//! [INPUT]: 平面镜头、拖动与滚轮、原图与草稿的可见版本
//! [OUTPUT]: 同机位立体预览缓存、深度拾取和贴地的路线投影
//! [POS]: 仅改变观察方式，地点和控制线仍然用世界坐标表达
//! [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
use super::render::{Buffer, View, draw};
use crate::{
    analysis::route::Route,
    viewer::{
        canvas::Camera,
        controls::{AQUA, INK, RED},
    },
    world::{World, XY, dist},
};
use eframe::egui::{
    self as eg, Color32 as C, Context, Painter, Pos2, Rect, TextureHandle, pos2, vec2,
};
use std::time::{Duration, Instant};

pub struct Frame {
    depth: Buffer,
    color: TextureHandle,
}

impl Frame {
    pub fn pick(&self, r: Rect, p: Pos2) -> Option<XY> {
        let [w, h] = self.depth.lens.view.size;
        let ratio = (p - r.min) / r.size();
        self.depth.pick(ratio.x * w as f32, ratio.y * h as f32)
    }
    pub fn pos(&self, r: Rect, w: &World, p: XY) -> Option<Pos2> {
        let [a, b] = self.depth.lens.view.size;
        let [x, y] = self.depth.visible([p[0], p[1], w.height(p)?])?;
        Some(r.min + r.size() * vec2(x / a as f32, y / b as f32))
    }
    pub fn route(&self, w: &World, c: &Camera, r: &Route, paint: &Painter) {
        let pos = |at| self.pos(c.screen, w, at);
        let col = if r.reachable { AQUA } else { RED };
        let mut last = None;
        for pair in r.points.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            let n = ((dist(a, b) * c.scale / 5.).ceil() as usize).clamp(1, 256);
            for j in 0..=n {
                let t = j as f64 / n as f64;
                let point = pos([0, 1].map(|i| a[i] + (b[i] - a[i]) * t));
                if let (Some(u), Some(v)) = (last, point) {
                    paint.line_segment([u, v], eg::Stroke::new(3., col));
                }
                last = point;
            }
        }
        for q in [r.start, r.end].into_iter().filter_map(pos) {
            paint.circle_filled(q, 7., INK);
            paint.circle_stroke(q, 8., eg::Stroke::new(2., col));
        }
    }
}

pub struct Orbit {
    pub active: bool,
    yaw: f64,
    tilt: f64,
    pivot: f64,
    frames: [Option<Frame>; 2],
    moved: Option<Instant>,
}
impl Default for Orbit {
    fn default() -> Self {
        Self {
            active: false,
            yaw: 17.,
            tilt: 56.,
            pivot: 0.,
            frames: [None, None],
            moved: None,
        }
    }
}
impl Orbit {
    pub fn reset(&mut self, z: f64) {
        self.pivot = z;
        self.yaw = 17.;
        self.tilt = 56.;
    }
    pub fn invalidate(&mut self) {
        self.frames = [None, None]
    }
    // ---- 正交视图中，同一像素上的物体投影位移相同，缩放无需借用上一帧深度 ----
    fn translate(&self, c: &mut Camera, pixels: eg::Vec2, units: f64) {
        let (s, t) = self.yaw.to_radians().sin_cos();
        let x = pixels.x as f64 * units;
        let y = -pixels.y as f64 * units / self.tilt.to_radians().cos();
        c.center[0] += x * t - y * s;
        c.center[1] += x * s + y * t;
    }
    fn zoom(&self, c: &mut Camera, cursor: Pos2, factor: f64) {
        let old = c.scale;
        let center = c.screen.center();
        c.zoom(factor, center);
        self.translate(c, cursor - center, 1. / old - 1. / c.scale);
    }
    pub fn input(&mut self, r: &eg::Response, c: &mut Camera) {
        let Some(cursor) = r.hover_pos().or_else(|| r.interact_pointer_pos()) else {
            return;
        };
        if r.double_clicked() {
            c.full();
            return;
        }
        let d = r.drag_delta();
        let (shift, k) = r.ctx.input(|i| {
            (
                i.modifiers.shift,
                (i.smooth_scroll_delta.y * 0.005).exp() * i.zoom_delta(),
            )
        });
        if r.dragged() {
            c.jump();
            if shift || r.dragged_by(eg::PointerButton::Secondary) {
                self.translate(c, -d, 1. / c.scale);
            } else {
                self.yaw = (self.yaw - d.x as f64 * 0.3).rem_euclid(360.);
                self.tilt = (self.tilt + d.y as f64 * 0.25).clamp(0., 78.);
            }
        }
        if k != 1. {
            self.zoom(c, cursor, k as f64);
        }
        if k != 1. || r.dragged() {
            self.moved = Some(Instant::now())
        }
    }
    fn view(&self, c: &Camera, wire: bool, size: [usize; 2]) -> View {
        View {
            center: c.center,
            z: self.pivot,
            span: c.screen.width() as f64 / c.scale,
            yaw: self.yaw,
            tilt: self.tilt,
            size,
            wire,
        }
    }
    pub fn camera(&self, c: &Camera, wire: bool) -> serde_json::Value {
        let [x, y] = [c.screen.width(), c.screen.height()];
        let view = self.view(c, wire, [x as usize, y as usize]);
        serde_json::json!({"mode":if self.active{"3d"}else{"map"},"center":view.center,"span":view.span,"size":view.size,"z":if self.active{view.z}else{0.},
            "tilt":if self.active{view.tilt}else{0.},"yaw":if self.active{view.yaw}else{0.},"wire":view.wire})
    }
    pub fn current(&self, base: bool) -> Option<&Frame> {
        if self.active {
            self.frames[base as usize].as_ref()
        } else {
            None
        }
    }
    fn resolution(&self, ctx: &Context, r: Rect) -> [usize; 2] {
        let moving = self
            .moved
            .is_some_and(|t| t.elapsed() < Duration::from_millis(110));
        let budget = if moving {
            ctx.request_repaint_after(Duration::from_millis(120));
            320_000.
        } else {
            2_800_000.
        };
        let ratio = ctx
            .pixels_per_point()
            .min((budget / r.area().max(1.)).sqrt());
        [r.width(), r.height()].map(|v| ((v * ratio).round() as usize).clamp(1, 4096))
    }
    pub fn paint(&mut self, w: &World, c: &Camera, wire: bool, base: bool, p: &Painter) {
        if c.moving() {
            self.moved = Some(Instant::now());
        }
        let view = self.view(c, wire, self.resolution(p.ctx(), c.screen));
        let slot = &mut self.frames[base as usize];
        if slot.as_ref().is_none_or(|f| f.depth.lens.view != view) {
            let (image, depth) = draw(w, view);
            let color = p
                .ctx()
                .load_texture("terrain", image, eg::TextureOptions::LINEAR);
            *slot = Some(Frame { depth, color });
        }
        let texture = &slot.as_ref().unwrap().color;
        p.image(
            texture.id(),
            c.screen,
            Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
            C::WHITE,
        );
    }
}

// ---- 斜视缩放须固定鼠标下的三维点，即便它不在镜头基面上 ----
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cursor_zoom_keeps_the_same_elevated_point_at_any_angle() {
        let w =
            World::parse("4\n0 0 0\n20 0 0\n20 20 0\n0 20 0\n2\n3 0 3 0 1 2\n3 0 3 0 2 3\n".into())
                .unwrap();
        let size = [920, 630];
        let rect = Rect::from_min_size(pos2(30., 20.), vec2(920., 630.));
        for (yaw, tilt) in [(0., 0.), (115., 47.), (23., 78.)] {
            let mut c = Camera::new(&w, rect);
            let orbit = Orbit {
                yaw,
                tilt,
                ..Default::default()
            };
            let pos = |camera: &Camera| {
                let [x, y, _] = orbit
                    .view(camera, false, size)
                    .lens()
                    .project([11., 8., 3.4]);
                rect.min + vec2(x, y)
            };
            let cursor = pos(&c);
            for k in [2., 0.4, 8., 0.05] {
                orbit.zoom(&mut c, cursor, k);
                assert!(pos(&c).distance(cursor) < 0.001);
            }
        }
    }
}
