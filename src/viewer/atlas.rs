//! [INPUT]: 视口中心、缩放、地图高程和桌面绘制上下文
//! [OUTPUT]: 一张常驻全图和按需更新的高清局部底图
//! [POS]: 复用 relief 的地貌渲染，拖动中仅变换纹理，不阻塞交互
//! [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
use super::{
    canvas::Camera,
    eg,
    relief::{Relief, Tile},
};
use crate::world::World;
use eg::{Color32 as C, ColorImage, Context, Rect, TextureHandle, pos2};
use std::{
    sync::{Arc, mpsc},
    time::{Duration, Instant},
};

struct Layer {
    tile: Tile,
    texture: TextureHandle,
}
impl Layer {
    fn new(ctx: &Context, tile: Tile, image: ColorImage) -> Self {
        Self {
            tile,
            texture: ctx.load_texture("relief", image, eg::TextureOptions::LINEAR),
        }
    }
    fn rect(&self, c: &Camera) -> Rect {
        Rect::from_two_pos(c.pos(self.tile.origin), c.pos(self.tile.end()))
    }
    fn paint(&self, c: &Camera, p: &eg::Painter) {
        p.image(
            self.texture.id(),
            self.rect(c),
            Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)),
            C::WHITE,
        );
    }
}
type Picture = (Tile, ColorImage);
pub struct Atlas {
    field: Arc<Relief>,
    world: Layer,
    detail: Option<Layer>,
    queue: Option<mpsc::Receiver<Picture>>,
    last_view: [f64; 3],
    changed: Instant,
}
impl Atlas {
    pub fn new(ctx: &Context, w: &World) -> Self {
        let field = Arc::new(Relief::new(w));
        let [[x, y], [a, b]] = w.bounds;
        let scale = 1728. / (a - x).max(b - y);
        let size = [a - x, b - y].map(|v| ((v * scale).ceil() as usize).max(1));
        let tile = Tile {
            origin: [x, b],
            scale,
            size,
        };
        let world = Layer::new(ctx, tile, field.image(tile));
        Self {
            field,
            world,
            detail: None,
            queue: None,
            last_view: [0.; 3],
            changed: Instant::now(),
        }
    }
    fn fetch(&mut self, ctx: &Context) {
        let Some(rx) = &self.queue else { return };
        match rx.try_recv() {
            Ok((tile, img)) => self.detail = Some(Layer::new(ctx, tile, img)),
            Err(mpsc::TryRecvError::Empty) => {
                ctx.request_repaint_after(Duration::from_millis(40));
                return;
            }
            Err(mpsc::TryRecvError::Disconnected) => {}
        }
        self.queue = None;
    }
    fn request(&mut self, c: &Camera, scale: f64, ctx: &Context) {
        let delay = Duration::from_millis(85);
        if self.queue.is_some() {
            return;
        }
        if self.changed.elapsed() < delay {
            ctx.request_repaint_after(delay);
            return;
        }
        let size = [c.screen.width(), c.screen.height()]
            .map(|len| ((len as f64 * 1.32 * scale / c.scale).ceil() as usize).clamp(1, 3072));
        let origin = [
            c.center[0] - size[0] as f64 * 0.5 / scale,
            c.center[1] + size[1] as f64 * 0.5 / scale,
        ];
        let tile = Tile {
            origin,
            size,
            scale,
        };
        let (tx, rx) = mpsc::channel();
        self.queue = Some(rx);
        let field = self.field.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let image = field.image(tile);
            if tx.send((tile, image)).is_ok() {
                ctx.request_repaint()
            }
        });
    }
    pub fn prepare(&mut self, c: &Camera, ctx: &Context) -> bool {
        self.fetch(ctx);
        let key = [c.center[0], c.center[1], c.scale];
        if key != self.last_view {
            self.changed = Instant::now();
            self.last_view = key
        }
        let px = ctx.pixels_per_point().clamp(1.55, 1.8);
        let scale = c.scale * px.min(2240. / c.screen.width().max(c.screen.height())) as f64;
        if scale <= self.world.tile.scale * 1.12 {
            return false;
        }
        let ready = self.detail.as_ref().is_some_and(|d| {
            d.rect(c).contains_rect(c.screen) && (0.73..=1.35).contains(&(scale / d.tile.scale))
        });
        if !ready {
            self.request(c, scale, ctx)
        }
        true
    }
    pub fn paint(&self, c: &Camera, p: &eg::Painter, detailed: bool) {
        if detailed
            && let Some(tile) = &self.detail
            && tile.rect(c).intersects(c.screen)
        {
            if !tile.rect(c).contains_rect(c.screen) {
                self.world.paint(c, p)
            }
            tile.paint(c, p);
            return;
        }
        self.world.paint(c, p);
    }
}
