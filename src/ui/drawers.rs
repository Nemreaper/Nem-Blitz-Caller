//! Setup-view collapsible drawer: NemBlitzBridge addon manager.

use eframe::egui::{
    self, Align, CornerRadius, Frame, Layout, Margin, Sense, Stroke, Ui, text::LayoutJob, vec2,
};

use crate::bridge_installer::{self, BridgeNotice, BridgeStatus};
use crate::theme::{
    self, ACCENT, ACCENT_DIM, BORDER, CARD, FONT_META, GREEN, HORDE, TEXT, TEXT_DIM, TEXT_WEAK,
    font, font_bold, mono,
};
use crate::updater::{CURRENT_VERSION, UpdaterState};

use super::BlitzApp;
use super::widgets::{
    bridge_disabled_button, bridge_dismiss_button, bridge_primary_button, bridge_secondary_button,
    bridge_status_chip, clear_focus, section_rule, small_button, status_dot,
};

impl BlitzApp {
    pub(super) fn bridge_drawer(&mut self, ui: &mut Ui) {
        let status = self.bridge.status().clone();
        let quiet_border = matches!(
            status,
            BridgeStatus::Installed { .. } | BridgeStatus::Newer { .. }
        );
        let border_col = if quiet_border { BORDER } else { ACCENT_DIM };
        Frame::new()
            .fill(CARD)
            .stroke(Stroke::new(1.0, border_col))
            .corner_radius(CornerRadius::same(theme::RADIUS))
            .inner_margin(Margin::symmetric(12, 7))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 4.0;

                // Row 1: headline + status pill + truncated path readout + right-aligned action buttons.
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    ui.label(egui::RichText::new("NemBlitzBridge addon").font(font_bold(13.0)).color(TEXT));
                    bridge_status_chip(ui, &status);

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;

                        let dismiss_resp = bridge_dismiss_button(ui)
                            .on_hover_text("Dismiss (reopen anytime from the Bridge button in the top bar)");
                        if dismiss_resp.clicked() {
                            clear_focus(ui, dismiss_resp.id);
                            if self.bridge.dismiss_drawer() {
                                self.save_prefs();
                            }
                        }

                        match &status {
                            BridgeStatus::NotInstalled => {
                                let cta_resp = bridge_primary_button(ui, "Install addon");
                                if cta_resp.clicked() {
                                    clear_focus(ui, cta_resp.id);
                                    if self.bridge.install() {
                                        self.save_prefs();
                                    }
                                }
                            }
                            BridgeStatus::UpdateAvailable { .. } => {
                                let cta_resp = bridge_primary_button(ui, "Update addon");
                                if cta_resp.clicked() {
                                    clear_focus(ui, cta_resp.id);
                                    if self.bridge.install() {
                                        self.save_prefs();
                                    }
                                }
                            }
                            BridgeStatus::Installed { .. } => {
                                let cta_resp = bridge_secondary_button(ui, "Reinstall");
                                if cta_resp.clicked() {
                                    clear_focus(ui, cta_resp.id);
                                    if self.bridge.install() {
                                        self.save_prefs();
                                    }
                                }
                            }
                            BridgeStatus::Newer { installed, bundled } => {
                                bridge_disabled_button(ui, "Newer installed").on_hover_text(format!(
                                    "Installed NemBlitzBridge v{installed} is newer than bundled v{bundled}. Downgrade disabled."
                                ));
                            }
                        }

                        let browse_resp = bridge_secondary_button(ui, "Browse WoW folder…")
                            .on_hover_text("Choose your World of Warcraft or _retail_/Interface/AddOns folder");
                        if browse_resp.clicked() {
                            clear_focus(ui, browse_resp.id);
                            if self.bridge.browse_folder() {
                                self.save_prefs();
                            }
                        }

                        let path_w = (ui.available_width() - 6.0).max(0.0);
                        if path_w > 60.0 {
                            let (display_text, tooltip) = match self.bridge.active_addons_dir() {
                                Some(dir) => {
                                    let max_chars = ((path_w / 7.2).floor() as usize).max(16);
                                    let short = bridge_installer::truncate_path_middle(dir, max_chars);
                                    (short, Some(dir.to_string_lossy().into_owned()))
                                }
                                None => ("WoW AddOns folder not found".to_string(), None),
                            };
                            let (rect, resp) = ui.allocate_exact_size(vec2(path_w, 20.0), Sense::hover());
                            let mut job = LayoutJob::single_section(
                                display_text,
                                egui::TextFormat::simple(mono(FONT_META), TEXT_WEAK),
                            );
                            job.wrap.max_width = path_w;
                            job.wrap.max_rows = 1;
                            job.wrap.break_anywhere = true;
                            let galley = ui.painter().layout_job(job);
                            ui.painter().galley(
                                egui::pos2(rect.left(), rect.center().y - galley.size().y * 0.5),
                                galley,
                                TEXT_WEAK,
                            );
                            if let Some(full) = tooltip {
                                resp.on_hover_text(full);
                            }
                        }
                    });
                });

                // Row 2: 1-line sublabel or post-install confirmation / error.
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    match self.bridge.notice() {
                        Some(BridgeNotice::Installed) => {
                            status_dot(ui, GREEN);
                            ui.label(
                                egui::RichText::new("Installed. Type /reload if WoW is already open.")
                                    .font(font(FONT_META))
                                    .color(TEXT_WEAK),
                            );
                        }
                        Some(BridgeNotice::Error(err)) => {
                            ui.label(egui::RichText::new(err).font(font(FONT_META)).color(ACCENT));
                        }
                        None => {
                            ui.label(
                                egui::RichText::new(
                                    "Auto-fills map, faction, and all 8 teammate specs in Blitz starting rooms.",
                                )
                                .font(font(FONT_META))
                                .color(TEXT_WEAK),
                            );
                        }
                    }
                });

                // Quiet manual app-update check footer row (Setup view only).
                ui.add_space(2.0);
                section_rule(ui);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    ui.label(
                        egui::RichText::new(format!("Nem: Blitz Caller v{CURRENT_VERSION}"))
                            .font(font(FONT_META))
                            .color(TEXT_DIM),
                    );

                    match self.updater.state() {
                        UpdaterState::Checking { .. } => {
                            ui.label(
                                egui::RichText::new("Checking for updates…")
                                    .font(font(FONT_META))
                                    .color(TEXT_WEAK),
                            );
                        }
                        UpdaterState::UpToDate { manual: true } => {
                            status_dot(ui, GREEN);
                            ui.label(
                                egui::RichText::new(format!("Up to date (v{CURRENT_VERSION})"))
                                    .font(font(FONT_META))
                                    .color(TEXT_WEAK),
                            );
                        }
                        UpdaterState::Available(info) => {
                            ui.label(
                                egui::RichText::new(format!("Version v{} is available.", info.version))
                                    .font(font(FONT_META))
                                    .color(ACCENT),
                            );
                        }
                        UpdaterState::Downloading { info, .. } => {
                            ui.label(
                                egui::RichText::new(format!("Downloading v{}…", info.version))
                                    .font(font(FONT_META))
                                    .color(ACCENT),
                            );
                        }
                        UpdaterState::Verifying { .. } => {
                            ui.label(
                                egui::RichText::new("Verifying SHA-256 checksum…")
                                    .font(font(FONT_META))
                                    .color(TEXT_WEAK),
                            );
                        }
                        UpdaterState::ReadyToInstall { info, .. } => {
                            ui.label(
                                egui::RichText::new(format!("Version v{} is ready to install.", info.version))
                                    .font(font(FONT_META))
                                    .color(GREEN),
                            );
                        }
                        UpdaterState::Installing { .. } => {
                            ui.label(
                                egui::RichText::new("Installing update and restarting…")
                                    .font(font(FONT_META))
                                    .color(ACCENT),
                            );
                        }
                        UpdaterState::Error { message, .. } => {
                            ui.label(
                                egui::RichText::new(message)
                                    .font(font(FONT_META))
                                    .color(HORDE),
                            );
                        }
                        _ => {}
                    }

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let can_check = !self.updater.is_busy();
                        let check_resp = small_button(ui, "Check for updates", can_check);
                        if check_resp.clicked() {
                            clear_focus(ui, check_resp.id);
                            let wake_ctx = ui.ctx().clone();
                            self.updater
                                .start_check(true, move || wake_ctx.request_repaint());
                        }
                    });
                });
            });
    }
}
