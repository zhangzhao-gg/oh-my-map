//! [INPUT]: 草稿差异、网格重建统计、检查结果、当前地点、图层和模型读取状态
//! [OUTPUT]: 历史列表和恢复确认、按需展开的验收详情、可滚动的操作记录、本体关联、定位操作、启动页导航和二次确认
//! [POS]: 只在确认弹窗中把用户看到的草稿版本交给写入层
//! [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
use super::relief::{ink, pigment};
use super::*;
use crate::analysis::risk::Finding;
use eg::{Align2, FontId, RichText};
use std::collections::BTreeMap;

fn pair(ui: &mut eg::Ui, key: &str, value: impl Into<String>) {
    ui.horizontal(|ui| {
        ui.add_sized([81., 22.], eg::Label::new(hint(key)).halign(eg::Align::Min));
        ui.label(value.into());
    });
}
fn heading(ui: &mut eg::Ui, text: &str) -> bool {
    let mut close = false;
    ui.horizontal(|ui| {
        ui.label(bold(text, 18.));
        ui.with_layout(eg::Layout::right_to_left(eg::Align::Center), |ui| {
            close = button(ui, Icon::Close, "", Style::Subtle)
                .on_hover_text("关闭 · Esc")
                .clicked();
        });
    });
    ui.separator();
    close
}
fn badge(ui: &mut eg::Ui, text: &str, color: C) {
    eg::Frame::new()
        .fill(color.gamma_multiply(0.12))
        .inner_margin(eg::Margin::symmetric(8, 4))
        .corner_radius(6)
        .show(ui, |ui| {
            ui.label(RichText::new(text).size(13.).color(color));
        });
}
fn item(ui: &mut eg::Ui, title: &str, detail: &str, color: C, locate: bool) -> bool {
    let frame = eg::Frame::new()
        .fill(SURFACE.gamma_multiply(0.64))
        .corner_radius(9)
        .inner_margin(10);
    let r = frame
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let w = ui.available_width() - if locate { 27. } else { 0. };
                ui.vertical(|ui| {
                    ui.set_width(w.max(40.));
                    ui.label(bold(title, 14.).color(color));
                    if !detail.is_empty() {
                        ui.label(hint(detail));
                    }
                });
                if locate {
                    let (rect, _) = ui.allocate_exact_size(vec2(20., 22.), eg::Sense::hover());
                    icon(ui.painter(), rect.center(), Icon::Target, 17., MUTED);
                }
            })
        })
        .response;
    if !locate {
        return false;
    }
    let r = r
        .interact(eg::Sense::click())
        .on_hover_cursor(eg::CursorIcon::PointingHand);
    if r.hovered() {
        ui.painter()
            .rect_stroke(r.rect, 9, eg::Stroke::new(1., GOLD), eg::StrokeKind::Inside);
    }
    r.clicked()
}
fn finding(ui: &mut eg::Ui, f: &Finding) -> Option<XY> {
    let label = match f.code {
        "land_split" => "陆路中断",
        "disconnected" | "isolated" => "地点隔离",
        "steep" => "新增陡坡",
        "enclosed" => "地块封闭",
        "terrain" | "site_terrain" => "地形变化",
        "required_route" => "指定路线不通",
        "overlap" => "地点重叠",
        "blocked_site" | "outside" | "on_bridge" | "on_lane" => "地点不可用",
        "compiled_only" => "只有编译文件",
        "degenerate" | "ambiguous_edge" => "网格异常",
        "bridge_move" => "桥梁移位",
        "outside_camera" => "镜头边界",
        _ => "请核对",
    };
    let title = if f.blocking {
        format!("需修复 · {label}")
    } else {
        label.to_owned()
    };
    let color = if f.blocking { RED } else { GOLD };
    if item(ui, &title, &f.message, color, f.at.is_some()) {
        f.at
    } else {
        None
    }
}
fn report(ui: &mut eg::Ui, r: &Report) -> Option<XY> {
    let mut at = None;
    if r.findings.is_empty() {
        ui.label(RichText::new("未发现需要处理的问题").color(AQUA));
    }
    for blocked in [true, false] {
        for f in r.findings.iter().filter(|f| f.blocking == blocked) {
            if let Some(q) = finding(ui, f) {
                at = Some(q)
            }
        }
    }
    at
}
impl App {
    pub(super) fn panels(&mut self, ctx: &Context) {
        let h = ctx.content_rect().height();
        let max = (h - 251.).max(210.);
        match self.pane {
            Some(Pane::Draft | Pane::Risk) => {
                area(ctx, "review", Align2::RIGHT_TOP, vec2(-18., 78.), |ui| {
                    frame(16).show(ui, |ui| {
                        ui.set_width(312.);
                        ui.set_max_height(max + 68.);
                        let changes = self.pane == Some(Pane::Draft);
                        if heading(
                            ui,
                            if changes {
                                if self.history.is_some() {
                                    "草稿历史"
                                } else if self.historical_id().is_some() {
                                    "历史预览"
                                } else {
                                    "当前草稿"
                                }
                            } else {
                                "风险检查"
                            },
                        ) {
                            self.pane = None
                        }
                        eg::ScrollArea::vertical()
                            .id_salt((changes, self.history.is_some(), self.history_offset))
                            .max_height(
                                if changes && self.plan().is_some() && self.history.is_none() {
                                    max - 62.
                                } else {
                                    max
                                },
                            )
                            .show(ui, |ui| {
                                if changes {
                                    self.draft_panel(ui)
                                } else {
                                    self.risk_panel(ui)
                                }
                                ui.add_space(4.);
                            });
                        if changes && self.plan().is_some() && self.history.is_none() {
                            self.draft_footer(ui)
                        }
                    });
                });
            }
            Some(Pane::Map) => self.map_panel(ctx),
            Some(Pane::Layers) => self.layer_panel(ctx),
            None => {}
        }
        self.position_panel(ctx);
        if self.confirm {
            self.confirmation(ctx)
        }
        self.notifications(ctx);
    }
    fn map_panel(&mut self, ctx: &Context) {
        area(ctx, "map-info", Align2::LEFT_TOP, vec2(18., 78.), |ui| {
            frame(16).show(ui, |ui| {
                ui.set_width(276.);
                if heading(ui, "地图信息") {
                    self.pane = None
                }
                ui.label(bold(
                    self.dir.file_name().unwrap_or_default().to_string_lossy(),
                    15.,
                ));
                let w = &self.base;
                pair(ui, "常显地点", w.places.len().to_string());
                pair(
                    ui,
                    "地形网格",
                    format!("{} 个顶点 · {} 个面", w.points.len(), w.faces.len()),
                );
                pair(ui, "规则来源", w.rules.evidence);
                if self.orbit.active {
                    self.render_info(ui);
                }
                pair(
                    ui,
                    "版本",
                    format!("oh-my-map  {}", env!("CARGO_PKG_VERSION")),
                );
                ui.separator();
                ui.horizontal(|ui| {
                    if button(ui, Icon::Home, "返回首页", Style::Plain).clicked() {
                        self.navigation = Some(Navigation::Home);
                    }
                    if button(ui, Icon::Folder, "打开 MOD", Style::Plain).clicked() {
                        self.navigation = Some(Navigation::Choose);
                        self.pane = None;
                    }
                    if button(ui, Icon::Reload, "", Style::Plain)
                        .on_hover_text("重新加载地图")
                        .clicked()
                    {
                        self.reload(ctx);
                        self.pane = None
                    }
                });
                ui.label(hint(
                    "按 3 切换立体视图，拖动旋转，右键平移。滚轮缩放，双击回到全图。单击标记，复制给 Agent。",
                ));
            });
        });
    }
    fn render_info(&mut self, ui: &mut eg::Ui) {
        let info = self.orbit.info(self.showing_base());
        let backend = info["device"].as_str().unwrap_or("软件地形");
        ui.horizontal(|ui| {
            ui.add_sized(
                [81., 22.],
                eg::Label::new(hint("立体视图")).halign(eg::Align::Min),
            );
            ui.add(eg::Label::new(backend).truncate())
                .on_hover_text(info["error"].as_str().unwrap_or(backend));
        });
        if info["loading"] == true {
            ui.label(hint("正在读取地点模型和森林…"));
        } else if let Some(a) = info.get("assets") {
            let warnings = a["warnings"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|v| v.as_str())
                .collect::<Vec<_>>();
            let mut summary = format!(
                "地点 {}/{} · 树木约 {} 棵",
                a["placed"], a["sites"], a["forest"]["instances"]
            );
            if !warnings.is_empty() {
                summary.push_str(&format!(" · {} 条提示", a["warning_count"]));
            }
            ui.label(hint(&summary)).on_hover_text(warnings.join("\n"));
        }
        let game = info["game"].as_str();
        let title = if game.is_some() {
            "更换战团本体"
        } else {
            "关联战团本体"
        };
        if button(ui, Icon::Folder, title, Style::Plain)
            .on_hover_text(game.unwrap_or("选择含 CommonRes 的目录"))
            .clicked()
            && let Some(dir) = rfd::FileDialog::new()
                .set_title("选择战团本体目录")
                .pick_folder()
        {
            match crate::launcher::remember_game(&dir) {
                Ok(()) => {
                    self.orbit.reload(Some(dir));
                    ui.ctx().request_repaint();
                }
                Err(e) => self.message(e.to_string()),
            }
        }
    }
    fn layer_panel(&mut self, ctx: &Context) {
        area(
            ctx,
            "layer-menu",
            Align2::RIGHT_BOTTOM,
            vec2(-77., -18.),
            |ui| {
                frame(15).show(ui, |ui| {
                    ui.set_width(230.);
                    ui.set_max_height(420.);
                    if heading(ui, "地图图层") {
                        self.pane = None
                    }
                    ui.checkbox(&mut self.layers.places, "地点与名称");
                    if !self.orbit.active {
                        ui.checkbox(&mut self.layers.lanes, "航线");
                    } else if self.orbit.graphics.ready() {
                        ui.add_enabled(
                            !self.layers.mesh,
                            eg::Checkbox::new(&mut self.orbit.terrain_only, "仅看地形"),
                        )
                        .on_hover_text("隐藏地点模型和估算森林。线框下自动隐藏。");
                    }
                    ui.checkbox(&mut self.layers.mesh, "三角网格");
                    if !self.routes.is_empty() {
                        ui.checkbox(&mut self.layers.route, "查看路线");
                    }
                    ui.separator();
                    let w = self.world();
                    let mut types = BTreeMap::new();
                    for i in 0..w.faces.len() {
                        let color = if w.role(i) == crate::world::Role::Sea {
                            AQUA
                        } else {
                            let [r, g, b] = pigment(ink(w, i));
                            C::from_rgb(r, g, b)
                        };
                        types.entry(w.label(i)).or_insert(color);
                    }
                    eg::ScrollArea::vertical().max_height(170.).show(ui, |ui| {
                        eg::Grid::new("legend")
                            .num_columns(2)
                            .spacing([8., 6.])
                            .show(ui, |ui| {
                                for (idx, (name, c)) in types.into_iter().enumerate() {
                                    ui.horizontal(|ui| {
                                        ui.set_width(103.);
                                        let (r, _) = ui.allocate_exact_size(
                                            vec2(15., 12.),
                                            eg::Sense::hover(),
                                        );
                                        ui.painter().rect_filled(r, 3, c);
                                        ui.label(hint(compact(name, 6)));
                                    });
                                    if idx % 2 == 1 {
                                        ui.end_row()
                                    }
                                }
                            });
                    });
                });
            },
        );
    }
    fn history_panel(&mut self, ui: &mut eg::Ui) {
        if button(ui, Icon::Close, "返回详情", Style::Plain).clicked() {
            self.history = None;
            return;
        }
        let Some(list) = &self.history else { return };
        ui.label(hint("点选版本，先在地图上预览。恢复只替换草稿。"));
        if list.versions.is_empty() {
            ui.label("暂无可用版本。下次保存时会自动保留当前草稿。");
        }
        if list.unreadable > 0 {
            ui.colored_label(GOLD, format!("{} 份历史记录无法读取", list.unreadable));
        }
        let mut selected = None;
        for row in &list.versions {
            let when = row.archived_at[..19].replace('T', " ");
            let title = format!("{when}   ·   {}", &row.revision[..8]);
            let info = format!(
                "{} 条操作 · {} 个选区 · {} 条路线\n{}",
                row.ops, row.remesh, row.routes, row.last
            );
            if item(ui, &title, &info, GOLD, true) {
                selected = Some(row.revision.clone());
            }
        }
        let next = list.next_offset;
        let prev = self.history_offset;
        ui.horizontal(|ui| {
            if prev > 0 && ui.button("上一页").clicked() {
                self.show_versions(prev.saturating_sub(draft::HISTORY_PAGE));
            }
            if let Some(offset) = next
                && ui.button("下一页").clicked()
            {
                self.show_versions(offset);
            }
        });
        if let Some(id) = selected {
            self.preview_version(ui.ctx(), &id);
        }
    }
    fn draft_panel(&mut self, ui: &mut eg::Ui) {
        if self.history.is_some() {
            self.history_panel(ui);
            return;
        }
        if self.plan().is_some() && button(ui, Icon::Stack, "草稿历史", Style::Plain).clicked()
        {
            self.show_versions(0);
            return;
        }
        let Some(plan) = self.plan() else {
            if let Some(e) = &self.problem {
                ui.colored_label(RED, e);
            } else {
                ui.label(
                    "还没有草稿。把提示词发给 Agent，告诉它你想改哪里。保存后这里会自动更新。",
                );
            }
            if button(ui, Icon::Copy, "复制提示词", Style::Accent).clicked() {
                self.copy(ui.ctx())
            }
            return;
        };
        ui.horizontal(|ui| {
            badge(
                ui,
                if self.historical_id().is_some() {
                    "历史预览"
                } else {
                    "已保存 · 未应用"
                },
                GOLD,
            );
            ui.label(hint(format!("版本  {}", &plan.revision[..8])));
        });
        ui.add_space(3.);
        ui.label(format!(
            "{} 个地形面  ·  {} 个顶点  ·  {} 个地点",
            plan.faces.len(),
            plan.vertices.len(),
            plan.sites.len()
        ));
        if !plan.meshes.is_empty() {
            eg::CollapsingHeader::new(format!("重建选区 · {} 个", plan.meshes.len()))
                .default_open(plan.meshes.len() <= 2)
                .show(ui, |ui| {
                    for mesh in &plan.meshes {
                        ui.label(hint(format!(
                            "选区 {} → {} 个三角面  ·  保留 {} 条边界边",
                            mesh.faces_before, mesh.faces_after, mesh.boundary_edges
                        )));
                        ui.label(hint(format!(
                            "新增 {} 个顶点  ·  高度 {:.2}–{:.2}",
                            mesh.added_vertices, mesh.heights[0], mesh.heights[1]
                        )));
                    }
                });
        }
        let mut pin = None;
        let mut frame = false;
        let mut review = false;
        ui.horizontal(|ui| {
            frame = button(ui, Icon::Target, "定位改动", Style::Plain).clicked();
            let n = plan.risk.findings.len();
            if n == 0 {
                badge(ui, "检查通过", AQUA)
            } else {
                review = button(ui, Icon::Arrow, &format!("查看风险  {n}"), Style::Plain).clicked();
            }
        });
        ui.label(hint("按住空格看原图，松开回到草稿。"));
        ui.separator();
        let ops = &plan.request.ops;
        ui.label(hint(format!("操作记录 · {} 条", ops.len())));
        eg::ScrollArea::vertical()
            .id_salt("draft-ops")
            .max_height(214.)
            .show_rows(
                ui,
                ui.text_style_height(&eg::TextStyle::Body),
                ops.len(),
                |ui, rows| {
                    for i in rows {
                        let suffix = if plan.skipped.unchanged_ops.binary_search(&(i + 1)).is_ok() {
                            " · 无变化"
                        } else {
                            ""
                        };
                        let label = format!("{:02}    {}{suffix}", i + 1, ops[i].label(&self.base));
                        ui.add(eg::Label::new(label).truncate());
                    }
                },
            );
        for &i in &plan.sites {
            let old = &self.base.places[i];
            let new = &plan.world.places[i];
            let mut fields = vec![];
            if old.at != new.at {
                fields.push(format!(
                    "({:.2}, {:.2}) → ({:.2}, {:.2})",
                    old.at[0], old.at[1], new.at[0], new.at[1]
                ));
            }
            if old.yaw != new.yaw {
                fields.push(format!("朝向 {:.1}° → {:.1}°", old.yaw, new.yaw));
            }
            let caption = fields.join("\n");
            if item(ui, &old.name, &caption, GOLD, true) {
                pin = Some(Pin {
                    point: new.at,
                    site: Some(i),
                })
            }
        }
        let skipped = &plan.skipped;
        if !skipped.reasons.is_empty() {
            ui.collapsing(
                format!("已跳过受保护区域 · {} 次", skipped.faces + skipped.vertices),
                |ui| {
                    for msg in &skipped.reasons {
                        ui.label(hint(msg));
                    }
                },
            );
        }

        if let Some(p) = pin {
            self.locate(p, true)
        }
        if frame {
            self.frame_changes()
        }
        if review {
            self.pane = Some(Pane::Risk)
        }
    }
    fn draft_footer(&mut self, ui: &mut eg::Ui) {
        ui.separator();
        if self.historical_id().is_some() {
            ui.horizontal(|ui| {
                if button(ui, Icon::Close, "返回当前", Style::Plain).clicked() {
                    self.return_current(ui.ctx());
                } else if button(ui, Icon::Stack, "恢复此版", Style::Accent).clicked() {
                    self.confirm = true;
                }
            });
            return;
        }
        if self.plan().is_some_and(|plan| plan.risk.blocked()) {
            ui.colored_label(RED, "请先让 Agent 修复风险列表中的阻断项。");
            return;
        }
        ui.horizontal(|ui| {
            ui.label(hint("写入前自动备份原文件"));
            ui.with_layout(eg::Layout::right_to_left(eg::Align::Center), |ui| {
                if button(ui, Icon::Apply, "应用草稿", Style::Accent).clicked() {
                    self.before = false;
                    self.holding = false;
                    self.confirm = true
                }
            });
        });
    }
    fn risk_panel(&mut self, ui: &mut eg::Ui) {
        let mut route = None;
        for (index, pair) in self.routes.iter().enumerate() {
            let r = &pair.1;
            let label = format!(
                "{} → {}",
                self.world().display(&r.query.from),
                self.world().display(&r.query.to)
            );
            let msg = match r.reason {
                Some(msg) => msg.to_owned(),
                None => format!(
                    "{} · 经过 {} 座桥",
                    if r.sea_faces > 0 {
                        "包含航线"
                    } else {
                        "陆路可达"
                    },
                    r.bridges.len()
                ),
            };
            if item(ui, &label, &msg, if r.reachable { AQUA } else { RED }, true) {
                route = Some(index)
            }
        }
        let mut selected = None;
        if let Some(plan) = self.plan() {
            ui.label(bold("本次改动", 15.));
            if let Some(point) = report(ui, &plan.risk) {
                selected = Some((point, false))
            }
            ui.separator();
            ui.collapsing(
                format!("原图已有问题  {}", self.baseline.findings.len()),
                |ui| {
                    if let Some(point) = report(ui, &self.baseline) {
                        selected = Some((point, true))
                    }
                },
            );
        } else {
            ui.label(bold("原图检查", 15.));
            if let Some(point) = report(ui, &self.baseline) {
                selected = Some((point, true))
            }
        }
        ui.add_space(3.);
        ui.label(hint(
            "按共享边和地形估算通行。实际行军、脚本限制仍需在游戏内确认。",
        ));
        if let Some((point, before)) = selected {
            self.before = before;
            let site = self.world().places.iter().position(|p| p.at == point);
            self.locate(Pin { point, site }, true)
        }
        if let Some(i) = route {
            self.route_index = i;
            self.before = false;
            self.frame_route();
            self.pane = None
        }
    }
    fn position_panel(&mut self, ctx: &Context) {
        if self.pane == Some(Pane::Map) {
            return;
        }
        let w = self.world();
        let narrow = ctx.content_rect().width() < 1120.;
        if let Some(pin) = self.pin {
            let at = pin.at(w);
            let site = pin.site.and_then(|i| w.places.get(i));
            let label = site.map_or("已标记位置", |p| &p.name);
            let mut hide = false;
            area(
                ctx,
                "position",
                Align2::LEFT_BOTTOM,
                vec2(18., -80.),
                |ui| {
                    frame(13).show(ui, |ui| {
                        ui.set_width(220.);
                        hide = heading(ui, &compact(label, 11));
                        if let Some(q) = site {
                            ui.label(hint(format!(
                                "{} · {} · {:.1}°",
                                q.kind.label(),
                                q.id,
                                q.yaw
                            )));
                        }
                        ui.label(format!("X  {:.2}    Y  {:.2}", at[0], at[1]));
                        if let Some(j) = w.locate(at) {
                            if let Some(z) = w.height(at) {
                                ui.label(hint(format!(
                                    "高度  {z:.2}    ·    坡度  {:.1}°",
                                    crate::analysis::slope(w, j)
                                )));
                            }
                            ui.label(hint(format!(
                                "{}  ·  地形 {}  ·  面 #{}",
                                w.label(j),
                                w.faces[j].terrain,
                                j
                            )));
                        } else {
                            ui.label(hint("网格范围之外"));
                        }
                        ui.label(hint("复制提示词时会附带此位置"));
                    });
                },
            );
            if hide {
                self.pin = None
            }
        } else if let Some(at) = self.hover
            && let Some(j) = w.locate(at)
            && !narrow
        {
            let label = format!(
                "X {:.2}    Y {:.2}    ·    {}   #{}",
                at[0],
                at[1],
                w.label(j),
                j
            );
            let painter = ctx.layer_painter(eg::LayerId::background());
            let pos = ctx.content_rect().left_bottom() + vec2(21., -58.);
            let font = FontId::proportional(12.5);
            let dims = painter
                .layout_no_wrap(label.clone(), font.clone(), TEXT)
                .size();
            canvas::halo(&painter, pos + vec2(dims.x * 0.5, 0.), &label, font, TEXT);
        }
    }
    fn notifications(&mut self, ctx: &Context) {
        if let Some(e) = &self.problem {
            let mut reload = false;
            area(
                ctx,
                "problem",
                Align2::CENTER_BOTTOM,
                vec2(0., -18.),
                |ui| {
                    frame(10).show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.set_max_width(595.);
                            ui.colored_label(RED, format!("暂时无法同步，当前画面仅供参考。{e}"));
                            reload = button(ui, Icon::Reload, "刷新", Style::Plain).clicked();
                        })
                    });
                },
            );
            if reload {
                self.reload(ctx)
            }
        }
        if let Some(t) = &self.toast
            && Instant::now() < t.until
        {
            area(
                ctx,
                "notification",
                Align2::CENTER_BOTTOM,
                vec2(0., -84.),
                |ui| {
                    frame(11).show(ui, |ui| {
                        ui.set_max_width(550.);
                        ui.label(&t.message);
                    });
                },
            );
        }
    }
    fn confirmation(&mut self, ctx: &Context) {
        let Some(plan) = self.plan() else { return };
        let mut confirm = false;
        let mut cancel = false;
        let restoring = self.historical_id().is_some();
        let modal = eg::Modal::new("apply-map".into())
            .frame(frame(24))
            .show(ctx, |ui| {
                ui.set_width(405.);
                ui.label(bold(
                    if restoring {
                        "恢复这份草稿？"
                    } else {
                        "将这份草稿应用到 MOD？"
                    },
                    20.,
                ));
                ui.add_space(8.);
                ui.label(format!(
                    "版本 {}   ·   {} 个地形面，{} 个顶点，{} 个地点",
                    &plan.revision[..8],
                    plan.faces.len(),
                    plan.vertices.len(),
                    plan.sites.len()
                ));
                if restoring {
                    ui.label(hint("当前草稿会存入历史，地图原件保持不变。"));
                } else {
                    ui.label(hint("以下原件会先备份到 MOD 的 .oh-my-map 目录。"));
                    for file in &plan.files {
                        ui.label(bold(*file, 14.));
                    }
                }
                if !plan.risk.findings.is_empty() {
                    ui.separator();
                    eg::ScrollArea::vertical().max_height(105.).show(ui, |ui| {
                        for f in &plan.risk.findings {
                            ui.colored_label(GOLD, &f.message);
                        }
                    });
                }
                ui.add_space(10.);
                ui.with_layout(eg::Layout::right_to_left(eg::Align::Center), |ui| {
                    confirm = button(
                        ui,
                        Icon::Check,
                        if restoring {
                            "确认恢复"
                        } else {
                            "确认应用"
                        },
                        Style::Accent,
                    )
                    .clicked();
                    cancel = button(ui, Icon::Close, "取消", Style::Plain).clicked();
                });
            });
        if cancel || modal.should_close() {
            self.confirm = false
        } else if confirm && restoring {
            self.confirm_restore(ctx)
        } else if confirm {
            self.confirm_apply(ctx)
        }
    }
}
