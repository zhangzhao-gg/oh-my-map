//! [INPUT]: World 三角网、Studio 几何、RGBA 贴图与模型放置记录
//! [OUTPUT]: 分批上传的地表、批量实例与地点占地范围，跨版本共享的 BRF 与 DDS
//! [POS]: 桌面和离屏的 GPU 场景装配，保持磁盘的世界坐标和实际高度
//! [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
use super::{
    super::{
        ink,
        render::{color, lighting},
    },
    Renderer, Sampled,
};
use crate::world::{
    World,
    assets::{Image, Library, Part},
};
use std::collections::BTreeMap;
use wgpu::util::DeviceExt;

fn buffer<T: bytemuck::Pod>(
    device: &wgpu::Device,
    label: &str,
    values: &[T],
    usage: wgpu::BufferUsages,
) -> wgpu::Buffer {
    device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some(label),
        contents: bytemuck::cast_slice(values),
        usage,
    })
}

struct Mesh {
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
    count: u32,
    diffuse: wgpu::BindGroup,
    radius: f32,
}

impl Mesh {
    fn upload(device: &wgpu::Device, part: &Part, diffuse: &wgpu::BindGroup) -> Self {
        let g = &part.geometry;
        let mut radius = 0f32;
        let vertices: Vec<_> = g
            .positions
            .chunks_exact(3)
            .enumerate()
            .map(|(i, p)| {
                let j = i * 3;
                radius = radius.max(p[0].hypot(p[1]));
                let tint = |n: usize| f32::from(g.colors[j + n]) / 255.;
                [
                    p[0],
                    p[1],
                    p[2],
                    g.normals[j],
                    g.normals[j + 1],
                    g.normals[j + 2],
                    g.uv[i * 2],
                    g.uv[i * 2 + 1],
                    tint(0),
                    tint(1),
                    tint(2),
                    part.alpha_cutoff,
                ]
            })
            .collect();
        Self {
            vertices: buffer(device, "BRF", &vertices, wgpu::BufferUsages::VERTEX),
            indices: buffer(device, "BRF indices", &g.indices, wgpu::BufferUsages::INDEX),
            count: g.indices.len() as u32,
            diffuse: diffuse.clone(),
            radius,
        }
    }
}

pub(super) struct Models {
    data: BTreeMap<String, Vec<Mesh>>,
    pub base: wgpu::BindGroup,
}

impl Models {
    pub fn upload(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        layout: &wgpu::BindGroupLayout,
        library: &Library,
    ) -> Self {
        let base = Sampled::diffuse(device, queue, layout, &Image::solid());
        let textures: BTreeMap<_, _> = library
            .images
            .iter()
            .map(|(id, image)| (id, Sampled::diffuse(device, queue, layout, image)))
            .collect();
        let upload = |part: &Part| {
            let image = part
                .image_key
                .as_ref()
                .and_then(|key| textures.get(key))
                .unwrap_or(&base);
            Mesh::upload(device, part, image)
        };
        let data = library
            .models
            .iter()
            .map(|(name, parts)| (name.clone(), parts.iter().map(upload).collect()))
            .collect();
        Self { data, base }
    }
}

pub struct Scene {
    ground: Vec<(wgpu::Buffer, u32)>,
    pub(super) footprints: BTreeMap<String, f32>,
    instances: Vec<(String, wgpu::Buffer, u32)>,
    pub summary: serde_json::Value,
    pub(super) radius: f32,
}

// ---- 实体桥下接续相邻的河面，桥头接续岸边。线框仍按通行角色着色 ----
fn bridge_base(w: &World, i: usize) -> u8 {
    let mut adjacent = w.grid.neighbors[i].iter().map(|&j| ink(w, j));
    if adjacent.clone().any(|k| k == 8) {
        return 8;
    }
    adjacent
        .find(|&k| k != 7)
        .unwrap_or(w.faces[i].terrain as u8)
}

impl Scene {
    pub fn new(r: &Renderer, w: &World, lib: &Library) -> Self {
        let (smooth, direct, hues) = lighting(w);
        let layout = lib.layout(w);
        let footprints: BTreeMap<_, _> = layout
            .sites
            .iter()
            .filter_map(|s| {
                let parts = r.models.data.get(&s.mesh)?;
                let radius = parts.iter().map(|m| m.radius).fold(0., f32::max);
                Some((s.id.clone(), radius * s.transform.scale.abs()))
            })
            .collect();
        // ---- 限制暂存区大小。每批都是完整三角形，保证线框的重心坐标不跨批 ----
        const BATCH: usize = 96_000 * 3;
        let mut ground = Vec::new();
        let mut vertices = Vec::with_capacity((w.faces.len() * 3).min(BATCH));
        let mut upload = |v: &[[f32; 12]]| {
            ground.push((
                buffer(&r.device, "terrain", v, wgpu::BufferUsages::VERTEX),
                v.len() as u32,
            ));
        };
        for (i, f) in w.faces.iter().enumerate() {
            if w.grid.areas[i] <= 5e-13 {
                continue;
            }
            let kind = ink(w, i);
            let bridge = w.bridge[i].is_some_and(|id| footprints.contains_key(&w.places[id].id));
            let pigment = if bridge { bridge_base(w, i) } else { kind };
            // ---- 低字节给实景，高字节给通行视图。桥下的河流与可走的桥面单独表示 ----
            let surface = f32::from(u16::from_le_bytes([pigment, kind]));
            for j in f.ids {
                let [x, y, z] = w.points[j].map(|p| p as f32);
                // ---- 水面不使用陆地混色，用同一个插值通道记录与陆地共用的顶点 ----
                let [a, b, c] = if matches!(pigment, 0 | 8) {
                    [f32::from(hues[j][0] > 0.), 0., 0.]
                } else {
                    hues[j]
                };
                let [r, g, b0] = color(pigment, z, 0.);
                vertices.push([x, y, z, surface, a, b, c, smooth[j], direct[i], r, g, b0]);
            }
            if vertices.len() == BATCH {
                upload(&vertices);
                vertices.clear();
            }
        }
        if !vertices.is_empty() {
            upload(&vertices);
        }
        let instances = layout
            .groups
            .iter()
            .map(|(name, group)| {
                let tree = f32::from(lib.is_tree(name));
                let transforms: Vec<_> = group
                    .iter()
                    .map(|placement| {
                        let [x, y, z] = placement.position;
                        let (s, c) = placement.yaw.to_radians().sin_cos();
                        [x, y, z, placement.scale, s, c, tree, 0.]
                    })
                    .collect();
                (
                    name.clone(),
                    buffer(
                        &r.device,
                        "instances",
                        &transforms,
                        wgpu::BufferUsages::VERTEX,
                    ),
                    transforms.len() as u32,
                )
            })
            .collect();
        let radius = w
            .points
            .iter()
            .map(|p| (p[0].abs() + p[1].abs() + p[2].abs()) as f32)
            .fold(1., f32::max)
            + 32.;
        Self {
            ground,
            footprints,
            instances,
            radius,
            summary: lib.summary(&layout),
        }
    }

    pub(super) fn shadow_key(&self) -> Option<&wgpu::Buffer> {
        self.ground.first().map(|(buffer, _)| buffer)
    }
    pub(super) fn encode(
        &self,
        p: &mut wgpu::RenderPass<'_>,
        r: &Renderer,
        shadow: bool,
        models: bool,
    ) {
        let pair = if shadow { &r.light } else { &r.color };
        p.set_pipeline(&pair.ground);
        p.set_bind_group(0, &r.camera, &[]);
        p.set_bind_group(1, &r.models.base, &[]);
        if !shadow {
            p.set_bind_group(2, &r.sun.bind, &[]);
        }
        for (vertices, n) in &self.ground {
            p.set_vertex_buffer(0, vertices.slice(..));
            p.draw(0..*n, 0..1);
        }
        if !models {
            return;
        }
        p.set_pipeline(&pair.objects);
        for (name, instances, n) in &self.instances {
            let Some(meshes) = r.models.data.get(name) else {
                continue;
            };
            p.set_vertex_buffer(1, instances.slice(..));
            for mesh in meshes {
                p.set_vertex_buffer(0, mesh.vertices.slice(..));
                p.set_index_buffer(mesh.indices.slice(..), wgpu::IndexFormat::Uint32);
                p.set_bind_group(1, &mesh.diffuse, &[]);
                p.draw_indexed(0..mesh.count, 0, 0..*n);
            }
        }
    }
}

pub(super) fn attributes(objects: bool) -> Vec<wgpu::VertexBufferLayout<'static>> {
    use wgpu::{VertexBufferLayout as Layout, VertexStepMode as Step};
    const GROUND: [wgpu::VertexAttribute; 3] =
        wgpu::vertex_attr_array![0=>Float32x4,1=>Float32x4,2=>Float32x4];
    const OBJECT: [wgpu::VertexAttribute; 4] =
        wgpu::vertex_attr_array![0=>Float32x3,1=>Float32x3,2=>Float32x2,3=>Float32x4];
    const INSTANCE: [wgpu::VertexAttribute; 2] =
        wgpu::vertex_attr_array![4=>Float32x4,5=>Float32x4];
    if objects {
        vec![
            Layout {
                array_stride: 48,
                step_mode: Step::Vertex,
                attributes: &OBJECT,
            },
            Layout {
                array_stride: 32,
                step_mode: Step::Instance,
                attributes: &INSTANCE,
            },
        ]
    } else {
        vec![Layout {
            array_stride: 48,
            step_mode: Step::Vertex,
            attributes: &GROUND,
        }]
    }
}
