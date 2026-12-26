//! [INPUT]: World 三维顶点、实际地形号、正交镜头、软件深度或 GPU 对应的拾取索引
//! [OUTPUT]: 软件帧、共用光照、可见表面坐标和顶点投影
//! [POS]: 立体预览与命令行出图共用，物理高度按原 XYZ 比例绘制
//! [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
use super::{C, ColorImage, Tile, ink, noise, pigment, raster, rgb};
use crate::world::{Point, World, XY};
use serde::{Deserialize, Serialize};
type V = [f32; 3];

#[derive(Debug, PartialEq, Clone, Copy, Serialize, Deserialize)]
pub struct View {
    pub center: XY,
    pub z: f64,
    pub span: f64,
    pub yaw: f64,
    pub tilt: f64,
    pub size: [usize; 2],
    pub wire: bool,
    #[serde(default)]
    pub terrain_only: bool,
}

#[derive(Clone, Copy)]
pub struct Lens {
    pub view: View,
    pub scale: f64,
    sx: f64,
    cx: f64,
    st: f64,
    ct: f64,
}
impl View {
    pub fn lens(self) -> Lens {
        let (sx, cx) = self.yaw.to_radians().sin_cos();
        let (st, ct) = self.tilt.to_radians().sin_cos();
        Lens {
            view: self,
            scale: self.size[0] as f64 / self.span,
            sx,
            cx,
            st,
            ct,
        }
    }
}
impl Lens {
    pub fn project(self, [x, y, z]: Point) -> V {
        let [a, b] = self.view.center;
        let (u, v, h) = (x - a, y - b, z - self.view.z);
        let back = self.cx * v - self.sx * u;
        let [w, t] = self.view.size;
        [
            (0.5 * w as f64 + self.scale * (self.cx * u + self.sx * v)) as f32,
            (0.5 * t as f64 - self.scale * (self.ct * back + self.st * h)) as f32,
            (self.ct * h - self.st * back) as f32,
        ]
    }
    pub fn unproject(self, [x, y, z]: V) -> Point {
        let [w, t] = self.view.size;
        let u = (x as f64 - 0.5 * w as f64) / self.scale;
        let v = (0.5 * t as f64 - y as f64) / self.scale;
        let back = self.ct * v - self.st * z as f64;
        [
            self.view.center[0] + self.cx * u - self.sx * back,
            self.view.center[1] + self.sx * u + self.cx * back,
            self.view.z + self.st * v + self.ct * z as f64,
        ]
    }
}

pub struct Buffer {
    pub lens: Lens,
    depth: Vec<f32>,
    picker: Option<super::gpu::Picker>,
}
impl Buffer {
    pub fn projected(w: &World, view: View) -> Self {
        let lens = view.lens();
        Self {
            lens,
            depth: vec![],
            picker: Some(super::gpu::Picker::new(w, lens)),
        }
    }
    fn empty(lens: Lens) -> Self {
        let [w, h] = lens.view.size;
        Self {
            lens,
            depth: vec![f32::NEG_INFINITY; w * h],
            picker: None,
        }
    }
    fn at(&self, x: f32, y: f32) -> Option<f32> {
        let [w, h] = self.lens.view.size;
        if x < 0. || y < 0. || x >= w as f32 || y >= h as f32 {
            return None;
        }
        if let Some(picker) = &self.picker {
            return picker.depth(x as usize, y as usize);
        }
        let z = self.depth[y as usize * w + x as usize];
        z.is_finite().then_some(z)
    }
    pub fn pick(&self, x: f32, y: f32) -> Option<XY> {
        let z = self.at(x, y)?;
        let [x, y, _] = self.lens.unproject([x.floor() + 0.5, y.floor() + 0.5, z]);
        Some([x, y])
    }
    pub fn visible(&self, pt: Point) -> Option<[f32; 2]> {
        let [x, y, z] = self.lens.project(pt);
        let front = self.at(x, y)?;
        (front - z < 2. / self.lens.scale as f32).then_some([x, y])
    }
    fn triangle(&mut self, pts: [V; 3], mut shade: impl FnMut(usize, V, f32)) {
        let tile = Tile {
            origin: [0.; 2],
            scale: 1.,
            size: self.lens.view.size,
        };
        let screen = pts.map(|[x, y, _]| [x, y]);
        let depth = pts.map(|v| v[2]);
        raster(tile, screen, |i, b, _| {
            let d = dot(depth, b);
            if d > self.depth[i] {
                self.depth[i] = d;
                shade(i, b, d)
            }
        });
    }
}

fn dot(a: V, b: V) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn blend([a, b, c]: [V; 3], w: V) -> V {
    [0, 1, 2].map(|i| dot([a[i], b[i], c[i]], w))
}
fn mix(a: V, b: V, t: f32) -> V {
    [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * t)
}
fn normal([a, b, c]: [Point; 3]) -> V {
    let [x, y, z] = [0, 1, 2].map(|i| b[i] - a[i]);
    let [u, v, w] = [0, 1, 2].map(|i| c[i] - a[i]);
    let n = [y * w - z * v, z * u - x * w, x * v - y * u];
    let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
    n.map(|v| (v * n[2].signum() / len.max(1e-14)) as f32)
}

fn amount(n: V) -> f32 {
    dot(n, [-0.755, 0.434, 0.492]) / dot(n, n).sqrt().max(1e-6)
}
pub(super) fn lighting(w: &World) -> (Vec<f32>, Vec<f32>, Vec<V>) {
    let mut hues = vec![[0.; 3]; w.points.len()];
    let mut weights = vec![0f32; w.points.len()];
    let mut smooth = vec![[0.; 3]; w.points.len()];
    let mut light = Vec::with_capacity(w.faces.len());
    for (i, f) in w.faces.iter().enumerate() {
        let t = ink(w, i);
        let n = normal(f.ids.map(|j| w.points[j]));
        for j in f.ids {
            if !matches!(t, 0 | 7 | 8) {
                weights[j] += 1.;
                for (c, v) in hues[j].iter_mut().zip(color(t, w.points[j][2] as f32, 0.)) {
                    *c += v
                }
            }
            for (val, t) in smooth[j].iter_mut().zip(n) {
                *val += t
            }
        }
        light.push(amount(n));
    }
    for (h, weight) in hues.iter_mut().zip(weights) {
        *h = h.map(|v| v / weight.max(1.));
    }
    (smooth.into_iter().map(amount).collect(), light, hues)
}
fn shadows(w: &World, view: View) -> (Vec<V>, Buffer) {
    let size = (view.size[0] * 3 / 2).clamp(512, 2304);
    let lens = View {
        size: [size; 2],
        yaw: -119.9,
        tilt: 60.5,
        span: 1.85 * view.span,
        ..view
    }
    .lens();
    let mut map = Buffer::empty(lens);
    let points: Vec<_> = w.points.iter().map(|&p| lens.project(p)).collect();
    for f in &w.faces {
        map.triangle(f.ids.map(|j| points[j]), |_, _, _| {});
    }
    (points, map)
}

fn altitudes(pts: [V; 3]) -> V {
    let [[a, b, _], [c, d, _], [e, f, _]] = pts;
    let area = ((c - a) * (f - b) - (e - a) * (d - b)).abs();
    [
        (e - c).hypot(f - d),
        (e - a).hypot(f - b),
        (c - a).hypot(d - b),
    ]
    .map(|v| area / v.max(1e-7))
}
pub(super) fn color(t: u8, z: f32, grain: f32) -> V {
    match t {
        0 => [29., 69., 86.],
        1 => mix(
            [81., 94., 69.],
            [217., 210., 194.],
            ((z - 3.15) * 0.32 + grain * 0.13).clamp(0., 1.),
        ),
        2 => [185., 167., 119.],
        3 => [128., 147., 97.],
        9..=11 => [62., 103., 77.],
        _ => pigment(t).map(|v| v as f32),
    }
}

struct Shader<'a> {
    kind: u8,
    light: V,
    hues: [V; 3],
    flat: f32,
    world: [V; 3],
    projected: [V; 3],
    sun: &'a Buffer,
    wire: Option<V>,
    span: f32,
}
impl Shader<'_> {
    fn color(&self, w: V, depth: f32) -> C {
        let [x, y, z] = blend(self.world, w);
        let grain = noise([x, y], 1.15) * 0.68 + noise([x, y], 7.5) * 0.32;
        let mut base = color(self.kind, z, grain);
        let [a, b, c] = w;
        if !matches!(self.kind, 0 | 7 | 8) && self.wire.is_none() {
            let depth = (a.min(b).min(c) * 2. + grain * 0.1).clamp(0., 0.6);
            base = mix(blend(self.hues, w), base, depth);
        }
        let detail = if matches!(self.kind, 9..=13) {
            0.13 * noise([x, y], 3.2)
        } else {
            0.
        };
        let base = base.map(|v| v * (1. + grain * 0.085 + detail));
        let light = 0.44 * self.flat + 0.56 * dot(self.light, w);
        let [u, v, d] = blend(self.projected, w);
        // ---- 斜面按投影坡度补偿深度采样的半像素偏差 ----
        let shadow = if self.flat <= 0.02 {
            0.
        } else {
            let bias = 0.81 / self.flat;
            self.sun.at(u, v).map_or(0., |h| {
                ((h - d) * self.sun.lens.scale as f32 - bias).clamp(0., 1.)
            })
        };
        let direct = (0.94 * light.max(0.) + 0.05) * (1. - shadow * 0.82);
        let ambient = [0.45, 0.52, 0.62];
        let mut color = [0, 1, 2].map(|i| base[i] * (ambient[i] + direct * [1.10, 1., 0.83][i]));
        if let Some(h) = self.wire {
            let distance = [0, 1, 2]
                .map(|i| h[i] * w[i])
                .into_iter()
                .fold(f32::MAX, f32::min);
            color = mix(color, [21., 29., 33.], (1.05 - distance).clamp(0., 0.82));
        }
        let haze = (0.04 - depth / self.span * 0.43).clamp(0., 0.54);
        rgb(mix(color, [173., 201., 210.], haze))
    }
}

// ---- 同一份三角网分别从光源和视点投影，背后的山谷不能穿过前景被点中 ----
pub fn draw(w: &World, view: View) -> (ColorImage, Buffer) {
    let lens = view.lens();
    let mut buffer = Buffer::empty(lens);
    let mut image = ColorImage::filled(view.size, C::from_rgb(29, 42, 51));
    let screen: Vec<_> = w.points.iter().map(|&p| lens.project(p)).collect();
    let (normals, direct, hues) = lighting(w);
    let (sun_pts, sun) = shadows(w, view);
    for (i, f) in w.faces.iter().enumerate() {
        if w.grid.areas[i] <= 5e-13 {
            continue;
        }
        let pts = f.ids.map(|j| screen[j]);
        let shader = Shader {
            kind: ink(w, i),
            light: f.ids.map(|j| normals[j]),
            hues: f.ids.map(|j| hues[j]),
            flat: direct[i],
            world: f.ids.map(|j| w.points[j].map(|v| v as f32)),
            projected: f.ids.map(|j| sun_pts[j]),
            sun: &sun,
            wire: view.wire.then(|| altitudes(pts)),
            span: view.span as f32,
        };
        buffer.triangle(pts, |k, b, d| image.pixels[k] = shader.color(b, d));
    }
    (image, buffer)
}

// ---- 反查屏幕位置时使用最近的可见面，结果与三角面绘制顺序无关 ----
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn depth_and_projection_agree_on_the_visible_surface() {
        let lens = View {
            center: [-19., -127.],
            z: 2.5,
            span: 155.,
            yaw: -37.,
            tilt: 68.,
            size: [800, 480],
            wire: false,
            terrain_only: false,
        }
        .lens();
        let point = [-12., -115., 6.4];
        let roundtrip = lens.unproject(lens.project(point));
        for (u, v) in point.iter().zip(roundtrip) {
            assert!((u - v).abs() < 0.00001);
        }
        for layers in [[2., 4.], [4., 2.]] {
            let mut buffer = Buffer::empty(lens);
            for d in layers {
                buffer.triangle(
                    [[380., 220., d], [420., 220., d], [400., 260., d]],
                    |_, _, _| {},
                );
            }
            let close = lens.unproject([400.5, 240.5, 4.]);
            let far = lens.unproject([400.5, 240.5, 2.]);
            let hit = buffer.pick(400., 240.).unwrap();
            assert!(crate::world::dist(hit, crate::world::xy(close)) < 0.00001);
            assert!(buffer.visible(close).is_some());
            assert!(buffer.visible(far).is_none());
            assert!(buffer.pick(10., 80.).is_none());
        }
    }
}
