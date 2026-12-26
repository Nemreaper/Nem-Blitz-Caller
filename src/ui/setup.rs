//! Setup-view panels: map picker, 8-slot roster, Enemy Intel strip, and 40-spec class grid.

use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, CursorIcon, Frame, Layout, Margin, Rect, Sense,
    Stroke, StrokeKind, Ui, vec2,
};

use crate::comp::MAX_TEAM;
use crate::platform::CMD_KEY_LABEL;
use crate::specs::{Class, Role, spec, specs_of};
use crate::strategy::Map;
use crate::theme::{
    self, ACCENT, BG, BORDER, CARD, CARD_HOVER, ROLE_HEALER, ROLE_TANK, TEXT, TEXT_DIM, TEXT_WEAK,
    font, font_bold, mix, readable_class_color, text_on,
};

use super::BlitzApp;
use super::widgets::{
    clear_focus, enemy_counter_chip, enemy_threat_badge, format_enemy_intel_tooltip,
    render_team_summary, section_rule, section_title, section_title_inline, small_button,
    small_button_sized,
};

impl BlitzApp {
    pub(super) fn map_list(&mut self, ui: &mut Ui) {
        section_title(ui, "MAP");
        for m in Map::ALL {
            let selected = self.session.map() == m;
            let (rect, resp) =
                ui.allocate_exact_size(vec2(ui.available_width(), 50.0), Sense::click());
            let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
            let p = ui.painter();
            let fill = if selected {
                mix(CARD, ACCENT, 0.11)
            } else if resp.hovered() {
                CARD_HOVER
            } else {
                CARD
            };
            p.rect_filled(rect, CornerRadius::same(theme::RADIUS), fill);
            let stroke = if resp.has_focus() {
                Stroke::new(1.5, Color32::WHITE)
            } else if selected {
                Stroke::new(1.5, ACCENT)
            } else {
                Stroke::new(1.0, BORDER)
            };
            p.rect_stroke(
                rect,
                CornerRadius::same(theme::RADIUS),
                stroke,
                StrokeKind::Inside,
            );
            if selected {
                let bar = Rect::from_min_max(
                    rect.min + vec2(1.0, 4.0),
                    egui::pos2(rect.left() + 4.0, rect.bottom() - 4.0),
                );
                p.rect_filled(bar, CornerRadius::same(2), ACCENT);
            }
            let code_col = if selected { ACCENT } else { TEXT };
            p.text(
                rect.left_center() + vec2(12.0, 0.0),
                Align2::LEFT_CENTER,
                m.code(),
                font_bold(15.0),
                code_col,
            );
            let x = rect.left() + 64.0;
            p.text(
                egui::pos2(x, rect.top() + 9.0),
                Align2::LEFT_TOP,
                m.name(),
                font(13.5),
                TEXT,
            );
            p.text(
                egui::pos2(x, rect.bottom() - 8.0),
                Align2::LEFT_BOTTOM,
                m.kind(),
                font(11.5),
                TEXT_WEAK,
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
                    .font(font_bold(12.0))
                    .color(if full { ACCENT } else { TEXT_WEAK }),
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
        let gap = 6.0;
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
                        vec2(w, 32.0),
                        if occupied { Sense::click() } else { Sense::hover() },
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
                        let raw_cc = theme::class_color(s.class);
                        let cc = if raw_cc == Color32::WHITE {
                            mix(raw_cc, BG, 0.12)
                        } else {
                            raw_cc
                        };
                        let fill = if resp.hovered() {
                            mix(cc, Color32::BLACK, 0.25)
                        } else {
                            cc
                        };
                        p.rect_filled(rect, r, fill);
                        let base = if is_mine {
                            format!("* {}", s.short)
                        } else {
                            s.short.to_string()
                        };
                        let label_owned = if resp.hovered() {
                            format!("{base} ×")
                        } else {
                            base
                        };
                        let fg = text_on(fill);
                        if resp.has_focus() {
                            let focus_col = if fg == Color32::WHITE { Color32::WHITE } else { ACCENT };
                            p.rect_stroke(rect, r, Stroke::new(2.0, focus_col), StrokeKind::Inside);
                        }
                        let max_w = rect.width() - 8.0;
                        let mut g = p.layout_no_wrap(label_owned.clone(), font_bold(12.0), fg);
                        if g.size().x > max_w {
                            g = p.layout_no_wrap(label_owned.clone(), font_bold(10.8), fg);
                        }
                        if g.size().x > max_w {
                            g = p.layout_no_wrap(label_owned, font(10.0), fg);
                        }
                        p.galley(rect.center() - g.size() * 0.5, g, fg);
                        let player_hdr = match self.session.team().name(slot) {
                            Some(nm) => format!("{nm} ({})\n", s.short),
                            None => String::new(),
                        };
                        let tip = if my_spec == Some(spec_id) {
                            format!("{player_hdr}Click to remove · Right-click to unpin My spec")
                        } else {
                            format!("{player_hdr}Click to remove · Right-click to pin as My spec (auto-fills on New match)")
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
                        p.rect_stroke(rect, r, Stroke::new(1.0, BORDER), StrokeKind::Inside);
                        p.text(
                            rect.center(),
                            Align2::CENTER_CENTER,
                            format!("{}", slot + 1),
                            font(12.0),
                            TEXT_DIM,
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
                    .font(font(11.5))
                    .color(TEXT_DIM),
            );
        });
        section_rule(ui);

        // All 40 specs at once, one row per class.
        let full = self.session.team().len() >= MAX_TEAM;
        let narrow_team = ui.available_width() < 370.0;
        let name_w = if narrow_team { 92.0 } else { 96.0 };
        let class_font = if narrow_team { 12.2 } else { 13.0 };
        let gap = 5.0;
        let bw = ((ui.available_width() - name_w - gap * 4.0) / 4.0).floor();
        let enemy_extra = if self.session.team().enemy_specs.is_empty() {
            208.0
        } else {
            236.0
        };
        let row_h = ((panel_h - enemy_extra) / 13.0 - 5.0)
            .clamp(22.0, 28.0)
            .floor();
        ui.spacing_mut().interact_size.y = row_h;
        for class in Class::ALL {
            let cc = theme::class_color(class);
            let label_cc = readable_class_color(class);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                let (rect, _) = ui.allocate_exact_size(vec2(name_w, row_h), Sense::hover());
                ui.painter().text(
                    rect.left_center(),
                    Align2::LEFT_CENTER,
                    class.name(),
                    font(class_font),
                    label_cc,
                );
                for id in specs_of(class) {
                    let s = spec(id);
                    let count = self.session.team().count_spec(id);
                    let disabled = full && count == 0;
                    let interactive = !disabled;
                    let (rect, resp) = ui.allocate_exact_size(
                        vec2(bw, row_h),
                        if interactive { Sense::click() } else { Sense::hover() },
                    );
                    let hovered = resp.hovered() && interactive;
                    let p = ui.painter();
                    let r = CornerRadius::same(5);
                    let fill_t = if hovered {
                        0.38
                    } else if count > 0 {
                        0.28
                    } else if disabled {
                        0.11
                    } else {
                        0.15
                    };
                    let fill = mix(BG, cc, fill_t);
                    p.rect_filled(rect, r, fill);
                    let stroke_col = if resp.has_focus() {
                        Color32::WHITE
                    } else if hovered {
                        mix(cc, Color32::WHITE, 0.25)
                    } else if count > 0 {
                        cc
                    } else if disabled {
                        mix(BG, BORDER, 0.55)
                    } else {
                        mix(BG, cc, 0.42)
                    };
                    p.rect_stroke(
                        rect,
                        r,
                        Stroke::new(if count > 0 || resp.has_focus() { 1.4 } else { 1.0 }, stroke_col),
                        StrokeKind::Inside,
                    );

                    let role_bar = match s.role {
                        Role::Tank => Some(if disabled { mix(BG, ROLE_TANK, 0.50) } else { ROLE_TANK }),
                        Role::Healer => Some(if disabled { mix(BG, ROLE_HEALER, 0.50) } else { ROLE_HEALER }),
                        _ => None,
                    };
                    if let Some(bar_col) = role_bar {
                        let bar = Rect::from_min_max(
                            rect.min + vec2(1.0, 3.0),
                            egui::pos2(rect.left() + 4.0, rect.bottom() - 3.0),
                        );
                        p.rect_filled(bar, CornerRadius::same(2), bar_col);
                    }

                    let txt = if disabled {
                        mix(BG, label_cc, 0.82)
                    } else if hovered || count > 0 {
                        Color32::WHITE
                    } else {
                        mix(cc, Color32::WHITE, 0.30)
                    };
                    let left_inset = if role_bar.is_some() { 6.0 } else { 2.0 };
                    let right_inset = if count >= 2 { 15.0 } else { 2.0 };
                    let text_rect = Rect::from_min_max(
                        egui::pos2(rect.left() + left_inset, rect.top()),
                        egui::pos2(
                            (rect.right() - right_inset).max(rect.left() + left_inset + 10.0),
                            rect.bottom(),
                        ),
                    );
                    let mut spec_font = if bw < 64.0 {
                        11.0
                    } else if narrow_team {
                        11.5
                    } else {
                        12.5
                    };
                    let mut g = p.layout_no_wrap(s.button().to_string(), font(spec_font), txt);
                    if g.size().x > text_rect.width() {
                        spec_font = (spec_font - 1.2).max(9.5);
                        g = p.layout_no_wrap(s.button().to_string(), font(spec_font), txt);
                    }
                    p.galley(text_rect.center() - g.size() * 0.5, g, txt);

                    if count >= 2 {
                        p.text(
                            rect.right_top() + vec2(-3.0, 1.0),
                            Align2::RIGHT_TOP,
                            format!("x{count}"),
                            font_bold(if bw < 64.0 { 8.5 } else { 9.5 }),
                            ACCENT,
                        );
                    }

                    if interactive {
                        let role_name = match s.role {
                            Role::Tank => "Tank",
                            Role::Healer => "Healer",
                            Role::Melee => "Melee DPS",
                            Role::Ranged => "Ranged DPS",
                        };
                        let resp = resp.on_hover_cursor(CursorIcon::PointingHand).on_hover_ui(|ui| {
                            if count > 0 && full {
                                ui.label(format!(
                                    "{} {} ({role_name} · {count} in team · click or right-click to remove)",
                                    s.name,
                                    class.name()
                                ));
                            } else if count > 0 {
                                ui.label(format!(
                                    "{} {} ({role_name} · {count} in team · right-click to remove)",
                                    s.name,
                                    class.name()
                                ));
                            } else {
                                ui.label(format!("{} {} ({role_name})", s.name, class.name()));
                            }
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
                    }
                }
            });
        }
    }

    fn render_setup_enemy_strip(&mut self, ui: &mut Ui) {
        let strip_resp = Frame::new()
            .fill(CARD)
            .stroke(Stroke::new(1.0, BORDER))
            .corner_radius(CornerRadius::same(theme::RADIUS))
            .inner_margin(Margin::symmetric(8, 5))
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
