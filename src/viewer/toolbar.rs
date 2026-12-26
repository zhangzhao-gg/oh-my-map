//! [INPUT]: 当前窗口、搜索词、路线与草稿状态
//! [OUTPUT]: 浮动搜索、地图菜单、2D 与 3D 视角控制、历史预览和验收快捷操作
//! [POS]: 常用只读入口，详细说明与写回留在 panels
//! [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
use super::*;
use eg::{Align2, FontId, RichText, Stroke};
impl App {
    pub(super) fn toolbar(&mut self, ctx: &Context) {
        let width = ctx.content_rect().width();
        self.brand(ctx, width);
        self.actions(ctx, width);
        if !matches!(self.pane, Some(Pane::Draft | Pane::Risk)) {
            self.camera_tools(ctx);
        }
        self.compare_bar(ctx, width);
        self.route_button(ctx, width);
        self.search_box(ctx, width);
    }
    fn brand(&mut self, ctx: &Context, width: f32) {
        area(ctx, "identity", Align2::LEFT_TOP, vec2(18., 18.), |ui| {
            let name = self.dir.file_name().unwrap_or_default().to_string_lossy();
            let title = compact(&name, if width > 1220. { 14 } else { 8 });
            let resp = frame(6)
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.set_height(36.);
                        ui.add_space(5.);
                        let (r, _) = ui.allocate_exact_size(vec2(25., 27.), eg::Sense::hover());
                        icon(ui.painter(), r.center(), Icon::Logo, 25., GOLD);
                        ui.add_space(1.);
                        ui.label(bold("oh-my-map", 18.));
                        if width >= 1070. {
                            ui.add_space(3.);
                            divide(ui);
                            ui.add_space(3.);
                            ui.label(RichText::new(title).color(MUTED).size(14.));
                        }
                        let (r, _) = ui.allocate_exact_size(vec2(21., 24.), eg::Sense::hover());
                        icon(ui.painter(), r.center(), Icon::Down, 15., MUTED);
                    })
                })
                .response
                .interact(eg::Sense::click())
                .on_hover_cursor(eg::CursorIcon::PointingHand)
                .on_hover_text(format!("{name} · 地图信息、打开 MOD 与返回首页"));
            if resp.clicked() {
                self.toggle(Pane::Map)
            }
        });
    }
    fn actions(&mut self, ctx: &Context, width: f32) {
        area(ctx, "actions", Align2::RIGHT_TOP, vec2(-18., 18.), |ui| {
            frame(6).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 3.;
                    let small = width < 990.;
                    let state = |pane| {
                        if self.pane == Some(pane) {
                            Style::Active
                        } else {
                            Style::Plain
                        }
                    };
                    let draft = if small {
                        ""
                    } else if width >= 1150. {
                        "草稿详情"
                    } else {
                        "草稿"
                    };
                    let resp = button(ui, Icon::Stack, draft, state(Pane::Draft))
                        .on_hover_text("查看改动、草稿历史和应用草稿");
                    if self.preview.is_some() {
                        ui.painter()
                            .circle_filled(resp.rect.right_top() + vec2(-6., 5.), 3., GOLD);
                    }
                    let n = self
                        .plan()
                        .map_or(self.baseline.findings.len(), |p| p.risk.findings.len());
                    let label = if small {
                        String::new()
                    } else if n == 0 {
                        "风险".to_string()
                    } else {
                        format!("风险 {n}")
                    };
                    let status = if n > 0 { Icon::Alert } else { Icon::Safe };
                    let risk = button(ui, status, &label, state(Pane::Risk))
                        .on_hover_text("路线、地点与地形检查");
                    if self.plan().is_some_and(|p| p.risk.blocked()) || small && n > 0 {
                        ui.painter()
                            .circle_filled(risk.rect.right_top() + vec2(-5., 5.), 3., RED);
                    }
                    if resp.clicked() {
                        self.toggle(Pane::Draft)
                    }
                    if risk.clicked() {
                        self.toggle(Pane::Risk)
                    }
                    ui.add_space(2.);
                    let label = if width > 1220. {
                        "复制 Agent 提示词"
                    } else {
                        "复制提示词"
                    };
                    if button(ui, Icon::Copy, label, Style::Accent)
                        .on_hover_text("复制本机程序、MOD 路径和当前标记，交给 Agent")
                        .clicked()
                    {
                        self.copy(ctx)
                    }
                })
            });
        });
    }
    fn search_box(&mut self, ctx: &Context, width: f32) {
        let size = (width - 805.).clamp(226., 368.);
        let offset = if width < 1070. { -22. } else { 0. };
        let id: eg::Id = "map-search".into();
        area(ctx, "search", Align2::CENTER_TOP, vec2(offset, 18.), |ui| {
            let mut frame = frame(6);
            if self.searching {
                frame.stroke = Stroke::new(1., GOLD)
            }
            frame.show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.set_height(36.);
                    ui.set_width(size - 14.);
                    let (r, search_icon) =
                        ui.allocate_exact_size(vec2(32., 36.), eg::Sense::click());
                    icon(ui.painter(), r.center(), Icon::Search, 20., MUTED);
                    let hint = if width >= 1080. {
                        "搜索地点、ID 或坐标"
                    } else {
                        "搜索地点或坐标"
                    };
                    let resp = ui.add_sized(
                        vec2(size - 103., 34.),
                        eg::TextEdit::singleline(&mut self.search)
                            .id(id)
                            .frame(false)
                            .vertical_align(eg::Align::Center)
                            .margin(eg::Margin::ZERO)
                            .hint_text(RichText::new(hint).color(MUTED))
                            .font(FontId::proportional(15.)),
                    );
                    if search_icon.on_hover_cursor(eg::CursorIcon::Text).clicked() {
                        resp.request_focus();
                        self.searching = true
                    }
                    if resp.gained_focus() || resp.changed() || resp.clicked() {
                        self.searching = true;
                        self.cursor = 0;
                    }
                    if resp.lost_focus()
                        && !ctx.input(|i| i.key_pressed(Key::Enter))
                        && self.search.is_empty()
                    {
                        self.searching = false
                    }
                    if !self.search.is_empty() || self.searching {
                        if button(ui, Icon::Close, "", Style::Subtle).clicked() {
                            self.search.clear();
                            self.searching = false;
                            resp.surrender_focus()
                        }
                    } else {
                        let (k, h) = ui.allocate_exact_size(vec2(36., 23.), eg::Sense::click());
                        ui.painter().rect(
                            k,
                            5,
                            SURFACE,
                            Stroke::new(1., EDGE),
                            eg::StrokeKind::Inside,
                        );
                        let key = if cfg!(target_os = "macos") {
                            "⌘ K"
                        } else {
                            "Ctrl K"
                        };
                        ui.painter().text(
                            k.center(),
                            Align2::CENTER_CENTER,
                            key,
                            FontId::proportional(11.5),
                            MUTED,
                        );
                        if h.clicked() {
                            resp.request_focus();
                            self.searching = true;
                        }
                    }
                })
            });
        });
        if !self.searching {
            return;
        }
        let q = self.search.trim().to_lowercase().replace('，', ",");
        let results = self.search_results(&q);
        let rows = results.len();
        let mut chosen = None;
        if rows > 0 {
            self.cursor = self.cursor.min(rows - 1);
            if ctx.input(|i| i.key_pressed(Key::ArrowDown)) {
                self.cursor = (self.cursor + 1) % rows
            }
            if ctx.input(|i| i.key_pressed(Key::ArrowUp)) {
                self.cursor = (self.cursor + rows - 1) % rows
            }
            if ctx.input(|i| i.key_pressed(Key::Enter)) {
                chosen = results.get(self.cursor).copied()
            }
        }
        eg::Area::new("search-results".into())
            .order(eg::Order::Foreground)
            .movable(false)
            .anchor(Align2::CENTER_TOP, vec2(offset, 77.))
            .show(ctx, |ui| {
                frame(6).show(ui, |ui| {
                    ui.set_width(size - 14.);
                    if rows == 0 {
                        ui.label(hint("  未找到地点，坐标请用 X,Y"));
                    }
                    for (n, entry) in results.iter().enumerate() {
                        let w = self.world();
                        let (label, note) = if let Some(i) = entry.site {
                            let place = &w.places[i];
                            (
                                compact(&place.name, 12),
                                format!("{}   {}", place.kind.label(), compact(&place.id, 19)),
                            )
                        } else {
                            (
                                format!("{:.2}, {:.2}", entry.point[0], entry.point[1]),
                                "地图坐标".to_string(),
                            )
                        };
                        let (rect, resp) = ui.allocate_exact_size(
                            vec2(ui.available_width(), 43.),
                            eg::Sense::click(),
                        );
                        let p = ui.painter();
                        if resp.hovered() || n == self.cursor {
                            p.rect_filled(rect, 8, SURFACE);
                        }
                        icon(
                            p,
                            rect.left_center() + vec2(17., 0.),
                            Icon::Pin,
                            16.,
                            if n == self.cursor { GOLD } else { MUTED },
                        );
                        let origin = rect.left_center() + vec2(34., 0.);
                        let a = p.text(origin, Align2::LEFT_CENTER, &label, strong(14.), TEXT);
                        let info = if a.right() + 150. > rect.right() {
                            note.split(' ').next().unwrap_or("")
                        } else {
                            &note
                        };
                        p.text(
                            rect.right_center() - vec2(11., 0.),
                            Align2::RIGHT_CENTER,
                            info,
                            FontId::proportional(12.),
                            MUTED,
                        );
                        if resp.on_hover_cursor(eg::CursorIcon::PointingHand).clicked() {
                            chosen = Some(*entry)
                        }
                    }
                })
            });
        if let Some(pin) = chosen {
            ctx.memory_mut(|m| m.surrender_focus(id));
            self.locate(pin, false)
        }
    }
    fn search_results(&self, q: &str) -> Vec<Pin> {
        let w = self.world();
        if q.contains(',') {
            return w
                .point(q)
                .ok()
                .map(|point| Pin { point, site: None })
                .into_iter()
                .collect();
        }
        let mut rows: Vec<_> = w
            .places
            .iter()
            .enumerate()
            .filter(|(_, p)| p.matches(q))
            .collect();
        rows.sort_by_key(|(_, p)| {
            (
                ![&p.id, &p.name, &p.original_name]
                    .iter()
                    .any(|s| s.eq_ignore_ascii_case(q)),
                !p.name.starts_with(q),
                p.kind != crate::world::Kind::Town,
            )
        });
        rows.into_iter()
            .take(6)
            .map(|(i, p)| Pin {
                site: Some(i),
                point: p.at,
            })
            .collect()
    }
    fn camera_tools(&mut self, ctx: &Context) {
        area(
            ctx,
            "camera",
            Align2::RIGHT_BOTTOM,
            vec2(-18., -18.),
            |ui| {
                ui.spacing_mut().item_spacing.y = 9.;
                frame(5).show(ui, |ui| {
                    let on = self.orbit.active;
                    let (text, hint) = if on {
                        ("2D", "返回俯视图 · 3")
                    } else {
                        ("3D", "立体查看地形 · 3")
                    };
                    let flag = if on { GOLD } else { TEXT };
                    let response = ui
                        .add_sized(
                            [36., 36.],
                            eg::Button::new(bold(text, 15.).color(flag)).frame(false),
                        )
                        .on_hover_cursor(eg::CursorIcon::PointingHand)
                        .on_hover_text(hint);
                    if response.clicked() {
                        self.toggle_terrain()
                    }
                });
                let active = if self.pane == Some(Pane::Layers) {
                    Style::Active
                } else {
                    Style::Plain
                };
                frame(5).show(ui, |ui| {
                    if button(ui, Icon::Layers, "", active)
                        .on_hover_text("图层与图例")
                        .clicked()
                    {
                        self.toggle(Pane::Layers)
                    }
                });
                frame(5).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 2.;
                    for (i, label, factor) in
                        [(Icon::Plus, "放大", 1.48), (Icon::Minus, "缩小", 1. / 1.48)]
                    {
                        if button(ui, i, "", Style::Plain)
                            .on_hover_text(label)
                            .clicked()
                        {
                            self.camera.zoom(factor, self.camera.screen.center())
                        }
                    }
                    ui.separator();
                    if button(ui, Icon::Fit, "", Style::Plain)
                        .on_hover_text("回到全图 · 双击地图")
                        .clicked()
                    {
                        self.camera.full();
                        self.pin = None;
                    }
                });
            },
        );
    }
    fn compare_bar(&mut self, ctx: &Context, width: f32) {
        let Some(plan) = self.plan() else { return };
        let blocked = plan.risk.blocked();
        let historical = self.historical_id().is_some();
        area(
            ctx,
            "compare",
            Align2::CENTER_BOTTOM,
            vec2(0., -18.),
            |ui| {
                frame(6).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 3.;
                        let active = |v| if v { Style::Active } else { Style::Subtle };
                        let shown = self.showing_base();
                        if button(ui, Icon::Eye, "原图", active(shown))
                            .on_hover_text("按住空格临时查看原图")
                            .clicked()
                        {
                            self.before = true
                        }
                        if button(
                            ui,
                            Icon::Stack,
                            if historical { "历史预览" } else { "草稿" },
                            active(!shown),
                        )
                        .clicked()
                        {
                            self.before = false
                        }
                        divide(ui);
                        if self.orbit.active {
                            if button(ui, Icon::Diff, "线框", active(self.layers.mesh))
                                .on_hover_text("查看每条三角边")
                                .clicked()
                            {
                                self.layers.mesh = !self.layers.mesh
                            }
                        } else {
                            let state = if shown {
                                Style::Disabled
                            } else {
                                active(self.layers.changes)
                            };
                            if button(
                                ui,
                                Icon::Diff,
                                if width < 985. { "" } else { "差异" },
                                state,
                            )
                            .on_hover_text("显示改动范围")
                            .clicked()
                            {
                                self.layers.changes = !self.layers.changes
                            }
                        }
                        if button(ui, Icon::Target, "定位改动", Style::Plain).clicked() {
                            self.frame_changes()
                        }
                        if historical {
                            divide(ui);
                            if button(ui, Icon::Close, "返回当前", Style::Plain).clicked() {
                                self.return_current(ctx);
                            } else if button(ui, Icon::Stack, "恢复此版", Style::Accent).clicked()
                            {
                                self.confirm = true;
                            }
                        } else if blocked {
                            divide(ui);
                            if button(ui, Icon::Alert, "需修复", Style::Active).clicked() {
                                self.toggle(Pane::Risk)
                            }
                        }
                    })
                });
            },
        );
    }
    fn route_button(&mut self, ctx: &Context, width: f32) {
        if !self.layers.route || self.pane == Some(Pane::Map) || width < 960. && self.searching {
            return;
        }
        let Some(r) = self.current_route() else {
            return;
        };
        let name = |s: &str| compact(self.world().display(s), 8);
        let mode = if !r.reachable {
            "不可达"
        } else if r.sea_faces > 0 {
            "含航线"
        } else {
            "陆路可达"
        };
        let label = format!("{} → {}    {mode}", name(&r.query.from), name(&r.query.to));
        let color = if r.reachable { AQUA } else { RED };
        area(ctx, "path", Align2::LEFT_TOP, vec2(18., 78.), |ui| {
            frame(4).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.;
                    let clicked = button(ui, Icon::Route, &label, Style::Plain)
                        .on_hover_text("定位路线 · 按共享边估算")
                        .clicked();
                    let (r, _) = ui.allocate_exact_size(vec2(8., 18.), eg::Sense::hover());
                    ui.painter().circle_filled(r.center(), 3., color);
                    if clicked {
                        self.frame_route()
                    }
                    if button(ui, Icon::Close, "", Style::Subtle)
                        .on_hover_text("隐藏路线")
                        .clicked()
                    {
                        self.layers.route = false
                    }
                })
            });
        });
    }
}
