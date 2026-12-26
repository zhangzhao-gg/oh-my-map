//! [INPUT]: wgpu 设备、地图版本、BRF 分件、正交镜头与目标纹理
//! [OUTPUT]: 日光深度与地形颜色两遍绘制，按地图和观察范围复用阴影
//! [POS]: 桌面直接展示显卡纹理，命令行在同一管线末端才读回 PNG
//! [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
mod desktop;
mod geometry;
mod output;
mod pick;
#[cfg(test)]
mod tests;

pub(super) use desktop::{Desktop, Screen};
pub(super) use geometry::Scene;
pub(super) use output::Target;
pub(super) use pick::Picker;

use super::render::View;
use crate::world::assets::Library;
use anyhow::{Context, Result};
use geometry::Models;
use output::Sampled;
use wgpu::*;

const COLOR: TextureFormat = TextureFormat::Rgba8Unorm;
const DEPTH: TextureFormat = TextureFormat::Depth32Float;
const SIDE: u32 = 2048;

struct Pipelines {
    ground: RenderPipeline,
    objects: RenderPipeline,
}
struct Shadow {
    view: TextureView,
    bind: BindGroup,
    last: Option<(Buffer, View)>,
}

pub struct Renderer {
    device: Device,
    queue: Queue,
    uniform: Buffer,
    camera: BindGroup,
    color: Pipelines,
    light: Pipelines,
    sun: Shadow,
    samples: Option<output::Samples>,
    images: BindGroupLayout,
    models: Models,
    pub backend: String,
}

impl Renderer {
    pub fn offscreen(lib: &Library) -> Result<Self> {
        let instance = Instance::new(&InstanceDescriptor::from_env_or_default());
        let adapter =
            pollster::block_on(instance.request_adapter(&RequestAdapterOptions::default()))
                .context("找不到可用的图形设备")?;
        let (device, queue) = pollster::block_on(adapter.request_device(&DeviceDescriptor {
            required_limits: Limits::downlevel_defaults().using_resolution(adapter.limits()),
            ..Default::default()
        }))
        .context("无法打开图形设备")?;
        Self::new(&device, &queue, &adapter, lib)
    }

    fn new(device: &Device, queue: &Queue, adapter: &Adapter, lib: &Library) -> Result<Self> {
        device.push_error_scope(ErrorFilter::Validation);
        let shader = device.create_shader_module(include_wgsl!("shader.wgsl"));
        let uniform = device.create_buffer(&BufferDescriptor {
            label: Some("camera"),
            size: 64,
            usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let camera_layout = device.create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: Some("camera"),
            entries: &[BindGroupLayoutEntry {
                binding: 0,
                visibility: ShaderStages::VERTEX_FRAGMENT,
                ty: BindingType::Buffer {
                    ty: BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let camera = device.create_bind_group(&BindGroupDescriptor {
            label: Some("camera"),
            layout: &camera_layout,
            entries: &[BindGroupEntry {
                binding: 0,
                resource: uniform.as_entire_binding(),
            }],
        });
        let images = Sampled::layout(device, false);
        let shadows = Sampled::layout(device, true);
        let light = Pipelines::new(device, &shader, &[&camera_layout, &images], true);
        let color = Pipelines::new(device, &shader, &[&camera_layout, &images, &shadows], false);
        let sun = Shadow::new(device, &shadows);
        let models = Models::upload(device, queue, &images, lib);
        if let Some(err) = pollster::block_on(device.pop_error_scope()) {
            anyhow::bail!("无法创建地图渲染管线 · {err}");
        }
        let info = adapter.get_info();
        Ok(Self {
            device: device.clone(),
            queue: queue.clone(),
            camera,
            uniform,
            sun,
            samples: None,
            color,
            light,
            models,
            images,
            backend: format!("{:?} · {}", info.backend, info.name),
        })
    }

    fn load_models(&mut self, lib: &Library) -> Result<()> {
        self.device.push_error_scope(ErrorFilter::Validation);
        self.models = Models::upload(&self.device, &self.queue, &self.images, lib);
        if let Some(err) = pollster::block_on(self.device.pop_error_scope()) {
            anyhow::bail!("地图模型上传失败 · {err}");
        }
        self.sun.last = None;
        Ok(())
    }

    pub fn paint(&mut self, scene: &Scene, view: View, target: &Target) {
        let sun = View {
            yaw: -119.9,
            tilt: 60.5,
            span: 1.85 * view.span,
            size: [SIDE as usize; 2],
            wire: false,
            terrain_only: view.terrain_only || view.wire,
            ..view
        };
        let [x, y] = view.center.map(|v| v as f32);
        let h = view.z as f32;
        let far = scene.radius + x.abs() + y.abs() + h.abs();
        let params = [
            [x, y, h, view.span as f32],
            basis(view),
            basis(sun),
            [
                view.size[0] as f32 / view.size[1] as f32,
                far,
                if view.wire {
                    1.
                } else if view.terrain_only {
                    -1.
                } else {
                    0.
                },
                sun.span as f32,
            ],
        ];
        self.queue
            .write_buffer(&self.uniform, 0, bytemuck::cast_slice(&params));
        let mut encoder = self.device.create_command_encoder(&Default::default());
        if self
            .sun
            .last
            .as_ref()
            .is_none_or(|(g, v)| Some(g) != scene.shadow_key() || *v != sun)
        {
            self.pass(&mut encoder, scene, &self.sun.view, None, !sun.terrain_only);
            self.sun.last = scene.shadow_key().map(|g| (g.clone(), sun));
        }
        if self.samples.as_ref().is_none_or(|s| s.size != target.size) {
            self.samples = Some(output::Samples::new(&self.device, target.size));
        }
        let samples = self.samples.as_ref().unwrap();
        self.pass(
            &mut encoder,
            scene,
            &samples.depth,
            Some((&samples.color, &target.view)),
            !sun.terrain_only,
        );
        self.queue.submit([encoder.finish()]);
    }

    fn pass(
        &self,
        encoder: &mut CommandEncoder,
        scene: &Scene,
        depth: &TextureView,
        color: Option<(&TextureView, &TextureView)>,
        models: bool,
    ) {
        let colors = [color.map(|(view, output)| RenderPassColorAttachment {
            view,
            resolve_target: Some(output),
            depth_slice: None,
            ops: Operations {
                load: LoadOp::Clear(Color {
                    r: 29. / 255.,
                    g: 42. / 255.,
                    b: 51. / 255.,
                    a: 1.,
                }),
                store: StoreOp::Discard,
            },
        })];
        let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
            label: Some(if color.is_some() {
                "terrain"
            } else {
                "sunlight"
            }),
            color_attachments: if color.is_some() { &colors } else { &[] },
            depth_stencil_attachment: Some(RenderPassDepthStencilAttachment {
                view: depth,
                depth_ops: Some(Operations {
                    load: LoadOp::Clear(1.),
                    store: if color.is_some() {
                        StoreOp::Discard
                    } else {
                        StoreOp::Store
                    },
                }),
                stencil_ops: None,
            }),
            ..Default::default()
        });
        scene.encode(&mut pass, self, color.is_none(), models);
    }
}

fn basis(view: View) -> [f32; 4] {
    let (s, c) = view.yaw.to_radians().sin_cos();
    let (st, ct) = view.tilt.to_radians().sin_cos();
    [s, c, st, ct].map(|n| n as f32)
}

impl Pipelines {
    fn new(
        device: &Device,
        shader: &ShaderModule,
        groups: &[&BindGroupLayout],
        shadow: bool,
    ) -> Self {
        let layout = device.create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some("world"),
            bind_group_layouts: groups,
            push_constant_ranges: &[],
        });
        let build = |objects, vs: &str, fs: Option<&str>| {
            let targets = [Some(ColorTargetState {
                format: COLOR,
                blend: None,
                write_mask: ColorWrites::ALL,
            })];
            device.create_render_pipeline(&RenderPipelineDescriptor {
                label: Some(vs),
                layout: Some(&layout),
                vertex: VertexState {
                    module: shader,
                    entry_point: Some(vs),
                    compilation_options: Default::default(),
                    buffers: &geometry::attributes(objects),
                },
                fragment: fs.map(|name| FragmentState {
                    module: shader,
                    entry_point: Some(name),
                    compilation_options: Default::default(),
                    targets: if shadow { &[] } else { &targets },
                }),
                primitive: PrimitiveState::default(),
                depth_stencil: Some(DepthStencilState {
                    format: DEPTH,
                    depth_write_enabled: true,
                    depth_compare: CompareFunction::Less,
                    stencil: StencilState::default(),
                    bias: DepthBiasState::default(),
                }),
                multisample: MultisampleState {
                    count: if shadow { 1 } else { 4 },
                    ..Default::default()
                },
                multiview: None,
                cache: None,
            })
        };
        if shadow {
            Self {
                ground: build(false, "sun_ground", None),
                objects: build(true, "sun_object", Some("cutout")),
            }
        } else {
            Self {
                ground: build(false, "ground", Some("land")),
                objects: build(true, "object", Some("material")),
            }
        }
    }
}

impl Shadow {
    fn new(device: &Device, layout: &BindGroupLayout) -> Self {
        let texture = output::texture(
            device,
            [SIDE, SIDE],
            DEPTH,
            TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING,
            1,
            1,
        );
        let view = texture.create_view(&Default::default());
        let sampler = device.create_sampler(&SamplerDescriptor {
            compare: Some(CompareFunction::LessEqual),
            mag_filter: FilterMode::Linear,
            min_filter: FilterMode::Linear,
            ..Default::default()
        });
        Self {
            bind: Sampled::bind(device, layout, &view, &sampler),
            view,
            last: None,
        }
    }
}
