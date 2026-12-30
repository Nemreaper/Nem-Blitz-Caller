//! Setup-view collapsible drawers: NemBlitzBridge addon manager and GitHub Releases updater.

use eframe::egui::{
    self, Align, CornerRadius, Frame, Layout, Margin, Sense, Stroke, Ui, text::LayoutJob, vec2,
};

use crate::bridge_installer::{self, BridgeNotice, BridgeStatus};
use crate::self_update::InstallCapability;
use crate::theme::{
    self, ACCENT, ACCENT_DIM, BG_SIDE, BORDER, CARD, FONT_CONTROL, FONT_META, GREEN, HORDE, TEXT,
    TEXT_DIM, TEXT_WEAK, font, font_bold, mix, mono,
};
use crate::updater::{self, CURRENT_VERSION, ErrorRetry, UpdaterState};

use super::BlitzApp;
use super::widgets::{
    bridge_disabled_button, bridge_dismiss_button, bridge_primary_button, bridge_secondary_button,
    bridge_status_chip, clear_focus, section_rule, small_button, status_dot, update_link_button,
    update_primary_button, version_transition_chip,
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

    pub(super) fn update_drawer(&mut self, ui: &mut Ui) {
        let state = self.updater.state().clone();
        let is_error = matches!(state, UpdaterState::Error { .. });
        let fill = if is_error {
            mix(CARD, HORDE, 0.22)
        } else {
            CARD
        };
        let border = if is_error { HORDE } else { BORDER };

        Frame::new()
            .fill(fill)
            .stroke(Stroke::new(1.0, border))
            .corner_radius(CornerRadius::same(theme::RADIUS))
            .inner_margin(Margin::symmetric(12, 7))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 5.0;

                match state {
                    UpdaterState::Available(info) => {
                        let capability = self.updater.capability();
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            ui.label(
                                egui::RichText::new(format!(
                                    "Version v{} is available.",
                                    info.version
                                ))
                                .font(font_bold(13.0))
                                .color(TEXT),
                            );
                            version_transition_chip(ui, CURRENT_VERSION, &info.version);

                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                let dismiss = bridge_dismiss_button(ui)
                                    .on_hover_text("Remind me next launch");
                                if dismiss.clicked() {
                                    clear_focus(ui, dismiss.id);
                                    self.updater.dismiss_drawer();
                                }
                            });
                        });

                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.spacing_mut().item_spacing.x = 8.0;
                                match &capability {
                                    InstallCapability::Supported => {
                                        let dl_btn = update_primary_button(ui, "Download update");
                                        if dl_btn.clicked() {
                                            clear_focus(ui, dl_btn.id);
                                            let wake_ctx = ui.ctx().clone();
                                            self.updater.start_download(info.clone(), move || {
                                                wake_ctx.request_repaint()
                                            });
                                        }

                                        let gh_btn =
                                            bridge_secondary_button(ui, "Download on GitHub");
                                        if gh_btn.clicked() {
                                            clear_focus(ui, gh_btn.id);
                                            updater::open_url_in_browser(&info.release_url);
                                        }
                                    }
                                    InstallCapability::ReadOnly(_)
                                    | InstallCapability::Unsupported(_) => {
                                        let cta = update_primary_button(ui, "Download on GitHub");
                                        if cta.clicked() {
                                            clear_focus(ui, cta.id);
                                            updater::open_url_in_browser(&info.release_url);
                                        }
                                    }
                                }

                                let notes = update_link_button(ui, "Release notes");
                                if notes.clicked() {
                                    clear_focus(ui, notes.id);
                                    updater::open_url_in_browser(&info.release_url);
                                }

                                let sub_text = match &capability {
                                    InstallCapability::Supported => info.summary.as_deref(),
                                    InstallCapability::ReadOnly(reason)
                                    | InstallCapability::Unsupported(reason) => {
                                        Some(reason.as_str())
                                    }
                                };
                                if let Some(summary) = sub_text {
                                    let avail_w = (ui.available_width() - 4.0).max(0.0);
                                    if avail_w > 60.0 {
                                        let (rect, resp) = ui.allocate_exact_size(
                                            vec2(avail_w, 20.0),
                                            Sense::hover(),
                                        );
                                        let mut job = LayoutJob::single_section(
                                            summary.to_string(),
                                            egui::TextFormat::simple(font(12.0), TEXT_WEAK),
                                        );
                                        job.wrap.max_width = avail_w;
                                        job.wrap.max_rows = 1;
                                        job.wrap.break_anywhere = true;
                                        let galley = ui.painter().layout_job(job);
                                        ui.painter().galley(
                                            egui::pos2(
                                                rect.left(),
                                                rect.center().y - galley.size().y * 0.5,
                                            ),
                                            galley,
                                            TEXT_WEAK,
                                        );
                                        resp.on_hover_text(summary);
                                    }
                                }
                            });
                        });
                    }
                    UpdaterState::Downloading { info, progress } => {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            ui.label(
                                egui::RichText::new(format!(
                                    "Downloading version v{}...",
                                    info.version
                                ))
                                .font(font_bold(13.0))
                                .color(TEXT),
                            );
                            version_transition_chip(ui, CURRENT_VERSION, &info.version);

                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                let cancel_btn = bridge_secondary_button(ui, "Cancel");
                                if cancel_btn.clicked() {
                                    clear_focus(ui, cancel_btn.id);
                                    self.updater.cancel_download();
                                }
                            });
                        });

                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 10.0;
                            let label_text = progress.format_label();
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.label(
                                    egui::RichText::new(label_text)
                                        .font(mono(FONT_META))
                                        .color(TEXT_WEAK),
                                );
                                let bar_w = (ui.available_width() - 4.0).max(60.0);
                                let (rect, _) =
                                    ui.allocate_exact_size(vec2(bar_w, 10.0), Sense::hover());
                                let p = ui.painter();
                                let r = CornerRadius::same(4);
                                p.rect_filled(rect, r, BG_SIDE);
                                p.rect_stroke(
                                    rect,
                                    r,
                                    Stroke::new(1.0, BORDER),
                                    egui::StrokeKind::Inside,
                                );
                                if let Some(frac) = progress.fraction() {
                                    let fill_w = (rect.width() * frac).max(if frac > 0.0 {
                                        6.0
                                    } else {
                                        0.0
                                    });
                                    let fill_rect = egui::Rect::from_min_size(
                                        rect.min,
                                        vec2(fill_w, rect.height()),
                                    );
                                    p.rect_filled(fill_rect, r, ACCENT);
                                } else {
                                    // Indeterminate sweep when Content-Length is absent.
                                    let t = (ui.ctx().input(|i| i.time) * 0.7) % 1.0;
                                    let seg_w = rect.width() * 0.28;
                                    let seg_x = rect.left() + (rect.width() - seg_w) * (t as f32);
                                    let seg_rect = egui::Rect::from_min_size(
                                        egui::pos2(seg_x, rect.top()),
                                        vec2(seg_w, rect.height()),
                                    );
                                    p.rect_filled(seg_rect, r, ACCENT_DIM);
                                }
                            });
                        });
                    }
                    UpdaterState::Verifying { info } => {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            ui.label(
                                egui::RichText::new("Verifying SHA-256 checksum...")
                                    .font(font_bold(13.0))
                                    .color(TEXT),
                            );
                            version_transition_chip(ui, CURRENT_VERSION, &info.version);
                        });
                    }
                    UpdaterState::ReadyToInstall { info, .. } => {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            status_dot(ui, GREEN);
                            ui.label(
                                egui::RichText::new(format!(
                                    "Version v{} is downloaded and verified (SHA-256). Close and restart Nem: Blitz Caller to install?",
                                    info.version
                                ))
                                .font(font_bold(FONT_CONTROL))
                                .color(TEXT),
                            );
                        });

                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            version_transition_chip(ui, CURRENT_VERSION, &info.version);
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.spacing_mut().item_spacing.x = 8.0;
                                let install_btn =
                                    update_primary_button(ui, "Close & Install Now");
                                if install_btn.clicked() {
                                    clear_focus(ui, install_btn.id);
                                    let ctx = ui.ctx().clone();
                                    let _ = self.execute_staged_update(&ctx);
                                }

                                let later_btn = bridge_secondary_button(ui, "Later");
                                if later_btn.clicked() {
                                    clear_focus(ui, later_btn.id);
                                    self.updater.defer_install();
                                }
                            });
                        });
                    }
                    UpdaterState::Installing { info } => {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            ui.label(
                                egui::RichText::new("Installing update and restarting...")
                                    .font(font_bold(13.0))
                                    .color(ACCENT),
                            );
                            version_transition_chip(ui, CURRENT_VERSION, &info.version);
                        });
                    }
                    UpdaterState::Error {
                        message,
                        release_url,
                        retry,
                    } => {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.spacing_mut().item_spacing.x = 6.0;
                                let dismiss = bridge_dismiss_button(ui);
                                if dismiss.clicked() {
                                    clear_focus(ui, dismiss.id);
                                    self.updater.dismiss_drawer();
                                }

                                let gh_btn = bridge_secondary_button(ui, "Download on GitHub");
                                if gh_btn.clicked() {
                                    clear_focus(ui, gh_btn.id);
                                    updater::open_url_in_browser(&release_url);
                                }

                                match retry {
                                    ErrorRetry::None => {}
                                    ErrorRetry::Check => {
                                        let retry_btn = bridge_secondary_button(ui, "Retry");
                                        if retry_btn.clicked() {
                                            clear_focus(ui, retry_btn.id);
                                            let wake_ctx = ui.ctx().clone();
                                            self.updater.start_check(true, move || {
                                                wake_ctx.request_repaint()
                                            });
                                        }
                                    }
                                    ErrorRetry::Download(info) => {
                                        let retry_btn = bridge_secondary_button(ui, "Retry");
                                        if retry_btn.clicked() {
                                            clear_focus(ui, retry_btn.id);
                                            let wake_ctx = ui.ctx().clone();
                                            self.updater.start_download(info, move || {
                                                wake_ctx.request_repaint()
                                            });
                                        }
                                    }
                                }

                                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                                    ui.add(
                                        egui::Label::new(
                                            egui::RichText::new(&message)
                                                .font(font(12.0))
                                                .color(TEXT),
                                        )
                                        .wrap(),
                                    );
                                });
                            });
                        });
                    }
                    UpdaterState::Idle
                    | UpdaterState::Checking { .. }
                    | UpdaterState::UpToDate { .. } => {}
                }
            });
    }
}
