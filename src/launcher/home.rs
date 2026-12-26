//! [INPUT]: 本机最近目录、草稿文件状态、操作反馈和窗口尺寸
//! [OUTPUT]: 启动页、打开 MOD、继续草稿与复制通用 Agent 提示词
//! [POS]: 只返回导航意图，文件加载与历史更新由 launcher 处理
//! [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
use super::{
    contours::{self, Contours},
    local::Local,
};
use crate::viewer::controls::{AQUA, Icon, MUTED, RED, icon, strong};
use eframe::egui::{
    self as eg, Align2, Color32 as C, FontId, Painter, Pos2, Rect, Sense, Stroke, Ui, pos2, vec2,
};
use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

const AMBER: C = C::from_rgb(255, 193, 118);
const WHITE: C = C::from_rgb(245, 243, 238);
const DIM: C = C::from_rgb(164, 176, 186);

pub(super) enum Action {
    Choose,
    Open(PathBuf),
    Forget(PathBuf),
}
#[derive(Default)]
pub(super) struct Home {
    background: Contours,
    copied: Option<Instant>,
    pub error: Option<anyhow::Error>,
    recent: Vec<Entry>,
    checked: Option<Instant>,
}
enum Status {
    Map,
    Draft,
    Check,
    Missing,
}
struct Entry {
    dir: PathBuf,
    status: Status,
}
impl Entry {
    fn new(dir: &Path) -> Self {
        let status = if !dir.join("map.txt").is_file() {
            Status::Missing
        } else {
            match crate::draft::has_draft(dir) {
                Ok(true) => Status::Draft,
                Ok(false) => Status::Map,
                Err(_) => Status::Check,
            }
        };
        Self {
            dir: dir.into(),
            status,
        }
    }
}
pub fn title(path: &Path) -> String {
    path.file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .into_owned()
}
// ---- 路径取靠近模组的目录。悬停仍能看完整路径。 ----
fn folder(dir: &Path, width: f32) -> String {
    let parent = dir.parent().unwrap_or(dir);
    let display = std::env::home_dir()
        .and_then(|p| parent.strip_prefix(p).ok())
        .map(|tail| Path::new("~").join(tail))
        .unwrap_or_else(|| parent.to_owned());
    let raw = display.to_string_lossy();
    let capacity = (width / 7.5).max(16.) as usize;
    if raw.chars().count() <= capacity {
        return raw.into_owned();
    }
    let mut tail = PathBuf::new();
    for entry in display.components().rev() {
        let next = Path::new(entry.as_os_str()).join(&tail);
        if next.to_string_lossy().chars().count() + 2 > capacity && !tail.as_os_str().is_empty() {
            break;
        }
        tail = next;
    }
    format!(
        "…{}{}",
        std::path::MAIN_SEPARATOR,
        tail.display()
            .to_string()
            .trim_end_matches(std::path::MAIN_SEPARATOR)
    )
}
fn text(p: &Painter, anchor: Pos2, s: &str, font: FontId, color: C, tracking: f32, width: f32) {
    let mut job = eg::text::LayoutJob::simple_singleline(s.into(), font, color);
    job.sections[0].format.extra_letter_spacing = tracking;
    job.wrap.max_width = width;
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    let galley = p.layout_job(job);
    p.galley(anchor - vec2(0., galley.size().y * 0.5), galley, color);
}
fn button(ui: &Ui, r: Rect, id: &str, label: &str) -> eg::Response {
    let resp = ui
        .interact(r, ui.id().with(id), Sense::click())
        .on_hover_cursor(eg::CursorIcon::PointingHand);
    resp.widget_info(|| eg::WidgetInfo::labeled(eg::WidgetType::Button, true, label));
    if resp.has_focus() {
        ui.painter().rect_stroke(
            r.expand(3.),
            9,
            Stroke::new(1.5, AMBER),
            eg::StrokeKind::Outside,
        );
    }
    resp
}
fn hover(resp: &eg::Response) -> f32 {
    resp.ctx
        .animate_bool_with_time(resp.id.with("hover"), resp.hovered(), 0.12)
}
fn choose(ui: &Ui, r: Rect) -> bool {
    let resp = button(ui, r, "choose", "打开 MOD");
    let p = ui.painter();
    let color = AMBER.lerp_to_gamma(C::from_rgb(255, 211, 160), hover(&resp));
    p.rect_filled(
        r,
        7,
        if resp.is_pointer_button_down_on() {
            AMBER.gamma_multiply(0.86)
        } else {
            color
        },
    );
    p.text(
        r.center(),
        Align2::CENTER_CENTER,
        "打开 MOD",
        strong(14.),
        C::from_rgb(37, 25, 8),
    );
    resp.on_hover_text(if cfg!(target_os = "macos") {
        "选择模组文件夹 · ⌘O"
    } else {
        "选择模组文件夹 · Ctrl+O"
    })
    .clicked()
}
fn copy(ui: &Ui, r: Rect, copied: bool) -> bool {
    let (label, symbol, color) = if copied {
        ("已复制提示词", Icon::Check, AQUA)
    } else {
        ("复制 Agent 提示词", Icon::Copy, WHITE)
    };
    let resp = button(ui, r, "prompt", label);
    let t = hover(&resp);
    let p = ui.painter();
    let bg = C::from_rgb(23, 29, 34).lerp_to_gamma(C::from_rgb(36, 45, 52), t);
    p.rect_filled(r, 7, bg);
    p.rect_stroke(
        r,
        7,
        Stroke::new(
            1.,
            if copied {
                AQUA.gamma_multiply(0.45)
            } else {
                C::from_white_alpha(54).lerp_to_gamma(AMBER.gamma_multiply(0.65), t)
            },
        ),
        eg::StrokeKind::Inside,
    );
    let galley = p.layout_no_wrap(label.into(), strong(14.), color);
    let start = r.center() - vec2((galley.size().x + 26.) * 0.5, 0.);
    icon(p, start + vec2(9., 0.), symbol, 17., color);
    p.galley(start + vec2(26., -galley.size().y * 0.5), galley, color);
    resp.on_hover_text("复制程序路径和调用说明，不包含最近打开的 MOD 路径")
        .clicked()
}
impl Home {
    pub fn refresh(&mut self, local: &Local) {
        self.recent = local.recent.iter().map(|dir| Entry::new(dir)).collect();
        self.checked = Some(Instant::now());
    }
    pub fn show(
        &mut self,
        ctx: &eg::Context,
        local: &mut Local,
        loading: Option<&str>,
    ) -> Option<Action> {
        let mut action = None;
        eg::CentralPanel::default()
            .frame(eg::Frame::new().fill(contours::BASE))
            .show(ctx, |ui| {
                let window = ui.max_rect();
                self.background.paint(ui.painter(), window);
                if let Some(title) = loading {
                    busy(ui, window, title);
                    return;
                }
                if self
                    .checked
                    .is_none_or(|t| t.elapsed() >= Duration::from_secs(2))
                {
                    local.reload();
                    self.refresh(local);
                }
                if !self.recent.is_empty() {
                    ctx.request_repaint_after(Duration::from_secs(2));
                }
                let x = window.left() + (window.width() * 0.09).min((window.width() - 716.) * 0.5);
                let anchor = pos2(x, window.center().y);
                action = self
                    .welcome(ui, anchor)
                    .or_else(|| self.list(ui, window, x - window.left()));
                if let Some(error) = &self.error {
                    let ypos = (anchor.y + 175.).min(window.bottom() - 30.);
                    let width = if self.recent.is_empty() {
                        window.width() - x * 2.
                    } else {
                        (window.width() * 0.48 - x).max(308.)
                    };
                    let pos = pos2(x, ypos);
                    icon(ui.painter(), pos + vec2(10., 0.), Icon::Alert, 18., RED);
                    text(
                        ui.painter(),
                        pos + vec2(27., 0.),
                        &error.to_string(),
                        FontId::proportional(14.),
                        RED,
                        0.,
                        width - 27.,
                    );
                    ui.interact(
                        Rect::from_min_size(pos - vec2(0., 15.), vec2(width, 30.)),
                        ui.id().with("issue"),
                        Sense::hover(),
                    )
                    .on_hover_text(format!("{error:#}"));
                }
            });
        action
    }
    fn welcome(&mut self, ui: &Ui, anchor: Pos2) -> Option<Action> {
        let p = ui.painter();
        let size = (ui.max_rect().width() * 0.055).clamp(48., 88.);
        let h = (size - 72.) * 0.5;
        let signature = anchor + vec2(0., -131. - h);
        icon(p, signature + vec2(11., 0.), Icon::Layers, 22., AMBER);
        text(
            p,
            signature + vec2(31., 0.),
            "OPENBRF STUDIO",
            FontId::monospace(13.),
            AMBER,
            1.9,
            240.,
        );
        text(
            p,
            anchor + vec2(-3., -60.),
            "oh-my-map",
            strong(size),
            WHITE,
            -size * 0.051,
            600.,
        );
        p.text(
            anchor + vec2(0., 10. + h),
            Align2::LEFT_CENTER,
            "打开战团大地图，查看 Agent 的修改方案。",
            FontId::proportional(16.),
            C::from_rgb(201, 208, 214),
        );
        let buttons = anchor + vec2(0., 59. + h);
        let open = choose(ui, Rect::from_min_size(buttons, vec2(112., 44.)));
        let copied = self
            .copied
            .is_some_and(|at| at.elapsed() < Duration::from_secs(2));
        if copy(
            ui,
            Rect::from_min_size(buttons + vec2(124., 0.), vec2(188., 44.)),
            copied,
        ) {
            ui.ctx().copy_text(crate::prompt(None));
            self.copied = Some(Instant::now());
            ui.ctx().request_repaint();
            ui.ctx().request_repaint_after(Duration::from_secs(2));
        }
        p.text(
            buttons + vec2(0., 68.),
            Align2::LEFT_CENTER,
            "选择含 map.txt 的模组文件夹，或直接拖到这里",
            FontId::proportional(14.),
            DIM,
        );
        open.then_some(Action::Choose)
    }
    fn list(&self, ui: &Ui, r: Rect, padding: f32) -> Option<Action> {
        if self.recent.is_empty() {
            return None;
        }
        let width = (r.width() * 0.398).clamp(344., 540.);
        let height = 76. + 64. * self.recent.len() as f32;
        let rect = Rect::from_center_size(
            pos2(r.right() - padding - width / 2., r.center().y),
            vec2(width, height),
        );
        let p = ui.painter();
        shadow(p, rect);
        p.text(
            rect.left_top() + vec2(22., 31.),
            Align2::LEFT_CENTER,
            "最近打开",
            strong(17.),
            WHITE,
        );
        p.text(
            rect.right_top() + vec2(-22., 31.),
            Align2::RIGHT_CENTER,
            format!("{} 个 MOD", self.recent.len()),
            FontId::proportional(13.),
            DIM,
        );
        let mut action = None;
        for (i, entry) in self.recent.iter().enumerate() {
            let row = Rect::from_min_size(
                rect.left_top() + vec2(11., 58. + 64. * i as f32),
                vec2(width - 22., 64.),
            );
            if let Some(a) = recent_row(ui, row, entry, i) {
                action = Some(a)
            }
        }
        action
    }
}
fn shadow(p: &Painter, r: Rect) {
    for i in 0..6 {
        p.rect_filled(
            r.translate(vec2(0., 6.)).expand(i as f32 * 2.),
            16 + i * 2,
            C::from_black_alpha(6),
        );
    }
    p.rect_filled(r, 16, C::from_rgba_unmultiplied(21, 27, 33, 249));
    p.rect_stroke(
        r,
        16,
        Stroke::new(1., C::from_white_alpha(36)),
        eg::StrokeKind::Inside,
    );
}
fn recent_row(ui: &Ui, r: Rect, entry: &Entry, i: usize) -> Option<Action> {
    let p = ui.painter();
    let dir = &entry.dir;
    let name = title(dir);
    let close = Rect::from_center_size(r.right_center() - vec2(17., 0.), vec2(28., 28.));
    let target = Rect::from_min_max(r.min + vec2(0., 1.), r.max - vec2(34., 1.));
    let resp = button(ui, target, &format!("record-{i}"), &name);
    let forget = button(ui, close, &format!("forget-{i}"), "从最近打开移除");
    let hovered = resp.hovered() || resp.has_focus() || forget.hovered() || forget.has_focus();
    p.hline(
        r.shrink(10.).x_range(),
        r.top(),
        Stroke::new(1., C::from_white_alpha(20)),
    );
    p.rect_filled(
        r.shrink2(vec2(0., 3.)),
        8,
        C::from_white_alpha((15. * hover(&resp)) as u8),
    );
    let (action, color) = match entry.status {
        Status::Map => ("", MUTED),
        Status::Draft => ("继续草稿", AMBER),
        Status::Missing => ("目录不可用", RED),
        Status::Check => ("核对草稿", RED),
    };
    let left = r.left_center() + vec2(11., 0.);
    let width = r.width() - if action.is_empty() { 68. } else { 146. };
    text(
        p,
        left - vec2(0., 11.),
        &name,
        strong(15.),
        if hovered { AMBER } else { WHITE },
        0.,
        width,
    );
    let parent = folder(dir, width);
    text(
        p,
        left + vec2(0., 12.),
        &parent,
        FontId::proportional(13.),
        DIM,
        0.,
        width,
    );
    if !action.is_empty() {
        p.text(
            close.left_center() - vec2(8., 0.),
            Align2::RIGHT_CENTER,
            action,
            strong(13.),
            color,
        );
    }
    if forget.hovered() {
        p.rect_filled(close, 6, C::from_white_alpha(20));
    }
    icon(
        p,
        close.center(),
        Icon::Close,
        16.,
        if forget.hovered() {
            WHITE
        } else {
            DIM.gamma_multiply(if hovered { 1. } else { 0.72 })
        },
    );
    if forget
        .on_hover_text("仅从最近打开移除，保留 MOD 和草稿")
        .clicked()
    {
        return Some(Action::Forget(dir.clone()));
    }
    if resp.on_hover_text(dir.display().to_string()).clicked() {
        return Some(Action::Open(dir.clone()));
    }
    None
}
fn busy(ui: &Ui, screen: Rect, title: &str) {
    let rect = Rect::from_center_size(screen.center(), vec2(320., 60.));
    shadow(ui.painter(), rect);
    eg::Spinner::new().size(18.).color(AMBER).paint_at(
        ui,
        Rect::from_center_size(rect.left_center() + vec2(30., 0.), vec2(20., 20.)),
    );
    text(
        ui.painter(),
        rect.left_center() + vec2(54., 0.),
        &format!("正在打开 {title}"),
        FontId::proportional(15.),
        AMBER,
        0.,
        244.,
    );
}
