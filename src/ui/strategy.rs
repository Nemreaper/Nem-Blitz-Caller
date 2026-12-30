//! Strategy view: header, enemy intel bar, partial-import/status banners, 1-col & 2-col
//! card layouts, Quick Calls dock, custom call editor, and callout keyboard shortcuts.

use std::time::{Duration, Instant};

use eframe::egui::{
    self, Align, CornerRadius, Event, Frame, Key, Layout, Margin, Rect, Sense, Stroke, StrokeKind,
    Ui, scroll_area::ScrollBarVisibility, text::LayoutJob, vec2,
};

use crate::comp::MAX_TEAM;
use crate::platform::CMD_KEY_LABEL;
use crate::session::{
    MAX_CUSTOM_QUICK, MAX_CUSTOM_QUICK_LEN, ViewSection, clean_custom_quick, truncate_chars,
};
use crate::strategy::Side;
use crate::theme::{
    self, ACCENT, CARD, FONT_HERO, FONT_META, FONT_TITLE, GREEN, HORDE, INK, INK2, ORANGE,
    ORANGE_BG, ROW_LINE, TEXT, TEXT_DIM, TEXT_WEAK, display, font, font_bold, mix, monob,
};

use super::widgets::{
    CardState, bridge_dismiss_button, card, clear_focus, compact_copied_card, faction_pill,
    format_enemy_intel_tooltip, paint_bottom_scroll_fade, quick_tile_dense, section_rule,
    section_title, section_title_inline, small_button, small_button_sized, status_badge,
    waiting_note,
};
use super::{BlitzApp, STATUS_NOTICE_DURATION};

#[derive(Clone, Copy)]
struct SectionRenderOpts {
    next: Option<usize>,
    scroll_next: Option<bool>,
    allow_collapse: bool,
    dense_quick_h: Option<f32>,
    quick_cols: usize,
    compact_cards: bool,
    align_header_to_button: bool,
}

impl BlitzApp {
    pub(super) fn strategy(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let now = ctx.input(|i| i.time);
        if let Some(left) = self.session.tick_flash(now) {
            ctx.request_repaint_after(Duration::from_secs_f64(left));
        }
        if let Some((_, _, created)) = &self.status_notice {
            let elapsed = Instant::now().saturating_duration_since(*created);
            if elapsed >= STATUS_NOTICE_DURATION {
                self.status_notice = None;
            } else {
                ctx.request_repaint_after(STATUS_NOTICE_DURATION - elapsed);
            }
        }

        let avail_w = ui.available_width();
        let header_w = if avail_w >= 820.0 {
            avail_w
        } else {
            (avail_w - 12.0).max(200.0)
        };

        self.render_strategy_header(ui, &ctx, avail_w, header_w);
        ui.add_space(6.0);

        if self.match_view && self.session.team().has_enemy_intel() {
            self.render_match_enemy_bar(ui, header_w);
        }

        self.render_strategy_banners(ui, &ctx, header_w);

        // Re-read post-header state (header side switch / reset / replace already reconciled synchronously).
        let next = self.session.next_opener_line();
        let total_opener = self.session.plan().opener_end;
        let opener_done = !self.session.team().is_empty() && total_opener > 0 && next.is_none();

        let mut clicked: Option<(usize, bool)> = None;
        let two_col = avail_w >= 820.0;

        // Track whether the pointer is inside the strategy area so cards never collapse under the mouse.
        let strat_rect = ui.available_rect_before_wrap();
        let pointer_in_strat = ctx.input(|i| {
            i.pointer
                .hover_pos()
                .is_some_and(|pos| strat_rect.contains(pos))
        });
        if !pointer_in_strat {
            self.defer_collapse = false;
            self.held_open.clear();
        }
        let allow_collapse = !self.defer_collapse;
        let mut scroll_next = self.scroll_to_next.take();
        if self.pending_realign && allow_collapse && !self.session.opener_flashing() {
            self.pending_realign = false;
            scroll_next = Some(true);
        }

        let quick_count = self
            .session
            .plan()
            .sections
            .get(3)
            .map_or(0, |s| s.lines.len());
        let max_quick_key = quick_count.clamp(1, 9);

        let reset_scroll_now = std::mem::take(&mut self.reset_scroll);
        if reset_scroll_now {
            self.pending_realign = false;
            scroll_next = None;
        }

        if two_col {
            self.render_strategy_two_col(
                ui,
                avail_w,
                next,
                scroll_next,
                allow_collapse,
                reset_scroll_now,
                max_quick_key,
                &mut clicked,
            );
        } else {
            self.render_strategy_single_col(
                ui,
                avail_w,
                next,
                opener_done,
                scroll_next,
                allow_collapse,
                reset_scroll_now,
                max_quick_key,
                &mut clicked,
            );
        }

        self.handle_strategy_hotkeys(&ctx, clicked, next, now);
    }

    fn render_strategy_header(
        &mut self,
        ui: &mut Ui,
        ctx: &egui::Context,
        avail_w: f32,
        header_w: f32,
    ) {
        let next = self.session.next_opener_line();
        let total_opener = self.session.plan().opener_end;
        let copied_opener = (0..total_opener)
            .filter(|&i| self.session.copied()[i])
            .count();
        let opener_done = !self.session.team().is_empty() && total_opener > 0 && next.is_none();

        let split_header = avail_w < 740.0;
        let tight_header = if self.match_view {
            header_w < 475.0
        } else {
            avail_w < 430.0
        };
        let quick_in_clip = self.session.active_quick_last_label();
        let quick_count = self
            .session
            .plan()
            .sections
            .get(3)
            .map_or(0, |s| s.lines.len());
        let max_quick_key = quick_count.clamp(1, 9);
        let empty_team_lbl = if self.match_view {
            "Edit team"
        } else {
            "Add team"
        };

        let (progress_text, progress_col) = if tight_header {
            if self.session.team().is_empty() && next.is_none() {
                (empty_team_lbl.to_string(), TEXT_WEAK)
            } else if opener_done {
                (format!("{copied_opener}/{total_opener} · Done"), GREEN)
            } else if quick_in_clip.is_some() && copied_opener > 0 {
                (format!("{copied_opener}/{total_opener} · QC"), GREEN)
            } else {
                (format!("{copied_opener}/{total_opener} · Space"), TEXT_WEAK)
            }
        } else if self.session.team().is_empty() {
            (
                format!("{copied_opener}/{total_opener} · {empty_team_lbl}"),
                TEXT_WEAK,
            )
        } else if opener_done {
            (format!("{copied_opener}/{total_opener} · Complete"), GREEN)
        } else if quick_in_clip.is_some() && copied_opener > 0 {
            (
                format!("{copied_opener}/{total_opener} · Last: Quick"),
                GREEN,
            )
        } else {
            (
                format!("{copied_opener}/{total_opener} · Space = next"),
                TEXT_WEAK,
            )
        };
        let progress_tip = match self.session.active_last_clipboard() {
            Some((lbl, true)) if !opener_done && copied_opener > 0 => format!(
                "Last copied: Quick Call ({lbl}), replacing the earlier opener. Click a copied card to re-copy or press Space for the next opener."
            ),
            Some((lbl, _)) => format!(
                "Last copied: {lbl}. Space copies the next opener line and keys 1–{max_quick_key} copy Quick Calls while this window is focused."
            ),
            None => format!(
                "Space copies the next opener line and keys 1–{max_quick_key} copy Quick Calls while this window is focused."
            ),
        };

        ui.allocate_ui(vec2(header_w, 0.0), |ui| {
            if self.match_view {
                ui.horizontal(|ui| {
                    self.render_side_controls(ui, tight_header);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let any = self.session.any_copied();
                        let reset_resp = small_button(
                            ui,
                            if tight_header {
                                "Reset"
                            } else {
                                "Reset copied"
                            },
                            any,
                        )
                        .on_hover_text(format!("Reset copied markers ({CMD_KEY_LABEL}+Z undoes)"));
                        if reset_resp.clicked() {
                            clear_focus(ui, reset_resp.id);
                            let eff = self.session.reset_copied(self.match_view);
                            self.apply_session_effects(ctx, eff);
                        }
                        ui.add_space(6.0);
                        status_badge(ui, &progress_text, progress_col).on_hover_text(&progress_tip);
                    });
                });
            } else {
                ui.horizontal(|ui| {
                    let title_sz = if avail_w < 360.0 {
                        FONT_TITLE
                    } else {
                        FONT_HERO
                    };
                    let mut title_job = LayoutJob::default();
                    title_job.append(
                        self.session.map().code(),
                        0.0,
                        egui::TextFormat::simple(monob(title_sz), INK2),
                    );
                    title_job.append(
                        if avail_w < 360.0 { " " } else { "  " },
                        0.0,
                        egui::TextFormat::simple(display(title_sz), INK),
                    );
                    title_job.append(
                        self.session.map().name(),
                        0.0,
                        egui::TextFormat::simple(display(title_sz), INK),
                    );
                    ui.label(title_job);

                    if !split_header {
                        ui.add_space(10.0);
                        self.render_side_controls(ui, false);
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let any = self.session.any_copied();
                        let reset_label = if tight_header {
                            "Reset"
                        } else {
                            "Reset copied"
                        };
                        let reset_resp = small_button(ui, reset_label, any).on_hover_text(format!(
                            "Reset copied markers ({CMD_KEY_LABEL}+Z undoes)"
                        ));
                        if reset_resp.clicked() {
                            clear_focus(ui, reset_resp.id);
                            let eff = self.session.reset_copied(self.match_view);
                            self.apply_session_effects(ctx, eff);
                        }
                        if !split_header {
                            ui.add_space(6.0);
                            status_badge(ui, &progress_text, progress_col)
                                .on_hover_text(&progress_tip);
                        }
                    });
                });
                if split_header {
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        self.render_side_controls(ui, tight_header);
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            status_badge(ui, &progress_text, progress_col)
                                .on_hover_text(&progress_tip);
                        });
                    });
                }
            }
        });
    }

    fn render_strategy_banners(&mut self, ui: &mut Ui, ctx: &egui::Context, header_w: f32) {
        if let Some(imp) = self.session.pending_partial_import() {
            let incoming = imp.team.len();
            let current = self.session.team().len();
            let mut do_replace = false;
            let mut do_dismiss = false;
            ui.allocate_ui(vec2(header_w, 0.0), |ui| {
                Frame::new()
                    .fill(ORANGE_BG)
                    .stroke(Stroke::new(1.0, ORANGE))
                    .corner_radius(CornerRadius::same(4))
                    .inner_margin(Margin::symmetric(8, 4))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            let label = if header_w < 440.0 {
                                format!("Watch skipped {incoming}/{MAX_TEAM} (have {current}/{MAX_TEAM})")
                            } else {
                                format!("Partial watch import ({incoming}/{MAX_TEAM}) skipped — keep current {current}/{MAX_TEAM}?")
                            };
                            ui.label(egui::RichText::new(label).font(font_bold(FONT_META)).color(TEXT));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.spacing_mut().item_spacing.x = 4.0;
                                let dismiss_resp =
                                    bridge_dismiss_button(ui).on_hover_text("Keep current team");
                                if dismiss_resp.clicked() {
                                    clear_focus(ui, dismiss_resp.id);
                                    do_dismiss = true;
                                }
                                let replace_resp = small_button_sized(ui, "Replace", true, 22.0)
                                    .on_hover_text(format!(
                                        "Replace current roster with the {incoming}/{MAX_TEAM} import ({CMD_KEY_LABEL}+V also imports)"
                                    ));
                                if replace_resp.clicked() {
                                    clear_focus(ui, replace_resp.id);
                                    do_replace = true;
                                }
                            });
                        });
                    });
            });
            ui.add_space(4.0);
            if do_replace {
                let (_, eff) = self.session.accept_pending_partial_import(self.match_view);
                self.apply_session_effects(ctx, eff);
            } else if do_dismiss {
                self.session.dismiss_pending_partial_import();
            }
        }

        if let Some((msg, is_err, _)) = &self.status_notice {
            let col = if *is_err { HORDE } else { ORANGE };
            let fill = if *is_err {
                mix(CARD, HORDE, 0.16)
            } else {
                ORANGE_BG
            };
            Frame::new()
                .fill(fill)
                .stroke(Stroke::new(1.0, col))
                .corner_radius(CornerRadius::same(4))
                .inner_margin(Margin::symmetric(8, 3))
                .show(ui, |ui| {
                    ui.label(
                        egui::RichText::new(msg)
                            .font(font_bold(FONT_META))
                            .color(TEXT),
                    );
                });
            ui.add_space(4.0);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn render_strategy_two_col(
        &mut self,
        ui: &mut Ui,
        avail_w: f32,
        next: Option<usize>,
        scroll_next: Option<bool>,
        allow_collapse: bool,
        reset_scroll_now: bool,
        max_quick_key: usize,
        clicked: &mut Option<(usize, bool)>,
    ) {
        let gap = 16.0;
        let left_w = ((avail_w - gap) * 0.48).floor();
        let right_w = (avail_w - gap - left_w).floor();
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            // Left column: Pre-gate + Assignments
            ui.allocate_ui_with_layout(
                vec2(left_w, ui.available_height()),
                Layout::top_down(Align::Min),
                |ui| {
                    let mut sa = egui::ScrollArea::vertical()
                        .id_salt("strat_left")
                        .scroll_bar_visibility(ScrollBarVisibility::VisibleWhenNeeded)
                        .auto_shrink([false, false]);
                    if reset_scroll_now {
                        sa = sa.vertical_scroll_offset(0.0);
                    }
                    let sa_out = sa.show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 6.0;
                        for (s_idx, sec) in self.session.plan().sections.iter().take(2).enumerate() {
                            if s_idx > 0 {
                                ui.add_space(4.0);
                            }
                            self.render_section(
                                ui,
                                sec,
                                SectionRenderOpts {
                                    next,
                                    scroll_next,
                                    allow_collapse,
                                    dense_quick_h: Some(28.0),
                                    quick_cols: 2,
                                    compact_cards: false,
                                    align_header_to_button: s_idx == 0,
                                },
                                clicked,
                            );
                        }
                        ui.add_space(10.0);
                    });
                    if sa_out.content_size.y > sa_out.inner_rect.height() + 2.0
                        && sa_out.state.clamped_offset().y + sa_out.inner_rect.height()
                            < sa_out.content_size.y - 2.0
                    {
                        paint_bottom_scroll_fade(ui.painter(), sa_out.inner_rect);
                    }
                },
            );

            // Right column: Quick calls pinned at top + Rules & mid-game scrolling cleanly below.
            ui.allocate_ui_with_layout(
                vec2(right_w, ui.available_height()),
                Layout::top_down(Align::Min),
                |ui| {
                    if self.session.plan().sections.len() > 3 {
                        ui.horizontal(|ui| {
                            let mut qjob = LayoutJob::default();
                            let mut title_fmt =
                                egui::TextFormat::simple(font_bold(FONT_META), INK);
                            title_fmt.extra_letter_spacing = 0.8;
                            qjob.append("QUICK CALLS", 0.0, title_fmt);
                            qjob.append(
                                &format!("   keys 1–{max_quick_key} (focused) · repeatable"),
                                0.0,
                                egui::TextFormat::simple(font(FONT_META), TEXT_DIM),
                            );
                            ui.label(qjob);
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                let custom_lbl = if self.custom_editor_open { "Done" } else { "Custom" };
                                let c_resp = small_button(ui, custom_lbl, true).on_hover_text(
                                    "Add or remove up to 4 personal quick calls (Shift+1–4 triggers custom calls)",
                                );
                                if c_resp.clicked() {
                                    clear_focus(ui, c_resp.id);
                                    self.custom_editor_open = !self.custom_editor_open;
                                }
                            });
                        });
                        section_rule(ui);
                        if self.custom_editor_open {
                            self.render_custom_quick_editor(ui, right_w);
                            ui.add_space(4.0);
                        }
                        if let Some(quick) = self.session.plan().sections.get(3) {
                            let q_cols = if right_w >= 680.0 { 3 } else { 2 };
                            let right_dense = if ui.available_height() < 560.0 { 26.0 } else { 28.0 };
                            self.render_quick_grid(ui, quick, right_dense, q_cols, clicked);
                        }
                        ui.add_space(8.0);
                    }
                    let mut sa = egui::ScrollArea::vertical()
                        .id_salt("strat_right")
                        .scroll_bar_visibility(ScrollBarVisibility::VisibleWhenNeeded)
                        .auto_shrink([false, false]);
                    if reset_scroll_now {
                        sa = sa.vertical_scroll_offset(0.0);
                    }
                    let sa_out = sa.show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 6.0;
                        if let Some(mid) = self.session.plan().sections.get(2) {
                            self.render_section(
                                ui,
                                mid,
                                SectionRenderOpts {
                                    next,
                                    scroll_next,
                                    allow_collapse,
                                    dense_quick_h: Some(28.0),
                                    quick_cols: 2,
                                    compact_cards: false,
                                    align_header_to_button: false,
                                },
                                clicked,
                            );
                        }
                        ui.add_space(10.0);
                    });
                    if sa_out.content_size.y > sa_out.inner_rect.height() + 2.0
                        && sa_out.state.clamped_offset().y + sa_out.inner_rect.height()
                            < sa_out.content_size.y - 2.0
                    {
                        paint_bottom_scroll_fade(ui.painter(), sa_out.inner_rect);
                    }
                },
            );
        });
    }

    #[allow(clippy::too_many_arguments)]
    fn render_strategy_single_col(
        &mut self,
        ui: &mut Ui,
        avail_w: f32,
        next: Option<usize>,
        opener_done: bool,
        mut scroll_next: Option<bool>,
        allow_collapse: bool,
        reset_scroll_now: bool,
        max_quick_key: usize,
        clicked: &mut Option<(usize, bool)>,
    ) {
        let total_h = ui.available_height();
        let compact_cards = total_h < 420.0;
        let medium_match = self.match_view && !compact_cards;
        let tight_dock = total_h < 560.0 || avail_w < 460.0;
        let dense_row_h = if compact_cards || medium_match {
            24.0
        } else if tight_dock {
            25.0
        } else {
            28.0
        };
        let dock_row_gap = if compact_cards || medium_match || tight_dock {
            4.0
        } else {
            5.0
        };
        let dock_cols = if avail_w >= 680.0 { 3 } else { 2 };
        let dock_w = (avail_w - 12.0).max(200.0);
        let measured_grid_h = self
            .session
            .plan()
            .sections
            .get(3)
            .map(|q| self.measure_quick_grid_height(q, dock_cols, dense_row_h, dock_row_gap))
            .unwrap_or(0.0);
        let custom_len = self.session.custom_quick().len();
        let editor_h = if self.quick_dock_open && self.custom_editor_open {
            let chip_rows = if custom_len == 0 {
                0.0
            } else if custom_len > 2 && dock_w < 460.0 {
                60.0
            } else {
                30.0
            };
            32.0 + chip_rows
        } else {
            0.0
        };
        let dock_btn_h = if compact_cards { 21.0 } else { 25.0 };
        let dock_chrome = if compact_cards {
            28.0
        } else if tight_dock {
            31.0
        } else {
            36.0
        };
        let sep_h = if compact_cards { 15.0 } else { 19.0 };
        let max_dock_h = if self.custom_editor_open {
            (total_h * 0.66)
                .max(196.0)
                .min((total_h - sep_h - 110.0).max(162.0))
        } else {
            (total_h * 0.56).max(162.0)
        };
        let dock_h = if self.quick_dock_open {
            (dock_chrome + editor_h + measured_grid_h + 2.0).min(max_dock_h)
        } else {
            34.0
        };
        let top_h = (total_h - dock_h - sep_h).max(110.0);

        let mid_first = opener_done
            && (self.was_mid_first || (!self.session.opener_flashing() && allow_collapse));
        let reopened_opener = self.was_mid_first && !mid_first;
        if reopened_opener {
            scroll_next = Some(true);
        }
        let reset_scroll_top = reset_scroll_now || (mid_first && !self.was_mid_first);
        self.was_mid_first = mid_first;
        let top_order: [usize; 3] = if mid_first { [2, 0, 1] } else { [0, 1, 2] };

        ui.allocate_ui_with_layout(vec2(avail_w, top_h), Layout::top_down(Align::Min), |ui| {
            let mut sa = egui::ScrollArea::vertical()
                .id_salt("strat_single_top")
                .scroll_bar_visibility(ScrollBarVisibility::AlwaysVisible)
                .auto_shrink([false, false]);
            if reset_scroll_top {
                sa = sa.vertical_scroll_offset(0.0);
            }
            let sa_out = sa.show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = if compact_cards {
                    4.0
                } else if medium_match || tight_dock {
                    4.5
                } else {
                    6.0
                };
                for (pos, idx) in top_order.into_iter().enumerate() {
                    if let Some(sec) = self.session.plan().sections.get(idx) {
                        if pos > 0 {
                            ui.add_space(if compact_cards || medium_match || tight_dock {
                                2.0
                            } else {
                                4.0
                            });
                        }
                        self.render_section(
                            ui,
                            sec,
                            SectionRenderOpts {
                                next,
                                scroll_next,
                                allow_collapse,
                                dense_quick_h: Some(dense_row_h),
                                quick_cols: dock_cols,
                                compact_cards: compact_cards || medium_match,
                                align_header_to_button: false,
                            },
                            clicked,
                        );
                    }
                }
                ui.add_space(10.0);
            });
            #[cfg(test)]
            {
                self.metrics.strat_single_top_viewport = Some(sa_out.inner_rect);
                if self.match_view {
                    self.metrics.match_card_viewport_h = Some(sa_out.inner_rect.height());
                }
            }
            if sa_out.content_size.y > sa_out.inner_rect.height() + 2.0
                && sa_out.state.clamped_offset().y + sa_out.inner_rect.height()
                    < sa_out.content_size.y - 2.0
            {
                let fade_rect = Rect::from_min_max(
                    sa_out.inner_rect.min,
                    egui::pos2(
                        (sa_out.inner_rect.left() + dock_w).min(sa_out.inner_rect.right()),
                        sa_out.inner_rect.bottom(),
                    ),
                );
                paint_bottom_scroll_fade(ui.painter(), fade_rect);
            }
        });

        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let sep_pad = if compact_cards { 1.0 } else { 3.0 };
            ui.add_space(sep_pad);
            let (sep, _) = ui.allocate_exact_size(vec2(dock_w, 1.0), Sense::hover());
            ui.painter().rect_filled(sep, CornerRadius::ZERO, ROW_LINE);
            ui.add_space(sep_pad);
        });

        ui.allocate_ui_with_layout(
            vec2(dock_w, ui.available_height()),
            Layout::top_down(Align::Min),
            |ui| {
                ui.spacing_mut().item_spacing.y = if compact_cards { 4.0 } else { 5.0 };
                ui.scope(|ui| {
                    ui.spacing_mut().interact_size.y = dock_btn_h;
                    ui.horizontal(|ui| {
                        section_title_inline(ui, "QUICK CALLS");
                        ui.add_space(6.0);
                        if !self.quick_dock_open
                            && let Some(lbl) = self.session.quick_flash_label()
                        {
                            let shown = if dock_w < 340.0 {
                                truncate_chars(lbl, 14)
                            } else {
                                lbl.to_string()
                            };
                            ui.label(
                                egui::RichText::new(format!("Copied: {shown}"))
                                    .font(font_bold(FONT_META))
                                    .color(GREEN),
                            )
                            .on_hover_text(lbl);
                        } else if !self.quick_dock_open
                            && let Some(lbl) = self.session.active_quick_last_label()
                        {
                            let shown = if dock_w < 340.0 {
                                truncate_chars(lbl, 14)
                            } else {
                                lbl.to_string()
                            };
                            ui.label(
                                egui::RichText::new(format!("Last: {shown}"))
                                    .font(font(FONT_META))
                                    .color(mix(TEXT_WEAK, GREEN, 0.75)),
                            )
                            .on_hover_text(lbl);
                        } else {
                            let hint = if dock_w < 340.0 {
                                format!("keys 1–{max_quick_key}")
                            } else if dock_w < 380.0 {
                                format!("keys 1–{max_quick_key} · focused")
                            } else {
                                format!("keys 1–{max_quick_key} (focused) · repeatable")
                            };
                            ui.label(
                                egui::RichText::new(hint)
                                    .font(font(FONT_META))
                                    .color(TEXT_DIM),
                            );
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let toggle_lbl = if self.quick_dock_open { "Hide" } else { "Show" };
                            let resp = small_button_sized(ui, toggle_lbl, true, dock_btn_h);
                            if resp.clicked() {
                                clear_focus(ui, resp.id);
                                self.quick_dock_open = !self.quick_dock_open;
                            }
                            let custom_lbl = if self.custom_editor_open { "Done" } else { "Custom" };
                            let c_resp = small_button_sized(ui, custom_lbl, true, dock_btn_h)
                                .on_hover_text(
                                    "Add or remove up to 4 personal quick calls (Shift+1–4 triggers custom calls)",
                                );
                            if c_resp.clicked() {
                                clear_focus(ui, c_resp.id);
                                self.custom_editor_open = !self.custom_editor_open;
                                if self.custom_editor_open {
                                    self.quick_dock_open = true;
                                }
                            }
                        });
                    });
                });

                if self.quick_dock_open && self.custom_editor_open {
                    self.render_custom_quick_editor(ui, dock_w);
                }

                if self.quick_dock_open
                    && let Some(quick) = self.session.plan().sections.get(3)
                {
                    egui::ScrollArea::vertical()
                        .id_salt("strat_quick_dock")
                        .scroll_bar_visibility(ScrollBarVisibility::VisibleWhenNeeded)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing.y = dock_row_gap;
                            self.render_quick_grid(ui, quick, dense_row_h, dock_cols, clicked);
                        });
                }
            },
        );
    }

    fn handle_strategy_hotkeys(
        &mut self,
        ctx: &egui::Context,
        clicked: Option<(usize, bool)>,
        next: Option<usize>,
        now: f64,
    ) {
        let text_editing = ctx.egui_wants_keyboard_input();
        let any_widget_focused =
            self.had_focus_at_frame_start || ctx.memory(|m| m.focused().is_some());
        let (key_copy, quick_num, custom_slot) = if text_editing {
            (false, None, None)
        } else {
            ctx.input(|inp| {
                let mut copy_next = false;
                let mut num: Option<usize> = None;
                let mut custom: Option<usize> = None;
                for ev in &inp.events {
                    if let Event::Key {
                        key,
                        physical_key,
                        pressed: true,
                        repeat: false,
                        modifiers,
                    } = ev
                    {
                        if !modifiers.any() {
                            match key {
                                Key::Space | Key::Enter if !any_widget_focused => copy_next = true,
                                Key::Num1 => num = Some(0),
                                Key::Num2 => num = Some(1),
                                Key::Num3 => num = Some(2),
                                Key::Num4 => num = Some(3),
                                Key::Num5 => num = Some(4),
                                Key::Num6 => num = Some(5),
                                Key::Num7 => num = Some(6),
                                Key::Num8 => num = Some(7),
                                Key::Num9 => num = Some(8),
                                _ => {}
                            }
                        } else if modifiers.shift && !modifiers.command && !modifiers.alt {
                            match physical_key.unwrap_or(*key) {
                                Key::Num1 => custom = Some(0),
                                Key::Num2 => custom = Some(1),
                                Key::Num3 => custom = Some(2),
                                Key::Num4 => custom = Some(3),
                                _ => {}
                            }
                        }
                    }
                }
                (copy_next, num, custom)
            })
        };

        if let Some((i, from_pointer)) = clicked {
            let pos = if from_pointer {
                ctx.input(|inp| inp.pointer.interact_pos())
            } else {
                None
            };
            self.handle_card_click(ctx, i, from_pointer, pos, now);
        } else if let Some(c_slot) = custom_slot {
            if let Some(target) = self.session.custom_quick_line_index(c_slot) {
                self.copy(ctx, target, true);
            }
        } else if let Some(q_idx) = quick_num {
            if let Some(target) = self.session.quick_line_index(q_idx) {
                self.copy(ctx, target, true);
            }
        } else if key_copy && let Some(i) = next {
            self.copy(ctx, i, true);
        }
    }

    fn render_match_enemy_bar(&mut self, ui: &mut Ui, width: f32) {
        let team = self.session.team();
        let es = team.enemy_summary();
        let labels = es.threat_labels();
        let compact_counts = width < 440.0;

        let mut base_parts: Vec<String> = Vec::new();
        if team.enemy_stealth > 0 {
            if compact_counts {
                base_parts.push(format!("{}S", team.enemy_stealth));
            } else {
                base_parts.push(format!("{} stealth", team.enemy_stealth));
            }
        }
        if team.enemy_knocks > 0 {
            if compact_counts {
                base_parts.push(format!("{}K", team.enemy_knocks));
            } else {
                base_parts.push(format!("{} knocks", team.enemy_knocks));
            }
        }

        let bar_h = 22.0;
        let pad_x = 8.0;
        let prefix_text = "ENEMY";
        let prefix_g =
            ui.painter()
                .layout_no_wrap(prefix_text.to_string(), font_bold(FONT_META), ACCENT);
        let body_x_offset = pad_x + prefix_g.size().x + 8.0;
        let max_body_w = (width - body_x_offset - pad_x).max(40.0);
        let body_font = font(FONT_META);

        let measure = |s: &str| -> f32 {
            ui.painter()
                .layout_no_wrap(s.to_string(), body_font.clone(), TEXT)
                .size()
                .x
        };

        let body_text = if !labels.is_empty() {
            let mut best = String::new();
            let mut found = false;
            for take in (0..=labels.len()).rev() {
                let mut parts = base_parts.clone();
                for &lbl in labels.iter().take(take) {
                    parts.push(lbl.to_string());
                }
                let rem = labels.len() - take;
                if rem > 0 {
                    parts.push(format!("+{rem}"));
                }
                let candidate = parts.join(" · ");
                if measure(&candidate) <= max_body_w {
                    best = candidate;
                    found = true;
                    break;
                }
            }
            if !found {
                let mut parts = base_parts;
                parts.push(format!("+{}", labels.len()));
                best = parts.join(" · ");
            }
            best
        } else {
            let mut parts = base_parts;
            if es.known > 0 {
                parts.push(format!("{}/{MAX_TEAM} enemy", es.known));
            }
            parts.join(" · ")
        };

        let (rect, resp) = ui.allocate_exact_size(vec2(width, bar_h), Sense::hover());
        let p = ui.painter();
        let r = CornerRadius::same(4);
        p.rect_filled(rect, r, ORANGE_BG);
        p.rect_stroke(rect, r, Stroke::new(1.0, ORANGE), StrokeKind::Inside);
        p.galley(
            egui::pos2(
                rect.left() + pad_x,
                rect.center().y - prefix_g.size().y * 0.5,
            ),
            prefix_g,
            ACCENT,
        );

        let mut job =
            LayoutJob::single_section(body_text.clone(), egui::TextFormat::simple(body_font, TEXT));
        job.wrap.max_width = max_body_w;
        job.wrap.max_rows = 1;
        job.wrap.break_anywhere = true;
        let body_g = p.layout_job(job);
        p.galley(
            egui::pos2(
                rect.left() + body_x_offset,
                rect.center().y - body_g.size().y * 0.5,
            ),
            body_g,
            TEXT,
        );
        resp.on_hover_text(format_enemy_intel_tooltip(team));

        #[cfg(test)]
        {
            self.metrics.match_enemy_bar_rect = Some(rect);
            self.metrics.match_enemy_bar_text = Some(body_text);
        }
    }

    fn render_custom_quick_editor(&mut self, ui: &mut Ui, avail_w: f32) {
        #[cfg(test)]
        {
            self.metrics.custom_editor_rendered = true;
        }
        let mut remove_custom: Option<usize> = None;
        let mut add_custom = false;
        ui.horizontal(|ui| {
            let can_add = self.session.custom_quick().len() < MAX_CUSTOM_QUICK;
            let te = egui::TextEdit::singleline(&mut self.custom_draft)
                .char_limit(MAX_CUSTOM_QUICK_LEN)
                .hint_text(if can_add {
                    "Add custom quick call..."
                } else {
                    "Max 4 custom calls reached"
                })
                .desired_width((avail_w - 64.0).max(120.0));
            let resp = ui.add_enabled(can_add, te);
            if can_add && resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                add_custom = true;
            }
            if small_button(
                ui,
                "Add",
                can_add && !clean_custom_quick(&self.custom_draft).is_empty(),
            )
            .clicked()
            {
                add_custom = true;
            }
        });
        if !self.session.custom_quick().is_empty() {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
                for (idx, q) in self.session.custom_quick().iter().enumerate() {
                    let short = format!("{} ×", truncate_chars(q, 24));
                    if small_button(ui, &short, true).on_hover_text(q).clicked() {
                        remove_custom = Some(idx);
                    }
                }
            });
        }
        if add_custom {
            let ctx = ui.ctx().clone();
            let (added, eff) = self.session.add_custom_quick(&self.custom_draft);
            if added {
                self.custom_draft.clear();
            }
            self.apply_session_effects(&ctx, eff);
        }
        if let Some(idx) = remove_custom {
            let ctx = ui.ctx().clone();
            let (_, eff) = self.session.remove_custom_quick(idx);
            self.apply_session_effects(&ctx, eff);
        }
    }

    fn render_side_controls(&mut self, ui: &mut Ui, compact: bool) {
        if let Some((a_lbl, h_lbl)) = self.session.map().side_labels() {
            for (side, lbl, accent) in [
                (Side::Alliance, a_lbl, theme::ALLIANCE),
                (Side::Horde, h_lbl, theme::HORDE),
            ] {
                let resp = faction_pill(
                    ui,
                    lbl,
                    self.session.side() == side,
                    accent,
                    if compact { 82.0 } else { 96.0 },
                );
                if resp.clicked() {
                    clear_focus(ui, resp.id);
                    let ctx = ui.ctx().clone();
                    let eff = self.session.select_side(side, self.match_view);
                    self.apply_session_effects(&ctx, eff);
                }
            }
        } else {
            status_badge(ui, "Symmetrical map", TEXT_DIM);
        }
    }

    fn render_section(
        &self,
        ui: &mut Ui,
        sec: &ViewSection,
        opts: SectionRenderOpts,
        clicked: &mut Option<(usize, bool)>,
    ) {
        if opts.align_header_to_button {
            ui.horizontal(|ui| {
                section_title_inline(ui, &sec.title.to_ascii_uppercase());
                let _ = ui.allocate_exact_size(vec2(1.0, 25.0), Sense::hover());
            });
            section_rule(ui);
        } else {
            section_title(ui, &sec.title.to_ascii_uppercase());
        }
        if let Some(note) = sec.note {
            let msg = if self.match_view {
                if ui.available_width() < 720.0 {
                    "Click Edit to add your team for named role calls."
                } else {
                    "Click Edit setup to add your team for named role calls."
                }
            } else {
                note
            };
            waiting_note(ui, msg);
            return;
        }
        if sec.is_quick {
            self.render_quick_grid(
                ui,
                sec,
                opts.dense_quick_h.unwrap_or(28.0),
                opts.quick_cols,
                clicked,
            );
        } else {
            let plan = self.session.plan();
            let copied = self.session.copied();
            for i in sec.lines.clone() {
                let line = &plan.lines[i];
                let flashing = self.session.is_flashing(&line.body);
                let in_clipboard = self.session.is_last_clipboard_text(&line.text);
                let is_next = opts.next == Some(i);
                let state = CardState {
                    copied: copied[i],
                    flashing,
                    in_clipboard,
                    next: is_next,
                    compact: opts.compact_cards,
                };
                let resp = if (opts.allow_collapse || !self.held_open.contains(&line.body))
                    && state.copied
                    && !state.flashing
                    && !state.next
                {
                    compact_copied_card(ui, line, in_clipboard)
                } else {
                    card(ui, line, state)
                };
                #[cfg(test)]
                self.metrics
                    .strat_card_rects
                    .borrow_mut()
                    .push((line.label.to_string(), resp.rect));
                if is_next && let Some(from_kb) = opts.scroll_next {
                    resp.scroll_to_me(if from_kb { Some(Align::TOP) } else { None });
                }
                if resp.clicked() {
                    clear_focus(ui, resp.id);
                    *clicked = Some((i, resp.clicked_by(egui::PointerButton::Primary)));
                }
            }
        }
    }

    fn measure_quick_grid_height(
        &self,
        sec: &ViewSection,
        cols: usize,
        row_h: f32,
        row_gap: f32,
    ) -> f32 {
        let count = sec.lines.len();
        if count == 0 {
            return 0.0;
        }
        let rows = count.div_ceil(cols);
        rows as f32 * row_h + rows.saturating_sub(1) as f32 * row_gap
    }

    fn render_quick_grid(
        &self,
        ui: &mut Ui,
        sec: &ViewSection,
        row_h: f32,
        cols: usize,
        clicked: &mut Option<(usize, bool)>,
    ) {
        let plan = self.session.plan();
        let ids: Vec<usize> = sec.lines.clone().collect();
        let gap = 6.0;
        let tile_w = ((ui.available_width() - gap * (cols as f32 - 1.0)) / cols as f32)
            .floor()
            .max(130.0);
        for (row_idx, row) in ids.chunks(cols).enumerate() {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for (col_idx, &i) in row.iter().enumerate() {
                    let line = &plan.lines[i];
                    let flashing = self.session.is_flashing(&line.body);
                    let last_copied = self.session.is_last_clipboard_text(&line.text);
                    let num = row_idx * cols + col_idx + 1;
                    let key_badge = if num <= 9 {
                        Some(format!("{num}"))
                    } else {
                        line.custom_slot.map(|slot| format!("S{}", slot + 1))
                    };
                    let resp = quick_tile_dense(
                        ui,
                        line,
                        tile_w,
                        row_h,
                        flashing,
                        last_copied,
                        key_badge.as_deref(),
                    );
                    if resp.clicked() {
                        clear_focus(ui, resp.id);
                        *clicked = Some((i, resp.clicked_by(egui::PointerButton::Primary)));
                    }
                }
            });
        }
    }
}
