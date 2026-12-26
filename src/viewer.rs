//! [INPUT]: 已验证地图、草稿文件、视角与悬停位置
//! [OUTPUT]: 原生地图审阅窗口，比较并确认写回
//! [POS]: 人的验收入口，不提供地形编辑工具
//! [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
use crate::{
    draft::{self, Plan},
    world::{World, XY, terrain, xy},
};
use anyhow::Result;
use eframe::egui::{
    self as eg, Align2, Color32 as C, FontId, Pos2, Rect, RichText as Text, Stroke, Vec2, pos2,
    vec2,
};
use std::{
    fs,
    path::PathBuf,
    time::{Duration, Instant},
};

const BG: C = C::from_rgb(17, 22, 27);
const PANEL: C = C::from_rgb(25, 31, 37);
const GOLD: C = C::from_rgb(255, 193, 112);
const MUTED: C = C::from_rgb(155, 173, 184);
const SEA: C = C::from_rgb(27, 53, 71);
fn color(kind: u32) -> C {
    let rgb = match kind % 256 {
        0 => return SEA,
        1 => [133, 121, 109],
        2 => [178, 160, 102],
        3 => [124, 155, 104],
        4 => [212, 220, 219],
        5 => [205, 170, 111],
        7 => [239, 176, 92],
        8 => [61, 129, 159],
        9..=11 | 13 => [54, 107, 84],
        12 => [134, 168, 164],
        _ => [165, 113, 149],
    };
    C::from_rgb(rgb[0], rgb[1], rgb[2])
}
fn shade(t: u32, [a, b, c]: [[f64; 3]; 3]) -> C {
    let base = color(t);
    if t.is_multiple_of(256) {
        return base;
    }
    let u = [0, 1, 2].map(|j| b[j] - a[j]);
    let v = [0, 1, 2].map(|j| c[j] - a[j]);
    let normal =
        [0, 1, 2].map(|j| u[(j + 1) % 3] * v[(j + 2) % 3] - u[(j + 2) % 3] * v[(j + 1) % 3]);
    let [x, y, z] = normal;
    let light = (y - x) * z.signum() / (x.hypot(y).hypot(z) + 1e-9);
    let lum = (0.96 + light * 0.36 + (a[2] + b[2] + c[2]) * 0.009).clamp(0.56, 1.38);
    let [r, g, b, _] = base.to_array().map(|v| (v as f64 * lum) as u8);
    C::from_rgb(r, g, b)
}
fn mesh(w: &World) -> eg::Mesh {
    let mut mesh = eg::Mesh::default();
    for f in &w.faces {
        let pts = f.ids.map(|i| w.points[i]);
        let color = shade(f.terrain, pts);
        let n = mesh.vertices.len() as u32;
        for [x, y, _] in pts {
            mesh.colored_vertex(pos2(x as f32, -y as f32), color)
        }
        mesh.add_triangle(n, n + 1, n + 2);
    }
    mesh
}
#[derive(Default)]
struct Camera {
    zoom: f32,
    offset: Vec2,
}
impl Camera {
    fn reset(&mut self) {
        self.zoom = 1.;
        self.offset = Vec2::ZERO
    }
    fn frame(&mut self, w: &World, r: &eg::Response) -> (Pos2, f32) {
        let [lo, hi] = w.bounds;
        let size = [0, 1].map(|i| (hi[i] - lo[i]) as f32);
        let scale = (r.rect.width() / size[0]).min(r.rect.height() / size[1]);
        if r.double_clicked() {
            self.reset()
        }
        if r.dragged() {
            self.offset += r.drag_delta()
        }
        if let Some(p) = r.hover_pos() {
            let wheel = r.ctx.input(|i| i.smooth_scroll_delta.y);
            let next = (self.zoom * (wheel * 0.004).exp()).clamp(0.6, 90.);
            let pivot = p - r.rect.center();
            self.offset = pivot - (pivot - self.offset) * (next / self.zoom);
            self.zoom = next;
        }
        let origin = vec2((lo[0] + hi[0]) as f32, -((lo[1] + hi[1]) as f32)) * 0.5;
        let scale = scale * self.zoom;
        (r.rect.center() + self.offset - origin * scale, scale)
    }
}
struct App {
    dir: PathBuf,
    base: World,
    original: eg::Mesh,
    preview: Option<(Plan, eg::Mesh)>,
    names: Vec<String>,
    selected: Option<String>,
    revision: String,
    checked: Instant,
    camera: Camera,
    confirm: bool,
    labels: bool,
    changes: bool,
    message: String,
    query: String,
    focus: Option<XY>,
    pin: Option<XY>,
}
impl App {
    fn new(dir: PathBuf, selected: Option<String>) -> Result<Self> {
        let base = World::load(&dir)?;
        let original = mesh(&base);
        let mut app = Self {
            dir,
            base,
            original,
            preview: None,
            names: vec![],
            selected,
            revision: String::new(),
            checked: Instant::now(),
            camera: Camera {
                zoom: 1.,
                ..Default::default()
            },
            confirm: false,
            labels: true,
            changes: true,
            message: String::new(),
            query: String::new(),
            focus: None,
            pin: None,
        };
        app.refresh()?;
        app.focus = app.preview.as_ref().map(|(p, _)| p.center);
        Ok(app)
    }
    fn select(&mut self, next: Option<String>) {
        self.confirm = false;
        self.revision.clear();
        self.preview = None;
        self.selected = next;
        self.message.clear();
        if let Err(e) = self.refresh() {
            self.message = format!("{e:#}")
        }
        if let Some((p, _)) = &self.preview {
            self.focus = Some(p.center)
        }
    }
    fn refresh(&mut self) -> Result<()> {
        self.checked = Instant::now();
        self.names = draft::list(&self.dir)?;
        let Some(name) = &self.selected else {
            return Ok(());
        };
        let data = draft::read(&self.dir, name)?;
        let rev = draft::sha(&data);
        if rev == self.revision && self.preview.is_some() {
            return Ok(());
        }
        self.preview = None;
        self.confirm = false;
        self.revision = rev;
        let plan = draft::review(&self.base, name, &data)?;
        let surface = mesh(&plan.world);
        self.preview = Some((plan, surface));
        self.message.clear();
        Ok(())
    }
    fn reload(&mut self) -> Result<()> {
        let w = World::load(&self.dir)?;
        self.original = mesh(&w);
        self.base = w;
        self.select(None);
        Ok(())
    }
    fn top(&mut self, ui: &mut eg::Ui) {
        ui.horizontal_centered(|ui| {
            ui.label(Text::new("oh-my-map").size(22.).strong().color(GOLD));
            ui.add_space(10.);
            ui.separator();
            ui.label(
                Text::new(self.dir.file_name().unwrap_or_default().to_string_lossy()).color(MUTED),
            );
            ui.with_layout(eg::Layout::right_to_left(eg::Align::Center), |ui| {
                if ui
                    .button(Text::new("复制 Agent 提示词").color(GOLD))
                    .clicked()
                {
                    let mut s = crate::prompt(&self.dir);
                    if let Some([x, y]) = self.pin {
                        s.push_str(&format!("\n我在地图上选中了 [{x:.3}, {y:.3}]。"))
                    }
                    ui.ctx().copy_text(s);
                    self.message = "已复制提示词".into();
                }
                if ui.button("重载地图").clicked()
                    && let Err(e) = self.reload()
                {
                    self.message = format!("{e:#}")
                }
                if ui.button("全图").clicked() {
                    self.camera.reset();
                    self.pin = None
                }
            });
        });
    }
    fn sidebar(&mut self, ui: &mut eg::Ui) {
        ui.spacing_mut().item_spacing.y = 10.;
        ui.label(Text::new("地点").strong().size(17.));
        ui.add(
            eg::TextEdit::singleline(&mut self.query)
                .hint_text("搜索城市、村庄或 ID")
                .desired_width(f32::INFINITY),
        );
        let q = self.query.trim().to_lowercase();
        if !q.is_empty() {
            for p in self
                .base
                .places
                .iter()
                .filter(|p| p.name.to_lowercase().contains(&q) || p.id.to_lowercase().contains(&q))
                .take(5)
            {
                if ui
                    .selectable_label(false, format!("{}   {}", p.name, p.id))
                    .clicked()
                {
                    self.focus = Some(p.at);
                    self.pin = Some(p.at)
                }
            }
        }
        ui.add_space(5.);
        ui.separator();
        ui.label(Text::new("地图草稿").strong().size(17.));
        if ui
            .selectable_label(self.selected.is_none(), "原始地图")
            .clicked()
        {
            self.select(None)
        }
        for name in self.names.clone() {
            if ui
                .selectable_label(
                    self.selected.as_ref() == Some(&name),
                    format!("  ·   {name}"),
                )
                .clicked()
            {
                self.select(Some(name))
            }
        }
        if self.names.is_empty() {
            ui.label(Text::new("Agent 提交的草稿会自动出现在这里。").color(MUTED));
        }
        if let Some((p, _)) = &self.preview {
            ui.label(format!(
                "{} 个面   ·   {} 个顶点有变化",
                p.faces.len(),
                p.vertices.len()
            ));
            for op in p.ops.iter().take(3) {
                ui.label(
                    Text::new(match op {
                        draft::Op::Paint {
                            from, to, radius, ..
                        } => format!("{} → {}    半径 {radius}", terrain(*from), terrain(*to)),
                        draft::Op::Raise { radius, delta, .. } => {
                            format!("高度 {delta:+}    半径 {radius}")
                        }
                        draft::Op::Height { id, z } => format!("顶点 #{id}    高度 {z}"),
                        draft::Op::Face { id, to } => format!("面 #{id} → {}", terrain(*to)),
                    })
                    .color(GOLD),
                );
            }
            if p.ops.len() > 3 {
                ui.label(format!("另有 {} 项操作", p.ops.len() - 3));
            }
            ui.checkbox(&mut self.changes, "标出差异");
            ui.label(Text::new("按住空格查看原图").color(MUTED));
            for msg in &p.warnings {
                ui.colored_label(GOLD, msg);
            }
            if ui.button("定位改动").clicked() {
                self.focus = Some(p.center)
            }
            if ui
                .add(eg::Button::new(Text::new("应用草稿").color(BG)).fill(GOLD))
                .clicked()
            {
                self.confirm = true
            }
        }
        if !self.message.is_empty() {
            ui.colored_label(GOLD, &self.message);
        }
        ui.add_space(6.);
        ui.separator();
        ui.checkbox(&mut self.labels, "显示地点");
        eg::Grid::new("legend").spacing([18., 6.]).show(ui, |ui| {
            for (i, t) in [3, 11, 1, 2, 4, 5, 8, 7].into_iter().enumerate() {
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(11., 11.), eg::Sense::hover());
                    ui.painter().rect_filled(r, 2., color(t));
                    ui.label(terrain(t));
                });
                if i % 2 == 1 {
                    ui.end_row()
                }
            }
        });
        ui.add_space(8.);
        ui.label(
            Text::new(format!(
                "{} 个顶点   ·   {} 个面\n{} 个地点",
                self.base.points.len(),
                self.base.faces.len(),
                self.base.places.len()
            ))
            .color(MUTED),
        );
    }
    fn draw(&mut self, ui: &mut eg::Ui) {
        let (r, painter) = ui.allocate_painter(ui.available_size(), eg::Sense::click_and_drag());
        let rect = r.rect;
        let (mut origin, mut scale) = self.camera.frame(&self.base, &r);
        if let Some([x, y]) = self.focus.take() {
            self.camera.offset = Vec2::ZERO;
            self.camera.zoom = 6.;
            (origin, scale) = self.camera.frame(&self.base, &r);
            self.camera.offset = rect.center() - (origin + vec2(x as f32, -(y as f32)) * scale);
            origin += self.camera.offset;
        }
        let project = |[x, y]: XY| origin + vec2(x as f32, -(y as f32)) * scale;
        let unproject = |pos: Pos2| {
            let p = (pos - origin) / scale;
            [p.x as f64, -(p.y as f64)]
        };
        let before = ui.input(|i| i.key_down(eg::Key::Space)) && !ui.ctx().wants_keyboard_input();
        let current = self.preview.as_ref().filter(|_| !before);
        let (world, mut surface) = match current {
            Some((p, m)) => (&p.world, m.clone()),
            None => (&self.base, self.original.clone()),
        };
        for v in &mut surface.vertices {
            v.pos = origin + v.pos.to_vec2() * scale
        }
        painter.add(eg::Shape::mesh(surface));
        if let Some((plan, _)) = current
            && self.changes
        {
            for &id in &plan.faces {
                let pts = world.faces[id].ids.map(|v| project(xy(world.points[v])));
                painter.add(eg::Shape::closed_line(pts.to_vec(), Stroke::new(1., GOLD)));
            }
            for &id in &plan.vertices {
                painter.circle_filled(project(xy(world.points[id])), 2., GOLD);
            }
        }
        if self.labels {
            draw_places(world, &painter, rect, self.camera.zoom, project)
        }
        if r.clicked() {
            self.pin = r.interact_pointer_pos().map(unproject)
        }
        if let Some(at) = self.pin {
            painter.circle_stroke(project(at), 8., Stroke::new(2., GOLD));
        }
        let mut caption = "拖动平移    滚轮缩放    单击标记    双击全图".to_string();
        if let Some(at) = r.hover_pos().map(unproject).or(self.pin)
            && let Some(i) = world.locate(at)
        {
            caption = format!(
                "X {:.2}     Y {:.2}     {}    面 #{}",
                at[0],
                at[1],
                terrain(world.faces[i].terrain),
                i
            )
        }
        let pos = rect.left_bottom() + vec2(16., -16.);
        let title = current.map(|(p, _)| p.name.as_str()).unwrap_or("原始地图");
        tag(&painter, pos, &format!("{}     /     {}", title, caption));
    }
    fn confirm(&mut self, ctx: &eg::Context) {
        let Some((p, _)) = &self.preview else { return };
        let mut apply = false;
        eg::Modal::new(eg::Id::new("confirm")).show(ctx, |ui| {
            ui.heading(format!("应用 {} 到 map.txt？", p.name));
            ui.label("先备份当前地图，再写入这份草稿。其他基于旧图的草稿需要重新生成。");
            ui.label(format!(
                "修改 {} 个面，{} 个顶点。",
                p.faces.len(),
                p.vertices.len()
            ));
            ui.horizontal(|ui| {
                if ui.button("取消").clicked() {
                    self.confirm = false;
                }
                apply = ui.button("确认写入").clicked();
            });
        });
        if apply {
            self.confirm = false;
            match draft::apply(&self.dir, p) {
                Ok(path) => {
                    self.message = match self.reload() {
                        Ok(()) => format!("已写入，备份在 {}", path.display()),
                        Err(e) => format!("已写入，重载失败 {e}"),
                    }
                }
                Err(e) => self.message = format!("{e:#}"),
            }
        }
    }
}
fn tag(p: &eg::Painter, pos: Pos2, label: &str) {
    let text = p.layout_no_wrap(label.to_owned(), FontId::proportional(14.), C::WHITE);
    let r = Rect::from_min_size(
        pos - vec2(0., text.size().y + 16.),
        text.size() + vec2(24., 16.),
    );
    p.rect_filled(r, 6., BG);
    p.galley(r.min + vec2(12., 8.), text, C::WHITE);
}
fn draw_places(w: &World, p: &eg::Painter, rect: Rect, zoom: f32, project: impl Fn(XY) -> Pos2) {
    let mut used = vec![];
    for place in &w.places {
        let town = place.id.starts_with("p_town_");
        let castle = place.id.starts_with("p_castle_");
        if !(town || castle && zoom > 1.6 || zoom > 4.) {
            continue;
        }
        let pos = project(place.at);
        if !rect.contains(pos) {
            continue;
        }
        let radius = if town { 3.7 } else { 2.4 };
        p.circle_filled(pos, radius + 1.5, BG);
        p.circle_filled(pos, radius, if town { GOLD } else { C::WHITE });
        let font = FontId::proportional(if town { 14. } else { 12. });
        let galley = p.layout_no_wrap(place.name.clone(), font, C::WHITE);
        let label = Align2::LEFT_CENTER
            .anchor_size(pos + vec2(7., 0.), galley.size())
            .expand2(vec2(3., 1.));
        if used.iter().any(|r| label.expand(2.).intersects(*r)) {
            continue;
        }
        used.push(label);
        p.rect_filled(label, 3., C::from_black_alpha(150));
        p.galley(label.min + vec2(3., 1.), galley, C::WHITE);
    }
}
impl eframe::App for App {
    fn update(&mut self, ctx: &eg::Context, _: &mut eframe::Frame) {
        ctx.request_repaint_after(Duration::from_millis(800));
        if self.checked.elapsed() >= Duration::from_millis(750)
            && let Err(e) = self.refresh()
        {
            self.confirm = false;
            self.preview = None;
            self.message = format!("{e:#}");
        }
        eg::TopBottomPanel::top("top")
            .exact_height(58.)
            .frame(eg::Frame::new().fill(BG).inner_margin(12))
            .show(ctx, |ui| self.top(ui));
        eg::SidePanel::right("review")
            .resizable(false)
            .exact_width(248.)
            .frame(eg::Frame::new().fill(PANEL).inner_margin(18))
            .show(ctx, |ui| {
                eg::ScrollArea::vertical().show(ui, |ui| self.sidebar(ui))
            });
        eg::CentralPanel::default()
            .frame(eg::Frame::new().fill(SEA))
            .show(ctx, |ui| self.draw(ui));
        if self.confirm {
            self.confirm(ctx)
        }
    }
}
fn setup(ctx: &eg::Context) {
    let mut fonts = eg::FontDefinitions::default();
    let options = [
        "/System/Library/Fonts/STHeiti Light.ttc",
        "C:/Windows/Fonts/msyh.ttc",
        "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/truetype/wqy/wqy-microhei.ttc",
    ];
    if let Some(bytes) = options.iter().find_map(|file| fs::read(file).ok()) {
        fonts
            .font_data
            .insert("cjk".into(), eg::FontData::from_owned(bytes).into());
        for names in fonts.families.values_mut() {
            names.push("cjk".into())
        }
        ctx.set_fonts(fonts);
    }
    ctx.set_theme(eg::Theme::Dark);
    ctx.all_styles_mut(|s| {
        s.visuals = eg::Visuals::dark();
        s.visuals.override_text_color = Some(C::from_rgb(221, 228, 234));
        s.visuals.widgets.inactive.weak_bg_fill = C::from_rgb(42, 51, 59);
        s.visuals.widgets.noninteractive.bg_stroke = Stroke::new(1., C::from_rgb(47, 56, 63));
        s.visuals.selection.bg_fill = C::from_rgb(84, 65, 43);
        s.visuals.widgets.inactive.bg_fill = C::from_rgb(41, 48, 55);
        s.spacing.button_padding = vec2(12., 7.);
        s.spacing.interact_size.y = 29.;
        for t in [eg::TextStyle::Button, eg::TextStyle::Body] {
            s.text_styles.insert(t, FontId::proportional(15.));
        }
    });
}
pub fn open(dir: PathBuf, selected: Option<String>) -> Result<()> {
    let app = App::new(dir, selected)?;
    let options = eframe::NativeOptions {
        viewport: eg::ViewportBuilder::default()
            .with_inner_size([1250., 810.])
            .with_min_inner_size([820., 560.]),
        ..Default::default()
    };
    eframe::run_native(
        "oh-my-map",
        options,
        Box::new(move |cc| {
            setup(&cc.egui_ctx);
            Ok(Box::new(app))
        }),
    )
    .map_err(|e| anyhow::anyhow!("{e}"))
}
