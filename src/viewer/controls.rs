//! [INPUT]: egui 字体、矢量画笔、指针与键盘状态
//! [OUTPUT]: 主题、浮层、按钮、符号与文本排版
//! [POS]: 启动页和地图共用的样式与交互反馈，不读写地图
//! [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
use super::eg::{self, Color32 as C, FontId, Pos2, Rect, RichText, Stroke, pos2, vec2};
use std::fs;

pub const INK: C = C::from_rgb(18, 25, 32);
pub const PANEL: C = C::from_rgb(25, 34, 43);
pub const SURFACE: C = C::from_rgb(42, 54, 64);
pub const EDGE: C = C::from_rgb(61, 74, 83);
pub const TEXT: C = C::from_rgb(241, 245, 245);
pub const MUTED: C = C::from_rgb(168, 185, 193);
pub const GOLD: C = C::from_rgb(255, 192, 104);
pub const AQUA: C = C::from_rgb(110, 220, 195);
pub const RED: C = C::from_rgb(255, 141, 123);
pub const ACTIVE: C = C::from_rgb(70, 59, 46);

fn font_file(files: &[(&str, u32)]) -> Option<eg::FontData> {
    let (bytes, index) = files
        .iter()
        .find_map(|&(path, i)| fs::read(path).ok().map(|b| (b, i)))?;
    let mut data = eg::FontData::from_owned(bytes);
    data.index = index;
    if cfg!(target_os = "macos") && files[0].0.contains("Hiragino") {
        data.tweak.y_offset_factor = 0.18;
    }
    Some(data)
}
fn heading() -> eg::FontFamily {
    eg::FontFamily::Name("heading".into())
}
pub fn strong(size: f32) -> FontId {
    FontId::new(size, heading())
}
pub fn bold(s: impl Into<String>, size: f32) -> RichText {
    RichText::new(s).font(strong(size))
}
pub fn hint(s: impl Into<String>) -> RichText {
    RichText::new(s).size(13.).color(MUTED)
}
pub fn setup(ctx: &eg::Context) {
    let mut fonts = eg::FontDefinitions::default();
    let mut normal = fonts.families[&eg::FontFamily::Proportional].clone();
    let mut heavy = normal.clone();
    let latin = font_file(&[
        ("/System/Library/Fonts/Avenir Next.ttc", 5),
        ("C:/Windows/Fonts/segoeui.ttf", 0),
        ("/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf", 0),
    ]);
    let latin_bold = font_file(&[
        ("/System/Library/Fonts/Avenir Next.ttc", 2),
        ("C:/Windows/Fonts/seguisb.ttf", 0),
        ("/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf", 0),
    ]);
    if let Some(data) = latin {
        fonts.font_data.insert("latin".into(), data.into());
        normal.insert(0, "latin".into());
    }
    if let Some(data) = latin_bold {
        fonts.font_data.insert("latin-bold".into(), data.into());
        heavy.insert(0, "latin-bold".into());
    }
    let cjk = font_file(&[
        ("/System/Library/Fonts/Hiragino Sans GB.ttc", 0),
        ("/System/Library/Fonts/STHeiti Light.ttc", 0),
        ("C:/Windows/Fonts/msyh.ttc", 0),
        ("/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc", 2),
        ("/usr/share/fonts/truetype/wqy/wqy-microhei.ttc", 0),
    ]);
    if let Some(data) = cjk {
        fonts.font_data.insert("cjk".into(), data.into());
        normal.push("cjk".into());
        heavy.push("cjk".into());
        fonts
            .families
            .get_mut(&eg::FontFamily::Monospace)
            .unwrap()
            .push("cjk".into());
    }
    if let Some(data) = font_file(&[
        ("/System/Library/Fonts/Hiragino Sans GB.ttc", 2),
        ("C:/Windows/Fonts/msyhbd.ttc", 0),
        ("/usr/share/fonts/opentype/noto/NotoSansCJK-Bold.ttc", 2),
    ]) {
        fonts.font_data.insert("cjk-bold".into(), data.into());
        heavy.insert(1, "cjk-bold".into());
    }
    fonts.families.insert(eg::FontFamily::Proportional, normal);
    fonts.families.insert(heading(), heavy);
    ctx.set_fonts(fonts);
    ctx.set_theme(eg::Theme::Dark);
    ctx.all_styles_mut(|s| {
        s.visuals = eg::Visuals::dark();
        s.visuals.override_text_color = Some(TEXT);
        s.visuals.extreme_bg_color = INK;
        s.visuals.window_fill = PANEL;
        s.visuals.widgets.noninteractive.bg_stroke = Stroke::new(1., EDGE);
        s.visuals.widgets.inactive.weak_bg_fill = SURFACE;
        s.visuals.widgets.hovered.weak_bg_fill = EDGE;
        s.visuals.selection.bg_fill = ACTIVE;
        s.visuals.selection.stroke = Stroke::new(1., GOLD);
        s.spacing.item_spacing = vec2(6., 6.);
        s.spacing.interact_size.y = 30.;
        for key in [eg::TextStyle::Button, eg::TextStyle::Body] {
            s.text_styles.insert(key, FontId::proportional(14.));
        }
    })
}
pub fn frame(padding: i8) -> eg::Frame {
    eg::Frame::new()
        .fill(C::from_rgba_unmultiplied(21, 29, 37, 249))
        .stroke(Stroke::new(1., C::from_white_alpha(33)))
        .inner_margin(padding)
        .corner_radius(14)
        .shadow(eg::epaint::Shadow {
            offset: [0, 5],
            blur: 16,
            spread: 1,
            color: C::from_black_alpha(60),
        })
}
pub fn area(
    ctx: &eg::Context,
    id: &'static str,
    anchor: eg::Align2,
    offset: eg::Vec2,
    draw: impl FnOnce(&mut eg::Ui),
) {
    eg::Area::new(id.into())
        .anchor(anchor, offset)
        .movable(false)
        .order(eg::Order::Middle)
        .fade_in(false)
        .show(ctx, draw);
}
#[derive(Clone, Copy)]
pub enum Icon {
    Logo,
    Home,
    Search,
    Copy,
    Layers,
    Stack,
    Alert,
    Safe,
    Check,
    Arrow,
    Down,
    Close,
    Plus,
    Minus,
    Fit,
    Target,
    Pin,
    Eye,
    Diff,
    Reload,
    Folder,
    Route,
    Apply,
}
pub fn icon(p: &eg::Painter, c: Pos2, i: Icon, size: f32, color: C) {
    let k = size / 24.;
    let pt = |x: f32, y: f32| pos2(c.x + (x - 12.) * k, c.y + (y - 12.) * k);
    let stroke = Stroke::new((1.85 * k).max(1.3), color);
    let line = |v: &[(f32, f32)]| {
        p.add(eg::Shape::line(
            v.iter().map(|&(x, y)| pt(x, y)).collect(),
            stroke,
        ))
    };
    let ring = |x, y, r: f32| p.circle_stroke(pt(x, y), r * k, stroke);
    let rect = |x, y, a, b| {
        p.rect_stroke(
            Rect::from_two_pos(pt(x, y), pt(a, b)),
            2,
            stroke,
            eg::StrokeKind::Middle,
        )
    };
    match i {
        Icon::Home => {
            line(&[(2., 11.), (12., 2.5), (22., 11.)]);
            line(&[
                (4.5, 9.),
                (4.5, 21.),
                (9.5, 21.),
                (9.5, 14.),
                (14.5, 14.),
                (14.5, 21.),
                (19.5, 21.),
                (19.5, 9.),
            ]);
        }
        Icon::Logo => {
            for (x, y, f) in [(1., 6., 0.78), (8.5, 3., 1.), (16., 6., 0.86)] {
                let h = if y == 6. { -3. } else { 3. };
                p.add(eg::Shape::convex_polygon(
                    vec![
                        pt(x, y),
                        pt(x + 6., y + h),
                        pt(x + 6., y + h + 15.),
                        pt(x, y + 15.),
                    ],
                    color.gamma_multiply(f),
                    Stroke::NONE,
                ));
            }
        }
        Icon::Search => {
            ring(10.5, 10.5, 7.5);
            line(&[(16., 16.), (21.5, 21.5)]);
        }
        Icon::Copy => {
            rect(8., 8., 21., 21.);
            line(&[(5., 16.), (3., 16.), (3., 3.), (16., 3.), (16., 5.)]);
        }
        Icon::Layers | Icon::Stack => {
            line(&[(2., 7.), (12., 2.), (22., 7.), (12., 12.), (2., 7.)]);
            line(&[(2., 12.), (12., 17.), (22., 12.)]);
            if matches!(i, Icon::Layers) {
                line(&[(2., 17.), (12., 22.), (22., 17.)]);
            }
        }
        Icon::Alert => {
            line(&[(12., 3.), (22., 20.), (2., 20.), (12., 3.)]);
            line(&[(12., 9.), (12., 13.)]);
            p.circle_filled(pt(12., 16.5), k, color);
        }
        Icon::Safe => {
            line(&[
                (12., 2.),
                (21., 5.5),
                (20., 14.),
                (17., 18.5),
                (12., 22.),
                (7., 18.5),
                (4., 14.),
                (3., 5.5),
                (12., 2.),
            ]);
            line(&[(8., 12.), (11., 15.), (16., 9.)]);
        }
        Icon::Check => {
            line(&[(3., 12.), (9., 18.), (21., 6.)]);
        }
        Icon::Arrow => {
            line(&[(9., 5.), (16., 12.), (9., 19.)]);
        }
        Icon::Down => {
            line(&[(5., 9.), (12., 16.), (19., 9.)]);
        }
        Icon::Close => {
            line(&[(5., 5.), (19., 19.)]);
            line(&[(5., 19.), (19., 5.)]);
        }
        Icon::Plus | Icon::Minus => {
            line(&[(4., 12.), (20., 12.)]);
            if matches!(i, Icon::Plus) {
                line(&[(12., 4.), (12., 20.)]);
            }
        }
        Icon::Fit => {
            for x in [-1., 1.] {
                for y in [-1., 1.] {
                    line(&[
                        (12. + x * 4., 12. + y * 9.),
                        (12. + x * 9., 12. + y * 9.),
                        (12. + x * 9., 12. + y * 4.),
                    ]);
                }
            }
        }
        Icon::Target => {
            ring(12., 12., 7.);
            p.circle_filled(c, k * 2.4, color);
            for (x, y) in [(1., 0.), (-1., 0.), (0., 1.), (0., -1.)] {
                line(&[(12. + x * 7., 12. + y * 7.), (12. + x * 11., 12. + y * 11.)]);
            }
        }
        Icon::Pin => {
            ring(12., 10., 3.);
            line(&[
                (12., 22.),
                (6., 15.),
                (4., 10.),
                (5., 6.),
                (8., 3.),
                (12., 2.),
                (16., 3.),
                (19., 6.),
                (20., 10.),
                (18., 15.),
                (12., 22.),
            ]);
        }
        Icon::Eye => {
            ring(12., 12., 3.);
            line(&[
                (2., 12.),
                (6., 7.),
                (12., 5.),
                (18., 7.),
                (22., 12.),
                (18., 17.),
                (12., 19.),
                (6., 17.),
                (2., 12.),
            ]);
        }
        Icon::Diff => {
            line(&[(8., 4.), (3., 4.), (3., 20.), (8., 20.)]);
            line(&[(16., 4.), (21., 4.), (21., 20.), (16., 20.)]);
            line(&[(12., 2.), (12., 22.)]);
        }
        Icon::Reload => {
            line(&[
                (21., 10.),
                (18., 5.),
                (12., 3.),
                (6., 5.),
                (3., 11.),
                (4., 16.),
                (8., 20.),
                (14., 21.),
                (19., 18.),
            ]);
            line(&[(21., 4.), (21., 10.), (15., 10.)]);
        }
        Icon::Folder => {
            line(&[
                (2., 5.),
                (9., 5.),
                (11., 8.),
                (22., 8.),
                (22., 20.),
                (2., 20.),
                (2., 5.),
            ]);
        }
        Icon::Route => {
            ring(5., 6., 3.);
            ring(19., 18., 3.);
            line(&[
                (8., 6.),
                (18., 6.),
                (21., 9.),
                (18., 12.),
                (6., 12.),
                (3., 15.),
                (6., 18.),
                (16., 18.),
            ]);
        }
        Icon::Apply => {
            line(&[(3., 6.), (3., 20.), (21., 20.), (21., 6.)]);
            line(&[(6., 10.), (12., 15.), (18., 10.)]);
            line(&[(12., 2.), (12., 15.)]);
        }
    }
}
#[derive(Clone, Copy, PartialEq)]
pub enum Style {
    Plain,
    Active,
    Accent,
    Subtle,
    Disabled,
}
pub fn button(ui: &mut eg::Ui, i: Icon, label: &str, style: Style) -> eg::Response {
    let font = strong(14.);
    let galley = ui.painter().layout_no_wrap(label.into(), font, TEXT);
    let width = if label.is_empty() {
        36.
    } else {
        galley.size().x + 46.
    };
    let sense = if style == Style::Disabled {
        eg::Sense::hover()
    } else {
        eg::Sense::click()
    };
    let (r, resp) = ui.allocate_exact_size(vec2(width, 36.), sense);
    let p = ui.painter();
    let (bg, fg) = match style {
        Style::Accent => (
            if resp.hovered() {
                C::from_rgb(255, 207, 133)
            } else {
                GOLD
            },
            INK,
        ),
        Style::Active => (ACTIVE, GOLD),
        Style::Disabled => (PANEL, MUTED),
        _ if resp.hovered() => (SURFACE, TEXT),
        Style::Subtle => (C::TRANSPARENT, MUTED),
        _ => (C::TRANSPARENT, TEXT),
    };
    p.rect_filled(r, 9, bg);
    let p0 = if label.is_empty() {
        r.center()
    } else {
        r.left_center() + vec2(19., 0.)
    };
    icon(p, p0, i, 18., fg);
    if !label.is_empty() {
        p.galley_with_override_text_color(
            r.left_center() + vec2(35., -galley.size().y * 0.5),
            galley,
            fg,
        )
    }
    if style == Style::Disabled {
        return resp;
    }
    resp.on_hover_cursor(eg::CursorIcon::PointingHand)
}
pub fn divide(ui: &mut eg::Ui) {
    let (r, _) = ui.allocate_exact_size(vec2(5., 20.), eg::Sense::hover());
    ui.painter()
        .vline(r.center().x, r.y_range(), Stroke::new(1., EDGE));
}
pub fn compact(s: &str, n: usize) -> String {
    if s.chars().count() <= n {
        return s.to_string();
    }
    format!(
        "{}…",
        s.chars().take(n.saturating_sub(1)).collect::<String>()
    )
}
