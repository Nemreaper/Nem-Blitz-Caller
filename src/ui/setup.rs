//! Setup-view panels: map picker, 8-slot roster, Enemy Intel strip, and 40-spec class grid.

use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, CursorIcon, Frame, Layout, Margin, Rect, Sense,
    Stroke, StrokeKind, Ui, vec2,
};

use crate::comp::MAX_TEAM;
use crate::platform::CMD_KEY_LABEL;
use crate::specs::{Class, Role, Spec, spec, specs_of};
use crate::strategy::Map;
use crate::theme::{
    self, ACCENT, BG, BORDER, BORDER_HI, CARD_RADIUS, FONT_CONTROL, FONT_META, INK, INK2, MUTED,
    ORANGE, ORANGE_BG, ROLE_HEALER, ROLE_TANK, SURFACE, SURFACE_HI, SURFACE2, TEXT_DIM, WELL, font,
    font_bold, mix, mono, monob, readable_class_color, semi, text_on,
};

use super::BlitzApp;
use super::widgets::{
    clear_focus, enemy_counter_chip, enemy_threat_badge, format_enemy_intel_tooltip,
    render_team_summary, section_rule, section_title, section_title_inline, small_button,
    small_button_sized,
};

pub(super) fn spec_button_tooltip(s: &Spec, class: Class, count: usize, full: bool) -> String {
    let role_name = match s.role {
        Role::Tank => "Tank",
        Role::Healer => "Healer",
        Role::Melee => "Melee DPS",
        Role::Ranged => "Ranged DPS",
    };
    if count > 0 && full {
        format!(
            "{} {} ({role_name} · {count} in team · click or right-click to remove)",
            s.name,
            class.name()
        )
    } else if full {
        format!(
            "{} {} ({role_name} · team full {MAX_TEAM}/{MAX_TEAM} · click a picked spec or roster chip to remove)",
            s.name,
            class.name()
        )
    } else if count > 0 {
        format!(
            "{} {} ({role_name} · {count} in team · right-click to remove)",
            s.name,
            class.name()
        )
    } else {
        format!("{} {} ({role_name})", s.name, class.name())
    }
}

impl BlitzApp {
    pub(super) fn map_list(&mut self, ui: &mut Ui) {
        section_title(ui, "MAP");
        for m in Map::ALL {
            let selected = self.session.map() == m;
            let (rect, resp) =
                ui.allocate_exact_size(vec2(ui.available_width(), 50.0), Sense::click());
            let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
            let p = ui.painter();
            let r = CornerRadius::same(CARD_RADIUS);
            let fill = if selected {
                ORANGE_BG
            } else if resp.hovered() {
                SURFACE_HI
            } else {
                SURFACE
            };
            p.rect_filled(rect, r, fill);
            let stroke = if resp.has_focus() {
                Stroke::new(1.5, Color32::WHITE)
            } else if selected {
                Stroke::new(1.0, ORANGE)
            } else if resp.hovered() {
                Stroke::new(1.0, BORDER_HI)
            } else {
                Stroke::new(1.0, BORDER)
            };
            p.rect_stroke(rect, r, stroke, StrokeKind::Inside);
            let code_col = if selected { ORANGE } else { INK };
            p.text(
                rect.left_center() + vec2(11.0, 0.0),
                Align2::LEFT_CENTER,
                m.code(),
                monob(FONT_CONTROL),
                code_col,
            );
            let x = rect.left() + 60.0;
            p.text(
                egui::pos2(x, rect.top() + 8.0),
                Align2::LEFT_TOP,
                m.name(),
                semi(FONT_CONTROL),
                INK,
            );
            p.text(
                egui::pos2(x, rect.bottom() - 7.0),
                Align2::LEFT_BOTTOM,
                m.kind(),
                font(FONT_META),
                MUTED,
            );
            if resp.clicked() {
                clear_focus(ui, resp.id);
                let ctx = ui.ctx().clone();
                let eff = self.session.select_map(m, self.match_view);
                self.apply_session_effects(&ctx, eff);
            }
        }
    }

    pub(super) fn team_builder(&mut self, ui: &mut Ui, panel_h: f32) {
        ui.horizontal(|ui| {
            section_title_inline(ui, "TEAM");
            let team_len = self.session.team().len();
            let full = team_len == MAX_TEAM;
            ui.label(
                egui::RichText::new(format!("{team_len}/{MAX_TEAM}"))
                    .font(monob(FONT_META))
                    .color(if full { ORANGE } else { MUTED }),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let clear_resp = small_button(ui, "Clear", self.session.can_clear_team());
                if clear_resp.clicked() {
                    clear_focus(ui, clear_resp.id);
                    let ctx = ui.ctx().clone();
                    let (_, eff) = self.session.clear_team(self.match_view);
                    self.apply_session_effects(&ctx, eff);
                }
                let undo_tip = match self.session.last_undo_action() {
                    Some(action) => format!("Undo {action} ({CMD_KEY_LABEL}+Z)"),
                    None => format!("Nothing to undo ({CMD_KEY_LABEL}+Z)"),
                };
                let undo_resp =
                    small_button(ui, "Undo", self.session.has_undo()).on_hover_text(undo_tip);
                if undo_resp.clicked() {
                    clear_focus(ui, undo_resp.id);
                    let ctx = ui.ctx().clone();
                    let eff = self.session.undo(self.match_view);
                    self.apply_session_effects(&ctx, eff);
                }
            });
        });
        section_rule(ui);

        // Roster: 8 slots, 4 per row. Click a chip to remove; right-click to pin/unpin as My spec.
        let narrow_team = ui.available_width() < 410.0;
        let gap = if narrow_team { 5.0 } else { 7.0 };
        let w = ((ui.available_width() - gap * 3.0) / 4.0).floor();
        let mut remove = None;
        let mut pin_toggle: Option<u8> = None;
        let mut starred_shown = false;
        let my_spec = self.session.my_spec();
        for row in 0..2 {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for col in 0..4 {
                    let slot = row * 4 + col;
                    let occupied = slot < self.session.team().len();
                    let (rect, resp) = ui.allocate_exact_size(
                        vec2(w, 34.0),
                        if occupied {
                            Sense::click()
                        } else {
                            Sense::hover()
                        },
                    );
                    let p = ui.painter();
                    let r = CornerRadius::same(theme::RADIUS);
                    if occupied {
                        let spec_id = self.session.team().ids()[slot];
                        let s = self.session.team().spec(slot);
                        let is_mine = my_spec == Some(spec_id) && !starred_shown;
                        if is_mine {
                            starred_shown = true;
                        }
                        let raw_cc = readable_class_color(s.class);
                        let cc = if raw_cc == Color32::WHITE {
                            mix(raw_cc, BG, 0.08)
                        } else {
                            raw_cc
                        };
                        let hovered = resp.hovered();
                        #[cfg(test)]
                        let hovered = hovered || self.force_hover_slots_for_test;
                        let fill = if hovered {
                            mix(cc, Color32::BLACK, 0.22)
                        } else {
                            cc
                        };
                        p.rect_filled(rect, r, fill);
                        let base = if is_mine {
                            format!("* {}", s.short)
                        } else {
                            s.short.to_string()
                        };
                        let label_owned = if hovered {
                            format!("{base} ×")
                        } else {
                            base
                        };
                        let fg = text_on(fill);
                        if resp.has_focus() {
                            let focus_col = if fg == Color32::WHITE {
                                Color32::WHITE
                            } else {
                                ACCENT
                            };
                            p.rect_stroke(rect, r, Stroke::new(2.0, focus_col), StrokeKind::Inside);
                        }
                        let max_w = (rect.width() - 6.0).max(16.0);
                        let mut g = p.layout_no_wrap(label_owned.clone(), semi(FONT_CONTROL), fg);
                        if g.size().x > max_w {
                            g = p.layout_no_wrap(label_owned.clone(), semi(FONT_META), fg);
                        }
                        if g.size().x > max_w {
                            g = p.layout_no_wrap(label_owned.clone(), font(FONT_META), fg);
                        }
                        // On narrow chips (960x620), long pinned+hovered labels like "* Guardian Druid ×"
                        // drop the text markers in favor of a painted left pin bar + hover border so the
                        // full spec name stays untruncated at the 12px typography floor.
                        let mut compact_pin_bar = false;
                        if g.size().x > max_w && (is_mine || hovered) {
                            let compact_label = if is_mine && hovered {
                                format!("*{}×", s.short)
                            } else if is_mine {
                                format!("*{}", s.short)
                            } else {
                                format!("{}×", s.short)
                            };
                            let cg = p.layout_no_wrap(compact_label, font(FONT_META), fg);
                            if cg.size().x <= max_w {
                                g = cg;
                            } else {
                                let plain_max_w = if is_mine {
                                    (rect.width() - 8.0).max(16.0)
                                } else {
                                    max_w
                                };
                                let plain_g =
                                    p.layout_no_wrap(s.short.to_string(), font(FONT_META), fg);
                                if plain_g.size().x <= plain_max_w {
                                    g = plain_g;
                                    compact_pin_bar = is_mine;
                                    if hovered && !resp.has_focus() {
                                        p.rect_stroke(
                                            rect,
                                            r,
                                            Stroke::new(1.0, fg),
                                            StrokeKind::Inside,
                                        );
                                    }
                                }
                            }
                        }
                        let effective_max_w = if compact_pin_bar {
                            (rect.width() - 8.0).max(16.0)
                        } else {
                            max_w
                        };
                        if g.size().x > effective_max_w {
                            #[cfg(test)]
                            self.metrics
                                .setup_truncated_labels
                                .push(format!("slot:{label_owned}"));
                            let mut job = egui::text::LayoutJob::single_section(
                                label_owned,
                                egui::TextFormat::simple(font(FONT_META), fg),
                            );
                            job.wrap.max_width = max_w;
                            job.wrap.max_rows = 1;
                            job.wrap.break_anywhere = true;
                            g = p.layout_job(job);
                        }
                        if compact_pin_bar {
                            let bar = Rect::from_min_max(
                                rect.min + vec2(3.0, 5.0),
                                egui::pos2(rect.left() + 5.5, rect.bottom() - 5.0),
                            );
                            p.rect_filled(bar, CornerRadius::same(1), fg);
                            let center = egui::pos2(rect.center().x + 2.0, rect.center().y);
                            p.galley(center - g.size() * 0.5, g, fg);
                        } else {
                            p.galley(rect.center() - g.size() * 0.5, g, fg);
                        }
                        let player_hdr = match self.session.team().name(slot) {
                            Some(nm) => format!("{nm} ({} {})\n", s.name, s.class.name()),
                            None => format!("{} {}\n", s.name, s.class.name()),
                        };
                        let tip = if my_spec == Some(spec_id) {
                            format!("{player_hdr}Click to remove · Right-click to unpin My spec")
                        } else {
                            format!(
                                "{player_hdr}Click to remove · Right-click to pin as My spec (auto-fills on New match)"
                            )
                        };
                        let resp = resp
                            .on_hover_cursor(CursorIcon::PointingHand)
                            .on_hover_text(tip);
                        if resp.secondary_clicked() {
                            clear_focus(ui, resp.id);
                            pin_toggle = Some(spec_id);
                        } else if resp.clicked() && !resp.double_clicked() {
                            clear_focus(ui, resp.id);
                            remove = Some(slot);
                        }
                    } else {
                        p.rect_filled(rect, r, WELL);
                        p.rect_stroke(rect, r, Stroke::new(1.0, BORDER), StrokeKind::Inside);
                        p.text(
                            rect.center(),
                            Align2::CENTER_CENTER,
                            format!("{}", slot + 1),
                            mono(FONT_META),
                            MUTED,
                        );
                    }
                }
            });
        }
        if let Some(id) = pin_toggle {
            let ctx = ui.ctx().clone();
            let eff = self.session.toggle_my_spec(id);
            self.apply_session_effects(&ctx, eff);
        }
        if let Some(slot) = remove {
            let ctx = ui.ctx().clone();
            let (_, eff) = self.session.remove_slot(slot, self.match_view);
            self.apply_session_effects(&ctx, eff);
        }
        ui.add_space(3.0);
        render_team_summary(ui, self.session.team());
        ui.add_space(4.0);
        self.render_setup_enemy_strip(ui);
        ui.add_space(6.0);

        ui.horizontal(|ui| {
            section_title_inline(ui, "ADD PLAYER");
            ui.add_space(6.0);
            let add_hint = if self.session.team().len() >= MAX_TEAM {
                "team full · click picked spec or chip to remove"
            } else {
                "left-click add · right-click remove"
            };
            ui.label(
                egui::RichText::new(add_hint)
                    .font(font(FONT_META))
                    .color(TEXT_DIM),
            );
        });
        section_rule(ui);

        // All 40 specs at once, one row per class (3 equal columns for 3-spec classes, 4 for Druid).
        let full = self.session.team().len() >= MAX_TEAM;
        let name_w = if narrow_team { 80.0 } else { 100.0 };
        let class_font = if narrow_team { FONT_META } else { FONT_CONTROL };
        let gap = if narrow_team { 4.0 } else { 6.0 };
        let enemy_extra = if self.session.team().enemy_specs.is_empty() {
            224.0
        } else {
            252.0
        };
        let row_h = ((panel_h - enemy_extra) / 13.0 - 5.0)
            .clamp(24.0, 32.0)
            .floor();
        ui.spacing_mut().interact_size.y = row_h;
        for class in Class::ALL {
            let label_cc = readable_class_color(class);
            let class_specs: Vec<u8> = specs_of(class).collect();
            let cols = class_specs.len() as f32;
            let row_gap = if narrow_team && cols >= 4.0 { 3.0 } else { gap };
            let avail_btns = (ui.available_width() - name_w - row_gap * cols).max(160.0);
            let default_bw = (avail_btns / cols).floor();
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = row_gap;
                let (rect, _) = ui.allocate_exact_size(vec2(name_w, row_h), Sense::hover());
                ui.painter().text(
                    rect.left_center(),
                    Align2::LEFT_CENTER,
                    class.name(),
                    semi(class_font),
                    label_cc,
                );
                for (spec_idx, id) in class_specs.into_iter().enumerate() {
                    let s = spec(id);
                    let bw = if narrow_team && cols >= 4.0 {
                        const DRUID_WEIGHTS: [f32; 4] = [0.255, 0.215, 0.305, 0.225];
                        (avail_btns * DRUID_WEIGHTS[spec_idx.min(3)]).floor()
                    } else {
                        default_bw
                    };
                    let count = self.session.team().count_spec(id);
                    let disabled = full && count == 0;
                    let interactive = !disabled;
                    let (rect, resp) = ui.allocate_exact_size(
                        vec2(bw, row_h),
                        if interactive {
                            Sense::click()
                        } else {
                            Sense::hover()
                        },
                    );
                    let hovered = resp.hovered() && interactive;
                    let p = ui.painter();
                    let r = CornerRadius::same(theme::RADIUS);
                    let fill = if count > 0 || hovered {
                        SURFACE_HI
                    } else {
                        WELL
                    };
                    p.rect_filled(rect, r, fill);
                    let stroke_col = if resp.has_focus() {
                        Color32::WHITE
                    } else if count > 0 {
                        label_cc
                    } else if hovered {
                        BORDER_HI
                    } else {
                        BORDER
                    };
                    p.rect_stroke(
                        rect,
                        r,
                        Stroke::new(
                            if count > 0 || resp.has_focus() {
                                1.2
                            } else {
                                1.0
                            },
                            stroke_col,
                        ),
                        StrokeKind::Inside,
                    );

                    // Inset 3px role stripes stay at full strength even at 8/8.
                    let role_bar = match s.role {
                        Role::Tank => Some(ROLE_TANK),
                        Role::Healer => Some(ROLE_HEALER),
                        _ => None,
                    };
                    if let Some(bar_col) = role_bar {
                        let bar = Rect::from_min_max(
                            rect.min + vec2(4.0, 5.0),
                            egui::pos2(rect.left() + 7.0, rect.bottom() - 5.0),
                        );
                        p.rect_filled(bar, CornerRadius::same(2), bar_col);
                    }

                    let txt = if count > 0 || hovered {
                        INK
                    } else if disabled {
                        MUTED
                    } else {
                        INK2
                    };
                    let left_inset = if role_bar.is_some() { 8.0 } else { 2.0 };
                    let right_inset = 2.0;
                    let text_rect = Rect::from_min_max(
                        egui::pos2(rect.left() + left_inset, rect.top()),
                        egui::pos2(
                            (rect.right() - right_inset).max(rect.left() + left_inset + 10.0),
                            rect.bottom(),
                        ),
                    );
                    let count_suffix = (count >= 2).then(|| format!("x{count}"));
                    let job_with_font = |f: egui::FontId| {
                        let mut job = egui::text::LayoutJob::default();
                        job.append(s.button(), 0.0, egui::TextFormat::simple(f, txt));
                        if let Some(ref suf) = count_suffix {
                            job.append(
                                suf,
                                2.0,
                                egui::TextFormat::simple(font_bold(FONT_META), ORANGE),
                            );
                        }
                        job
                    };
                    let mut g = p.layout_job(job_with_font(semi(FONT_CONTROL)));
                    if g.size().x > text_rect.width() {
                        g = p.layout_job(job_with_font(semi(FONT_META)));
                    }
                    if g.size().x > text_rect.width() {
                        g = p.layout_job(job_with_font(font(FONT_META)));
                    }
                    if g.size().x > text_rect.width() {
                        #[cfg(test)]
                        self.metrics.setup_truncated_labels.push(format!(
                            "spec:{}{}",
                            s.button(),
                            count_suffix.as_deref().unwrap_or("")
                        ));
                        let mut job = job_with_font(font(FONT_META));
                        job.wrap.max_width = text_rect.width();
                        job.wrap.max_rows = 1;
                        job.wrap.break_anywhere = true;
                        g = p.layout_job(job);
                    }
                    p.galley(text_rect.center() - g.size() * 0.5, g, txt);

                    let tip = spec_button_tooltip(s, class, count, full);
                    if interactive {
                        let resp =
                            resp.on_hover_cursor(CursorIcon::PointingHand)
                                .on_hover_ui(|ui| {
                                    ui.label(&tip);
                                });
                        if resp.clicked() {
                            clear_focus(ui, resp.id);
                            let now = ui.ctx().input(|i| i.time);
                            let bounced = self
                                .last_full_spec_click
                                .is_some_and(|(sid, t)| sid == id && now - t < 0.5);
                            if !bounced {
                                let ctx = ui.ctx().clone();
                                if !full {
                                    let (added, eff) = self.session.add_spec(id, self.match_view);
                                    self.apply_session_effects(&ctx, eff);
                                    if added && self.session.team().len() >= MAX_TEAM {
                                        self.last_full_spec_click = Some((id, now));
                                    }
                                } else if count > 0 && !resp.double_clicked() {
                                    let (removed, eff) =
                                        self.session.remove_last_spec(id, self.match_view);
                                    self.apply_session_effects(&ctx, eff);
                                    if removed {
                                        self.last_full_spec_click = Some((id, now));
                                    }
                                }
                            }
                        } else if resp.secondary_clicked() && count > 0 {
                            clear_focus(ui, resp.id);
                            let ctx = ui.ctx().clone();
                            let (_, eff) = self.session.remove_last_spec(id, self.match_view);
                            self.apply_session_effects(&ctx, eff);
                        }
                    } else {
                        #[cfg(test)]
                        self.metrics.disabled_spec_tooltips.push((id, tip.clone()));
                        resp.on_hover_ui(|ui| {
                            ui.label(&tip);
                        });
                    }
                }
            });
        }
    }

    fn render_setup_enemy_strip(&mut self, ui: &mut Ui) {
        let strip_resp = Frame::new()
            .fill(SURFACE2)
            .stroke(Stroke::new(1.0, BORDER))
            .corner_radius(CornerRadius::same(CARD_RADIUS))
            .inner_margin(Margin::symmetric(10, 6))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 4.0;
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    section_title_inline(ui, "ENEMY");

                    let enemy_stealth = self.session.team().enemy_stealth;
                    let stealth_resp = enemy_counter_chip(
                        ui,
                        "Stealth",
                        enemy_stealth,
                        enemy_stealth >= 2,
                    )
                    .on_hover_text(
                        "Enemy stealth count (0-8). Left-click +1, right-click -1. Warns in Notes at 2+ stealth unless a higher-priority enemy warning on this map takes the single Notes slot.",
                    );
                    if stealth_resp.clicked() {
                        clear_focus(ui, stealth_resp.id);
                        let ctx = ui.ctx().clone();
                        let (_, eff) = self.session.inc_enemy_stealth(self.match_view);
                        self.apply_session_effects(&ctx, eff);
                    } else if stealth_resp.secondary_clicked() {
                        clear_focus(ui, stealth_resp.id);
                        let ctx = ui.ctx().clone();
                        let (_, eff) = self.session.dec_enemy_stealth(self.match_view);
                        self.apply_session_effects(&ctx, eff);
                    }

                    let enemy_knocks = self.session.team().enemy_knocks;
                    let knocks_resp = enemy_counter_chip(
                        ui,
                        "Knocks",
                        enemy_knocks,
                        enemy_knocks >= 2,
                    )
                    .on_hover_text(
                        "Enemy knockback count (0-8). Left-click +1, right-click -1. Warns in Notes at 2+ knocks on AB, DHR, EOTS, SSM, and TP unless a higher-priority enemy warning on this map takes the single Notes slot.",
                    );
                    if knocks_resp.clicked() {
                        clear_focus(ui, knocks_resp.id);
                        let ctx = ui.ctx().clone();
                        let (_, eff) = self.session.inc_enemy_knocks(self.match_view);
                        self.apply_session_effects(&ctx, eff);
                    } else if knocks_resp.secondary_clicked() {
                        clear_focus(ui, knocks_resp.id);
                        let ctx = ui.ctx().clone();
                        let (_, eff) = self.session.dec_enemy_knocks(self.match_view);
                        self.apply_session_effects(&ctx, eff);
                    }

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let reset_resp = small_button_sized(
                            ui,
                            "Reset enemy",
                            self.session.team().has_enemy_intel(),
                            22.0,
                        )
                        .on_hover_text(format!(
                            "Clear enemy stealth, knocks, and imported enemy specs while keeping your ally roster ({CMD_KEY_LABEL}+Z undoes)"
                        ));
                        if reset_resp.clicked() {
                            clear_focus(ui, reset_resp.id);
                            let ctx = ui.ctx().clone();
                            let (_, eff) = self.session.reset_enemy_intel(self.match_view);
                            self.apply_session_effects(&ctx, eff);
                        }
                    });
                });

                if !self.session.team().enemy_specs.is_empty() {
                    let es = self.session.team().enemy_summary();
                    let labels = es.threat_labels();
                    let tip = format_enemy_intel_tooltip(self.session.team());
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
                        if labels.is_empty() {
                            let known_lbl = format!("{}/{MAX_TEAM} enemy", es.known);
                            enemy_threat_badge(ui, &known_lbl, false).on_hover_text(&tip);
                        } else {
                            for lbl in &labels {
                                enemy_threat_badge(ui, lbl, true).on_hover_text(&tip);
                            }
                        }
                    });
                }
            });
        #[cfg(test)]
        {
            self.metrics.setup_enemy_strip_rect = Some(strip_resp.response.rect);
        }
        let _ = strip_resp;
    }
}
