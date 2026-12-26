//! [INPUT]: MOD 原图、当前草稿、可选路线和焦点
//! [OUTPUT]: 原生全窗口地图、同机位对比、自动刷新与人工确认
//! [POS]: 地图验收入口，协调画面、检索和面板，不提供直接编辑工具
//! [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
mod atlas;
mod canvas;
mod controls;
mod panels;
mod relief;
#[cfg(test)]
#[path = "../tests/desktop.rs"]
mod tests;
mod toolbar;
use crate::{
    analysis::{
        risk::{self, Report},
        route::{Query, Route},
    },
    draft::{self, Plan},
    world::{DiskStamp, World, XY},
};
use anyhow::{Result, ensure};
use atlas::Atlas;
use canvas::{Camera, Layers, Outline, Pin};
use controls::*;
use eframe::egui::{self as eg, Color32 as C, Context, Key, Rect, pos2, vec2};
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

struct Preview {
    plan: Plan,
    atlas: Option<Atlas>,
    outline: Outline,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Pane {
    Draft,
    Risk,
    Layers,
    Map,
}
struct Toast {
    message: String,
    until: Instant,
}
struct App {
    dir: PathBuf,
    base: World,
    original: Atlas,
    baseline: Report,
    preview: Option<Preview>,
    stamp: DiskStamp,
    revision: Option<String>,
    checked: Instant,
    camera: Camera,
    layers: Layers,
    hover: Option<XY>,
    pin: Option<Pin>,
    pane: Option<Pane>,
    confirm: bool,
    before: bool,
    holding: bool,
    search: String,
    searching: bool,
    cursor: usize,
    problem: Option<String>,
    toast: Option<Toast>,
    query: Option<Query>,
    routes: Vec<(Route, Route)>,
    route_index: usize,
}
fn screen(ctx: &Context) -> Rect {
    let r = ctx.content_rect();
    if r.width() > 5000. || r.height() > 5000. || r.width() < 5. {
        Rect::from_min_size(pos2(0., 0.), vec2(1320., 820.))
    } else {
        r
    }
}
impl App {
    fn load(
        ctx: &Context,
        dir: PathBuf,
        w: World,
        focus_draft: bool,
        focus: Option<String>,
        query: Option<Query>,
    ) -> Result<Self> {
        let mut app = Self {
            camera: Camera::new(&w, screen(ctx)),
            original: Atlas::new(ctx, &w),
            baseline: risk::validate(&w),
            preview: None,
            stamp: World::disk_stamp(&dir),
            dir,
            base: w,
            revision: None,
            checked: Instant::now(),
            layers: Layers::default(),
            hover: None,
            pin: None,
            pane: None,
            confirm: false,
            before: false,
            holding: false,
            search: String::new(),
            searching: false,
            cursor: 0,
            problem: None,
            toast: None,
            query,
            routes: vec![],
            route_index: 0,
        };
        if let Err(e) = app.refresh(ctx, true) {
            if focus_draft {
                return Err(e);
            }
            app.failed(e);
        }
        if focus_draft {
            ensure!(app.preview.is_some(), "当前没有草稿，使用 view 查看原图")
        }
        if let Some(s) = focus {
            let point = app.world().point(&s)?;
            app.locate(
                Pin {
                    point,
                    site: app.world().resolve(&s).ok(),
                },
                false,
            );
        } else if app.query.is_some() {
            app.frame_route()
        } else if app.preview.is_some() {
            app.frame_changes()
        }
        app.camera.jump();
        Ok(app)
    }
    fn message(&mut self, s: impl Into<String>) {
        self.toast = Some(Toast {
            message: s.into(),
            until: Instant::now() + Duration::from_secs(3),
        });
    }
    fn failed(&mut self, e: anyhow::Error) {
        self.confirm = false;
        self.preview = None;
        self.routes.clear();
        self.problem = Some(format!("{e:#}"));
    }
    fn plan(&self) -> Option<&Plan> {
        self.preview.as_ref().map(|p| &p.plan)
    }
    fn showing_base(&self) -> bool {
        self.preview.is_none() || self.before || self.holding
    }
    fn world(&self) -> &World {
        if !self.showing_base()
            && let Some(p) = &self.preview
        {
            &p.plan.world
        } else {
            &self.base
        }
    }
    fn confirm_apply(&mut self, ctx: &Context) {
        self.confirm = false;
        let Some(plan) = self.plan() else { return };
        match draft::apply(&self.dir, plan) {
            Ok(path) => {
                self.pane = None;
                let note = format!(
                    "已应用草稿，备份在 .oh-my-map/{}",
                    path.file_name().unwrap_or_default().to_string_lossy()
                );
                self.reload(ctx);
                self.message(note);
            }
            Err(e) => {
                self.reload(ctx);
                self.message(format!("应用中止 · {e:#}"));
            }
        }
    }
    fn reload(&mut self, ctx: &Context) {
        self.stamp.clear();
        if let Err(e) = self.refresh(ctx, true) {
            self.failed(e)
        }
    }
    fn refresh(&mut self, ctx: &Context, force: bool) -> Result<()> {
        self.checked = Instant::now();
        let data = draft::read(&self.dir)?;
        let revision = data.as_deref().map(draft::sha);
        let stamp = World::disk_stamp(&self.dir);
        let map_changed = stamp != self.stamp;
        if !force && !map_changed && self.revision == revision && self.problem.is_none() {
            return Ok(());
        }
        self.confirm = false;
        if map_changed {
            let w = World::load(&self.dir)?;
            self.original = Atlas::new(ctx, &w);
            self.baseline = risk::validate(&w);
            self.base = w;
            self.pin = None;
            self.stamp = stamp;
        }
        let new_draft = self.preview.is_none();
        self.preview = if let Some(raw) = data {
            let plan = draft::review(&self.base, &raw)?;
            let outline = Outline::new(&plan);
            let changed = !plan.faces.is_empty()
                || !plan.vertices.is_empty()
                || plan.world.bridge != self.base.bridge;
            let atlas = changed.then(|| Atlas::new(ctx, &plan.world));
            Some(Preview {
                plan,
                outline,
                atlas,
            })
        } else {
            None
        };
        self.before = false;
        self.problem = None;
        self.revision = revision;
        self.compute_routes()?;
        if !force {
            if new_draft && self.preview.is_some() {
                self.frame_changes()
            }
            self.message(if self.preview.is_some() {
                "草稿已更新"
            } else {
                "已刷新原图"
            });
        }
        Ok(())
    }
    fn compute_routes(&mut self) -> Result<()> {
        self.routes.clear();
        self.route_index = 0;
        let after = self.preview.as_ref().map_or(&self.base, |p| &p.plan.world);
        if let Some(q) = &self.query {
            self.routes
                .push((q.compute(&self.base)?, q.compute(after)?));
        }
        if let Some(p) = &self.preview {
            for route in &p.plan.risk.routes {
                let q = &route.query;
                if self
                    .query
                    .as_ref()
                    .is_some_and(|r| r.from == q.from && r.to == q.to && r.land_only == q.land_only)
                {
                    continue;
                }
                self.routes.push((q.compute(&self.base)?, route.clone()));
            }
        }
        Ok(())
    }
    fn current_route(&self) -> Option<&Route> {
        let r = self.routes.get(self.route_index)?;
        Some(if self.showing_base() { &r.0 } else { &r.1 })
    }
    fn frame_route(&mut self) {
        if let Some(r) = self.current_route() {
            let b = canvas::extent(r.points.iter().copied().chain([r.start, r.end]));
            self.camera.frame(b);
            self.layers.route = true;
            self.pin = None;
        }
    }
    fn frame_changes(&mut self) {
        if let Some(p) = self.plan() {
            let bounds = p.bounds;
            self.camera.frame(bounds);
            self.before = false;
            self.pin = None;
            self.pane = None;
        }
    }
    fn locate(&mut self, pin: Pin, side: bool) {
        let at = pin.at(self.world());
        self.camera.focus(at, side);
        self.pin = Some(pin);
        self.searching = false;
        self.search.clear();
        if !side {
            self.pane = None
        }
    }
    fn copy(&mut self, ctx: &Context) {
        let mut text = crate::prompt(&self.dir);
        if let Some(pin) = self.pin {
            let w = self.world();
            let [x, y] = pin.at(w);
            let info = serde_json::json!({"xy":[x,y],"height":w.height([x,y]),"face":w.locate([x,y]),"place":pin.site.map(|i|w.describe(&w.places[i])),
                "view":if self.showing_base(){"original"}else{"draft"}});
            text.push_str(&format!("\n我在地图上标记了这里，请用 near 再核对。{info}"));
        }
        ctx.copy_text(text);
        self.message(if self.pin.is_some() {
            "已复制提示词和标记位置"
        } else {
            "已复制 Agent 提示词"
        });
    }
    fn toggle(&mut self, pane: Pane) {
        self.pane = (self.pane != Some(pane)).then_some(pane);
        self.searching = false;
    }
    fn keys(&mut self, ctx: &Context) {
        if self.confirm {
            return;
        }
        if ctx.input_mut(|i| i.consume_key(eg::Modifiers::COMMAND, Key::K)) {
            self.searching = true;
            ctx.memory_mut(|m| m.request_focus("map-search".into()));
        }
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            if self.searching {
                self.searching = false;
                self.search.clear();
                ctx.memory_mut(|m| m.surrender_focus("map-search".into()));
            } else if self.pane.is_some() {
                self.pane = None
            } else {
                self.pin = None
            }
        }
        self.holding = !ctx.wants_keyboard_input() && ctx.input(|i| i.key_down(Key::Space));
    }
    fn draw(&mut self, ui: &mut eg::Ui) {
        let (r, response) =
            ui.allocate_exact_size(ui.available_size(), eg::Sense::click_and_drag());
        let cursor = if response.dragged() {
            eg::CursorIcon::Grabbing
        } else {
            eg::CursorIcon::Grab
        };
        let response = response.on_hover_cursor(cursor);
        self.camera.screen = r;
        if !self.confirm {
            self.camera.input(&response);
            self.camera.step(ui.ctx());
        }
        let c = &self.camera;
        let paint = ui.painter_at(r);
        let base = self.showing_base();
        // ---- 原图和草稿采用同样的精度，空格切换无需临时重建视口 ----
        let detail = self.original.prepare(c, ui.ctx());
        let alternate = self.preview.as_mut().and_then(|p| p.atlas.as_mut());
        if let Some(alt) = alternate {
            alt.prepare(c, ui.ctx());
            if base {
                self.original.paint(c, &paint, detail)
            } else {
                alt.paint(c, &paint, detail)
            }
        } else {
            self.original.paint(c, &paint, detail)
        }
        canvas::guides(c, &paint);
        self.hover = response.hover_pos().map(|q| c.at(q));
        let w = self.world();
        let pointer = response
            .hover_pos()
            .map(|q| canvas::pick(w, c, q, self.layers.places));
        if self.layers.mesh {
            canvas::mesh(w, c, &paint)
        }
        if self.layers.lanes {
            canvas::lanes(w, c, &paint)
        }
        if !base
            && self.layers.changes
            && let Some(preview) = &self.preview
        {
            preview.outline.paint(w, c, &paint);
            canvas::moves(&self.base, &preview.plan, c, &paint);
        }
        let route = self.current_route().filter(|_| self.layers.route);
        if let Some(r) = route {
            canvas::route(r, c, &paint)
        }
        canvas::places(
            w,
            c,
            &paint,
            self.pin,
            pointer.and_then(|pin| pin.site),
            self.layers.places,
            route,
        );
        canvas::scale_bar(c, &paint);
        if !self.confirm && response.clicked() && !response.double_clicked() {
            let was_open = self.pane.take().is_some() || self.searching;
            self.searching = false;
            if !was_open {
                self.pin = pointer
            }
        }
        if response.double_clicked() {
            self.pin = None
        }
    }
}
impl eframe::App for App {
    fn update(&mut self, ctx: &Context, _: &mut eframe::Frame) {
        ctx.request_repaint_after(Duration::from_millis(680));
        if self.checked.elapsed() >= Duration::from_millis(640)
            && let Err(e) = self.refresh(ctx, false)
        {
            self.failed(e)
        }
        self.keys(ctx);
        eg::CentralPanel::default()
            .frame(eg::Frame::new().fill(relief::SEA))
            .show(ctx, |ui| self.draw(ui));
        self.toolbar(ctx);
        self.panels(ctx);
    }
}
pub fn open(dir: PathBuf, draft: bool, focus: Option<String>, route: Option<Query>) -> Result<()> {
    let w = World::load(&dir)?;
    let options = eframe::NativeOptions {
        viewport: eg::ViewportBuilder::default()
            .with_inner_size([1320., 820.])
            .with_min_inner_size([820., 540.]),
        ..Default::default()
    };
    eframe::run_native(
        "oh-my-map",
        options,
        Box::new(move |cc| {
            setup(&cc.egui_ctx);
            Ok(Box::new(App::load(
                &cc.egui_ctx,
                dir,
                w,
                draft,
                focus,
                route,
            )?))
        }),
    )
    .map_err(|e| anyhow::anyhow!("{e}"))
}
