//! [INPUT]: 原生窗口尺寸、oh-my-scene 启动页的等高线参数
//! [OUTPUT]: 深色渐变和向左淡出的地形线
//! [POS]: 启动页共用背景，按窗口尺寸缓存，不读取游戏资源
//! [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
use eframe::egui::{Color32 as C, Mesh, Painter, Rect, Shape, epaint::PathStroke, pos2, vec2};
use std::f32::consts::TAU;

pub const BASE: C = C::from_rgb(17, 22, 27);

#[derive(Default)]
pub(super) struct Contours {
    cache: Option<(Rect, Vec<Shape>)>,
}
impl Contours {
    pub fn paint(&mut self, p: &Painter, r: Rect) {
        if self.cache.as_ref().is_none_or(|(old, _)| *old != r) {
            let mut shapes = vec![gradient(r)];
            shapes.extend((0..68).map(|i| contour(r, i)));
            self.cache = Some((r, shapes));
        }
        if let Some((_, shapes)) = &self.cache {
            p.extend(shapes.iter().cloned());
        }
    }
}
fn gradient(r: Rect) -> Shape {
    const N: u32 = 32;
    let mut mesh = Mesh::default();
    for row in 0..=N {
        for col in 0..=N {
            let x = col as f32 / N as f32;
            let y = row as f32 / N as f32;
            let weight = (1. - ((x - 0.8) / 0.735).hypot((y - 0.6) / 0.552)).max(0.);
            let tint = |min: f32, delta: f32| (min + delta * weight).round() as u8;
            mesh.colored_vertex(
                pos2(r.left() + x * r.width(), r.top() + y * r.height()),
                C::from_rgb(tint(17., 20.), tint(22., 29.), tint(27., 32.)),
            );
            if row > 0 && col > 0 {
                let i = row * (N + 1) + col;
                mesh.add_triangle(i - N - 2, i - N - 1, i);
                mesh.add_triangle(i - N - 2, i, i - 1);
            }
        }
    }
    Shape::mesh(mesh)
}
fn contour(r: Rect, i: u32) -> Shape {
    let scale = (r.width() / 1300.).max(r.height() / 800.);
    let level = i as f32;
    let points = (0..360)
        .map(|j| {
            let t = j as f32 * TAU / 360.;
            let wave = 1.
                + 0.12 * (3. * t + level * 0.027).sin()
                + 0.06 * (7. * t).cos()
                + 0.035 * (12. * t - level * 0.09).sin();
            let radius = (32. + level * 10.) * wave;
            let x = radius * t.cos();
            let y = radius * t.sin() * 0.73 - 0.24 * x;
            r.center() + vec2(400. + x, -58. + y) * scale
        })
        .collect();
    let alpha = if i.is_multiple_of(5) { 138. } else { 65. };
    let stroke = PathStroke::new_uv((0.86 * scale).clamp(0.7, 1.5), move |_, p| {
        let fade = ((p.x - r.left() - r.width() * 0.15) / (r.width() * 0.67)).clamp(0., 1.);
        C::from_rgba_unmultiplied(222, 170, 115, (alpha * fade).round() as u8)
    });
    Shape::closed_line(points, stroke)
}
