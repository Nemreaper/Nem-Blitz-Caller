//! Application UI shell: `BlitzApp`, top bar, frame orchestration, global hotkeys, and layout tests.

mod drawers;
mod setup;
mod strategy;
mod widgets;

use std::collections::HashSet;
use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui::{
    self, Align, ColorImage, CornerRadius, Event, Frame, Key, Layout, Margin, Rect, Sense, Stroke,
    TextureHandle, TextureOptions, Ui, Vec2, ViewportCommand, WindowLevel, vec2,
};

use crate::bridge_installer::BridgeController;
use crate::chat::Prefix;
use crate::clipboard::{ClipboardMonitor, ManualRead};
use crate::comp::Team;
use crate::plan_store::PlanStore;
use crate::platform::CMD_KEY_LABEL;
use crate::prefs::{MATCH_DEFAULT_SIZE, MATCH_MIN_H, MATCH_MIN_W, Prefs, PrefsStore};
use crate::session::{HoverCollapseEffect, MatchSession, NoticeEffect, PlanEffect, SessionEffects};
use crate::strategy::{Map, Side};
use crate::theme::{
    self, ACCENT, BG, BORDER, BORDER_HI, FONT_BODY, FONT_CONTROL, FONT_TITLE, INK, MUTED, ORANGE,
    ORANGE_BG, PANEL_RADIUS, RAIL, ROW_LINE, STATUS_GREEN, SURFACE, SURFACE_HI, TEXT,
    TOP_BAR_HEIGHT, TOP_BAR_ICON_SIZE, WELL, display, semi,
};
use crate::updater::UpdaterController;

use self::widgets::{
    action_pill, bridge_top_pill, clear_focus, ghost_dot_pill, pill, status_badge, update_top_pill,
};

pub(super) const STATUS_NOTICE_DURATION: Duration = Duration::from_secs(4);
const SETUP_MIN_SIZE: Vec2 = vec2(960.0, 620.0);
const MATCH_MIN_SIZE: Vec2 = vec2(MATCH_MIN_W, MATCH_MIN_H);
#[cfg(test)]
const MATCH_ENEMY_BAR_BOTTOM_GAP: f32 = 6.0;

/// Consolidated test-only layout observation metrics recorded during `render_frame`.
#[cfg(test)]
#[derive(Default)]
pub(super) struct LayoutMetrics {
    pub top_bar_gap: Option<f32>,
    pub custom_editor_rendered: bool,
    pub setup_enemy_strip_rect: Option<Rect>,
    pub setup_team_panel_rect: Option<Rect>,
    pub setup_team_content_size: Option<Vec2>,
    pub setup_team_viewport_size: Option<Vec2>,
    pub match_enemy_bar_rect: Option<Rect>,
    pub match_enemy_bar_text: Option<String>,
    pub match_card_viewport_h: Option<f32>,
    pub setup_truncated_labels: Vec<String>,
    pub disabled_spec_tooltips: Vec<(u8, String)>,
    pub strat_single_top_viewport: Option<Rect>,
    pub strat_card_rects: std::cell::RefCell<Vec<(String, Rect)>>,
}

#[cfg(test)]
impl LayoutMetrics {
    fn reset_frame(&mut self) {
        self.custom_editor_rendered = false;
        self.setup_enemy_strip_rect = None;
        self.setup_team_panel_rect = None;
        self.setup_team_content_size = None;
        self.setup_team_viewport_size = None;
        self.match_enemy_bar_rect = None;
        self.match_enemy_bar_text = None;
        self.match_card_viewport_h = None;
        self.setup_truncated_labels.clear();
        self.disabled_spec_tooltips.clear();
        self.strat_single_top_viewport = None;
        self.strat_card_rects.borrow_mut().clear();
    }
}

pub struct BlitzApp {
    pub(super) session: MatchSession,
    on_top: bool,
    clipboard: ClipboardMonitor,
    /// `(message, is_error, created_at)` shown briefly for clipboard errors or partial imports.
    pub(super) status_notice: Option<(String, bool, Instant)>,
    prefs_store: PrefsStore,
    plan_store: PlanStore,
    pub(super) match_view: bool,
    pub(super) quick_dock_open: bool,
    pub(super) custom_editor_open: bool,
    pub(super) custom_draft: String,
    saved_setup_size: Option<Vec2>,
    entered_match_maximized: bool,
    zoom: f32,
    #[cfg(test)]
    pub(super) metrics: LayoutMetrics,
    #[cfg(test)]
    pub(super) force_hover_slots_for_test: bool,
    /// Timestamp and pointer position of the last mouse card copy to ignore accidental slow double-clicks.
    last_card_click: Option<(f64, egui::Pos2)>,
    /// `(spec_id, timestamp)` after crossing the 8/8 full-team boundary so rapid clicks cannot immediately reverse.
    pub(super) last_full_spec_click: Option<(u8, f64)>,
    /// `Some(true)` = keyboard scroll (align top), `Some(false)` = mouse scroll (only if offscreen).
    pub(super) scroll_to_next: Option<bool>,
    /// Stored independently of `flash` so collapsing opener cards always re-align NEXT even if a Quick Call flashes.
    pub(super) pending_realign: bool,
    /// Tracks whether Mid-game promotion was active last frame so we reset scroll to 0 once.
    pub(super) was_mid_first: bool,
    /// Resets strategy scroll to top after map change, side change, Reset copied, or New match.
    pub(super) reset_scroll: bool,
    /// Sends unscaled MinInnerSize on the frame after zoom_factor updates.
    pending_min_size: bool,
    /// Prevents copied cards from collapsing under the user's cursor after mouse clicks.
    pub(super) defer_collapse: bool,
    /// Only cards clicked during the current mouse visit stay expanded; already-collapsed cards never re-expand.
    pub(super) held_open: HashSet<String>,
    /// Snapshot of widget focus at the start of the frame so Space/Enter cannot double-fire after clear_focus.
    pub(super) had_focus_at_frame_start: bool,
    brand_tex: TextureHandle,
    pub(super) bridge: BridgeController,
    pub(super) updater: UpdaterController,
    /// Verified update waiting for 1 painted `"Installing..."` frame before synchronous swap.
    pending_staged_install: Option<(
        crate::updater::ReleaseInfo,
        crate::self_update::StagedUpdate,
        bool,
    )>,
}

impl BlitzApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        demo_state: Option<&str>,
        plans_dir: Option<&std::path::Path>,
    ) -> Self {
        theme::install(&cc.egui_ctx);
        let rgba = include_bytes!("../../assets/icon_64.rgba");
        let img = ColorImage::from_rgba_unmultiplied([64, 64], rgba);
        let brand_tex = cc
            .egui_ctx
            .load_texture("nem_brand_icon", img, TextureOptions::LINEAR);

        let persist_prefs = demo_state.is_none();
        let (prefs, prefs_store) = PrefsStore::open_default(persist_prefs);
        let plan_store = PlanStore::open_for_launch(persist_prefs, plans_dir);
        if prefs.on_top {
            cc.egui_ctx
                .send_viewport_cmd(ViewportCommand::WindowLevel(WindowLevel::AlwaysOnTop));
        }
        let zoom_changed_at_launch = (prefs.zoom - 1.0).abs() > 0.01;
        if zoom_changed_at_launch {
            cc.egui_ctx.set_zoom_factor(prefs.zoom);
        }

        let mut map = Map::default();
        let side = Side::default();
        let mut team = Team::new();
        let mut match_view = false;

        if let Some(mode) = demo_state {
            for id in [8u8, 5, 9, 27, 32, 38, 17, 13] {
                team.add(id);
            }
            match mode {
                "setup-eots" | "min-960" => map = Map::Eots,
                "match-520" | "match-420" => {
                    map = Map::Eots;
                    match_view = true;
                }
                "wide-1600" => map = Map::Ab,
                _ => {}
            }
        } else if let Some(my_id) = prefs.my_spec {
            team.add(my_id);
        }

        let session = MatchSession::new(
            map,
            side,
            team,
            prefs.prefix,
            prefs.my_spec,
            prefs.custom_quick,
        );
        let bridge = if persist_prefs {
            let bridge_wake_ctx = cc.egui_ctx.clone();
            BridgeController::new(prefs.addons_dir, prefs.bridge_banner_dismissed, move || {
                bridge_wake_ctx.request_repaint()
            })
        } else {
            BridgeController::disabled()
        };
        let mut updater = UpdaterController::new();
        if persist_prefs {
            #[cfg(not(test))]
            if let Some(data_dir) = crate::platform::app_data_dir() {
                crate::self_update::spawn_startup_cleanup(
                    crate::updater::blitz_self_update_config(data_dir),
                );
            }
            let upd_wake_ctx = cc.egui_ctx.clone();
            updater.start_check(false, move || upd_wake_ctx.request_repaint());
        }
        let wake_ctx = cc.egui_ctx.clone();
        let clipboard = ClipboardMonitor::new(
            prefs.auto_watch,
            persist_prefs,
            Arc::new(move || wake_ctx.request_repaint()),
        );
        Self {
            session,
            on_top: prefs.on_top,
            clipboard,
            status_notice: None,
            prefs_store,
            plan_store,
            match_view,
            quick_dock_open: true,
            custom_editor_open: false,
            custom_draft: String::new(),
            saved_setup_size: None,
            entered_match_maximized: false,
            zoom: prefs.zoom,
            #[cfg(test)]
            metrics: LayoutMetrics::default(),
            #[cfg(test)]
            force_hover_slots_for_test: false,
            last_card_click: None,
            last_full_spec_click: None,
            scroll_to_next: None,
            pending_realign: false,
            was_mid_first: false,
            reset_scroll: false,
            pending_min_size: zoom_changed_at_launch,
            defer_collapse: false,
            held_open: HashSet::new(),
            had_focus_at_frame_start: false,
            brand_tex,
            bridge,
            updater,
            pending_staged_install: None,
        }
    }

    fn current_prefs(&self) -> Prefs {
        Prefs {
            on_top: self.on_top,
            auto_watch: self.clipboard.is_watch_enabled(),
            prefix: self.session.prefix(),
            match_size: self.prefs_store.match_size(),
            zoom: self.zoom,
            my_spec: self.session.my_spec(),
            custom_quick: self.session.custom_quick().to_vec(),
            addons_dir: self.bridge.prefs_addons_dir(),
            bridge_banner_dismissed: self.bridge.banner_dismissed(),
        }
    }

    pub(super) fn save_prefs(&mut self) {
        let prefs = self.current_prefs();
        self.prefs_store.save(&prefs);
    }

    /// Latches `Installing` and defers the synchronous binary swap until `"Installing..."`
    /// has visibly painted for one frame.
    pub(super) fn queue_staged_update(&mut self, ctx: &egui::Context) -> bool {
        if self.match_view
            || self.updater.install_in_progress()
            || self.pending_staged_install.is_some()
        {
            return false;
        }
        let Some((info, staged)) = self.updater.begin_install() else {
            return false;
        };
        self.pending_staged_install = Some((info, staged, false));
        ctx.request_repaint();
        true
    }

    pub(super) fn take_painted_staged_install(
        &mut self,
    ) -> Option<(
        crate::updater::ReleaseInfo,
        crate::self_update::StagedUpdate,
    )> {
        if self
            .pending_staged_install
            .as_ref()
            .is_some_and(|(_, _, painted)| *painted)
        {
            self.pending_staged_install
                .take()
                .map(|(info, staged, _)| (info, staged))
        } else {
            None
        }
    }

    /// Executes a queued staged update synchronously after its `"Installing..."` frame painted.
    pub(super) fn finish_queued_staged_update(
        &mut self,
        ctx: &egui::Context,
        info: crate::updater::ReleaseInfo,
        staged: crate::self_update::StagedUpdate,
    ) -> bool {
        let Some(data_dir) = crate::platform::app_data_dir() else {
            self.updater.finish_install_error(
                info,
                crate::self_update::SelfUpdateError::SwapFailed(
                    "Could not resolve application data folder.".to_string(),
                ),
            );
            return false;
        };
        let config = crate::updater::blitz_self_update_config(data_dir);
        let cwd = std::env::current_dir().ok();
        let files = crate::self_update::RealFileOps;
        let extractor = crate::self_update::RealExtractor;
        let launcher = crate::updater::DesktopLauncher;
        self.finish_queued_staged_update_with(
            ctx,
            info,
            staged,
            &config,
            crate::self_update::TargetPlatform::current(),
            std::process::id(),
            cwd.as_deref(),
            crate::self_update::RetryPolicy::production_swap(),
            &files,
            &extractor,
            &launcher,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn finish_queued_staged_update_with(
        &mut self,
        ctx: &egui::Context,
        info: crate::updater::ReleaseInfo,
        staged: crate::self_update::StagedUpdate,
        config: &crate::self_update::SelfUpdateConfig,
        platform: crate::self_update::TargetPlatform,
        pid: u32,
        cwd: Option<&std::path::Path>,
        retry: crate::self_update::RetryPolicy,
        files: &dyn crate::self_update::FileOps,
        extractor: &dyn crate::self_update::Extractor,
        launcher: &dyn crate::self_update::Launcher,
    ) -> bool {
        let prefs = self.current_prefs();
        self.prefs_store.flush_pending_match_size_save_now(&prefs);

        match crate::self_update::apply_staged_update_with(
            config, platform, &staged, pid, cwd, retry, files, extractor, launcher,
        ) {
            Ok(()) => {
                ctx.send_viewport_cmd(ViewportCommand::Close);
                true
            }
            Err(err) => {
                self.updater.finish_install_error(info, err);
                false
            }
        }
    }

    #[cfg(test)]
    #[allow(clippy::too_many_arguments)]
    pub(super) fn execute_staged_update_with(
        &mut self,
        ctx: &egui::Context,
        config: &crate::self_update::SelfUpdateConfig,
        platform: crate::self_update::TargetPlatform,
        pid: u32,
        cwd: Option<&std::path::Path>,
        retry: crate::self_update::RetryPolicy,
        files: &dyn crate::self_update::FileOps,
        extractor: &dyn crate::self_update::Extractor,
        launcher: &dyn crate::self_update::Launcher,
    ) -> bool {
        if self.match_view || self.updater.install_in_progress() {
            return false;
        }
        let Some((info, staged)) = self.updater.begin_install() else {
            return false;
        };
        self.finish_queued_staged_update_with(
            ctx, info, staged, config, platform, pid, cwd, retry, files, extractor, launcher,
        )
    }

    fn set_status_notice(&mut self, msg: String, is_error: bool, now: Instant) {
        self.status_notice = Some((msg, is_error, now));
    }

    fn apply_session_effects_without_view(&mut self, eff: SessionEffects) {
        debug_assert!(
            eff.set_match_view.is_none(),
            "match-view transition requires egui::Context"
        );
        if eff.reset_scroll {
            self.reset_scroll = true;
            self.was_mid_first = false;
        }
        if eff.clear_scroll_and_realign {
            self.scroll_to_next = None;
            self.pending_realign = false;
        }
        if let Some(scroll) = eff.scroll_to_next {
            self.scroll_to_next = Some(scroll);
        }
        if eff.pending_realign {
            self.pending_realign = true;
        }
        match eff.hover_collapse {
            HoverCollapseEffect::Keep => {}
            HoverCollapseEffect::Clear => {
                self.defer_collapse = false;
                self.held_open.clear();
            }
            HoverCollapseEffect::Hold { body, prev_flash } => {
                self.defer_collapse = true;
                self.held_open.insert(body);
                if let Some(prev) = prev_flash {
                    self.held_open.insert(prev);
                }
            }
        }
        if eff.clear_full_spec_bounce {
            self.last_full_spec_click = None;
        }
        match eff.notice {
            NoticeEffect::Keep => {}
            NoticeEffect::Clear => self.status_notice = None,
            NoticeEffect::ClearIfError => {
                if self
                    .status_notice
                    .as_ref()
                    .is_some_and(|(_, is_err, _)| *is_err)
                {
                    self.status_notice = None;
                }
            }
            NoticeEffect::Info(msg) => self.set_status_notice(msg, false, Instant::now()),
            NoticeEffect::Error(msg) => self.set_status_notice(msg, true, Instant::now()),
        }
        match eff.plan_effect {
            PlanEffect::None => {}
            PlanEffect::Reset => self.plan_store.reset_active_plan(),
            PlanEffect::SameContextBridgeImport => {
                self.plan_store
                    .on_same_context_bridge_import(&self.session, self.match_view);
            }
        }
        if eff.prefs_dirty {
            self.save_prefs();
        }
    }

    pub(super) fn apply_session_effects(&mut self, ctx: &egui::Context, mut eff: SessionEffects) {
        let view_change = eff.set_match_view.take();
        self.apply_session_effects_without_view(eff);
        if let Some(enable) = view_change {
            self.set_match_view(ctx, enable);
        }
    }

    fn try_import_text(&mut self, raw: &str) -> bool {
        let (ok, eff) = self.session.import_bridge_text(raw, false, self.match_view);
        self.apply_session_effects_without_view(eff);
        ok
    }

    fn try_import_clipboard_manual(&mut self) -> bool {
        match self.clipboard.read_manual() {
            ManualRead::NbcText(text) => self.try_import_text(&text),
            ManualRead::Empty => {
                self.set_status_notice(
                    "Clipboard is empty — copy a comp from NemBlitzBridge first".to_string(),
                    true,
                    Instant::now(),
                );
                false
            }
            ManualRead::NotBridgeComp => {
                self.set_status_notice(
                    "No valid Blitz Bridge comp on clipboard".to_string(),
                    true,
                    Instant::now(),
                );
                false
            }
            ManualRead::Busy => {
                self.set_status_notice(
                    "Clipboard busy, try again".to_string(),
                    true,
                    Instant::now(),
                );
                false
            }
        }
    }

    fn poll_auto_watch(&mut self, ctx: &egui::Context, now: Instant) {
        let poll = self
            .clipboard
            .poll_watch(now, self.session.last_imported_nbc());
        if let Some(raw) = poll.candidate {
            let (imported, eff) = self.session.import_bridge_text(&raw, true, self.match_view);
            self.apply_session_effects_without_view(eff);
            if imported {
                ctx.request_repaint();
            }
        }
        if let Some(after) = poll.repaint_after {
            ctx.request_repaint_after(after);
        }
    }

    fn set_match_view(&mut self, ctx: &egui::Context, enable: bool) {
        if self.match_view == enable || (enable && self.updater.install_in_progress()) {
            return;
        }
        let maximized = ctx.input(|i| i.viewport().maximized).unwrap_or(false);
        let current_sz = ctx.input(|i| i.viewport().inner_rect.map(|r| r.size() * self.zoom));
        if enable {
            if !maximized {
                self.saved_setup_size = current_sz;
            }
            self.entered_match_maximized = maximized;
            ctx.send_viewport_cmd(ViewportCommand::MinInnerSize(MATCH_MIN_SIZE));
            if !maximized {
                let sz = self.prefs_store.match_size();
                ctx.send_viewport_cmd(ViewportCommand::InnerSize(vec2(sz[0], sz[1]) / self.zoom));
            }
        } else {
            if !maximized
                && !self.entered_match_maximized
                && let Some(sz) = current_sz
            {
                self.prefs_store.set_match_size_immediate([sz.x, sz.y]);
                self.save_prefs();
            }
            self.entered_match_maximized = false;
            ctx.send_viewport_cmd(ViewportCommand::MinInnerSize(SETUP_MIN_SIZE));
            if !maximized && let Some(sz) = self.saved_setup_size.take() {
                ctx.send_viewport_cmd(ViewportCommand::InnerSize(sz / self.zoom));
            }
        }
        self.match_view = enable;
        if enable {
            self.plan_store.on_enter_match_view(&self.session);
        }
    }

    pub(super) fn handle_card_click(
        &mut self,
        ctx: &egui::Context,
        i: usize,
        from_pointer: bool,
        pos: Option<egui::Pos2>,
        now: f64,
    ) -> bool {
        let repeat = if from_pointer && let Some(p) = pos {
            !self.session.line_is_repeatable(i)
                && self
                    .last_card_click
                    .is_some_and(|(t, prev)| now - t < 0.5 && prev.distance(p) < 4.0)
        } else {
            false
        };
        if repeat {
            return false;
        }
        let ok = self.copy(ctx, i, !from_pointer);
        if ok
            && from_pointer
            && let Some(p) = pos
        {
            self.last_card_click = Some((now, p));
        }
        ok
    }

    pub(super) fn copy(&mut self, ctx: &egui::Context, i: usize, from_keyboard: bool) -> bool {
        let Some(text) = self.session.line_text(i).map(str::to_string) else {
            return false;
        };
        if let Err(msg) = self.clipboard.write_text(&text) {
            self.set_status_notice(msg.to_string(), true, Instant::now());
            return false;
        }
        let now = ctx.input(|inp| inp.time);
        let eff = self.session.commit_copy(i, from_keyboard, now);
        self.plan_store
            .record_copy(&self.session, i, self.match_view);
        self.apply_session_effects(ctx, eff);
        true
    }

    fn top_bar(&mut self, ui: &mut Ui) {
        let avail_w = ui.available_width();
        let compact = self.match_view && avail_w < 960.0;
        let update_btn = (!self.match_view)
            .then(|| self.updater.top_button())
            .flatten();
        let tight_setup = !self.match_view && avail_w < 1060.0;
        let mut brand_right = 0.0f32;
        let mut leftmost_pill = f32::INFINITY;
        ui.horizontal_centered(|ui| {
            ui.add(
                egui::Image::new(&self.brand_tex)
                    .fit_to_exact_size(vec2(TOP_BAR_ICON_SIZE, TOP_BAR_ICON_SIZE)),
            );
            if !compact {
                ui.add_space(12.0);
                let mut title_job = egui::text::LayoutJob::default();
                for (word, col) in [("Nem ", INK), ("Blitz Caller", ORANGE)] {
                    let fmt = egui::TextFormat::simple(display(FONT_TITLE), col);
                    title_job.append(word, 0.0, fmt);
                }
                ui.label(title_job);
            }

            // Recessed #090909 tab-bar container (1px solid #2D2D2D) with #FF6A00 active indicator.
            let ultra_compact = self.match_view && avail_w < 460.0;
            ui.add_space(if ultra_compact {
                4.0
            } else if compact {
                6.0
            } else {
                14.0
            });
            let tab_font = if ultra_compact {
                semi(theme::FONT_META)
            } else if compact {
                semi(FONT_CONTROL)
            } else {
                semi(FONT_BODY)
            };
            let tab_w = if ultra_compact {
                40.0
            } else if compact {
                50.0
            } else {
                66.0
            };
            let tab_h = 32.0;
            let mut next_match_view: Option<bool> = None;
            let tab_well = Frame::new()
                .fill(WELL)
                .stroke(Stroke::new(1.0, BORDER))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::same(3))
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    ui.horizontal(|ui| {
                        for (label, is_match) in [("Setup", false), ("Match", true)] {
                            let active = self.match_view == is_match;
                            let (rect, resp) =
                                ui.allocate_exact_size(vec2(tab_w, tab_h), Sense::click());
                            let resp = resp
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .on_hover_text(format!(
                                    "Switch between Setup and Match view (M · {CMD_KEY_LABEL} +/- adjusts text size)"
                                ));
                            let p = ui.painter();
                            let r = CornerRadius::same(6);
                            if active {
                                p.rect_filled(rect, r, ORANGE_BG);
                                let bar = Rect::from_min_max(
                                    egui::pos2(rect.left() + 6.0, rect.bottom() - 2.0),
                                    egui::pos2(rect.right() - 6.0, rect.bottom()),
                                );
                                p.rect_filled(bar, CornerRadius::same(1), ORANGE);
                            } else if resp.hovered() {
                                p.rect_filled(rect, r, SURFACE_HI);
                            }
                            if resp.has_focus() {
                                p.rect_stroke(
                                    rect,
                                    r,
                                    Stroke::new(1.0, BORDER_HI),
                                    egui::StrokeKind::Inside,
                                );
                            }
                            let text_col = if active || resp.hovered() { INK } else { MUTED };
                            p.text(
                                rect.center(),
                                egui::Align2::CENTER_CENTER,
                                label,
                                tab_font.clone(),
                                text_col,
                            );
                            if resp.clicked() {
                                clear_focus(ui, resp.id);
                                next_match_view = Some(is_match);
                            }
                        }
                    });
                });
            brand_right = tab_well.response.rect.right();
            if let Some(enable) = next_match_view {
                let ctx = ui.ctx().clone();
                self.set_match_view(&ctx, enable);
            }

            if self.match_view {
                ui.add_space(if ultra_compact {
                    4.0
                } else if compact {
                    6.0
                } else {
                    12.0
                });
                let mut parts = vec![self.session.map().code().to_string()];
                if !self.session.team().is_empty() {
                    let s = self.session.team().summary();
                    if ultra_compact {
                        parts.push(format!("{}/{}/{}", s.healers, s.tanks, s.dps));
                    } else {
                        parts.push(format!("{}H {}T {}D", s.healers, s.tanks, s.dps));
                    }
                }
                let summary = parts.join(" · ");
                let badge_resp = status_badge(ui, &summary, TEXT);
                brand_right = badge_resp.rect.right();
            }

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = if compact || tight_setup { 5.0 } else { 8.0 };

                let on_top_label = if ultra_compact {
                    "Pin"
                } else if compact {
                    if self.on_top { "Pin: ON" } else { "Pin" }
                } else if tight_setup {
                    if self.on_top { "Pin: ON" } else { "Pin: off" }
                } else if self.on_top {
                    "On top: ON"
                } else {
                    "On top: off"
                };
                let pin_dot = if self.on_top { STATUS_GREEN } else { MUTED };
                let pin_min_w = if ultra_compact {
                    0.0
                } else if compact {
                    38.0
                } else if tight_setup {
                    54.0
                } else {
                    92.0
                };
                let pin_resp = ghost_dot_pill(
                    ui,
                    on_top_label,
                    Some(pin_dot),
                    self.on_top,
                    ultra_compact || tight_setup,
                    pin_min_w,
                )
                .on_hover_text("Keep window above WoW (always on top)");
                leftmost_pill = leftmost_pill.min(pin_resp.rect.left());
                if pin_resp.clicked() {
                    clear_focus(ui, pin_resp.id);
                    self.on_top = !self.on_top;
                    let level = if self.on_top {
                        WindowLevel::AlwaysOnTop
                    } else {
                        WindowLevel::Normal
                    };
                    ui.ctx()
                        .send_viewport_cmd(ViewportCommand::WindowLevel(level));
                    self.save_prefs();
                }

                let chat_label = if compact || tight_setup {
                    self.session.prefix().label().to_string()
                } else {
                    format!("Chat: {}", self.session.prefix().label())
                };
                let chat_min_w = if ultra_compact {
                    34.0
                } else if compact {
                    36.0
                } else if tight_setup {
                    38.0
                } else {
                    82.0
                };
                let chat_resp = pill(
                    ui,
                    &chat_label,
                    self.session.prefix() != Prefix::Bg,
                    ACCENT,
                    chat_min_w,
                )
                .on_hover_text(format!(
                    "Click to cycle chat prefix (/bg, /i, /p, /ra, none); resets copied markers ({CMD_KEY_LABEL}+Z undoes). Right-click for /bg."
                ));
                leftmost_pill = leftmost_pill.min(chat_resp.rect.left());
                if chat_resp.clicked() {
                    clear_focus(ui, chat_resp.id);
                    let ctx = ui.ctx().clone();
                    let eff = self.session.cycle_prefix(self.match_view);
                    self.apply_session_effects(&ctx, eff);
                } else if chat_resp.secondary_clicked() {
                    clear_focus(ui, chat_resp.id);
                    let ctx = ui.ctx().clone();
                    let eff = self.session.reset_prefix(self.match_view);
                    self.apply_session_effects(&ctx, eff);
                }

                let (div, _) = ui.allocate_exact_size(vec2(1.0, 20.0), Sense::hover());
                ui.painter().rect_filled(div, CornerRadius::ZERO, ROW_LINE);

                let can_reset = self.session.can_reset_match();
                let new_label = if compact || tight_setup {
                    "New"
                } else {
                    "New match"
                };
                let new_min_w = if ultra_compact {
                    36.0
                } else if compact {
                    38.0
                } else if tight_setup {
                    44.0
                } else {
                    86.0
                };
                let new_resp = action_pill(ui, new_label, can_reset, new_min_w).on_hover_text(
                    format!(
                        "Clear team and copied state for the next queue ({CMD_KEY_LABEL}+N · {CMD_KEY_LABEL}+Z restores)"
                    ),
                );
                leftmost_pill = leftmost_pill.min(new_resp.rect.left());
                if new_resp.clicked() {
                    clear_focus(ui, new_resp.id);
                    let ctx = ui.ctx().clone();
                    let eff = self.session.new_match(self.match_view);
                    self.apply_session_effects(&ctx, eff);
                }

                if !compact {
                    let paste_lbl = if tight_setup { "Paste" } else { "Paste comp" };
                    let paste_resp = action_pill(
                        ui,
                        paste_lbl,
                        true,
                        if tight_setup { 50.0 } else { 84.0 },
                    )
                    .on_hover_text(format!(
                        "Import an NBC1 comp string from clipboard ({CMD_KEY_LABEL}+V)"
                    ));
                    leftmost_pill = leftmost_pill.min(paste_resp.rect.left());
                    if paste_resp.clicked() {
                        clear_focus(ui, paste_resp.id);
                        self.try_import_clipboard_manual();
                    }

                    let (div2, _) = ui.allocate_exact_size(vec2(1.0, 20.0), Sense::hover());
                    ui.painter().rect_filled(div2, CornerRadius::ZERO, ROW_LINE);

                    let watch_on = self.clipboard.is_watch_enabled();
                    let watch_lbl = if watch_on { "Watch: ON" } else { "Watch: off" };
                    let watch_dot = if watch_on { STATUS_GREEN } else { MUTED };
                    let w_resp = ghost_dot_pill(
                        ui,
                        watch_lbl,
                        Some(watch_dot),
                        watch_on,
                        tight_setup,
                        if tight_setup { 72.0 } else { 88.0 },
                    )
                    .on_hover_text("Auto-import NBC1 comp strings copied from NemBlitzBridge in WoW");
                    leftmost_pill = leftmost_pill.min(w_resp.rect.left());
                    if w_resp.clicked() {
                        clear_focus(ui, w_resp.id);
                        self.clipboard.set_watch_enabled(!watch_on);
                        self.save_prefs();
                    }

                    if !self.match_view {
                        let bridge_resp = bridge_top_pill(
                            ui,
                            self.bridge.status(),
                            self.bridge.drawer_open(),
                            self.bridge.banner_dismissed(),
                        );
                        leftmost_pill = leftmost_pill.min(bridge_resp.rect.left());
                        if bridge_resp.clicked() {
                            clear_focus(ui, bridge_resp.id);
                            self.bridge.toggle_drawer();
                        }

                        if let Some(btn) = update_btn {
                            let upd_resp = update_top_pill(ui, &btn);
                            leftmost_pill = leftmost_pill.min(upd_resp.rect.left());
                            if let Some((_, _, painted)) = &mut self.pending_staged_install
                                && !*painted
                            {
                                *painted = true;
                                ui.ctx().request_repaint();
                            }
                            if btn.enabled && upd_resp.clicked() {
                                clear_focus(ui, upd_resp.id);
                                let ctx = ui.ctx().clone();
                                let wake_ctx = ctx.clone();
                                if self
                                    .updater
                                    .trigger_top_action(move || wake_ctx.request_repaint())
                                {
                                    let _ = self.queue_staged_update(&ctx);
                                }
                            }
                        }
                    }
                }
            });
        });
        #[cfg(test)]
        {
            self.metrics.top_bar_gap =
                (leftmost_pill.is_finite()).then_some(leftmost_pill - brand_right);
        }
        let _ = (brand_right, leftmost_pill);
    }

    fn render_frame(&mut self, ui: &mut Ui) -> (Option<Rect>, Option<Rect>, Rect) {
        #[cfg(test)]
        self.metrics.reset_frame();
        self.had_focus_at_frame_start = ui.ctx().memory(|m| m.focused().is_some());

        // Run any queued staged update now that its `"Installing..."` frame has painted.
        if let Some((info, staged)) = self.take_painted_staged_install() {
            let ctx = ui.ctx().clone();
            let _ = self.finish_queued_staged_update(&ctx, info, staged);
        }

        // Poll background update-check and WoW folder cold-start detection events.
        self.updater.poll();
        if self.match_view {
            self.updater.clear_auto_install_ready();
        } else if self.updater.take_auto_install_ready() {
            let ctx = ui.ctx().clone();
            let _ = self.queue_staged_update(&ctx);
        }
        self.bridge.poll();
        if self.updater.is_busy() || self.bridge.is_detecting() {
            ui.ctx().request_repaint_after(Duration::from_millis(100));
        }

        // Apply pending MinInnerSize on the frame after zoom_factor changed.
        if self.pending_min_size {
            self.pending_min_size = false;
            let min_sz = if self.match_view {
                MATCH_MIN_SIZE
            } else {
                SETUP_MIN_SIZE
            };
            ui.ctx()
                .send_viewport_cmd(ViewportCommand::MinInnerSize(min_sz));
        }

        // Persist Match view size dynamically, debounced ~500ms after the last size change.
        let now_instant = Instant::now();
        let cur_prefs = self.current_prefs();
        self.prefs_store
            .flush_pending_match_size_save(now_instant, &cur_prefs);
        if self.match_view && self.prefs_store.is_enabled() {
            let (maximized, cur_sz, pointer_down) = ui.ctx().input(|i| {
                (
                    i.viewport().maximized.unwrap_or(false),
                    i.viewport().inner_rect.map(|r| r.size()),
                    i.pointer.any_down(),
                )
            });
            if !maximized
                && !pointer_down
                && let Some(sz) = cur_sz
            {
                if self.entered_match_maximized {
                    self.entered_match_maximized = false;
                    let saved = self.prefs_store.match_size();
                    ui.ctx().send_viewport_cmd(ViewportCommand::InnerSize(
                        vec2(saved[0], saved[1]) / self.zoom,
                    ));
                } else {
                    let unzoomed = sz * self.zoom;
                    self.prefs_store
                        .schedule_match_size_save([unzoomed.x, unzoomed.y], now_instant);
                }
            }
        }
        if let Some(rem) = self.prefs_store.pending_save_remaining(now_instant) {
            ui.ctx().request_repaint_after(rem);
        }

        // Global hotkeys: Ctrl+Z undo, Ctrl+N new match, Ctrl+V paste comp, M match view, Ctrl+/-/0 zoom.
        let text_editing = ui.ctx().egui_wants_keyboard_input();
        let (do_undo, do_new, do_match_toggle, zoom_delta, pasted_text) = ui.ctx().input(|i| {
            let mut undo = false;
            let mut new_m = false;
            let mut match_t = false;
            let mut zd = 0i8;
            let mut pasted: Option<String> = None;
            for ev in &i.events {
                match ev {
                    Event::Paste(s) if !text_editing => pasted = Some(s.clone()),
                    Event::Key {
                        key,
                        pressed: true,
                        repeat: false,
                        modifiers,
                        ..
                    } => {
                        if modifiers.command {
                            match key {
                                Key::Z if !modifiers.shift && !modifiers.alt && !text_editing => {
                                    undo = true
                                }
                                Key::N if !modifiers.shift && !modifiers.alt => new_m = true,
                                Key::Plus | Key::Equals => zd = 1,
                                Key::Minus => zd = -1,
                                Key::Num0 => zd = 2,
                                _ => {}
                            }
                        } else if !modifiers.any() && !text_editing && *key == Key::M {
                            match_t = true;
                        }
                    }
                    _ => {}
                }
            }
            (undo, new_m, match_t, zd, pasted)
        });
        if let Some(txt) = pasted_text {
            self.try_import_text(&txt);
        }
        if do_undo && self.session.can_undo(self.match_view) {
            let ctx = ui.ctx().clone();
            let eff = self.session.undo(self.match_view);
            self.apply_session_effects(&ctx, eff);
        }
        if do_new && self.session.can_reset_match() {
            let ctx = ui.ctx().clone();
            let eff = self.session.new_match(self.match_view);
            self.apply_session_effects(&ctx, eff);
        }
        if do_match_toggle {
            let ctx = ui.ctx().clone();
            self.set_match_view(&ctx, !self.match_view);
        }
        if zoom_delta != 0 {
            let win_sz = ui.ctx().input(|i| {
                i.viewport().inner_rect.map_or(
                    if self.match_view {
                        vec2(MATCH_DEFAULT_SIZE[0], MATCH_DEFAULT_SIZE[1])
                    } else {
                        vec2(1180.0, 760.0)
                    },
                    |r| r.size(),
                )
            }) * self.zoom;
            let min_sz = if self.match_view {
                MATCH_MIN_SIZE
            } else {
                SETUP_MIN_SIZE
            };
            let max_z = (win_sz.x / min_sz.x)
                .min(win_sz.y / min_sz.y)
                .clamp(1.0, 1.25);
            let new_zoom = match zoom_delta {
                1 => (self.zoom + 0.1).min(max_z),
                -1 => (self.zoom - 0.1).max(0.9),
                _ => 1.0,
            };
            if (new_zoom - self.zoom).abs() > 0.005 {
                self.zoom = new_zoom;
                ui.ctx().set_zoom_factor(self.zoom);
                self.pending_min_size = true;
                self.save_prefs();
            }
        }

        let top_resp = egui::Panel::top("top")
            .exact_size(TOP_BAR_HEIGHT)
            .frame(
                Frame::new()
                    .fill(RAIL)
                    .inner_margin(Margin::symmetric(16, 6)),
            )
            .show(ui, |ui| self.top_bar(ui));
        let r = top_resp.response.rect;
        ui.painter().line_segment(
            [
                egui::pos2(r.left(), r.bottom() - 0.5),
                egui::pos2(r.right(), r.bottom() - 0.5),
            ],
            Stroke::new(1.0, BORDER),
        );

        let update_drawer_rect = None;

        let mut bridge_drawer_rect = None;
        if !self.match_view && self.bridge.drawer_open() {
            let drawer_resp = egui::Panel::top("bridge_drawer")
                .frame(
                    Frame::new()
                        .fill(RAIL)
                        .inner_margin(Margin::symmetric(14, 6)),
                )
                .show(ui, |ui| self.bridge_drawer(ui));
            let dr = drawer_resp.response.rect;
            bridge_drawer_rect = Some(dr);
            ui.painter().line_segment(
                [
                    egui::pos2(dr.left(), dr.bottom() - 0.5),
                    egui::pos2(dr.right(), dr.bottom() - 0.5),
                ],
                Stroke::new(1.0, BORDER),
            );
        }

        if !self.match_view {
            let narrow_setup = ui.available_width() < 1060.0;
            let panel_pad = if narrow_setup { 12 } else { 16 };
            let _maps_resp = egui::Panel::left("maps")
                .exact_size(232.0)
                .resizable(false)
                .frame(Frame::new().fill(BG).inner_margin(Margin {
                    left: 12,
                    right: 6,
                    top: 12,
                    bottom: 12,
                }))
                .show(ui, |ui| {
                    Frame::new()
                        .fill(RAIL)
                        .stroke(Stroke::new(1.0, BORDER))
                        .corner_radius(CornerRadius::same(PANEL_RADIUS))
                        .inner_margin(Margin::same(12))
                        .show(ui, |ui| {
                            egui::ScrollArea::vertical()
                                .id_salt("map_scroll")
                                .auto_shrink([false, false])
                                .show(ui, |ui| {
                                    ui.spacing_mut().item_spacing.y = 6.0;
                                    self.map_list(ui);
                                });
                        });
                });

            let team_w = if narrow_setup { 434.0 } else { 496.0 };
            let mut team_sa_metrics: Option<(Vec2, Vec2)> = None;
            let team_resp = egui::Panel::left("team")
                .exact_size(team_w)
                .resizable(false)
                .frame(Frame::new().fill(BG).inner_margin(Margin {
                    left: 6,
                    right: 6,
                    top: 12,
                    bottom: 12,
                }))
                .show(ui, |ui| {
                    Frame::new()
                        .fill(SURFACE)
                        .stroke(Stroke::new(1.0, BORDER))
                        .corner_radius(CornerRadius::same(PANEL_RADIUS))
                        .inner_margin(Margin::same(panel_pad))
                        .show(ui, |ui| {
                            let panel_h = ui.available_height();
                            let sa_out = egui::ScrollArea::vertical()
                                .id_salt("team_scroll")
                                .auto_shrink([false, false])
                                .show(ui, |ui| {
                                    ui.spacing_mut().item_spacing.y = 5.0;
                                    self.team_builder(ui, panel_h);
                                });
                            team_sa_metrics = Some((sa_out.content_size, sa_out.inner_rect.size()));
                        });
                });
            let tr = team_resp.response.rect;
            #[cfg(test)]
            {
                self.metrics.setup_team_panel_rect = Some(tr);
                if let Some((content_sz, viewport_sz)) = team_sa_metrics {
                    self.metrics.setup_team_content_size = Some(content_sz);
                    self.metrics.setup_team_viewport_size = Some(viewport_sz);
                }
            }
            let _ = (tr, team_sa_metrics);
        }

        let central_outer = if self.match_view {
            Margin::same(10)
        } else {
            Margin {
                left: 6,
                right: 12,
                top: 12,
                bottom: 12,
            }
        };
        let central_inner = if self.match_view { 12 } else { 16 };
        let central_resp = egui::CentralPanel::default()
            .frame(Frame::new().fill(BG).inner_margin(central_outer))
            .show(ui, |ui| {
                Frame::new()
                    .fill(SURFACE)
                    .stroke(Stroke::new(1.0, BORDER))
                    .corner_radius(CornerRadius::same(PANEL_RADIUS))
                    .inner_margin(Margin::same(central_inner))
                    .show(ui, |ui| self.strategy(ui));
            });

        (
            update_drawer_rect,
            bridge_drawer_rect,
            central_resp.response.rect,
        )
    }
}

impl eframe::App for BlitzApp {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let now = Instant::now();
        self.poll_auto_watch(ctx, now);
        let prefs = self.current_prefs();
        self.prefs_store.flush_pending_match_size_save(now, &prefs);
    }

    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let _ = self.render_frame(ui);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        let prefs = self.current_prefs();
        self.prefs_store.flush_pending_match_size_save_now(&prefs);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bridge_installer::{BridgeNotice, BridgeStatus};
    use crate::clipboard::test_support::{FakeClipState, FakeClipboard};
    use crate::updater::{self, UpdaterState};
    use eframe::egui::Color32;
    use std::cell::RefCell;
    use std::path::PathBuf;
    use std::rc::Rc;

    fn test_app_with_clip(
        map: Map,
        side: Side,
    ) -> (egui::Context, BlitzApp, Rc<RefCell<FakeClipState>>) {
        let ctx = egui::Context::default();
        let mut team = Team::new();
        for id in [8u8, 5, 9, 27, 32, 38, 17, 13] {
            team.add(id);
        }
        let session = MatchSession::new(map, side, team, Prefix::Bg, None, Vec::new());
        let brand_tex = ctx.load_texture(
            "test_icon",
            ColorImage::new([1, 1], vec![Color32::TRANSPARENT]),
            TextureOptions::NEAREST,
        );
        let clip_state = Rc::new(RefCell::new(FakeClipState {
            seq: Some(1),
            ..Default::default()
        }));
        let clipboard = ClipboardMonitor::with_backend(
            false,
            false,
            Box::new(FakeClipboard(Rc::clone(&clip_state))),
        );
        let app = BlitzApp {
            session,
            on_top: false,
            clipboard,
            status_notice: None,
            prefs_store: PrefsStore::disabled(),
            plan_store: PlanStore::disabled(),
            match_view: false,
            quick_dock_open: true,
            custom_editor_open: false,
            custom_draft: String::new(),
            saved_setup_size: None,
            entered_match_maximized: false,
            zoom: 1.0,
            metrics: LayoutMetrics::default(),
            force_hover_slots_for_test: false,
            last_card_click: None,
            last_full_spec_click: None,
            scroll_to_next: None,
            pending_realign: false,
            was_mid_first: false,
            reset_scroll: false,
            pending_min_size: false,
            defer_collapse: false,
            held_open: HashSet::new(),
            had_focus_at_frame_start: false,
            brand_tex,
            bridge: BridgeController::disabled(),
            updater: UpdaterController::new(),
            pending_staged_install: None,
        };
        (ctx, app, clip_state)
    }

    fn test_app(map: Map, side: Side) -> (egui::Context, BlitzApp) {
        let (ctx, app, _) = test_app_with_clip(map, side);
        (ctx, app)
    }

    fn run_setup_frame(
        ctx: &egui::Context,
        app: &mut BlitzApp,
        size: Vec2,
    ) -> (Option<Rect>, Option<Rect>, Rect) {
        let mut rects = (None, None, Rect::NOTHING);
        for _ in 0..2 {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, size)),
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| {
                rects = app.render_frame(ui);
            });
            out.textures_delta.clear();
        }
        rects
    }

    fn sample_release_info() -> updater::ReleaseInfo {
        updater::ReleaseInfo {
            version: "0.4.2".to_string(),
            summary: Some(
                "Compact drawer layout fix and bridge status indicator polish.".to_string(),
            ),
            release_url: "https://github.com/Nemreaper/Nem-Blitz-Caller/releases/tag/v0.4.2"
                .to_string(),
            assets: Vec::new(),
        }
    }

    /// Returns the production code slice of a Rust source file before its top-level
    /// `#[cfg(test)] mod ...` block, or the entire file when no embedded test module exists.
    fn production_slice(src: &str) -> &str {
        let mut offset = 0usize;
        let mut lines = src.split_inclusive('\n').peekable();
        while let Some(line) = lines.next() {
            let trimmed = line.trim_end_matches(['\r', '\n']);
            if trimmed == "#[cfg(test)]"
                && let Some(next_line) = lines.peek()
            {
                let next_trimmed = next_line.trim_end_matches(['\r', '\n']);
                if next_trimmed.starts_with("mod ") {
                    return &src[..offset];
                }
            }
            offset += line.len();
        }
        src
    }

    /// Scans a source file's production code (ignoring comments and any trailing `#[cfg(test)] mod`)
    /// for glyphs known to render as missing-glyph tofu boxes on default Windows/egui fonts.
    fn find_forbidden_ui_glyph(name: &str, src: &str) -> Option<(usize, char, String)> {
        const FORBIDDEN: &[char] = &[
            '\u{2713}', '\u{2714}', '\u{2717}', '\u{2715}', '\u{2197}', '\u{2192}',
        ];
        let prod = production_slice(src);
        assert!(!prod.is_empty(), "{name} produced empty production slice");
        for (idx, line) in prod.lines().enumerate() {
            let trimmed = line.trim_start();
            if trimmed.starts_with("//") {
                continue;
            }
            for &ch in FORBIDDEN {
                if line.contains(ch) {
                    return Some((idx + 1, ch, trimmed.to_string()));
                }
            }
        }
        None
    }

    #[test]
    fn forbidden_glyph_guard_rejects_injected_glyph_with_and_without_test_mod() {
        // File WITHOUT an embedded #[cfg(test)] mod: injected glyph in production triggers hit.
        let no_test_mod = "pub fn label() -> &'static str { \"Done \u{2713}\" }\n";
        let hit = find_forbidden_ui_glyph("synthetic_no_test.rs", no_test_mod);
        assert_eq!(hit.map(|(line, ch, _)| (line, ch)), Some((1, '\u{2713}')));

        // File WITH an embedded #[cfg(test)] mod: production hit is caught, test-mod glyph is ignored.
        let with_test_mod_hit = "pub fn label() -> &'static str { \"Go \u{2192} mid\" }\n\n#[cfg(test)]\nmod tests {}\n";
        let hit2 = find_forbidden_ui_glyph("synthetic_with_test.rs", with_test_mod_hit);
        assert_eq!(hit2.map(|(line, ch, _)| (line, ch)), Some((1, '\u{2192}')));

        let only_in_test_mod = "pub fn ok() -> &'static str { \"Clean\" }\n// comment \u{2713}\n#[cfg(test)]\nmod tests {\n    const X: char = '\u{2717}';\n}\n";
        assert_eq!(
            find_forbidden_ui_glyph("synthetic_clean.rs", only_in_test_mod),
            None
        );
    }

    #[test]
    fn ui_and_updater_contain_no_unsupported_symbol_glyphs() {
        for (name, src) in [
            ("src/ui/mod.rs", include_str!("mod.rs")),
            ("src/ui/setup.rs", include_str!("setup.rs")),
            ("src/ui/strategy.rs", include_str!("strategy.rs")),
            ("src/ui/drawers.rs", include_str!("drawers.rs")),
            ("src/ui/widgets.rs", include_str!("widgets.rs")),
            ("src/session.rs", include_str!("../session.rs")),
            ("src/clipboard.rs", include_str!("../clipboard.rs")),
            ("src/prefs.rs", include_str!("../prefs.rs")),
            (
                "src/bridge_installer.rs",
                include_str!("../bridge_installer.rs"),
            ),
            ("src/updater.rs", include_str!("../updater.rs")),
            ("src/self_update.rs", include_str!("../self_update.rs")),
            ("src/comp.rs", include_str!("../comp.rs")),
        ] {
            if let Some((line_no, ch, trimmed)) = find_forbidden_ui_glyph(name, src) {
                panic!(
                    "{name}:{line_no} contains forbidden UI glyph U+{:04X}: {trimmed}",
                    ch as u32
                );
            }
        }
    }

    #[test]
    fn new_match_from_match_view_ctrl_z_restores_match_view() {
        let (ctx, mut app) = test_app(Map::Eots, Side::Horde);
        theme::install(&ctx);
        app.match_view = true;
        assert!(app.copy(&ctx, 0, true));
        assert!(app.session.copied()[0]);

        let send_cmd_key = |ctx: &egui::Context, app: &mut BlitzApp, key: Key, size: Vec2| {
            let mut input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, size)),
                ..Default::default()
            };
            input.events.push(Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::COMMAND,
            });
            let mut out = ctx.run_ui(input, |ui| {
                let _ = app.render_frame(ui);
            });
            out.textures_delta.clear();
        };

        send_cmd_key(&ctx, &mut app, Key::N, MATCH_MIN_SIZE);
        assert!(
            !app.match_view,
            "New match from Match view should return to Setup view"
        );
        assert!(app.session.team().is_empty());

        send_cmd_key(&ctx, &mut app, Key::Z, SETUP_MIN_SIZE);
        assert!(
            app.match_view,
            "Undo after New match from Match view must restore Match view"
        );
        assert_eq!(app.session.map(), Map::Eots);
        assert_eq!(app.session.side(), Side::Horde);
        assert_eq!(app.session.team().len(), 8);
        assert!(app.session.copied()[0]);
    }

    #[test]
    fn on_exit_flushes_pending_debounced_match_size_immediately() {
        let dir = std::env::temp_dir().join(format!(
            "nbc_ui_on_exit_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let prefs_path = dir.join("prefs.txt");

        let (_ctx, mut app) = test_app(Map::Eots, Side::Alliance);
        let (_, store) = PrefsStore::open(prefs_path.clone());
        app.prefs_store = store;

        let t0 = Instant::now();
        assert!(app.prefs_store.schedule_match_size_save([612.0, 734.0], t0));
        assert!(!prefs_path.exists());

        eframe::App::on_exit(&mut app, None);
        assert!(app.prefs_store.pending_save_remaining(t0).is_none());
        let saved_raw = std::fs::read_to_string(&prefs_path).expect("on_exit must write prefs.txt");
        assert_eq!(Prefs::parse(&saved_raw).match_size, [612.0, 734.0]);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn f6_unplugged_addons_dir_is_preserved_across_prefs_saves() {
        let dir = std::env::temp_dir().join(format!(
            "nbc_f6_unplugged_addons_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let prefs_path = dir.join("prefs.txt");
        let unplugged_addons = dir
            .join("ExternalDriveWoW")
            .join("_retail_")
            .join("Interface")
            .join("AddOns");

        let (_ctx, mut app) = test_app(Map::Eots, Side::Alliance);
        let (_, store) = PrefsStore::open(prefs_path.clone());
        app.prefs_store = store;
        app.bridge = BridgeController::new_with_deps(
            Some(unplugged_addons.clone()),
            false,
            || None,
            || {},
            Box::new(|_| None),
        );
        let deadline = Instant::now() + Duration::from_secs(2);
        while app.bridge.is_detecting() && Instant::now() < deadline {
            app.bridge.poll();
            std::thread::sleep(Duration::from_millis(5));
        }

        app.on_top = true;
        app.save_prefs();
        let reloaded = Prefs::load_from(&prefs_path);
        assert!(reloaded.on_top);
        assert_eq!(
            reloaded.addons_dir,
            Some(unplugged_addons.clone()),
            "temporarily unavailable AddOns path must not be deleted on prefs save"
        );

        std::fs::create_dir_all(unplugged_addons.parent().unwrap().parent().unwrap()).unwrap();
        app.bridge.refresh_status();
        assert_eq!(
            app.bridge.active_addons_dir(),
            Some(unplugged_addons.as_path())
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn bridge_drawer_layout_is_compact_at_960x620() {
        let (ctx, mut app) = test_app(Map::Eots, Side::Alliance);
        theme::install(&ctx);
        let custom_dir = Some(PathBuf::from(
            r"C:\Program Files (x86)\World of Warcraft\_retail_\Interface\AddOns",
        ));

        let statuses = [
            (BridgeStatus::NotInstalled, None),
            (
                BridgeStatus::Installed {
                    version: "1.0.0".to_string(),
                },
                Some(BridgeNotice::Installed),
            ),
            (
                BridgeStatus::UpdateAvailable {
                    installed: "0.9.0".to_string(),
                    bundled: "1.0.0".to_string(),
                },
                None,
            ),
            (
                BridgeStatus::Newer {
                    installed: "9.9.9".to_string(),
                    bundled: "1.0.0".to_string(),
                },
                None,
            ),
        ];

        for (status, notice) in statuses {
            app.bridge
                .set_test_state(status, notice, true, custom_dir.clone());
            let (upd_rect, bridge_rect, content_rect) =
                run_setup_frame(&ctx, &mut app, SETUP_MIN_SIZE);
            assert!(upd_rect.is_none());
            let br = bridge_rect.expect("bridge drawer should render");
            assert!(br.height() > 24.0 && br.height() < 150.0);
            assert!(content_rect.height() > 300.0);
        }
    }

    #[test]
    fn stationary_update_button_renders_in_top_bar_without_drawer_across_all_states_at_960x620() {
        let (ctx, mut app) = test_app(Map::Eots, Side::Alliance);
        theme::install(&ctx);
        let info = sample_release_info();
        let staged = crate::self_update::StagedUpdate {
            version: info.version.clone(),
            sha256_hex: "a".repeat(64),
            zip_path: PathBuf::from("staged.zip"),
            staging_dir: PathBuf::from("staging"),
            install_target: PathBuf::from("NemBlitzCaller.exe"),
            companions_to_swap: Vec::new(),
        };

        let states: Vec<(&str, UpdaterState)> = vec![
            ("Available", UpdaterState::Available(info.clone())),
            (
                "Downloading-known",
                UpdaterState::Downloading {
                    info: info.clone(),
                    progress: crate::self_update::DownloadProgress {
                        downloaded_bytes: 2 * 1024 * 1024,
                        total_bytes: Some(5 * 1024 * 1024),
                    },
                },
            ),
            (
                "Downloading-indeterminate",
                UpdaterState::Downloading {
                    info: info.clone(),
                    progress: crate::self_update::DownloadProgress {
                        downloaded_bytes: 1024 * 1024,
                        total_bytes: None,
                    },
                },
            ),
            ("Verifying", UpdaterState::Verifying { info: info.clone() }),
            (
                "ReadyToInstall",
                UpdaterState::ReadyToInstall {
                    info: info.clone(),
                    staged,
                },
            ),
            (
                "Installing",
                UpdaterState::Installing { info: info.clone() },
            ),
            (
                "Error",
                UpdaterState::Error {
                    message: updater::MSG_CHECK_FAILED.to_string(),
                    retry: updater::ErrorRetry::Check,
                },
            ),
            (
                "RollbackFailed",
                UpdaterState::Error {
                    message: crate::self_update::SelfUpdateError::RollbackFailed {
                        backup_path: PathBuf::from(r"C:\Tools\NemBlitzCaller.exe.old"),
                        target_path: PathBuf::from(r"C:\Tools\NemBlitzCaller.exe"),
                        cause: "access denied".to_string(),
                        additional_failures: Vec::new(),
                    }
                    .user_message(),
                    retry: updater::ErrorRetry::None,
                },
            ),
        ];

        for (name, st) in states {
            app.updater.set_test_state(st);
            let (upd_rect, bridge_rect, content_rect) =
                run_setup_frame(&ctx, &mut app, SETUP_MIN_SIZE);
            assert!(
                upd_rect.is_none(),
                "no update dropdown/drawer should render in {name}"
            );
            assert!(bridge_rect.is_none());
            assert!(content_rect.height() > 300.0);
            let gap = app
                .metrics
                .top_bar_gap
                .unwrap_or_else(|| panic!("top bar should record gap in {name}"));
            assert!(
                gap >= 8.0,
                "stationary update button collided in top bar at 960px in {name} (gap={gap:.1}px)"
            );
        }

        // Verify Bridge drawer + stationary update button coexist cleanly at 960x620.
        app.bridge.set_test_state(
            BridgeStatus::Installed {
                version: "1.0.0".to_string(),
            },
            None,
            true,
            None,
        );
        app.updater
            .set_test_state(UpdaterState::Available(sample_release_info()));
        let (upd_rect, bridge_rect, content_rect) = run_setup_frame(&ctx, &mut app, SETUP_MIN_SIZE);
        assert!(upd_rect.is_none());
        let br = bridge_rect.expect("bridge drawer should render");
        assert!(br.height() > 24.0 && br.height() < 150.0);
        assert!(content_rect.height() > 300.0);
        assert!(
            br.bottom() <= content_rect.top() + 1.0,
            "bridge drawer overlaps content"
        );

        // Extreme SemVer tag must stay compact and never cause top-bar overlap at 960x620.
        app.bridge
            .set_test_state(BridgeStatus::NotInstalled, None, false, None);
        app.updater
            .set_test_state(UpdaterState::Available(updater::ReleaseInfo {
                version: format!("{}.{}.{}", u64::MAX, u64::MAX, u64::MAX),
                summary: None,
                release_url: "https://github.com/Nemreaper/Nem-Blitz-Caller/releases/latest"
                    .to_string(),
                assets: Vec::new(),
            }));
        let _ = run_setup_frame(&ctx, &mut app, SETUP_MIN_SIZE);
        let extreme_gap = app
            .metrics
            .top_bar_gap
            .expect("top bar gap for extreme tag");
        assert!(
            extreme_gap >= 8.0,
            "extreme SemVer tag overflowed top bar at 960px (gap={extreme_gap:.1}px)"
        );
    }

    #[test]
    fn deferred_install_paints_installing_frame_before_executing_swap() {
        let (ctx, mut app) = test_app(Map::Eots, Side::Alliance);
        theme::install(&ctx);
        let info = sample_release_info();
        let staged = crate::self_update::StagedUpdate {
            version: info.version.clone(),
            sha256_hex: "a".repeat(64),
            zip_path: PathBuf::from("staged.zip"),
            staging_dir: PathBuf::from("staging"),
            install_target: PathBuf::from("NemBlitzCaller.exe"),
            companions_to_swap: Vec::new(),
        };
        app.updater.set_test_state(UpdaterState::ReadyToInstall {
            info: info.clone(),
            staged: staged.clone(),
        });

        assert!(app.queue_staged_update(&ctx));
        assert!(app.updater.install_in_progress());
        assert!(matches!(
            app.updater.state(),
            UpdaterState::Installing { .. }
        ));
        assert_eq!(
            app.updater.top_button().map(|b| (b.label, b.enabled)),
            Some(("Installing...".to_string(), false))
        );
        // Before any frame paints "Installing...", swap must NOT be ready to execute yet.
        assert!(app.take_painted_staged_install().is_none());

        // Painting one frame renders "Installing..." and flips the painted flag without swapping yet.
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, SETUP_MIN_SIZE)),
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| {
            let _ = app.render_frame(ui);
        });
        out.textures_delta.clear();
        assert!(matches!(
            app.updater.state(),
            UpdaterState::Installing { .. }
        ));

        // On the next frame boundary, the painted staged update is ready for synchronous execution.
        let (queued_info, queued_staged) = app
            .take_painted_staged_install()
            .expect("staged install should be ready after Installing... painted");
        assert_eq!(queued_info, info);
        assert_eq!(queued_staged, staged);
        assert!(app.take_painted_staged_install().is_none());
    }

    #[test]
    fn failed_clipboard_write_leaves_copied_and_next_untouched_and_reports_busy() {
        let (ctx, mut app, clip) = test_app_with_clip(Map::Eots, Side::Alliance);
        clip.borrow_mut().fail_write = true;

        assert!(!app.copy(&ctx, 0, true));
        assert!(!app.session.copied()[0]);
        assert_eq!(app.session.next_opener_line(), Some(0));
        assert!(!app.session.is_flashing_any());
        assert!(app.session.active_last_clipboard().is_none());
        assert_eq!(
            app.status_notice
                .as_ref()
                .map(|(m, err, _)| (m.as_str(), *err)),
            Some(("Clipboard busy, try again", true))
        );

        clip.borrow_mut().fail_write = false;
        assert!(app.copy(&ctx, 0, true));
        assert!(app.session.copied()[0]);
        assert_ne!(app.session.next_opener_line(), Some(0));
        assert!(app.session.is_flashing_any());
        assert!(app.session.active_last_clipboard().is_some());
        assert!(app.status_notice.is_none());
    }

    #[test]
    fn manual_paste_reports_empty_invalid_and_busy_clipboard_while_watch_stays_quiet() {
        let (ctx, mut app, clip) = test_app_with_clip(Map::Eots, Side::Alliance);
        app.clipboard =
            ClipboardMonitor::with_backend(true, true, Box::new(FakeClipboard(Rc::clone(&clip))));

        {
            let mut st = clip.borrow_mut();
            st.seq = Some(10);
            st.text = Some("not a blitz export".to_string());
        }
        app.poll_auto_watch(&ctx, Instant::now());
        assert!(app.status_notice.is_none());

        assert!(!app.try_import_clipboard_manual());
        assert_eq!(
            app.status_notice
                .as_ref()
                .map(|(m, err, _)| (m.as_str(), *err)),
            Some(("No valid Blitz Bridge comp on clipboard", true))
        );

        clip.borrow_mut().text = None;
        assert!(!app.try_import_clipboard_manual());
        assert_eq!(
            app.status_notice
                .as_ref()
                .map(|(m, err, _)| (m.as_str(), *err)),
            Some((
                "Clipboard is empty — copy a comp from NemBlitzBridge first",
                true
            ))
        );

        clip.borrow_mut().fail_read = true;
        assert!(!app.try_import_clipboard_manual());
        assert_eq!(
            app.status_notice
                .as_ref()
                .map(|(m, err, _)| (m.as_str(), *err)),
            Some(("Clipboard busy, try again", true))
        );
    }

    #[test]
    fn failed_copy_click_does_not_suppress_immediate_retry_within_500ms() {
        let (ctx, mut app, clip) = test_app_with_clip(Map::Eots, Side::Alliance);
        let click_pos = egui::pos2(200.0, 200.0);

        clip.borrow_mut().fail_write = true;
        assert!(!app.handle_card_click(&ctx, 0, true, Some(click_pos), 10.0));
        assert!(!app.session.copied()[0]);
        assert!(app.last_card_click.is_none());

        clip.borrow_mut().fail_write = false;
        assert!(app.handle_card_click(&ctx, 0, true, Some(click_pos), 10.1));
        assert!(app.session.copied()[0]);
        assert!(app.last_card_click.is_some());

        assert!(!app.handle_card_click(&ctx, 0, true, Some(click_pos), 10.2));
    }

    #[test]
    fn shift_1_to_4_targets_all_four_custom_quick_calls_even_on_eots() {
        let (ctx, mut app, clip) = test_app_with_clip(Map::Eots, Side::Alliance);
        theme::install(&ctx);
        let long_first = format!("Peel healers {}", "now ".repeat(70))
            .trim()
            .to_string();
        app.session.set_custom_quick_for_test(vec![
            long_first,
            "Focus enemy FC".to_string(),
            "Watch stealth".to_string(),
            "Hold 2 towers".to_string(),
        ]);

        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, SETUP_MIN_SIZE)),
            events: vec![Event::Key {
                key: Key::Exclamationmark,
                physical_key: Some(Key::Num1),
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::SHIFT,
            }],
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| {
            let _ = app.render_frame(ui);
        });
        out.textures_delta.clear();
        assert!(
            clip.borrow()
                .written
                .last()
                .is_some_and(|s| s.starts_with("/bg Peel healers")),
            "US Shift+1 (logical Exclamationmark, physical Num1) must copy custom call 1"
        );

        for (slot, expected) in [
            (1, "/bg Focus enemy FC"),
            (2, "/bg Watch stealth"),
            (3, "/bg Hold 2 towers"),
        ] {
            let idx = app
                .session
                .custom_quick_line_index(slot)
                .expect("custom slot should resolve");
            assert!(app.copy(&ctx, idx, true));
            assert_eq!(
                clip.borrow().written.last().map(String::as_str),
                Some(expected)
            );
        }
    }

    #[test]
    fn top_bar_has_no_overlap_at_960px_with_bridge_and_update_pills() {
        let (ctx, mut app) = test_app(Map::Eots, Side::Alliance);
        theme::install(&ctx);
        app.bridge
            .set_test_state(BridgeStatus::NotInstalled, None, false, None);
        app.updater
            .set_test_state(UpdaterState::Available(sample_release_info()));

        let _ = run_setup_frame(&ctx, &mut app, SETUP_MIN_SIZE);
        let gap = app
            .metrics
            .top_bar_gap
            .expect("top bar should record title-to-pill gap");
        assert!(
            gap >= 8.0,
            "top bar pills collided at 960px (gap={gap:.1}px)"
        );
    }

    #[test]
    fn match_view_top_bar_has_no_overlap_across_narrow_mid_and_wide_widths() {
        for map in [Map::Dwg, Map::Eots] {
            for prefix in [Prefix::Bg, Prefix::None] {
                for on_top in [false, true] {
                    let (ctx, mut app) = test_app(map, Side::Alliance);
                    theme::install(&ctx);
                    app.match_view = true;
                    app.on_top = on_top;
                    while app.session.prefix() != prefix {
                        let _ = app.session.cycle_prefix(true);
                    }

                    for width in [
                        420.0, 520.0, 720.0, 748.0, 800.0, 900.0, 950.0, 960.0, 1000.0, 1200.0,
                    ] {
                        let _ = run_setup_frame(&ctx, &mut app, vec2(width, 620.0));
                        let gap = app
                            .metrics
                            .top_bar_gap
                            .expect("match view top bar should record gap");
                        assert!(
                            gap >= 4.0,
                            "Match view top bar overlapped at width {width}px ({map:?}, {prefix:?}, on_top={on_top}, gap = {gap:.1}px)"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn setup_view_spec_names_and_x2_counts_do_not_truncate_at_960_and_1180() {
        for size in [SETUP_MIN_SIZE, vec2(1180.0, 760.0)] {
            let (ctx, mut app) = test_app(Map::Eots, Side::Alliance);
            theme::install(&ctx);
            // Populate worst-case long spec names & x2 duplicates (Guardian Druid, Shadow Priest, Outlaw Rogue, Devourer DH).
            let mut team = Team::new();
            for id in [8u8, 8, 5, 5, 27, 27, 30, 32] {
                team.add(id);
            }
            app.session = MatchSession::new(
                Map::Eots,
                Side::Alliance,
                team,
                Prefix::Bg,
                None,
                Vec::new(),
            );
            let _ = run_setup_frame(&ctx, &mut app, size);
            assert!(
                app.metrics.setup_truncated_labels.is_empty(),
                "Truncated labels at {}x{}: {:?}",
                size.x,
                size.y,
                app.metrics.setup_truncated_labels
            );
        }
    }

    #[test]
    fn production_ui_typography_enforces_12px_floor_and_five_step_scale() {
        let files: &[(&str, &str)] = &[
            ("src/theme.rs", include_str!("../theme.rs")),
            ("src/ui/mod.rs", include_str!("mod.rs")),
            ("src/ui/setup.rs", include_str!("setup.rs")),
            ("src/ui/strategy.rs", include_str!("strategy.rs")),
            ("src/ui/widgets.rs", include_str!("widgets.rs")),
            ("src/ui/drawers.rs", include_str!("drawers.rs")),
        ];
        const CALLERS: &[&str] = &[
            "font(",
            "font_bold(",
            "body(",
            "semi(",
            "display(",
            "mono(",
            "monob(",
            "FontId::new(",
        ];
        const ALLOWED: &[f32] = &[12.0, 13.0, 14.0, 16.0, 20.0];

        let mut violations = Vec::new();
        for &(name, src) in files {
            let prod = production_slice(src);
            for caller in CALLERS {
                let mut search_from = 0usize;
                while let Some(pos) = prod[search_from..].find(caller) {
                    let abs_pos = search_from + pos;
                    let line_start = prod[..abs_pos].rfind('\n').map_or(0, |i| i + 1);
                    let line_prefix = prod[line_start..abs_pos].trim_start();
                    if line_prefix.starts_with("//") {
                        search_from = abs_pos + caller.len();
                        continue;
                    }
                    let arg_start = abs_pos + caller.len();
                    let mut depth = 1usize;
                    let mut arg_end = arg_start;
                    for (off, ch) in prod[arg_start..].char_indices() {
                        match ch {
                            '(' => depth += 1,
                            ')' => {
                                depth -= 1;
                                if depth == 0 {
                                    arg_end = arg_start + off;
                                    break;
                                }
                            }
                            _ => {}
                        }
                    }
                    let arg_slice = &prod[arg_start..arg_end];
                    let bytes = arg_slice.as_bytes();
                    let mut i = 0usize;
                    while i < bytes.len() {
                        if bytes[i].is_ascii_digit() {
                            let num_start = i;
                            while i < bytes.len() && (bytes[i].is_ascii_digit() || bytes[i] == b'.')
                            {
                                i += 1;
                            }
                            let tok = &arg_slice[num_start..i];
                            if tok.contains('.')
                                && let Ok(size) = tok.parse::<f32>()
                                && (size < 12.0 || !ALLOWED.contains(&size))
                            {
                                let line_no =
                                    prod[..abs_pos].bytes().filter(|&b| b == b'\n').count() + 1;
                                violations.push(format!(
                                    "{name}:{line_no}: {caller}{arg_slice}) contains {tok} violating 12/13/14/16/20px scale"
                                ));
                            }
                        } else {
                            i += 1;
                        }
                    }
                    search_from = arg_start;
                }
            }
        }
        assert!(
            violations.is_empty(),
            "Found sub-12px or off-scale font literals:\n{}",
            violations.join("\n")
        );
    }

    #[test]
    fn wide_two_col_layout_renders_custom_quick_editor_cleanly() {
        let (ctx, mut app) = test_app(Map::Ab, Side::Alliance);
        theme::install(&ctx);
        app.custom_editor_open = true;
        assert!(app.session.add_custom_quick("Peel healers first").0);

        let (_upd, _bridge, content_rect) = run_setup_frame(&ctx, &mut app, vec2(1600.0, 900.0));
        assert!(content_rect.width() >= 820.0);
        assert!(content_rect.height() >= 800.0);
        assert!(app.metrics.custom_editor_rendered);
    }

    #[test]
    fn intel_only_empty_team_ctrl_n_clears_intel_in_render_frame() {
        let (ctx, mut app) = test_app(Map::Ab, Side::Alliance);
        theme::install(&ctx);
        assert!(app.session.clear_team(false).0);
        assert!(app.session.inc_enemy_stealth(false).0);
        assert!(app.session.inc_enemy_stealth(false).0);
        assert!(app.session.can_reset_match());

        let mut input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, SETUP_MIN_SIZE)),
            ..Default::default()
        };
        input.events.push(Event::Key {
            key: Key::N,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::COMMAND,
        });
        let mut out = ctx.run_ui(input, |ui| {
            let _ = app.render_frame(ui);
        });
        out.textures_delta.clear();
        assert!(!app.session.team().has_enemy_intel());
        assert!(!app.session.can_reset_match());
    }

    #[test]
    fn setup_enemy_strip_layout_fits_without_overflow_at_960x620_including_both_drawers() {
        let (ctx, mut app) = test_app(Map::Eots, Side::Alliance);
        theme::install(&ctx);
        app.session.inc_enemy_stealth(false);
        app.session.inc_enemy_stealth(false);
        app.session.inc_enemy_knocks(false);
        app.session.inc_enemy_knocks(false);

        for both_drawers in [false, true] {
            if both_drawers {
                app.bridge.set_test_state(
                    BridgeStatus::Installed {
                        version: "1.0.0".to_string(),
                    },
                    None,
                    true,
                    None,
                );
                app.updater
                    .set_test_state(UpdaterState::Available(sample_release_info()));
            } else {
                app.bridge
                    .set_test_state(BridgeStatus::NotInstalled, None, false, None);
                app.updater.set_test_state(UpdaterState::Idle);
            }

            let (_upd, _br, content_rect) = run_setup_frame(&ctx, &mut app, SETUP_MIN_SIZE);
            let gap = app.metrics.top_bar_gap.expect("top bar gap");
            assert!(gap >= 8.0);

            let strip_rect = app
                .metrics
                .setup_enemy_strip_rect
                .expect("enemy strip rect");
            let team_rect = app.metrics.setup_team_panel_rect.expect("team panel rect");
            assert!(strip_rect.height() >= 20.0);
            assert!(
                strip_rect.left() >= team_rect.left() - 0.5
                    && strip_rect.right() <= team_rect.right() + 0.5
            );

            let team_content = app
                .metrics
                .setup_team_content_size
                .expect("team content size");
            let team_viewport = app
                .metrics
                .setup_team_viewport_size
                .expect("team viewport size");
            assert!(team_viewport.y > 150.0);
            assert!(team_content.x <= team_viewport.x + 1.0);
            assert!(content_rect.height() > 300.0);
        }
    }

    #[test]
    fn enemy_intel_tooltip_lists_threat_labels_counts_and_grouped_specs() {
        let mut team = Team::new();
        team.enemy_stealth = 2;
        team.enemy_knocks = 3;
        let id = |short: &str| {
            crate::specs::SPECS
                .iter()
                .position(|s| s.short == short)
                .unwrap() as u8
        };
        team.enemy_specs = vec![
            id("Guardian Druid"),
            id("Unholy DK"),
            id("Unholy DK"),
            id("Frost DK"),
            id("Fury Warrior"),
            id("Pres Evoker"),
            id("Disc Priest"),
        ];
        let tip = widgets::format_enemy_intel_tooltip(&team);
        for expected in [
            "Mobile FC",
            "Rot/Cleave",
            "Melee Rush",
            "High Sustain",
            "Tank Lobby",
            "Stealth: 2",
            "Knocks: 3",
            "2x Unholy DK",
            "Guardian Druid",
        ] {
            assert!(
                tip.contains(expected),
                "tooltip missing {expected:?}:\n{tip}"
            );
        }
    }

    #[test]
    fn setup_enemy_strip_wraps_five_simultaneous_threat_labels_without_overflow_at_960x620() {
        let (ctx, mut app) = test_app(Map::Eots, Side::Alliance);
        theme::install(&ctx);
        let id = |short: &str| {
            crate::specs::SPECS
                .iter()
                .position(|s| s.short == short)
                .unwrap() as u8
        };

        app.session.set_enemy_intel_for_test(
            2,
            2,
            vec![
                id("Guardian Druid"),
                id("Pres Evoker"),
                id("Disc Priest"),
                id("Unholy DK"),
                id("Frost DK"),
                id("Fury Warrior"),
                id("Arms Warrior"),
            ],
        );

        let (_upd, _br, content_rect) = run_setup_frame(&ctx, &mut app, SETUP_MIN_SIZE);
        assert!(app.metrics.top_bar_gap.expect("top bar gap") >= 8.0);
        let strip_rect = app
            .metrics
            .setup_enemy_strip_rect
            .expect("enemy strip rect");
        let team_rect = app.metrics.setup_team_panel_rect.expect("team panel rect");
        assert!(
            strip_rect.left() >= team_rect.left() - 0.5
                && strip_rect.right() <= team_rect.right() + 0.5
        );
        assert!(strip_rect.height() > 40.0);
        let team_content = app
            .metrics
            .setup_team_content_size
            .expect("team content size");
        let team_viewport = app
            .metrics
            .setup_team_viewport_size
            .expect("team viewport size");
        assert!(team_content.x <= team_viewport.x + 1.0);
        assert!(content_rect.height() > 300.0);

        app.session
            .set_enemy_intel_for_test(2, 2, vec![id("Arms Warrior"), id("Frost Mage")]);
        let _ = run_setup_frame(&ctx, &mut app, SETUP_MIN_SIZE);
        let strip_rect_known = app.metrics.setup_enemy_strip_rect.expect("strip rect");
        assert!(strip_rect_known.height() > 40.0);
        assert!(strip_rect_known.right() <= team_rect.right() + 0.5);
    }

    #[test]
    fn match_view_enemy_intel_bar_zero_height_when_inactive_and_width_aware_overflow_at_420x480() {
        let (ctx, mut app) = test_app(Map::Eots, Side::Alliance);
        theme::install(&ctx);
        app.match_view = true;

        let (_upd, _br, content_rect) = run_setup_frame(&ctx, &mut app, MATCH_MIN_SIZE);
        assert!(app.metrics.match_enemy_bar_rect.is_none());
        assert!(app.metrics.match_enemy_bar_text.is_none());
        let baseline_h = app.metrics.match_card_viewport_h.expect("viewport height");
        assert!(app.metrics.top_bar_gap.expect("top bar gap") >= 4.0);

        app.session.set_enemy_intel_for_test(2, 3, Vec::new());
        let (_upd, _br, content_rect_counts) = run_setup_frame(&ctx, &mut app, MATCH_MIN_SIZE);
        let counts_rect = app.metrics.match_enemy_bar_rect.expect("counts bar rect");
        let counts_text = app.metrics.match_enemy_bar_text.as_deref().unwrap_or("");
        assert!(counts_text.contains("2S") && counts_text.contains("3K"));
        assert!(counts_rect.height() >= 20.0 && counts_rect.height() <= 28.0);
        assert!(counts_rect.right() <= content_rect_counts.right() + 0.5);

        let id = |short: &str| {
            crate::specs::SPECS
                .iter()
                .position(|s| s.short == short)
                .unwrap() as u8
        };
        app.session.set_enemy_intel_for_test(
            2,
            3,
            vec![
                id("Guardian Druid"),
                id("Pres Evoker"),
                id("Disc Priest"),
                id("Unholy DK"),
                id("Frost DK"),
                id("Fury Warrior"),
                id("Arms Warrior"),
            ],
        );
        let (_upd, _br, content_rect_5) = run_setup_frame(&ctx, &mut app, MATCH_MIN_SIZE);
        let bar_rect = app.metrics.match_enemy_bar_rect.expect("5-label bar rect");
        let bar_text = app.metrics.match_enemy_bar_text.as_deref().unwrap_or("");
        assert!(bar_text.contains('+'));
        assert!(
            bar_rect.width() <= MATCH_MIN_SIZE.x
                && bar_rect.right() <= content_rect_5.right() + 0.5
        );
        assert!(app.metrics.top_bar_gap.expect("top bar gap") >= 4.0);
        let active_h = app
            .metrics
            .match_card_viewport_h
            .expect("active viewport h");
        let expected_delta = bar_rect.height() + MATCH_ENEMY_BAR_BOTTOM_GAP;
        let actual_delta = baseline_h - active_h;
        assert!((actual_delta - expected_delta).abs() <= 1.0);
        assert!(active_h >= 150.0);

        assert!(app.session.reset_enemy_intel(true).0);
        let (_upd, _br, _cr) = run_setup_frame(&ctx, &mut app, MATCH_MIN_SIZE);
        assert!(app.metrics.match_enemy_bar_rect.is_none());
        let restored_h = app
            .metrics
            .match_card_viewport_h
            .expect("restored viewport h");
        assert!((restored_h - baseline_h).abs() < 0.01);
        let _ = content_rect;
    }

    #[test]
    fn match_view_blocks_setup_enemy_intel_and_reset_enemy_undo() {
        let (ctx, mut app) = test_app(Map::Eots, Side::Alliance);
        theme::install(&ctx);

        assert!(app.session.inc_enemy_stealth(false).0);
        assert_eq!(app.session.team().enemy_stealth, 1);
        app.match_view = true;
        assert!(!app.session.can_undo(true));

        let send_ctrl_z = |ctx: &egui::Context, app: &mut BlitzApp| {
            let mut input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, MATCH_MIN_SIZE)),
                ..Default::default()
            };
            input.events.push(Event::Key {
                key: Key::Z,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::COMMAND,
            });
            let mut out = ctx.run_ui(input, |ui| {
                let _ = app.render_frame(ui);
            });
            out.textures_delta.clear();
        };

        send_ctrl_z(&ctx, &mut app);
        assert_eq!(app.session.team().enemy_stealth, 1);

        app.match_view = false;
        assert!(app.session.reset_enemy_intel(false).0);
        assert_eq!(app.session.team().enemy_stealth, 0);
        app.match_view = true;
        assert!(!app.session.can_undo(true));
        send_ctrl_z(&ctx, &mut app);
        assert_eq!(app.session.team().enemy_stealth, 0);
    }

    #[test]
    fn headless_setup_and_match_views_render_all_nine_maps_and_roster_states() {
        let (ctx, mut app) = test_app(Map::Ab, Side::Alliance);
        theme::install(&ctx);

        // Empty roster across all 9 maps in Setup (960x620) and Match (420x480) views.
        assert!(app.session.clear_team(false).0);
        for map in Map::ALL {
            let eff = app.session.select_map(map, false);
            app.apply_session_effects(&ctx, eff);

            app.match_view = false;
            let (_u, _b, setup_rect) = run_setup_frame(&ctx, &mut app, SETUP_MIN_SIZE);
            assert!(setup_rect.height() > 300.0);

            app.match_view = true;
            let (_u, _b, match_rect) = run_setup_frame(&ctx, &mut app, MATCH_MIN_SIZE);
            assert!(match_rect.height() > 200.0);
        }

        // Partial named roster with duplicate specs + pinned my_spec.
        app.match_view = false;
        let nbc = "NBC1|WSG|A|64:Jaina,64:Khadgar,105:Malfurion|1|0|";
        assert!(app.try_import_text(nbc));
        let eff = app.session.toggle_my_spec(app.session.team().ids()[0]);
        app.apply_session_effects(&ctx, eff);
        let (_u, _b, rect) = run_setup_frame(&ctx, &mut app, vec2(1180.0, 760.0));
        assert!(rect.width() > 300.0);
    }

    #[test]
    fn headless_strategy_covers_opener_completion_collapsed_dock_editor_and_banners() {
        let (ctx, mut app) = test_app(Map::Ab, Side::Alliance);
        theme::install(&ctx);

        // Copy all opener lines to trigger opener_done + mid_first promotion + compact_copied_card.
        let opener_end = app.session.plan().opener_end;
        assert!(opener_end > 0);
        for i in 0..opener_end {
            assert!(app.copy(&ctx, i, true));
        }
        // Expire flash so cards collapse and mid-game promotes to top in single-col view.
        let _ = app.session.tick_flash(100.0);

        // Show status notice + partial watch import banner simultaneously in narrow & wide layouts.
        // Incoming specs (104 Guardian Druid, 105 Resto Druid) are a subset of test_app's 8/8 roster.
        app.set_status_notice("Test error notice".to_string(), true, Instant::now());
        let partial_nbc = "NBC1|AB|A|104:Tank,105:Heal|0|0|";
        let (imported, eff) = app.session.import_bridge_text(partial_nbc, true, false);
        app.apply_session_effects(&ctx, eff);
        assert!(!imported);
        assert!(app.session.pending_partial_import().is_some());

        // Single-col Match view with collapsed Quick Calls dock + active quick call label.
        app.match_view = true;
        let q_idx = app
            .session
            .quick_line_index(0)
            .expect("quick call 0 should exist");
        assert!(app.copy(&ctx, q_idx, true));
        app.quick_dock_open = false;
        let (_u, _b, r_narrow) = run_setup_frame(&ctx, &mut app, MATCH_MIN_SIZE);
        assert!(r_narrow.height() > 200.0);

        // Open dock + custom editor filled to MAX_CUSTOM_QUICK (4) in compact Match and wide 2-col Setup.
        app.quick_dock_open = true;
        app.custom_editor_open = true;
        for msg in ["Call 1", "Call 2", "Call 3", "Call 4"] {
            assert!(app.session.add_custom_quick(msg).0);
        }
        let (_u, _b, r_match_ed) = run_setup_frame(&ctx, &mut app, vec2(520.0, 680.0));
        assert!(r_match_ed.height() > 300.0);
        assert!(app.metrics.custom_editor_rendered);

        app.match_view = false;
        app.set_status_notice("Info notice".to_string(), false, Instant::now());
        let (_u, _b, r_wide) = run_setup_frame(&ctx, &mut app, vec2(1600.0, 900.0));
        assert!(r_wide.width() >= 820.0);
        assert!(app.metrics.custom_editor_rendered);
    }

    #[test]
    fn headless_drawers_render_all_notice_path_and_updater_states() {
        let (ctx, mut app) = test_app(Map::Eots, Side::Alliance);
        theme::install(&ctx);

        // Bridge drawer with no AddOns dir, error notice, and Checking/UpToDate/Available footer states.
        for (notice, upd_state) in [
            (
                Some(BridgeNotice::Error(
                    "Permission denied writing AddOns".to_string(),
                )),
                UpdaterState::Checking { manual: true },
            ),
            (
                Some(BridgeNotice::Installed),
                UpdaterState::UpToDate { manual: true },
            ),
            (
                None,
                UpdaterState::Available(updater::ReleaseInfo {
                    version: "1.2.0".to_string(),
                    summary: None,
                    release_url:
                        "https://github.com/Nemreaper/Nem-Blitz-Caller/releases/tag/v1.2.0"
                            .to_string(),
                    assets: Vec::new(),
                }),
            ),
        ] {
            app.bridge
                .set_test_state(BridgeStatus::NotInstalled, notice, true, None);
            app.updater.set_test_state(upd_state);
            let (_upd_rect, bridge_rect, content_rect) =
                run_setup_frame(&ctx, &mut app, SETUP_MIN_SIZE);
            assert!(bridge_rect.is_some());
            assert!(content_rect.height() > 250.0);
        }
    }

    #[test]
    fn match_view_hides_update_drawer_and_blocks_staged_install_and_flush_runs_before_swap() {
        use crate::self_update::{
            Extractor, FileOps, Launcher, RealExtractor, RealFileOps, RetryPolicy, SelfUpdateError,
            StagedUpdate, TargetPlatform, hash_file_sha256,
        };
        use std::io::Write;
        use std::sync::Mutex;
        use zip::CompressionMethod;
        use zip::write::SimpleFileOptions;

        let root = std::env::temp_dir().join(format!(
            "nbc_ui_self_update_order_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let app_dir = root.join("app");
        let stage_dir = root
            .join("data")
            .join("update-staging")
            .join("pid-91-v0.9.3");
        let prefs_path = root.join("data").join("prefs.txt");
        std::fs::create_dir_all(&app_dir).unwrap();
        std::fs::create_dir_all(&stage_dir).unwrap();

        let make_pe = |tag: &[u8]| {
            let mut buf = vec![0u8; 0x80 + tag.len()];
            buf[0] = b'M';
            buf[1] = b'Z';
            buf[0x3c..0x40].copy_from_slice(&0x40u32.to_le_bytes());
            buf[0x40..0x44].copy_from_slice(b"PE\0\0");
            buf[0x80..0x80 + tag.len()].copy_from_slice(tag);
            buf
        };
        let old_pe = make_pe(b"v0.9.2");
        let new_pe = make_pe(b"v0.9.3");
        let exe_path = app_dir.join("NemBlitzCaller.exe");
        std::fs::write(&exe_path, &old_pe).unwrap();

        let zip_path = stage_dir.join("NemBlitzCaller-v0.9.3-windows-x64.zip");
        {
            let f = std::fs::File::create(&zip_path).unwrap();
            let mut zw = zip::ZipWriter::new(f);
            zw.start_file(
                "NemBlitzCaller.exe",
                SimpleFileOptions::default().compression_method(CompressionMethod::Stored),
            )
            .unwrap();
            zw.write_all(&new_pe).unwrap();
            zw.finish().unwrap();
        }
        let zip_hash = hash_file_sha256(&zip_path).unwrap();

        let staged = StagedUpdate {
            version: "0.9.3".to_string(),
            sha256_hex: zip_hash,
            zip_path,
            staging_dir: stage_dir,
            install_target: exe_path.clone(),
            companions_to_swap: Vec::new(),
        };
        let info = sample_release_info();
        let cfg = updater::blitz_self_update_config(root.join("data"));
        let retry = RetryPolicy {
            max_attempts: 3,
            base_delay: Duration::ZERO,
            max_delay: Duration::ZERO,
            cleanup_settle_delay: Duration::ZERO,
        };

        struct OrderCheckingLauncher {
            prefs_path: PathBuf,
            prefs_flushed_before_spawn: Mutex<bool>,
            spawn_args: Mutex<Vec<Vec<String>>>,
            fail: bool,
        }
        impl Launcher for OrderCheckingLauncher {
            fn spawn_windows(
                &self,
                _exe: &std::path::Path,
                args: &[String],
                _cwd: Option<&std::path::Path>,
            ) -> Result<(), SelfUpdateError> {
                let flushed = std::fs::read_to_string(&self.prefs_path)
                    .ok()
                    .is_some_and(|raw| Prefs::parse(&raw).match_size == [618.0, 742.0]);
                *self.prefs_flushed_before_spawn.lock().unwrap() = flushed;
                self.spawn_args.lock().unwrap().push(args.to_vec());
                if self.fail {
                    return Err(SelfUpdateError::LaunchFailed("injected fail".to_string()));
                }
                Ok(())
            }
            fn open_macos_bundle(
                &self,
                _p: &std::path::Path,
                _a: &[String],
            ) -> Result<(), SelfUpdateError> {
                Ok(())
            }
        }

        struct OrderCheckingFileOps {
            prefs_path: PathBuf,
            prefs_flushed_before_first_rename: Mutex<Option<bool>>,
        }
        impl FileOps for OrderCheckingFileOps {
            fn exists(&self, p: &std::path::Path) -> bool {
                RealFileOps.exists(p)
            }
            fn is_dir(&self, p: &std::path::Path) -> bool {
                RealFileOps.is_dir(p)
            }
            fn is_file(&self, p: &std::path::Path) -> bool {
                RealFileOps.is_file(p)
            }
            fn read_dir_names(&self, d: &std::path::Path) -> std::io::Result<Vec<String>> {
                RealFileOps.read_dir_names(d)
            }
            fn create_dir_all(&self, p: &std::path::Path) -> std::io::Result<()> {
                RealFileOps.create_dir_all(p)
            }
            fn probe_writable(&self, d: &std::path::Path, n: &str) -> std::io::Result<()> {
                RealFileOps.probe_writable(d, n)
            }
            fn rename(&self, from: &std::path::Path, to: &std::path::Path) -> std::io::Result<()> {
                let mut guard = self.prefs_flushed_before_first_rename.lock().unwrap();
                if guard.is_none() {
                    let flushed = std::fs::read_to_string(&self.prefs_path)
                        .ok()
                        .is_some_and(|raw| Prefs::parse(&raw).match_size == [618.0, 742.0]);
                    *guard = Some(flushed);
                }
                RealFileOps.rename(from, to)
            }
            fn remove_file(&self, p: &std::path::Path) -> std::io::Result<()> {
                RealFileOps.remove_file(p)
            }
            fn remove_dir_all(&self, p: &std::path::Path) -> std::io::Result<()> {
                RealFileOps.remove_dir_all(p)
            }
            fn copy_stream(
                &self,
                s: &mut dyn std::io::Read,
                d: &std::path::Path,
            ) -> std::io::Result<u64> {
                RealFileOps.copy_stream(s, d)
            }
        }

        let (ctx, mut app) = test_app(Map::Eots, Side::Alliance);
        theme::install(&ctx);
        app.updater.set_test_state(UpdaterState::ReadyToInstall {
            info: info.clone(),
            staged: staged.clone(),
        });

        // 1. Setup-only guard: in Match view, drawer never renders and install is blocked.
        app.match_view = true;
        let (upd_rect, _br, _cr) = run_setup_frame(&ctx, &mut app, MATCH_MIN_SIZE);
        assert!(
            upd_rect.is_none(),
            "update drawer must never render in Match view"
        );
        // Attach the real prefs store and schedule the pending debounced resize AFTER the
        // headless UI frames so first-frame system font loading (e.g. macOS SFNS.ttf in debug
        // builds) cannot exceed the 500ms debounce window and flush prefs.txt inside render_frame.
        let (_, store) = PrefsStore::open(prefs_path.clone());
        app.prefs_store = store;
        assert!(
            app.prefs_store
                .schedule_match_size_save([618.0, 742.0], Instant::now())
        );
        let dummy_launcher = OrderCheckingLauncher {
            prefs_path: prefs_path.clone(),
            prefs_flushed_before_spawn: Mutex::new(false),
            spawn_args: Mutex::new(Vec::new()),
            fail: false,
        };
        assert!(!app.execute_staged_update_with(
            &ctx,
            &cfg,
            TargetPlatform::Windows,
            91,
            None,
            retry,
            &RealFileOps,
            &RealExtractor,
            &dummy_launcher,
        ));
        assert!(
            !prefs_path.exists(),
            "blocked Match-view install must not run"
        );
        assert!(dummy_launcher.spawn_args.lock().unwrap().is_empty());

        // 2. Setup view: failed launch rolls back, clears latch, and surfaces Error.
        app.match_view = false;
        let fail_launcher = OrderCheckingLauncher {
            prefs_path: prefs_path.clone(),
            prefs_flushed_before_spawn: Mutex::new(false),
            spawn_args: Mutex::new(Vec::new()),
            fail: true,
        };
        let order_files = OrderCheckingFileOps {
            prefs_path: prefs_path.clone(),
            prefs_flushed_before_first_rename: Mutex::new(None),
        };
        assert!(!app.execute_staged_update_with(
            &ctx,
            &cfg,
            TargetPlatform::Windows,
            91,
            None,
            retry,
            &order_files,
            &RealExtractor,
            &fail_launcher,
        ));
        assert_eq!(
            *order_files
                .prefs_flushed_before_first_rename
                .lock()
                .unwrap(),
            Some(true),
            "flush_pending_match_size_save_now must execute strictly BEFORE swap"
        );
        assert!(
            *fail_launcher.prefs_flushed_before_spawn.lock().unwrap(),
            "prefs must already be flushed BEFORE spawn"
        );
        assert_eq!(
            *fail_launcher.spawn_args.lock().unwrap(),
            vec![Vec::<String>::new()],
            "relaunch must never forward --demo-state"
        );
        assert!(
            !app.updater.install_in_progress(),
            "latch must clear on failure"
        );
        assert!(matches!(
            app.updater.state(),
            UpdaterState::Error {
                retry: updater::ErrorRetry::Download(_),
                ..
            }
        ));
        assert_eq!(std::fs::read(&exe_path).unwrap(), old_pe);

        // 3. Setup view success path swaps binary and emits ViewportCommand::Close.
        app.updater
            .set_test_state(UpdaterState::ReadyToInstall { info, staged });
        let ok_launcher = OrderCheckingLauncher {
            prefs_path: prefs_path.clone(),
            prefs_flushed_before_spawn: Mutex::new(false),
            spawn_args: Mutex::new(Vec::new()),
            fail: false,
        };
        assert!(app.execute_staged_update_with(
            &ctx,
            &cfg,
            TargetPlatform::Windows,
            91,
            None,
            retry,
            &RealFileOps,
            &RealExtractor as &dyn Extractor,
            &ok_launcher,
        ));
        assert_eq!(std::fs::read(&exe_path).unwrap(), new_pe);
        assert_eq!(
            *ok_launcher.spawn_args.lock().unwrap(),
            vec![Vec::<String>::new()]
        );

        let _ = std::fs::remove_dir_all(&root);
    }

    fn temp_ui_plans_dir(tag: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!("nbc_ui_plans_{tag}_{}_{nanos}", std::process::id()))
    }

    fn read_ui_saved_plans(dir: &std::path::Path) -> Vec<crate::plan_store::SavedPlan> {
        let mut out = Vec::new();
        if !dir.exists() {
            return out;
        }
        for entry in std::fs::read_dir(dir).unwrap() {
            let entry = entry.unwrap();
            let name = entry.file_name().to_string_lossy().into_owned();
            if crate::plan_store::parse_plan_filename(&name).is_some() {
                let raw = std::fs::read_to_string(entry.path()).unwrap();
                out.push(serde_json::from_str(&raw).unwrap());
            }
        }
        out.sort_by(|a, b| a.plan_id.cmp(&b.plan_id));
        out
    }

    #[test]
    fn plan_store_lifecycle_triggers_and_d1_d3_d7_rotation() {
        let dir = temp_ui_plans_dir("lifecycle");
        let clock_ms = Rc::new(std::cell::Cell::new(1_766_793_600_000u64));
        let clk = Rc::clone(&clock_ms);

        let (ctx, mut app, _) = test_app_with_clip(Map::Eots, Side::Alliance);
        assert!(
            !app.plan_store.is_enabled(),
            "test_app_with_clip must default to a disabled plan store (D8)"
        );
        app.plan_store = PlanStore::with_clock(dir.clone(), move || clk.get());

        // 1. Entering Match view starts and persists Plan 1.
        app.set_match_view(&ctx, true);
        let plans = read_ui_saved_plans(&dir);
        assert_eq!(plans.len(), 1);
        assert_eq!(plans[0].match_started_at_utc_ms, Some(1_766_793_600_000));
        let plan1_id = plans[0].plan_id.clone();

        // 2. Copying a line appends a timestamped call to Plan 1.
        clock_ms.set(1_766_793_605_000);
        assert!(app.copy(&ctx, 0, true));
        let plans = read_ui_saved_plans(&dir);
        assert_eq!(plans.len(), 1);
        assert_eq!(plans[0].calls.len(), 1);
        assert_eq!(plans[0].calls[0].at_utc_ms, 1_766_793_605_000);

        // 3. No-op select_map / select_side must NOT rotate active plan handle (D3).
        let eff_map = app.session.select_map(Map::Eots, app.match_view);
        app.apply_session_effects(&ctx, eff_map);
        let eff_side = app.session.select_side(Side::Alliance, app.match_view);
        app.apply_session_effects(&ctx, eff_side);
        assert_eq!(app.plan_store.active_plan_id(), Some(plan1_id.as_str()));

        // 4. Same-context bridge import updating enemy specs updates Plan 1 in place.
        let same_specs_csv = app
            .session
            .team()
            .ids()
            .iter()
            .map(|&idx| crate::specs::spec(idx).wow_spec_id.to_string())
            .collect::<Vec<_>>()
            .join(",");
        clock_ms.set(1_766_793_610_000);
        assert!(app.try_import_text(&format!("NBC1|EOTS|A|{same_specs_csv}|1|0|261,62")));
        let plans = read_ui_saved_plans(&dir);
        assert_eq!(plans.len(), 1);
        assert_eq!(plans[0].enemy_wow_spec_ids, vec![261, 62]);

        // 5. New Match followed by Ctrl+Z splits cleanly to Plan 2 instead of merging (D7).
        let eff_new = app.session.new_match(app.match_view);
        app.apply_session_effects(&ctx, eff_new);
        assert!(!app.match_view);
        assert!(app.plan_store.active_plan_id().is_none());

        clock_ms.set(1_766_793_620_000);
        let eff_undo = app.session.undo(app.match_view);
        app.apply_session_effects(&ctx, eff_undo);
        assert!(app.match_view);
        let plan2_id = app.plan_store.active_plan_id().unwrap().to_string();
        assert_ne!(plan2_id, plan1_id, "New Match -> Ctrl+Z must rotate (D7)");

        clock_ms.set(1_766_793_625_000);
        assert!(app.copy(&ctx, 0, true));
        let plans = read_ui_saved_plans(&dir);
        assert_eq!(plans.len(), 2);
        assert_eq!(plans[0].calls.len(), 1, "Plan 1 must stay untouched");
        assert_eq!(plans[1].calls.len(), 1, "Plan 2 receives post-undo call");

        // 6. Successful clear_team rotates active plan handle (D1).
        app.set_match_view(&ctx, false);
        let (cleared, eff_clear) = app.session.clear_team(app.match_view);
        assert!(cleared);
        app.apply_session_effects(&ctx, eff_clear);
        assert!(
            app.plan_store.active_plan_id().is_none(),
            "successful clear_team must clear active plan handle (D1)"
        );

        clock_ms.set(1_766_793_630_000);
        assert!(app.copy(&ctx, 0, true));
        let plans = read_ui_saved_plans(&dir);
        assert_eq!(plans.len(), 3, "copy after clear_team must create Plan 3");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn f7_pinned_and_hovered_slot_labels_never_truncate_at_960x620_for_all_40_specs() {
        for spec_id in 0..crate::specs::SPEC_COUNT as u8 {
            let (ctx, mut app) = test_app(Map::Eots, Side::Alliance);
            theme::install(&ctx);
            let mut team = Team::new();
            for _ in 0..8 {
                team.add(spec_id);
            }
            app.session = MatchSession::new(
                Map::Eots,
                Side::Alliance,
                team,
                Prefix::Bg,
                Some(spec_id),
                Vec::new(),
            );
            app.force_hover_slots_for_test = true;
            let _ = run_setup_frame(&ctx, &mut app, SETUP_MIN_SIZE);
            assert!(
                app.metrics.setup_truncated_labels.is_empty(),
                "Pinned+hovered slot truncated at 960x620 for spec {} ({}): {:?}",
                spec_id,
                crate::specs::spec(spec_id).short,
                app.metrics.setup_truncated_labels
            );
        }
    }

    #[test]
    fn f7_unused_spec_grid_buttons_at_full_8_of_8_have_helpful_tooltips() {
        let (ctx, mut app) = test_app(Map::Eots, Side::Alliance);
        theme::install(&ctx);
        assert_eq!(app.session.team().len(), 8);
        let _ = run_setup_frame(&ctx, &mut app, SETUP_MIN_SIZE);

        // 8 unique specs in test_app -> 32 unused spec buttons must each expose a full-team tooltip.
        assert_eq!(
            app.metrics.disabled_spec_tooltips.len(),
            crate::specs::SPEC_COUNT - 8
        );
        for (spec_id, tip) in &app.metrics.disabled_spec_tooltips {
            let s = crate::specs::spec(*spec_id);
            assert!(
                tip.contains(s.name) && tip.contains(s.class.name()),
                "Tooltip missing spec/class name: {tip}"
            );
            assert!(
                tip.contains("8/8") && tip.contains("remove"),
                "Tooltip for disabled 8/8 spec button should explain full roster and removal: {tip}"
            );
        }
    }

    #[test]
    fn p6_eots_notes_card_renders_without_bottom_fold_clipping_at_1180x760() {
        let (ctx, mut app) = test_app(Map::Eots, Side::Alliance);
        theme::install(&ctx);
        let _ = run_setup_frame(&ctx, &mut app, vec2(1180.0, 760.0));

        let viewport = app
            .metrics
            .strat_single_top_viewport
            .expect("single-col strategy viewport should record at 1180x760");
        let notes_rect = app
            .metrics
            .strat_card_rects
            .borrow()
            .iter()
            .find(|(lbl, _)| lbl == "Notes")
            .map(|(_, r)| *r)
            .expect("EOTS demo roster should render Notes card");
        assert!(
            notes_rect.bottom() <= viewport.bottom(),
            "EOTS Notes card bottom ({:.1}) clips past strat_single_top viewport bottom ({:.1}) by {:.1}px at 1180x760",
            notes_rect.bottom(),
            viewport.bottom(),
            notes_rect.bottom() - viewport.bottom()
        );
    }
}
