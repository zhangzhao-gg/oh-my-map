//! [INPUT]: 原始三角面、地形角色、顶点高度和目标采样区域
//! [OUTPUT]: 平面与立体地形、离屏 PNG 和三组同机位比较图
//! [POS]: 顶视与立体预览共享地形分类，展示插值不参与地点或通行计算
//! [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
pub(crate) mod export;
mod gpu;
pub(super) mod orbit;
pub(crate) mod proof;
mod render;
use super::eg::{Color32 as C, ColorImage};
use crate::world::{Role, World, XY};

pub const SEA: C = C::from_rgb(22, 45, 61);
const BRIDGE: u8 = 7;
pub fn pigment(t: u8) -> [u8; 3] {
    match t {
        0 => [22, 45, 61],
        1 => [129, 122, 105],
        2 => [186, 167, 105],
        3 => [129, 151, 106],
        4 => [202, 219, 221],
        5 => [209, 179, 126],
        BRIDGE => [241, 190, 112],
        8 => [63, 120, 146],
        9..=11 | 13 => [51, 95, 73],
        12 => [138, 177, 168],
        _ => [167, 113, 145],
    }
}
pub fn ink(w: &World, i: usize) -> u8 {
    match w.role(i) {
        Role::Bridge => BRIDGE,
        Role::Sea => 0,
        _ => w.faces[i].terrain as u8,
    }
}
#[derive(Clone, Copy)]
pub struct Tile {
    pub origin: XY,
    pub scale: f64,
    pub size: [usize; 2],
}
impl Tile {
    pub fn end(&self) -> XY {
        [
            self.origin[0] + self.size[0] as f64 / self.scale,
            self.origin[1] - self.size[1] as f64 / self.scale,
        ]
    }
    fn pos(&self, [x, y]: XY) -> [f32; 2] {
        [
            ((x - self.origin[0]) * self.scale) as f32,
            ((self.origin[1] - y) * self.scale) as f32,
        ]
    }
}
#[derive(Clone, Copy, Default)]
struct Vertex {
    at: XY,
    z: f32,
    light: f32,
    rgb: [f32; 3],
    weight: f32,
}
struct Triangle {
    ids: [usize; 3],
    kind: u8,
    light: f32,
}
pub struct Relief {
    verts: Vec<Vertex>,
    tri: Vec<Triangle>,
}
fn shade(w: &World, ids: [usize; 3]) -> f32 {
    let [a, b, c] = ids.map(|i| w.points[i]);
    let [x, y, z] = [0, 1, 2].map(|i| b[i] - a[i]);
    let [u, v, h] = [0, 1, 2].map(|i| c[i] - a[i]);
    let area = x * v - y * u;
    if area.abs() < 1e-12 {
        return 0.;
    }
    let dx = (z * v - y * h) / area;
    let dy = (x * h - z * u) / area;
    ((dx - dy) / (dx * dx + dy * dy + 0.13).sqrt()) as f32
}

impl Relief {
    pub fn new(w: &World) -> Self {
        let mut verts: Vec<_> = w
            .points
            .iter()
            .map(|&[x, y, z]| Vertex {
                at: [x, y],
                z: z as f32,
                ..Vertex::default()
            })
            .collect();
        let mut tri = Vec::new();
        for (i, f) in w.faces.iter().enumerate() {
            let kind = ink(w, i);
            if kind == 0 || w.grid.areas[i] <= 5e-13 {
                continue;
            }
            let light = shade(w, f.ids);
            tri.push(Triangle {
                ids: f.ids,
                kind,
                light,
            });
            if kind == 8 || kind == BRIDGE {
                continue;
            }
            let color = pigment(kind);
            for id in f.ids {
                let v = &mut verts[id];
                v.weight += 1.;
                v.light += light;
                for (x, tint) in v.rgb.iter_mut().zip(color) {
                    *x += tint as f32
                }
            }
        }
        for vertex in &mut verts {
            let n = vertex.weight.max(1.);
            vertex.light /= n;
            vertex.rgb = vertex.rgb.map(|v| v / n);
        }
        Self { verts, tri }
    }
    pub fn image(&self, t: Tile) -> ColorImage {
        let [width, height] = t.size;
        let mut pixels = vec![SEA; width * height];
        let mut dist = vec![255u8; width * height];
        let uv: Vec<_> = self.verts.iter().map(|v| t.pos(v.at)).collect();
        for face in &self.tri {
            let pts = face.ids.map(|i| uv[i]);
            let verts = face.ids.map(|i| self.verts[i]);
            raster(t, pts, |i, weights, p| {
                pixels[i] = land(face, verts, weights, p, t.scale as f32);
                dist[i] = 0;
            });
        }
        water(&mut pixels, &mut dist, t);
        ColorImage::new(t.size, pixels)
    }
}
// ---- 在采样点计算重心坐标，地形边界始终使用原面 ----
fn raster(
    t: Tile,
    [[ax, ay], [bx, by], [cx, cy]]: [[f32; 2]; 3],
    mut paint: impl FnMut(usize, [f32; 3], [f32; 2]),
) {
    let [w, h] = t.size;
    let x0 = ax.min(bx).min(cx).floor() as usize;
    let x1 = (ax.max(bx).max(cx).ceil() as usize).min(w);
    let y0 = ay.min(by).min(cy).floor() as usize;
    let y1 = (ay.max(by).max(cy).ceil() as usize).min(h);
    if x0 >= x1 || y0 >= y1 {
        return;
    }
    let d = (by - cy) * (ax - cx) + (cx - bx) * (ay - cy);
    if d.abs() < 1e-10 {
        return;
    }
    let inv = 1. / d;
    let res = 1. / t.scale as f32;
    for j in y0..y1 {
        let y = j as f32 + 0.5;
        for i in x0..x1 {
            let x = i as f32 + 0.5;
            let u = ((by - cy) * (x - cx) + (cx - bx) * (y - cy)) * inv;
            let v = ((cy - ay) * (x - cx) + (ax - cx) * (y - cy)) * inv;
            let k = 1. - u - v;
            if u.min(v).min(k) < -0.00001 {
                continue;
            }
            paint(
                j * w + i,
                [u, v, k],
                [t.origin[0] as f32 + x * res, t.origin[1] as f32 - y * res],
            );
        }
    }
}
fn hash(x: i32, y: i32) -> f32 {
    let mut n = (x as u32).wrapping_mul(0x9e3779b9) ^ (y as u32).wrapping_mul(0xc2b2ae35);
    n = (n ^ (n >> 16)).wrapping_mul(0x7feb352d);
    n = (n ^ (n >> 15)).wrapping_mul(0x846ca68b);
    ((n ^ (n >> 16)) as f32) * (2. / u32::MAX as f32) - 1.
}
fn noise([x, y]: [f32; 2], rate: f32) -> f32 {
    let a = x * rate;
    let b = y * rate;
    let (i, j) = (a.floor() as i32, b.floor() as i32);
    let (dx, dy) = (a - i as f32, b - j as f32);
    let p = hash(i, j) * (1. - dx) + hash(i.wrapping_add(1), j) * dx;
    let q =
        hash(i, j.wrapping_add(1)) * (1. - dx) + hash(i.wrapping_add(1), j.wrapping_add(1)) * dx;
    p + (q - p) * dy
}
fn rgb([r, g, b]: [f32; 3]) -> C {
    C::from_rgb(r as u8, g as u8, b as u8)
}
fn land(f: &Triangle, [a, b, c]: [Vertex; 3], [u, v, k]: [f32; 3], p: [f32; 2], scale: f32) -> C {
    let base = pigment(f.kind);
    if f.kind == 8 || f.kind == BRIDGE {
        let v = noise(p, 0.6) * 5.0;
        return rgb(base.map(|k| k as f32 + v));
    }
    let z = a.z * u + b.z * v + c.z * k;
    let normal = a.light * u + b.light * v + c.light * k;
    let features = noise(p, 0.68);
    let grain = noise(p, scale.min(10.));
    let detail = noise(p, 2.7_f32.min(scale * 0.7));
    let forest = matches!(f.kind, 9..=13);
    let mountain = f.kind == 1;
    let roughness = if forest { 0.21 } else { 0.05 };
    let texture = features * 0.063 + grain * 0.038 + detail * roughness;
    let hill = normal * 0.34 + f.light * 0.052;
    let mut light = (0.95 + hill + texture + z.clamp(-1., 5.) * 0.023).clamp(0.48, 1.54);
    let mut snow = 0.;
    if mountain {
        snow = ((z + features * 0.4 - 2.65) * 0.24).clamp(0., 0.8);
        let contour = (z * 2. + 0.5).fract() - 0.5;
        if scale > 4. && contour.abs() < 0.03 {
            light *= 0.92
        }
    }
    let edge = (u.min(v).min(k) * 3.).clamp(0., 1.);
    let tint = (0.14 + edge * 0.61 + features * 0.22).clamp(0., 1.);
    rgb([0, 1, 2].map(|i| {
        let smooth = a.rgb[i] * u + b.rgb[i] * v + c.rgb[i] * k;
        let color = smooth + (base[i] as f32 - smooth) * tint;
        ((1. - snow) * color + snow * [225., 222., 206.][i]) * light
    }))
}
// ---- 两次距离传播绘出浅水带，航线不改变海岸形状 ----
fn water(pixels: &mut [C], d: &mut [u8], t: Tile) {
    let [w, h] = t.size;
    for y in 0..h {
        for x in 0..w {
            let i = y * w + x;
            if d[i] == 0 {
                continue;
            }
            if x > 0 {
                d[i] = d[i].min(d[i - 1].saturating_add(3))
            }
            if y > 0 {
                d[i] = d[i].min(d[i - w].saturating_add(3));
                if x > 0 {
                    d[i] = d[i].min(d[i - w - 1].saturating_add(4))
                }
                if x + 1 < w {
                    d[i] = d[i].min(d[i - w + 1].saturating_add(4))
                }
            }
        }
    }
    let fade = (t.scale as f32 * 4.0).clamp(14., 41.);
    for y in (0..h).rev() {
        for x in (0..w).rev() {
            let i = y * w + x;
            if d[i] == 0 {
                continue;
            }
            if x + 1 < w {
                d[i] = d[i].min(d[i + 1].saturating_add(3))
            }
            if y + 1 < h {
                d[i] = d[i].min(d[i + w].saturating_add(3));
                if x + 1 < w {
                    d[i] = d[i].min(d[i + w + 1].saturating_add(4))
                }
                if x > 0 {
                    d[i] = d[i].min(d[i + w - 1].saturating_add(4))
                }
            }
            if d[i] == 255 {
                continue;
            }
            let steps = d[i] as f32 / 3.;
            let f = 1. / (1. + steps * steps * 2. / (fade * fade));
            let mix = f * (1. - steps / 85.);
            let edge = if d[i] <= 4 { 0.5 } else { 0. };
            let ring = if d[i] == (fade * 1.5) as u8 || d[i] == (fade * 2.8) as u8 {
                7.
            } else {
                0.
            };
            pixels[i] = rgb([
                SEA.r() as f32 + 27. * mix + 137. * edge + ring,
                SEA.g() as f32 + 54. * mix + 120. * edge + ring,
                SEA.b() as f32 + 50. * mix + 79. * edge + ring,
            ]);
        }
    }
}
