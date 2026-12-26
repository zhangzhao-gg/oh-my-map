//! [INPUT]: MOD 原图、当前草稿、可选路线、焦点和桌面显卡设备
//! [OUTPUT]: 全窗口地图、立体地形与地点模型、同机位对比、历史预览与恢复、自动刷新与人工确认
//! [POS]: 由 launcher 挂载，提供当前标记和导航请求，不提供直接编辑工具
//! [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
mod atlas;
mod canvas;
pub(crate) mod controls;
mod panels;
mod relief;
pub(crate) use relief::{export::Render, proof::Proof};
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
pub(crate) enum Navigation {
    Home,
    Choose,
}

pub(crate) struct App {
    pub dir: PathBuf,
    navigation: Option<Navigation>,
    base: World,
    fingerprint: String,
    original: Atlas,
    baseline: Report,
    preview: Option<Preview>,
    history: Option<draft::History>,
    history_offset: usize,
    stamp: DiskStamp,
    revision: Option<String>,
    checked: Instant,
    camera: Camera,
    orbit: relief::orbit::Orbit,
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
    pub fn attach_device(&mut self, state: Option<&eframe::egui_wgpu::RenderState>) {
        self.orbit.graphics.attach(state);
    }
    pub fn load(
        ctx: &Context,
        dir: PathBuf,
        w: World,
        focus_draft: bool,
        focus: Option<String>,
        query: Option<Query>,
    ) -> Result<Self> {
        let mut app = Self {
            navigation: None,
            camera: Camera::new(&w, screen(ctx)),
            orbit: Default::default(),
            original: Atlas::new(ctx, &w),
            baseline: risk::validate(&w),
            preview: None,
            history: None,
            history_offset: 0,
            stamp: World::disk_stamp(&dir),
            dir,
            fingerprint: w.fingerprint(),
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
    pub fn message(&mut self, s: impl Into<String>) {
        self.toast = Some(Toast {
            message: s.into(),
            until: Instant::now() + Duration::from_secs(3),
        });
    }
    fn failed(&mut self, e: anyhow::Error) {
        self.confirm = false;
        self.preview = None;
        self.history = None;
        self.orbit.invalidate();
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
        self.history = None;
        if map_changed {
            let w = World::load(&self.dir)?;
            self.orbit.reload(self.orbit.graphics.game.clone());
            self.original = Atlas::new(ctx, &w);
            self.baseline = risk::validate(&w);
            self.fingerprint = w.fingerprint();
            self.base = w;
            self.pin = None;
            self.stamp = stamp;
        }
        let new_draft = self.preview.is_none();
        let plan = data
            .as_deref()
            .map(|raw| draft::review(&self.base, raw))
            .transpose()?;
        self.revision = revision;
        self.display_plan(ctx, plan)?;
        if new_draft && self.query.is_none() && self.plan().is_some_and(|p| !p.meshes.is_empty()) {
            self.layers.route = false;
        }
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
    fn display_plan(&mut self, ctx: &Context, plan: Option<Plan>) -> Result<()> {
        self.confirm = false;
        self.orbit.invalidate_draft();
        self.preview = plan.map(|plan| {
            let outline = Outline::new(&plan);
            let changed = !plan.faces.is_empty()
                || !plan.vertices.is_empty()
                || plan.world.bridge != self.base.bridge;
            let atlas = changed.then(|| Atlas::new(ctx, &plan.world));
            Preview {
                plan,
                outline,
                atlas,
            }
        });
        self.before = false;
        self.problem = None;
        self.compute_routes()
    }
    fn historical_id(&self) -> Option<&str> {
        self.plan()
            .map(|p| p.revision.as_str())
            .filter(|id| Some(*id) != self.revision.as_deref())
    }
    fn view_name(&self) -> &'static str {
        if self.showing_base() {
            "original"
        } else if self.historical_id().is_some() {
            "history"
        } else {
            "draft"
        }
    }
    fn show_versions(&mut self, offset: usize) {
        match draft::history(&self.dir, &self.base, offset) {
            Ok(list) if list.current == self.revision => {
                self.history_offset = offset;
                self.history = Some(list)
            }
            Ok(_) => self.message("草稿有变化，请刷新后查看"),
            Err(e) => self.message(format!("读取历史失败 · {e:#}")),
        }
    }
    fn preview_version(&mut self, ctx: &Context, id: &str) {
        let result = draft::historical(&self.dir, &self.base, id)
            .and_then(|plan| self.display_plan(ctx, Some(plan)));
        if let Err(e) = result {
            self.return_current(ctx);
            self.message(format!("无法预览 · {e:#}"));
        } else {
            self.history = None;
            self.pane = None;
        }
    }
    fn return_current(&mut self, ctx: &Context) {
        if let Err(e) = self.refresh(ctx, true) {
            self.failed(e)
        }
    }
    fn confirm_restore(&mut self, ctx: &Context) {
        self.confirm = false;
        let (Some(id), Some(current)) = (self.historical_id(), self.revision.as_deref()) else {
            return;
        };
        let result = draft::restore(&self.dir, id, Some(current));
        self.return_current(ctx);
        self.message(match result {
            Ok(_) => "草稿已恢复，切换前的版本已存入历史".into(),
            Err(e) => format!("未恢复 · {e:#}"),
        })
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
            if p.meshes.is_empty() {
                self.camera.frame(bounds);
            } else {
                self.orbit.reset(self.base.height(p.center()).unwrap_or(0.));
                self.camera.detail(bounds, self.orbit.active);
            }
            self.before = false;
            self.pin = None;
            self.pane = None;
        }
    }
    fn locate(&mut self, pin: Pin, side: bool) {
        let at = pin.at(self.world());
        if self.orbit.active && pin.site.is_some() {
            self.orbit.center_at(self.world().height(at));
            self.camera.close_up(at);
        } else {
            self.camera.focus(at, side);
        }
        self.pin = Some(pin);
        self.searching = false;
        self.search.clear();
        if !side {
            self.pane = None
        }
    }
    pub fn toggle_terrain(&mut self) {
        self.orbit.active = !self.orbit.active;
        self.camera.jump();
        self.orbit
            .reset(self.base.height(self.camera.center).unwrap_or(0.));
    }
    pub fn open_terrain(&mut self) {
        self.toggle_terrain();
        if let Some(pin) = self.pin.filter(|p| p.site.is_some()) {
            self.locate(pin, false);
            self.camera.jump();
        }
        if self.pin.is_none() && self.query.is_none() {
            self.frame_changes();
            self.camera.jump();
        }
    }
    pub fn can_switch(&self) -> bool {
        !self.confirm
    }
    fn marked(&self) -> Option<serde_json::Value> {
        let pin = self.pin?;
        let w = self.world();
        let at = pin.at(w);
        Some(
            serde_json::json!({"xy":at,"height":w.height(at),"face":w.locate(at),
            "place":pin.site.and_then(|i|w.places.get(i)).map(|site|w.describe(site)),
            "view":self.view_name()}),
        )
    }
    pub fn current(&self) -> serde_json::Value {
        serde_json::json!({"app_version":env!("CARGO_PKG_VERSION"),"module":self.dir,"base":self.fingerprint,"view":self.view_name(),
            "draft_revision":self.revision,"history_revision":self.historical_id(),"needs_review":self.problem.is_some(),"pin":self.marked(),"camera":self.orbit.camera(&self.camera,self.layers.mesh),
            "rendering": self.orbit.info(self.showing_base())})
    }
    fn copy(&mut self, ctx: &Context) {
        let mut text = crate::prompt(Some(&self.dir));
        if let Some(info) = self.marked() {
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
        self.history = None;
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
        if !self.searching && !ctx.wants_keyboard_input() && ctx.input(|i| i.key_pressed(Key::Num3))
        {
            self.toggle_terrain();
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
            if self.orbit.active {
                self.orbit.input(&response, &mut self.camera);
            } else {
                self.camera.input(&response);
            }
            self.camera.step(ui.ctx());
        }
        let c = &self.camera;
        let paint = ui.painter_at(r);
        let base = self.showing_base();
        // ---- 原图和草稿采用同样的精度，空格切换无需临时重建视口 ----
        if self.orbit.active {
            let w = if base {
                &self.base
            } else {
                &self.preview.as_ref().unwrap().plan.world
            };
            self.orbit.paint(w, c, self.layers.mesh, base, &paint);
        } else {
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
        }
        let view = canvas::Overlay {
            camera: c,
            terrain: self.orbit.current(base),
        };
        self.hover = response.hover_pos().and_then(|q| view.at(q));
        let w = self.world();
        let pointer = response
            .hover_pos()
            .and_then(|q| canvas::pick(w, &view, q, self.layers.places));
        if !self.orbit.active {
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
        }
        let route = self.current_route().filter(|_| self.layers.route);
        if let Some(r) = route {
            if let Some(frame) = view.terrain {
                frame.route(w, c, r, &paint)
            } else {
                canvas::route(r, c, &paint)
            }
        }
        canvas::places(
            w,
            &view,
            &paint,
            self.pin,
            pointer.and_then(|pin| pin.site),
            self.layers.places,
            route,
        );
        if self.orbit.active {
            if r.width() > 1020. {
                canvas::halo(
                    &paint,
                    r.left_bottom() + vec2(143., -32.),
                    "拖动旋转    右键平移    滚轮缩放    3 切换",
                    eg::FontId::proportional(12.5),
                    TEXT,
                );
            }
        } else {
            canvas::scale_bar(c, &paint);
        }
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
    pub fn show(&mut self, ctx: &Context) -> Option<Navigation> {
        ctx.request_repaint_after(Duration::from_millis(680));
        if self.checked.elapsed() >= Duration::from_millis(640)
            && let Err(e) = self.refresh(ctx, false)
        {
            self.failed(e)
        }
        self.keys(ctx);
        self.orbit
            .prepare(ctx, &self.dir, &self.base, self.layers.mesh);
        eg::CentralPanel::default()
            .frame(eg::Frame::new().fill(relief::SEA))
            .show(ctx, |ui| self.draw(ui));
        self.toolbar(ctx);
        self.panels(ctx);
        self.navigation.take()
    }
}
