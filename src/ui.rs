//! The interface: top bar, map list, team builder, strategy cards, and pinned quick-call dock.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::Duration;

use eframe::egui::{
    self, Align, Align2, Color32, ColorImage, CornerRadius, CursorIcon, Event, FontFamily, FontId, Frame, Key, Layout,
    Margin, Rect, Sense, Stroke, StrokeKind, TextureHandle, TextureOptions, Ui, Vec2, ViewportCommand, WindowLevel,
    scroll_area::ScrollBarVisibility, text::LayoutJob, vec2,
};

use crate::bridge;
use crate::bridge_installer::{self, BridgeStatus};
use crate::chat::{CHAT_LIMIT, Prefix, sanitize, split};
use crate::comp::{MAX_TEAM, Team};
use crate::platform::{self, CMD_KEY_LABEL};
use crate::specs::{Class, Role, SPEC_COUNT, spec, specs_of};
use crate::strategy::{Map, Side, generate};
use crate::theme::{
    self, ACCENT, ACCENT_DIM, BG, BG_SIDE, BORDER, CARD, CARD_DONE, CARD_HOVER, GREEN, HORDE, ROLE_HEALER, ROLE_TANK,
    TEXT, TEXT_DIM, TEXT_WEAK, font, font_bold, mix, readable_class_color, text_on,
};
use crate::updater::{
    self, CURRENT_VERSION, UpdaterController, UpdaterState,
};

const FLASH_SECS: f64 = 1.2;
const MAX_UNDO: usize = 32;
const MAX_CUSTOM_QUICK: usize = 4;
const SETUP_MIN_SIZE: Vec2 = vec2(960.0, 620.0);
const MATCH_MIN_SIZE: Vec2 = vec2(420.0, 480.0);
const MATCH_DEFAULT_SIZE: Vec2 = vec2(520.0, 680.0);

/// Lightweight persisted user settings (`%LOCALAPPDATA%\NemBlitzCaller\prefs.txt` on Windows,
/// `~/Library/Application Support/NemBlitzCaller/prefs.txt` on macOS).
#[derive(Clone, Debug, PartialEq)]
struct Prefs {
    on_top: bool,
    auto_watch: bool,
    prefix: Prefix,
    match_size: Vec2,
    zoom: f32,
    my_spec: Option<u8>,
    custom_quick: Vec<String>,
    addons_dir: Option<PathBuf>,
    bridge_banner_dismissed: bool,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            on_top: false,
            auto_watch: true,
            prefix: Prefix::Bg,
            match_size: MATCH_DEFAULT_SIZE,
            zoom: 1.0,
            my_spec: None,
            custom_quick: Vec::new(),
            addons_dir: None,
            bridge_banner_dismissed: false,
        }
    }
}

impl Prefs {
    fn path() -> Option<PathBuf> {
        platform::prefs_path()
    }

    fn parse(raw: &str) -> Self {
        let mut prefs = Self::default();
        let (mut mw, mut mh) = (prefs.match_size.x, prefs.match_size.y);
        for line in raw.lines() {
            let Some((k, v)) = line.split_once('=') else { continue };
            match k.trim() {
                "on_top" => prefs.on_top = v.trim() == "1",
                "auto_watch" => prefs.auto_watch = v.trim() == "1",
                "prefix" => {
                    prefs.prefix = match v.trim() {
                        "i" => Prefix::Instance,
                        "p" => Prefix::Party,
                        "ra" => Prefix::Raid,
                        "none" => Prefix::None,
                        _ => Prefix::Bg,
                    };
                }
                "match_w" => {
                    if let Ok(x) = v.trim().parse::<f32>() {
                        mw = x.clamp(MATCH_MIN_SIZE.x, 1200.0);
                    }
                }
                "match_h" => {
                    if let Ok(y) = v.trim().parse::<f32>() {
                        mh = y.clamp(MATCH_MIN_SIZE.y, 1200.0);
                    }
                }
                "zoom" => {
                    if let Ok(z) = v.trim().parse::<f32>() {
                        prefs.zoom = z.clamp(0.9, 1.25);
                    }
                }
                "my_spec" => {
                    if let Ok(id) = v.trim().parse::<usize>() && id < SPEC_COUNT {
                        prefs.my_spec = Some(id as u8);
                    }
                }
                "quick_1" | "quick_2" | "quick_3" | "quick_4" => {
                    let clean = sanitize(v);
                    if !clean.is_empty() && prefs.custom_quick.len() < MAX_CUSTOM_QUICK {
                        prefs.custom_quick.push(clean);
                    }
                }
                "addons_dir" => {
                    let trimmed = v.trim();
                    if !trimmed.is_empty() {
                        prefs.addons_dir = Some(PathBuf::from(trimmed));
                    }
                }
                "bridge_banner_dismissed" => {
                    prefs.bridge_banner_dismissed = v.trim() == "1";
                }
                _ => {}
            }
        }
        prefs.match_size = vec2(mw, mh);
        prefs
    }

    fn serialize(&self) -> String {
        let p_code = match self.prefix {
            Prefix::Bg => "bg",
            Prefix::Instance => "i",
            Prefix::Party => "p",
            Prefix::Raid => "ra",
            Prefix::None => "none",
        };
        let mut body = format!(
            "on_top={}\nauto_watch={}\nprefix={}\nmatch_w={:.0}\nmatch_h={:.0}\nzoom={:.2}\n",
            if self.on_top { 1 } else { 0 },
            if self.auto_watch { 1 } else { 0 },
            p_code,
            self.match_size.x,
            self.match_size.y,
            self.zoom
        );
        if let Some(id) = self.my_spec {
            body.push_str(&format!("my_spec={id}\n"));
        }
        for (idx, q) in self.custom_quick.iter().take(MAX_CUSTOM_QUICK).enumerate() {
            let clean = sanitize(q);
            if !clean.is_empty() {
                body.push_str(&format!("quick_{}={clean}\n", idx + 1));
            }
        }
        if let Some(dir) = &self.addons_dir {
            let s = dir.to_string_lossy();
            if !s.is_empty() && !s.contains('\n') && !s.contains('\r') {
                body.push_str(&format!("addons_dir={s}\n"));
            }
        }
        body.push_str(&format!(
            "bridge_banner_dismissed={}\n",
            if self.bridge_banner_dismissed { 1 } else { 0 }
        ));
        body
    }

    fn load() -> Self {
        let Some(p) = Self::path() else { return Self::default() };
        let Ok(raw) = std::fs::read_to_string(p) else { return Self::default() };
        Self::parse(&raw)
    }

    fn save(&self) {
        let Some(p) = Self::path() else { return };
        if let Some(dir) = p.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(p, self.serialize());
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum BridgeNotice {
    Installed,
    Error(String),
}

#[derive(Clone)]
struct UndoSnap {
    action: &'static str,
    team: Team,
    copied_bodies: HashSet<String>,
    restore_copied: bool,
    restore_view: bool,
    match_view: bool,
    prefix: Prefix,
    map: Map,
    side: Side,
}

/// One copyable chat line, prefix included.
struct Line {
    label: &'static str,
    /// Full string copied to clipboard (includes prefix).
    text: String,
    /// Prefix slice length in bytes so we can dim or strip it visually.
    prefix_len: usize,
    /// Prefix-free body used to preserve copied and flash state across edits.
    body: String,
    /// (part, of) when a callout was split into several lines.
    part: Option<(usize, usize)>,
    /// Quick-call lines are repeatable and never mark as copied or move NEXT.
    repeatable: bool,
}

struct ViewSection {
    title: &'static str,
    note: Option<&'static str>,
    lines: std::ops::Range<usize>,
    is_quick: bool,
}

/// Generated output for one (map, side, team, prefix). Rebuilt only on change.
struct Plan {
    lines: Vec<Line>,
    sections: Vec<ViewSection>,
    /// Exclusive end index of Pre-gate + Assignments (scoped NEXT / Space range).
    opener_end: usize,
}

impl Plan {
    fn build(map: Map, side: Side, team: &Team, prefix: Prefix, custom_quick: &[String]) -> Self {
        let mut lines = Vec::new();
        let mut sections = Vec::new();
        let mut opener_end = 0;
        let p_str = prefix.as_str();
        for (idx, sec) in generate(map, side, team).into_iter().enumerate() {
            let start = lines.len();
            let is_quick = sec.title == "Quick calls";
            for co in &sec.callouts {
                let parts = split(&co.text, prefix);
                let n = parts.len();
                for (i, text) in parts.into_iter().enumerate() {
                    let prefix_len = if !p_str.is_empty() && text.starts_with(p_str) { p_str.len() } else { 0 };
                    let body = text[prefix_len..].to_string();
                    lines.push(Line {
                        label: co.label,
                        text,
                        prefix_len,
                        body,
                        part: (n > 1).then_some((i + 1, n)),
                        repeatable: is_quick,
                    });
                }
            }
            if is_quick {
                for raw in custom_quick.iter().take(MAX_CUSTOM_QUICK) {
                    let parts = split(raw, prefix);
                    let n = parts.len();
                    for (i, text) in parts.into_iter().enumerate() {
                        let prefix_len = if !p_str.is_empty() && text.starts_with(p_str) { p_str.len() } else { 0 };
                        let body = text[prefix_len..].to_string();
                        lines.push(Line {
                            label: "Custom",
                            text,
                            prefix_len,
                            body,
                            part: (n > 1).then_some((i + 1, n)),
                            repeatable: true,
                        });
                    }
                }
            }
            let end = lines.len();
            if idx <= 1 {
                opener_end = end;
            }
            sections.push(ViewSection { title: sec.title, note: sec.note, lines: start..end, is_quick });
        }
        Plan { lines, sections, opener_end }
    }
}

pub struct BlitzApp {
    map: Map,
    built_map: Map,
    side: Side,
    prefix: Prefix,
    team: Team,
    undo_stack: Vec<UndoSnap>,
    on_top: bool,
    auto_watch: bool,
    last_clip_poll: f64,
    last_imported_nbc: Option<String>,
    match_view: bool,
    quick_dock_open: bool,
    custom_editor_open: bool,
    custom_draft: String,
    my_spec: Option<u8>,
    custom_quick: Vec<String>,
    saved_setup_size: Option<Vec2>,
    saved_match_size: Vec2,
    entered_match_maximized: bool,
    zoom: f32,
    persist_prefs: bool,
    plan: Plan,
    dirty: bool,
    copied: Vec<bool>,
    copied_bodies: HashSet<String>,
    /// `(body, label, timestamp, is_opener, is_quick)` — keyed by body so roster edits cannot flash
    /// the wrong index, `label` feeds collapsed-dock confirmation, `is_opener` tracks opener flashes,
    /// and `is_quick` restricts hidden Quick Calls confirmation strictly to repeatable Quick Calls.
    flash: Option<(String, &'static str, f64, bool, bool)>,
    /// `(full_text, label, is_quick)` of the line most recently written to the system clipboard,
    /// matched against full prefixed text so changing `/bg` to `/i` never mislabels an old copy.
    last_clipboard: Option<(String, &'static str, bool)>,
    /// Timestamp and pointer position of the last mouse card copy to ignore accidental slow double-clicks.
    last_card_click: Option<(f64, egui::Pos2)>,
    /// `(spec_id, timestamp)` after crossing the 8/8 full-team boundary so rapid clicks cannot immediately reverse.
    last_full_spec_click: Option<(u8, f64)>,
    /// `Some(true)` = keyboard scroll (align top), `Some(false)` = mouse scroll (only if offscreen).
    scroll_to_next: Option<bool>,
    /// Stored independently of `flash` so collapsing opener cards always re-align NEXT even if a Quick Call flashes.
    pending_realign: bool,
    /// Tracks whether Mid-game promotion was active last frame so we reset scroll to 0 once.
    was_mid_first: bool,
    /// Resets strategy scroll to top after map change, side change, Reset copied, or New match.
    reset_scroll: bool,
    /// Sends unscaled MinInnerSize on the frame after zoom_factor updates.
    pending_min_size: bool,
    /// Prevents copied cards from collapsing under the user's cursor after mouse clicks.
    defer_collapse: bool,
    /// Only cards clicked during the current mouse visit stay expanded; already-collapsed cards never re-expand.
    held_open: HashSet<String>,
    /// Snapshot of widget focus at the start of the frame so Space/Enter cannot double-fire after clear_focus.
    had_focus_at_frame_start: bool,
    brand_tex: TextureHandle,
    custom_addons_dir: Option<PathBuf>,
    detected_addons_dir: Option<PathBuf>,
    bridge_status: BridgeStatus,
    bridge_banner_dismissed: bool,
    bridge_drawer_open: bool,
    bridge_notice: Option<BridgeNotice>,
    updater: UpdaterController,
}

impl BlitzApp {
    pub fn new(cc: &eframe::CreationContext<'_>, demo_state: Option<&str>) -> Self {
        theme::install(&cc.egui_ctx);
        let rgba = include_bytes!("../assets/icon_64.rgba");
        let img = ColorImage::from_rgba_unmultiplied([64, 64], rgba);
        let brand_tex = cc.egui_ctx.load_texture("nem_brand_icon", img, TextureOptions::LINEAR);

        let persist_prefs = demo_state.is_none();
        let prefs = if persist_prefs { Prefs::load() } else { Prefs::default() };
        if prefs.on_top {
            cc.egui_ctx.send_viewport_cmd(ViewportCommand::WindowLevel(WindowLevel::AlwaysOnTop));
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
            // 8-player team including Guardian Druid (8) and Devourer DH (5).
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

        let plan = Plan::build(map, side, &team, prefs.prefix, &prefs.custom_quick);
        let n = plan.lines.len();
        let (custom_addons_dir, detected_addons_dir, bridge_status, bridge_banner_dismissed, bridge_drawer_open) =
            if persist_prefs {
                let detected = platform::detect_wow_retail_addons_dir();
                let custom = prefs.addons_dir;
                let status = custom
                    .as_deref()
                    .or(detected.as_deref())
                    .map(bridge_installer::detect_status)
                    .unwrap_or(BridgeStatus::NotInstalled);
                let dismissed = prefs.bridge_banner_dismissed;
                let open = !dismissed
                    && matches!(status, BridgeStatus::NotInstalled | BridgeStatus::UpdateAvailable { .. });
                (custom, detected, status, dismissed, open)
            } else {
                (None, None, BridgeStatus::NotInstalled, true, false)
            };
        let mut updater = UpdaterController::new();
        if persist_prefs {
            updater.start_check(false, cc.egui_ctx.clone());
        }
        Self {
            map,
            built_map: map,
            side,
            prefix: prefs.prefix,
            team,
            undo_stack: Vec::new(),
            on_top: prefs.on_top,
            auto_watch: prefs.auto_watch,
            last_clip_poll: 0.0,
            last_imported_nbc: None,
            match_view,
            quick_dock_open: true,
            custom_editor_open: false,
            custom_draft: String::new(),
            my_spec: prefs.my_spec,
            custom_quick: prefs.custom_quick,
            saved_setup_size: None,
            saved_match_size: prefs.match_size,
            entered_match_maximized: false,
            zoom: prefs.zoom,
            persist_prefs,
            plan,
            dirty: false,
            copied: vec![false; n],
            copied_bodies: HashSet::new(),
            flash: None,
            last_clipboard: None,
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
            custom_addons_dir,
            detected_addons_dir,
            bridge_status,
            bridge_banner_dismissed,
            bridge_drawer_open,
            bridge_notice: None,
            updater,
        }
    }

    fn save_prefs(&self) {
        if !self.persist_prefs {
            return;
        }
        Prefs {
            on_top: self.on_top,
            auto_watch: self.auto_watch,
            prefix: self.prefix,
            match_size: self.saved_match_size,
            zoom: self.zoom,
            my_spec: self.my_spec,
            custom_quick: self.custom_quick.clone(),
            addons_dir: self.custom_addons_dir.clone(),
            bridge_banner_dismissed: self.bridge_banner_dismissed,
        }
        .save();
    }

    fn active_addons_dir(&self) -> Option<&Path> {
        self.custom_addons_dir
            .as_deref()
            .or(self.detected_addons_dir.as_deref())
    }

    fn refresh_bridge_status(&mut self) {
        self.bridge_status = self
            .active_addons_dir()
            .map(bridge_installer::detect_status)
            .unwrap_or(BridgeStatus::NotInstalled);
    }

    fn browse_wow_addons_folder(&mut self) {
        if let Some(chosen) = bridge_installer::pick_wow_addons_folder(self.active_addons_dir()) {
            self.custom_addons_dir = Some(chosen);
            self.bridge_notice = None;
            self.refresh_bridge_status();
            self.save_prefs();
        }
    }

    fn install_bridge_addon(&mut self) {
        let target_dir = match self.active_addons_dir().map(Path::to_path_buf) {
            Some(dir) => dir,
            None => match bridge_installer::pick_wow_addons_folder(None) {
                Some(chosen) => {
                    self.custom_addons_dir = Some(chosen.clone());
                    self.save_prefs();
                    chosen
                }
                None => return,
            },
        };

        match bridge_installer::install_to(&target_dir) {
            Ok(_) => {
                self.refresh_bridge_status();
                self.bridge_notice = Some(BridgeNotice::Installed);
                self.bridge_banner_dismissed = true;
                self.save_prefs();
            }
            Err(err) => {
                self.bridge_notice = Some(BridgeNotice::Error(err));
            }
        }
    }

    fn apply_bridge_import(&mut self, imp: bridge::BridgeImport, raw: &str) {
        self.push_undo_labeled("bridge import", true, false);
        self.map = imp.map;
        self.side = imp.side;
        self.team = imp.team;
        self.clear_copied_state();
        self.reset_scroll = true;
        self.was_mid_first = false;
        self.last_imported_nbc = Some(raw.trim().to_string());
        self.dirty = true;
    }

    fn try_import_text(&mut self, raw: &str) -> bool {
        if let Some(imp) = bridge::parse(raw) {
            self.apply_bridge_import(imp, raw);
            true
        } else {
            false
        }
    }

    fn try_import_clipboard(&mut self, only_if_new: bool) -> bool {
        let Ok(mut cb) = arboard::Clipboard::new() else { return false };
        let Ok(text) = cb.get_text() else { return false };
        let trimmed = text.trim();
        if !trimmed.starts_with("NBC1|") {
            return false;
        }
        if only_if_new && self.last_imported_nbc.as_deref() == Some(trimmed) {
            return false;
        }
        self.try_import_text(trimmed)
    }

    fn push_undo(&mut self, restore_copied: bool) {
        self.push_undo_labeled("roster edit", restore_copied, false);
    }

    fn push_undo_labeled(&mut self, action: &'static str, restore_copied: bool, restore_view: bool) {
        if self.undo_stack.len() >= MAX_UNDO {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(UndoSnap {
            action,
            team: self.team.clone(),
            copied_bodies: if restore_copied { self.copied_bodies.clone() } else { HashSet::new() },
            restore_copied,
            restore_view,
            match_view: self.match_view,
            prefix: self.prefix,
            map: self.map,
            side: self.side,
        });
    }

    fn can_undo_now(&self) -> bool {
        self.undo_stack.last().is_some_and(|s| !self.match_view || s.match_view)
    }

    fn undo(&mut self, ctx: &egui::Context) {
        if let Some(prev) = self.undo_stack.pop() {
            self.team = prev.team;
            if prev.restore_copied {
                self.copied_bodies = prev.copied_bodies;
                let context_changed = self.map != prev.map || self.side != prev.side || self.prefix != prev.prefix;
                if self.map != prev.map || self.side != prev.side {
                    self.reset_scroll = true;
                    self.was_mid_first = false;
                }
                if context_changed {
                    self.flash = None;
                    self.defer_collapse = false;
                    self.held_open.clear();
                }
                self.map = prev.map;
                self.built_map = prev.map;
                self.side = prev.side;
                if self.prefix != prev.prefix {
                    self.prefix = prev.prefix;
                    self.save_prefs();
                }
            }
            if prev.restore_view && self.match_view != prev.match_view {
                self.set_match_view(ctx, prev.match_view);
            }
            self.last_full_spec_click = None;
            self.dirty = true;
        }
    }

    fn set_match_view(&mut self, ctx: &egui::Context, enable: bool) {
        if self.match_view == enable {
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
                ctx.send_viewport_cmd(ViewportCommand::InnerSize(self.saved_match_size / self.zoom));
            }
        } else {
            if !maximized && !self.entered_match_maximized && let Some(sz) = current_sz {
                self.saved_match_size = vec2(sz.x.clamp(MATCH_MIN_SIZE.x, 1200.0), sz.y.clamp(MATCH_MIN_SIZE.y, 1200.0));
                self.save_prefs();
            }
            self.entered_match_maximized = false;
            ctx.send_viewport_cmd(ViewportCommand::MinInnerSize(SETUP_MIN_SIZE));
            if !maximized && let Some(sz) = self.saved_setup_size.take() {
                ctx.send_viewport_cmd(ViewportCommand::InnerSize(sz / self.zoom));
            }
        }
        self.match_view = enable;
    }

    fn rebuild_if_dirty(&mut self) {
        if !self.dirty {
            return;
        }
        let map_changed = self.map != self.built_map;
        self.plan = Plan::build(self.map, self.side, &self.team, self.prefix, &self.custom_quick);
        self.built_map = self.map;
        if map_changed {
            self.copied_bodies.clear();
            self.flash = None;
            self.last_clipboard = None;
            self.defer_collapse = false;
            self.held_open.clear();
            self.was_mid_first = false;
            self.reset_scroll = true;
        }
        self.copied = self
            .plan
            .lines
            .iter()
            .map(|l| !l.repeatable && self.copied_bodies.contains(&l.body))
            .collect();
        self.dirty = false;
    }

    fn clear_copied_state(&mut self) {
        self.copied = vec![false; self.plan.lines.len()];
        self.copied_bodies.clear();
        self.flash = None;
        self.last_clipboard = None;
        self.defer_collapse = false;
        self.held_open.clear();
        self.scroll_to_next = None;
        self.pending_realign = false;
        self.was_mid_first = false;
        self.reset_scroll = true;
    }

    fn reset_copied(&mut self) {
        if self.copied.iter().any(|&c| c) || !self.copied_bodies.is_empty() {
            self.push_undo_labeled("reset copied", true, false);
        }
        self.clear_copied_state();
    }

    fn new_match(&mut self, ctx: &egui::Context) {
        self.push_undo_labeled("new match", true, true);
        self.team.clear();
        if let Some(id) = self.my_spec {
            self.team.add(id);
        }
        self.clear_copied_state();
        if self.match_view {
            self.set_match_view(ctx, false);
        }
        self.dirty = true;
    }

    /// Next uncopied line inside Pre-gate + Assignments only.
    fn next_opener_line(&self) -> Option<usize> {
        (0..self.plan.opener_end).find(|&i| !self.copied[i])
    }

    fn copy(&mut self, ctx: &egui::Context, i: usize, from_keyboard: bool) {
        let line = &self.plan.lines[i];
        ctx.copy_text(line.text.clone());
        let body = line.body.clone();
        let label = line.label;
        let is_opener = i < self.plan.opener_end;
        let is_quick = line.repeatable;
        if !is_quick {
            // Prune obsolete bodies from earlier roster edits so an A -> B -> A correction
            // always prompts a fresh callout rather than reviving stale copied state.
            self.copied_bodies.retain(|b| self.plan.lines.iter().any(|l| !l.repeatable && l.body == *b));
            self.copied[i] = true;
            self.copied_bodies.insert(body.clone());
            self.defer_collapse = !from_keyboard;
            if from_keyboard {
                self.held_open.clear();
            } else {
                self.held_open.insert(body.clone());
                if let Some((prev, ..)) = &self.flash {
                    self.held_open.insert(prev.clone());
                }
            }
            if is_opener {
                self.scroll_to_next = Some(from_keyboard);
                self.pending_realign = true;
            }
        }
        self.last_clipboard = Some((line.text.clone(), label, is_quick));
        self.flash = Some((body, label, ctx.input(|inp| inp.time), is_opener, is_quick));
    }

    fn is_flashing(&self, body: &str) -> bool {
        self.flash.as_ref().is_some_and(|(b, ..)| b == body)
    }

    fn opener_flashing(&self) -> bool {
        self.flash.as_ref().is_some_and(|(_, _, _, is_op, _)| *is_op)
    }

    fn quick_flash_label(&self) -> Option<&'static str> {
        self.flash.as_ref().and_then(|(b, lbl, _, _, is_q)| {
            (*is_q && self.plan.lines.iter().any(|l| l.repeatable && l.body == *b)).then_some(*lbl)
        })
    }

    fn active_quick_last_label(&self) -> Option<&'static str> {
        self.last_clipboard.as_ref().and_then(|(t, lbl, is_q)| {
            (*is_q && self.plan.lines.iter().any(|l| l.repeatable && l.text == *t)).then_some(*lbl)
        })
    }

    fn active_last_clipboard(&self) -> Option<(&'static str, bool)> {
        self.last_clipboard.as_ref().and_then(|(t, lbl, is_q)| {
            self.plan.lines.iter().any(|l| l.text == *t).then_some((*lbl, *is_q))
        })
    }

    // ---------------------------------------------------------------- top bar

    fn top_bar(&mut self, ui: &mut Ui) {
        let avail_w = ui.available_width();
        let compact = self.match_view && avail_w < 720.0;
        ui.horizontal_centered(|ui| {
            ui.add(egui::Image::new(&self.brand_tex).fit_to_exact_size(vec2(26.0, 26.0)));
            if !compact {
                ui.add_space(6.0);
                ui.label(egui::RichText::new("Nem: Blitz Caller").font(font_bold(18.0)).color(ACCENT));
            }

            if self.match_view {
                ui.add_space(if compact { 6.0 } else { 14.0 });
                let mut parts = vec![self.map.code().to_string()];
                if !self.team.is_empty() {
                    let s = self.team.summary();
                    parts.push(format!("{}H {}T {}D", s.healers, s.tanks, s.dps));
                }
                let summary = parts.join(" · ");
                status_badge(ui, &summary, TEXT);
            }

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = if compact { 4.0 } else { 6.0 };

                let on_top_label = if compact {
                    if self.on_top { "Pin: ON" } else { "Pin" }
                } else if self.on_top {
                    "On top: ON"
                } else {
                    "On top: off"
                };
                let pin_resp = pill(ui, on_top_label, self.on_top, ACCENT, if compact { 38.0 } else { 92.0 })
                    .on_hover_text("Keep window above WoW (always on top)");
                if pin_resp.clicked() {
                    clear_focus(ui, pin_resp.id);
                    self.on_top = !self.on_top;
                    let level = if self.on_top { WindowLevel::AlwaysOnTop } else { WindowLevel::Normal };
                    ui.ctx().send_viewport_cmd(ViewportCommand::WindowLevel(level));
                    self.save_prefs();
                }

                let chat_label = if compact {
                    self.prefix.label().to_string()
                } else {
                    format!("Chat: {}", self.prefix.label())
                };
                let chat_resp = pill(ui, &chat_label, self.prefix != Prefix::Bg, ACCENT, if compact { 36.0 } else { 86.0 })
                    .on_hover_text(format!("Click to cycle chat prefix (/bg, /i, /p, /ra, none); resets copied markers ({CMD_KEY_LABEL}+Z undoes). Right-click for /bg."));
                if chat_resp.clicked() {
                    clear_focus(ui, chat_resp.id);
                    self.push_undo_labeled("chat prefix change", true, false);
                    self.prefix = self.prefix.next();
                    self.clear_copied_state();
                    self.dirty = true;
                    self.save_prefs();
                } else if chat_resp.secondary_clicked() && self.prefix != Prefix::Bg {
                    clear_focus(ui, chat_resp.id);
                    self.push_undo_labeled("chat prefix change", true, false);
                    self.prefix = Prefix::Bg;
                    self.clear_copied_state();
                    self.dirty = true;
                    self.save_prefs();
                }

                // Neutral action pill when in Match view ("Edit" is an action to leave, not an active mode).
                let mv_label = if compact {
                    "Edit"
                } else if self.match_view {
                    "Edit setup"
                } else {
                    "Match view"
                };
                let mv_resp = action_pill(ui, mv_label, true, if compact { 40.0 } else { 92.0 })
                    .on_hover_text(format!("Toggle compact match overlay (M · {CMD_KEY_LABEL} +/- adjusts text size)"));
                if mv_resp.clicked() {
                    clear_focus(ui, mv_resp.id);
                    let ctx = ui.ctx().clone();
                    self.set_match_view(&ctx, !self.match_view);
                }

                // Visually separate destructive "New" from "Edit" with a subtle divider.
                ui.add_space(if compact { 4.0 } else { 6.0 });
                let (div, _) = ui.allocate_exact_size(vec2(1.0, 18.0), Sense::hover());
                ui.painter().rect_filled(div, CornerRadius::ZERO, BORDER);
                ui.add_space(if compact { 4.0 } else { 6.0 });

                let can_reset = !self.team.is_empty() || self.copied.iter().any(|&c| c);
                let new_label = if compact { "New" } else { "New match" };
                let new_resp = action_pill(ui, new_label, can_reset, if compact { 38.0 } else { 86.0 })
                    .on_hover_text(format!("Clear team and copied state for the next queue ({CMD_KEY_LABEL}+N · {CMD_KEY_LABEL}+Z restores)"));
                if new_resp.clicked() {
                    clear_focus(ui, new_resp.id);
                    let ctx = ui.ctx().clone();
                    self.new_match(&ctx);
                }

                if !compact {
                    let watch_lbl = if self.auto_watch { "Watch: ON" } else { "Watch: off" };
                    let w_resp = pill(ui, watch_lbl, self.auto_watch, GREEN, 82.0)
                        .on_hover_text("Auto-import NBC1 comp strings copied from NemBlitzBridge in WoW");
                    if w_resp.clicked() {
                        clear_focus(ui, w_resp.id);
                        self.auto_watch = !self.auto_watch;
                        self.save_prefs();
                    }

                    let paste_resp = action_pill(ui, "Paste comp", true, 84.0)
                        .on_hover_text(format!("Import an NBC1 comp string from clipboard ({CMD_KEY_LABEL}+V)"));
                    if paste_resp.clicked() {
                        clear_focus(ui, paste_resp.id);
                        self.try_import_clipboard(false);
                    }

                    if !self.match_view {
                        let bridge_resp = bridge_top_pill(ui, &self.bridge_status, self.bridge_drawer_open);
                        if bridge_resp.clicked() {
                            clear_focus(ui, bridge_resp.id);
                            self.bridge_drawer_open = !self.bridge_drawer_open;
                            if self.bridge_drawer_open {
                                self.refresh_bridge_status();
                            }
                        }

                        if let Some(pill_label) = self.updater.top_pill_label() {
                            let upd_resp = update_top_pill(ui, &pill_label, self.updater.drawer_open());
                            if upd_resp.clicked() {
                                clear_focus(ui, upd_resp.id);
                                self.updater.toggle_drawer();
                            }
                        }
                    }
                }
            });
        });
    }

    // --------------------------------------------------------- bridge drawer

    fn bridge_drawer(&mut self, ui: &mut Ui) {
        let installed = matches!(self.bridge_status, BridgeStatus::Installed { .. });
        let border_col = if installed { BORDER } else { ACCENT_DIM };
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
                    bridge_status_chip(ui, &self.bridge_status);

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;

                        let dismiss_resp = bridge_dismiss_button(ui)
                            .on_hover_text("Dismiss (reopen anytime from the Bridge button in the top bar)");
                        if dismiss_resp.clicked() {
                            clear_focus(ui, dismiss_resp.id);
                            self.bridge_drawer_open = false;
                            if !self.bridge_banner_dismissed {
                                self.bridge_banner_dismissed = true;
                                self.save_prefs();
                            }
                        }

                        let (cta_label, accent_cta) = match &self.bridge_status {
                            BridgeStatus::NotInstalled => ("Install addon", true),
                            BridgeStatus::UpdateAvailable { .. } => ("Update addon", true),
                            BridgeStatus::Installed { .. } => ("Reinstall", false),
                        };
                        let cta_resp = if accent_cta {
                            bridge_primary_button(ui, cta_label)
                        } else {
                            bridge_secondary_button(ui, cta_label)
                        };
                        if cta_resp.clicked() {
                            clear_focus(ui, cta_resp.id);
                            self.install_bridge_addon();
                        }

                        let browse_resp = bridge_secondary_button(ui, "Browse WoW folder…")
                            .on_hover_text("Choose your World of Warcraft or _retail_/Interface/AddOns folder");
                        if browse_resp.clicked() {
                            clear_focus(ui, browse_resp.id);
                            self.browse_wow_addons_folder();
                        }

                        let path_w = (ui.available_width() - 6.0).max(0.0);
                        if path_w > 60.0 {
                            let (display_text, tooltip) = match self.active_addons_dir() {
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
                                egui::TextFormat::simple(FontId::new(12.0, FontFamily::Monospace), TEXT_WEAK),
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
                    match &self.bridge_notice {
                        Some(BridgeNotice::Installed) => {
                            status_dot(ui, GREEN);
                            ui.label(
                                egui::RichText::new("Installed. Type /reload if WoW is already open.")
                                    .font(font(11.5))
                                    .color(TEXT_WEAK),
                            );
                        }
                        Some(BridgeNotice::Error(err)) => {
                            ui.label(egui::RichText::new(err).font(font(11.5)).color(ACCENT));
                        }
                        None => {
                            ui.label(
                                egui::RichText::new(
                                    "Auto-fills map, faction, and all 8 teammate specs in Blitz starting rooms.",
                                )
                                .font(font(11.5))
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
                            .font(font(11.5))
                            .color(TEXT_DIM),
                    );

                    match self.updater.state() {
                        UpdaterState::Checking { .. } => {
                            ui.label(egui::RichText::new("Checking for updates…").font(font(11.5)).color(TEXT_WEAK));
                        }
                        UpdaterState::UpToDate { manual: true } => {
                            status_dot(ui, GREEN);
                            ui.label(
                                egui::RichText::new(format!("Up to date (v{CURRENT_VERSION})"))
                                    .font(font(11.5))
                                    .color(TEXT_WEAK),
                            );
                        }
                        UpdaterState::Available(info) => {
                            ui.label(
                                egui::RichText::new(format!("Version v{} is available.", info.version))
                                    .font(font(11.5))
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
                            self.updater.start_check(true, ui.ctx().clone());
                        }
                    });
                });
            });
    }

    // --------------------------------------------------------- update drawer

    fn update_drawer(&mut self, ui: &mut Ui) {
        let state = self.updater.state().clone();
        let is_error = matches!(state, UpdaterState::Error { .. });
        let fill = if is_error { mix(CARD, HORDE, 0.22) } else { CARD };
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
                        // Row 1: status + version transition chip + dismiss (snooze for session).
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            ui.label(
                                egui::RichText::new(format!("Version v{} is available.", info.version))
                                    .font(font_bold(13.0))
                                    .color(TEXT),
                            );
                            version_transition_chip(ui, CURRENT_VERSION, &info.version);

                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                let dismiss = bridge_dismiss_button(ui).on_hover_text("Remind me next launch");
                                if dismiss.clicked() {
                                    clear_focus(ui, dismiss.id);
                                    self.updater.dismiss_drawer();
                                }
                            });
                        });

                        // Row 2: 1-line summary + Release notes link + Download on GitHub CTA.
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.spacing_mut().item_spacing.x = 8.0;
                                let cta = update_primary_button(ui, "Download on GitHub");
                                if cta.clicked() {
                                    clear_focus(ui, cta.id);
                                    updater::open_url_in_browser(&info.release_url);
                                }

                                let notes = update_link_button(ui, "Release notes");
                                if notes.clicked() {
                                    clear_focus(ui, notes.id);
                                    updater::open_url_in_browser(&info.release_url);
                                }

                                if let Some(summary) = &info.summary {
                                    let avail_w = (ui.available_width() - 4.0).max(0.0);
                                    if avail_w > 60.0 {
                                        let (rect, _) = ui.allocate_exact_size(vec2(avail_w, 20.0), Sense::hover());
                                        let mut job = LayoutJob::single_section(
                                            summary.clone(),
                                            egui::TextFormat::simple(font(12.0), TEXT_WEAK),
                                        );
                                        job.wrap.max_width = avail_w;
                                        job.wrap.max_rows = 1;
                                        let galley = ui.painter().layout_job(job);
                                        ui.painter().galley(
                                            egui::pos2(rect.left(), rect.center().y - galley.size().y * 0.5),
                                            galley,
                                            TEXT_WEAK,
                                        );
                                    }
                                }
                            });
                        });
                    }
                    UpdaterState::Error {
                        message,
                        release_url,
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

                                let gh_btn = bridge_secondary_button(ui, "Open GitHub Release");
                                if gh_btn.clicked() {
                                    clear_focus(ui, gh_btn.id);
                                    updater::open_url_in_browser(&release_url);
                                }

                                let retry_btn = bridge_secondary_button(ui, "Retry");
                                if retry_btn.clicked() {
                                    clear_focus(ui, retry_btn.id);
                                    self.updater.start_check(true, ui.ctx().clone());
                                }

                                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                                    ui.label(egui::RichText::new(&message).font(font(12.5)).color(TEXT));
                                });
                            });
                        });
                    }
                    UpdaterState::Idle | UpdaterState::Checking { .. } | UpdaterState::UpToDate { .. } => {}
                }
            });
    }

    // --------------------------------------------------------------- map list

    fn map_list(&mut self, ui: &mut Ui) {
        section_title(ui, "MAP");
        for m in Map::ALL {
            let selected = self.map == m;
            let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 50.0), Sense::click());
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
            p.rect_stroke(rect, CornerRadius::same(theme::RADIUS), stroke, StrokeKind::Inside);
            if selected {
                let bar = Rect::from_min_max(rect.min + vec2(1.0, 4.0), egui::pos2(rect.left() + 4.0, rect.bottom() - 4.0));
                p.rect_filled(bar, CornerRadius::same(2), ACCENT);
            }
            let code_col = if selected { ACCENT } else { TEXT };
            p.text(rect.left_center() + vec2(12.0, 0.0), Align2::LEFT_CENTER, m.code(), font_bold(15.0), code_col);
            let x = rect.left() + 64.0;
            p.text(egui::pos2(x, rect.top() + 9.0), Align2::LEFT_TOP, m.name(), font(13.5), TEXT);
            p.text(egui::pos2(x, rect.bottom() - 8.0), Align2::LEFT_BOTTOM, m.kind(), font(11.5), TEXT_WEAK);
            if resp.clicked() {
                clear_focus(ui, resp.id);
                if !selected {
                    self.push_undo_labeled("map change", true, false);
                    self.map = m;
                    self.dirty = true;
                }
            }
        }
    }

    // ----------------------------------------------------------- team builder

    fn team_builder(&mut self, ui: &mut Ui, panel_h: f32) {
        ui.horizontal(|ui| {
            section_title_inline(ui, "TEAM");
            let full = self.team.len() == MAX_TEAM;
            ui.label(
                egui::RichText::new(format!("{}/{}", self.team.len(), MAX_TEAM))
                    .font(font_bold(12.0))
                    .color(if full { ACCENT } else { TEXT_WEAK }),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let clear_resp = small_button(ui, "Clear", !self.team.is_empty());
                if clear_resp.clicked() {
                    clear_focus(ui, clear_resp.id);
                    self.push_undo_labeled("clear team", false, false);
                    self.team.clear();
                    self.dirty = true;
                }
                let undo_tip = match self.undo_stack.last() {
                    Some(snap) => format!("Undo {} ({CMD_KEY_LABEL}+Z)", snap.action),
                    None => format!("Nothing to undo ({CMD_KEY_LABEL}+Z)"),
                };
                let undo_resp = small_button(ui, "Undo", !self.undo_stack.is_empty())
                    .on_hover_text(undo_tip);
                if undo_resp.clicked() {
                    clear_focus(ui, undo_resp.id);
                    let ctx = ui.ctx().clone();
                    self.undo(&ctx);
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
        for row in 0..2 {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for col in 0..4 {
                    let slot = row * 4 + col;
                    let occupied = slot < self.team.len();
                    let (rect, resp) = ui.allocate_exact_size(
                        vec2(w, 32.0),
                        if occupied { Sense::click() } else { Sense::hover() },
                    );
                    let p = ui.painter();
                    let r = CornerRadius::same(theme::RADIUS);
                    if occupied {
                        let spec_id = self.team.ids()[slot];
                        let s = self.team.spec(slot);
                        let is_mine = self.my_spec == Some(spec_id) && !starred_shown;
                        if is_mine {
                            starred_shown = true;
                        }
                        let raw_cc = theme::class_color(s.class);
                        // Soften pure-white Priest chip slightly so it doesn't overpower the orange NEXT card.
                        let cc = if raw_cc == Color32::WHITE { mix(raw_cc, BG, 0.12) } else { raw_cc };
                        let fill = if resp.hovered() { mix(cc, Color32::BLACK, 0.25) } else { cc };
                        p.rect_filled(rect, r, fill);
                        let base = if is_mine { format!("* {}", s.short) } else { s.short.to_string() };
                        let label_owned = if resp.hovered() { format!("{base} ×") } else { base };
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
                        let player_hdr = match self.team.name(slot) {
                            Some(nm) => format!("{nm} ({})\n", s.short),
                            None => String::new(),
                        };
                        let tip = if self.my_spec == Some(spec_id) {
                            format!("{player_hdr}Click to remove · Right-click to unpin My spec")
                        } else {
                            format!("{player_hdr}Click to remove · Right-click to pin as My spec (auto-fills on New match)")
                        };
                        let resp = resp.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(tip);
                        if resp.secondary_clicked() {
                            clear_focus(ui, resp.id);
                            pin_toggle = Some(spec_id);
                        } else if resp.clicked() && !resp.double_clicked() {
                            clear_focus(ui, resp.id);
                            remove = Some(slot);
                        }
                    } else {
                        p.rect_stroke(rect, r, Stroke::new(1.0, BORDER), StrokeKind::Inside);
                        p.text(rect.center(), Align2::CENTER_CENTER, format!("{}", slot + 1), font(12.0), TEXT_DIM);
                    }
                }
            });
        }
        if let Some(id) = pin_toggle {
            self.my_spec = if self.my_spec == Some(id) { None } else { Some(id) };
            self.save_prefs();
        }
        if let Some(slot) = remove {
            self.push_undo(false);
            self.team.remove(slot);
            self.dirty = true;
        }
        ui.add_space(3.0);
        render_team_summary(ui, &self.team);
        ui.add_space(6.0);

        ui.horizontal(|ui| {
            section_title_inline(ui, "ADD PLAYER");
            ui.add_space(6.0);
            let add_hint = if self.team.len() >= MAX_TEAM {
                "team full · click picked spec or chip to remove"
            } else {
                "left-click add · right-click remove"
            };
            ui.label(egui::RichText::new(add_hint).font(font(11.5)).color(TEXT_DIM));
        });
        section_rule(ui);

        // All 40 specs at once, one row per class.
        let full = self.team.len() >= MAX_TEAM;
        let narrow_team = ui.available_width() < 370.0;
        let name_w = if narrow_team { 92.0 } else { 96.0 };
        let class_font = if narrow_team { 12.2 } else { 13.0 };
        let gap = 5.0;
        let bw = ((ui.available_width() - name_w - gap * 4.0) / 4.0).floor();
        let row_h = ((panel_h - 172.0) / 13.0 - 5.0).clamp(22.0, 28.0).floor();
        ui.spacing_mut().interact_size.y = row_h;
        for class in Class::ALL {
            let cc = theme::class_color(class);
            let label_cc = readable_class_color(class);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                let (rect, _) = ui.allocate_exact_size(vec2(name_w, row_h), Sense::hover());
                ui.painter().text(rect.left_center(), Align2::LEFT_CENTER, class.name(), font(class_font), label_cc);
                for id in specs_of(class) {
                    let s = spec(id);
                    let count = self.team.count_spec(id);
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
                        0.09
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

                    // 3px left-edge role accent bar; dimmed when roster is full so it doesn't overpower text.
                    let role_bar = match s.role {
                        Role::Tank => Some(if disabled { mix(BG, ROLE_TANK, 0.35) } else { ROLE_TANK }),
                        Role::Healer => Some(if disabled { mix(BG, ROLE_HEALER, 0.35) } else { ROLE_HEALER }),
                        _ => None,
                    };
                    if let Some(bar_col) = role_bar {
                        let bar = Rect::from_min_max(
                            rect.min + vec2(1.0, 3.0),
                            egui::pos2(rect.left() + 4.0, rect.bottom() - 3.0),
                        );
                        p.rect_filled(bar, CornerRadius::same(2), bar_col);
                    }

                    // Legible disabled contrast on dark classes (DK, DH, Shaman, Warlock).
                    let txt = if disabled {
                        mix(BG, label_cc, 0.62)
                    } else if hovered || count > 0 {
                        Color32::WHITE
                    } else {
                        mix(cc, Color32::WHITE, 0.30)
                    };
                    let left_inset = if role_bar.is_some() { 6.0 } else { 2.0 };
                    let right_inset = if count >= 2 { 15.0 } else { 2.0 };
                    let text_rect = Rect::from_min_max(
                        egui::pos2(rect.left() + left_inset, rect.top()),
                        egui::pos2((rect.right() - right_inset).max(rect.left() + left_inset + 10.0), rect.bottom()),
                    );
                    let mut spec_font = if bw < 64.0 { 11.0 } else if narrow_team { 11.5 } else { 12.5 };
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
                                ui.label(format!("{} {} ({role_name} · {count} in team · click or right-click to remove)", s.name, class.name()));
                            } else if count > 0 {
                                ui.label(format!("{} {} ({role_name} · {count} in team · right-click to remove)", s.name, class.name()));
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
                                if !full {
                                    self.push_undo(false);
                                    if self.team.add(id) {
                                        self.dirty = true;
                                        if self.team.len() >= MAX_TEAM {
                                            self.last_full_spec_click = Some((id, now));
                                        }
                                    }
                                } else if count > 0 && !resp.double_clicked() {
                                    self.push_undo(false);
                                    if self.team.remove_last_spec(id) {
                                        self.dirty = true;
                                        self.last_full_spec_click = Some((id, now));
                                    }
                                }
                            }
                        } else if resp.secondary_clicked() && count > 0 {
                            clear_focus(ui, resp.id);
                            self.push_undo(false);
                            if self.team.remove_last_spec(id) {
                                self.dirty = true;
                            }
                        }
                    }
                }
            });
        }
    }

    // ---------------------------------------------------------- strategy area

    fn strategy(&mut self, ui: &mut Ui) {
        // Apply any map, prefix, or roster edits from the top/left panels before computing
        // header progress so counts never lag by one frame.
        self.rebuild_if_dirty();

        let ctx = ui.ctx().clone();
        let now = ctx.input(|i| i.time);
        if let Some((_, _, t, _, _)) = &self.flash {
            let left = FLASH_SECS - (now - *t);
            if left <= 0.0 {
                self.flash = None;
            } else {
                ctx.request_repaint_after(Duration::from_secs_f64(left));
            }
        }

        let next = self.next_opener_line();
        let total_opener = self.plan.opener_end;
        let copied_opener = (0..total_opener).filter(|&i| self.copied[i]).count();
        let opener_done = !self.team.is_empty() && total_opener > 0 && next.is_none();

        let avail_w = ui.available_width();
        let header_w = if avail_w >= 820.0 { avail_w } else { (avail_w - 12.0).max(200.0) };
        let split_header = avail_w < 740.0;
        let tight_header = if self.match_view { header_w < 475.0 } else { avail_w < 430.0 };
        let quick_in_clip = self.active_quick_last_label();
        let quick_count = self.plan.sections.get(3).map_or(0, |s| s.lines.len());
        let max_quick_key = quick_count.clamp(1, 9);
        let empty_team_lbl = if self.match_view { "Edit team" } else { "Add team" };

        let (progress_text, progress_col) = if tight_header {
            if self.team.is_empty() && next.is_none() {
                (empty_team_lbl.to_string(), TEXT_WEAK)
            } else if opener_done {
                (format!("{copied_opener}/{total_opener} · Done"), GREEN)
            } else if quick_in_clip.is_some() && copied_opener > 0 {
                (format!("{copied_opener}/{total_opener} · QC"), GREEN)
            } else {
                (format!("{copied_opener}/{total_opener} · Space"), TEXT_WEAK)
            }
        } else if self.team.is_empty() {
            (format!("{copied_opener}/{total_opener} · {empty_team_lbl}"), TEXT_WEAK)
        } else if opener_done {
            (format!("{copied_opener}/{total_opener} · Complete"), GREEN)
        } else if quick_in_clip.is_some() && copied_opener > 0 {
            (format!("{copied_opener}/{total_opener} · Last: Quick"), GREEN)
        } else {
            (format!("{copied_opener}/{total_opener} · Space = next"), TEXT_WEAK)
        };
        let progress_tip = match self.active_last_clipboard() {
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

        // In single-column view, align the header's right rail with the 12px scrollbar gutter
        // so Reset, card Copy chips, the divider, and Hide share one vertical edge.
        ui.allocate_ui(vec2(header_w, 0.0), |ui| {
            // In Match view, the top bar already displays the map code & comp — use a compact 1-row header
            // (Side pills + progress + Reset) to reclaim ~35px for cards.
            if self.match_view {
                ui.horizontal(|ui| {
                    self.render_side_controls(ui, tight_header);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let any = self.copied.iter().any(|&c| c);
                        let reset_resp = small_button(ui, if tight_header { "Reset" } else { "Reset copied" }, any)
                            .on_hover_text(format!("Reset copied markers ({CMD_KEY_LABEL}+Z undoes)"));
                        if reset_resp.clicked() {
                            clear_focus(ui, reset_resp.id);
                            self.reset_copied();
                        }
                        ui.add_space(6.0);
                        status_badge(ui, &progress_text, progress_col)
                            .on_hover_text(&progress_tip);
                    });
                });
            } else {
                ui.horizontal(|ui| {
                    let title_sz = if avail_w < 360.0 { 14.5 } else { 18.5 };
                    let code_sz = if avail_w < 360.0 { 15.5 } else { 19.5 };
                    let mut title_job = LayoutJob::default();
                    title_job.append(self.map.code(), 0.0, egui::TextFormat::simple(font_bold(code_sz), ACCENT));
                    title_job.append(if avail_w < 360.0 { " " } else { "  " }, 0.0, egui::TextFormat::simple(font(title_sz), TEXT));
                    title_job.append(self.map.name(), 0.0, egui::TextFormat::simple(font_bold(title_sz), TEXT));
                    ui.label(title_job);

                    if !split_header {
                        ui.add_space(10.0);
                        self.render_side_controls(ui, false);
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let any = self.copied.iter().any(|&c| c);
                        let reset_label = if tight_header { "Reset" } else { "Reset copied" };
                        let reset_resp = small_button(ui, reset_label, any)
                            .on_hover_text(format!("Reset copied markers ({CMD_KEY_LABEL}+Z undoes)"));
                        if reset_resp.clicked() {
                            clear_focus(ui, reset_resp.id);
                            self.reset_copied();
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
        ui.add_space(6.0);

        // Apply any side change or reset from the header immediately so cards and same-frame
        // keyboard shortcuts never read a stale plan.
        self.rebuild_if_dirty();
        let next = self.next_opener_line();
        let total_opener = self.plan.opener_end;
        let opener_done = !self.team.is_empty() && total_opener > 0 && next.is_none();

        let mut clicked: Option<(usize, bool)> = None;
        // Activates 2-column layout at 1600x900 (avail_w ~= 916px) and wider.
        let two_col = avail_w >= 820.0;

        // Track whether the pointer is inside the strategy area so cards never collapse under the mouse.
        let strat_rect = ui.available_rect_before_wrap();
        let pointer_in_strat = ctx.input(|i| i.pointer.hover_pos().is_some_and(|pos| strat_rect.contains(pos)));
        if !pointer_in_strat {
            self.defer_collapse = false;
            self.held_open.clear();
        }
        let allow_collapse = !self.defer_collapse;
        let mut scroll_next = self.scroll_to_next.take();
        // When copied opener cards finish collapsing (either after flash or after pointer leaves),
        // re-align NEXT cleanly even if a Quick Call flashed in between.
        if self.pending_realign && allow_collapse && !self.opener_flashing() {
            self.pending_realign = false;
            scroll_next = Some(true);
        }

        let quick_count = self.plan.sections.get(3).map_or(0, |s| s.lines.len());
        let max_quick_key = quick_count.clamp(1, 9);

        let reset_scroll_now = std::mem::take(&mut self.reset_scroll);
        if reset_scroll_now {
            self.pending_realign = false;
            scroll_next = None;
        }

        if two_col {
            let gap = 16.0;
            let left_w = ((avail_w - gap) * 0.54).floor();
            let right_w = (avail_w - gap - left_w).floor();
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                // Left column: Pre-gate + Assignments
                ui.allocate_ui_with_layout(vec2(left_w, ui.available_height()), Layout::top_down(Align::Min), |ui| {
                    let mut sa = egui::ScrollArea::vertical()
                        .id_salt("strat_left")
                        .scroll_bar_visibility(ScrollBarVisibility::VisibleWhenNeeded)
                        .auto_shrink([false, false]);
                    if reset_scroll_now {
                        sa = sa.vertical_scroll_offset(0.0);
                    }
                    sa.show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 6.0;
                        for (s_idx, sec) in self.plan.sections.iter().take(2).enumerate() {
                            if s_idx > 0 {
                                ui.add_space(4.0);
                            }
                            self.render_section(ui, sec, next, scroll_next, allow_collapse, None, 2, false, &mut clicked);
                        }
                        ui.add_space(10.0);
                    });
                });

                // Right column: Quick calls pinned at top + Rules & mid-game scrolling cleanly below.
                ui.allocate_ui_with_layout(vec2(right_w, ui.available_height()), Layout::top_down(Align::Min), |ui| {
                    if let Some(quick) = self.plan.sections.get(3) {
                        // Single label with LayoutJob matches section_title height to the pixel (0px offset vs PRE-GATE).
                        let mut qjob = LayoutJob::default();
                        let mut title_fmt = egui::TextFormat::simple(font_bold(11.5), TEXT_WEAK);
                        title_fmt.extra_letter_spacing = 1.1;
                        qjob.append("QUICK CALLS", 0.0, title_fmt);
                        qjob.append(
                            &format!("   keys 1–{max_quick_key} (focused) · repeatable"),
                            0.0,
                            egui::TextFormat::simple(font(11.0), TEXT_DIM),
                        );
                        ui.label(qjob);
                        section_rule(ui);
                        let q_cols = if right_w >= 680.0 { 3 } else { 2 };
                        let right_dense = (ui.available_height() < 560.0).then_some(26.0);
                        self.render_quick_grid(ui, quick, right_dense, q_cols, &mut clicked);
                        ui.add_space(8.0);
                    }
                    let mut sa = egui::ScrollArea::vertical()
                        .id_salt("strat_right")
                        .scroll_bar_visibility(ScrollBarVisibility::VisibleWhenNeeded)
                        .auto_shrink([false, false]);
                    if reset_scroll_now {
                        sa = sa.vertical_scroll_offset(0.0);
                    }
                    sa.show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 6.0;
                        if let Some(mid) = self.plan.sections.get(2) {
                            self.render_section(ui, mid, next, scroll_next, allow_collapse, None, 2, false, &mut clicked);
                        }
                        ui.add_space(10.0);
                    });
                });
            });
        } else {
            // Single column: scrollable Opener + Assignments + Rules on top, compact 1-line Quick Calls dock below.
            let total_h = ui.available_height();
            let compact_cards = total_h < 420.0;
            let medium_match = self.match_view && !compact_cards;
            let tight_dock = total_h < 560.0 || avail_w < 460.0;
            let dense_row_h = if compact_cards || medium_match { 24.0 } else if tight_dock { 26.0 } else { 28.0 };
            let dock_row_gap = if compact_cards || medium_match { 4.0 } else { 5.0 };
            let dock_cols = if avail_w >= 680.0 { 3 } else { 2 };
            // Align dock right edge flush with the top scroll area's 12px scrollbar gutter.
            let dock_w = (avail_w - 12.0).max(200.0);
            let measured_grid_h = self
                .plan
                .sections
                .get(3)
                .map(|q| self.measure_quick_grid_height(ui, q, dock_w, dock_cols, Some(dense_row_h), dock_row_gap))
                .unwrap_or(0.0);
            let dock_chrome = 36.0;
            let sep_h = if compact_cards { 15.0 } else { 19.0 };
            let max_dock_h = (total_h * 0.56).max(162.0);
            let dock_h = if self.quick_dock_open {
                (dock_chrome + measured_grid_h + 4.0).min(max_dock_h)
            } else {
                34.0
            };
            let top_h = (total_h - dock_h - sep_h).max(110.0);

            // Latch mid_first once promoted so clicking Rules cards never demotes Rules back below Opener.
            // If a roster edit later re-opens an uncopied opener/assignment (mid_first flips true -> false),
            // scroll directly to NEXT so the newly active callout is immediately visible.
            let mid_first = opener_done && (self.was_mid_first || (!self.opener_flashing() && allow_collapse));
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
                sa.show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = if compact_cards { 4.0 } else if medium_match { 4.5 } else { 6.0 };
                    for (pos, idx) in top_order.into_iter().enumerate() {
                        if let Some(sec) = self.plan.sections.get(idx) {
                            if pos > 0 {
                                ui.add_space(if compact_cards || medium_match { 2.0 } else { 4.0 });
                            }
                            self.render_section(ui, sec, next, scroll_next, allow_collapse, Some(dense_row_h), dock_cols, compact_cards || medium_match, &mut clicked);
                        }
                    }
                    ui.add_space(6.0);
                });
            });

            ui.scope(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                let sep_pad = if compact_cards { 1.0 } else { 3.0 };
                ui.add_space(sep_pad);
                let (sep, _) = ui.allocate_exact_size(vec2(dock_w, 1.0), Sense::hover());
                ui.painter().rect_filled(sep, CornerRadius::ZERO, BORDER);
                ui.add_space(sep_pad);
            });

            ui.allocate_ui_with_layout(vec2(dock_w, ui.available_height()), Layout::top_down(Align::Min), |ui| {
                ui.spacing_mut().item_spacing.y = 5.0;
                ui.horizontal(|ui| {
                    section_title_inline(ui, "QUICK CALLS");
                    ui.add_space(6.0);
                    if !self.quick_dock_open && let Some(lbl) = self.quick_flash_label() {
                        ui.label(egui::RichText::new(format!("Copied: {lbl}")).font(font_bold(11.0)).color(GREEN));
                    } else if !self.quick_dock_open
                        && let Some(lbl) = self.active_quick_last_label()
                    {
                        ui.label(
                            egui::RichText::new(format!("Last: {lbl}"))
                                .font(font(11.0))
                                .color(mix(TEXT_WEAK, GREEN, 0.75)),
                        );
                    } else {
                        let hint = if dock_w < 380.0 {
                            format!("keys 1–{max_quick_key} · focused")
                        } else {
                            format!("keys 1–{max_quick_key} (focused) · repeatable")
                        };
                        ui.label(egui::RichText::new(hint).font(font(11.0)).color(TEXT_DIM));
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let toggle_lbl = if self.quick_dock_open { "Hide" } else { "Show" };
                        let resp = small_button(ui, toggle_lbl, true);
                        if resp.clicked() {
                            clear_focus(ui, resp.id);
                            self.quick_dock_open = !self.quick_dock_open;
                        }
                        let custom_lbl = if self.custom_editor_open { "Done" } else { "Custom" };
                        let c_resp = small_button(ui, custom_lbl, true)
                            .on_hover_text("Add or remove up to 4 personal quick calls (saved automatically)");
                        if c_resp.clicked() {
                            clear_focus(ui, c_resp.id);
                            self.custom_editor_open = !self.custom_editor_open;
                            if self.custom_editor_open {
                                self.quick_dock_open = true;
                            }
                        }
                    });
                });

                if self.quick_dock_open && self.custom_editor_open {
                    let mut remove_custom: Option<usize> = None;
                    let mut add_custom = false;
                    ui.horizontal(|ui| {
                        let can_add = self.custom_quick.len() < MAX_CUSTOM_QUICK;
                        let te = egui::TextEdit::singleline(&mut self.custom_draft)
                            .hint_text(if can_add { "Add custom quick call..." } else { "Max 4 custom calls reached" })
                            .desired_width((dock_w - 64.0).max(120.0));
                        let resp = ui.add_enabled(can_add, te);
                        if can_add && resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                            add_custom = true;
                        }
                        if small_button(ui, "Add", can_add && !sanitize(&self.custom_draft).is_empty()).clicked() {
                            add_custom = true;
                        }
                    });
                    if !self.custom_quick.is_empty() {
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
                            for (idx, q) in self.custom_quick.iter().enumerate() {
                                let short = if q.len() > 26 { format!("{}... ×", &q[..23]) } else { format!("{q} ×") };
                                if small_button(ui, &short, true).on_hover_text(q).clicked() {
                                    remove_custom = Some(idx);
                                }
                            }
                        });
                    }
                    if add_custom && self.custom_quick.len() < MAX_CUSTOM_QUICK {
                        let clean = sanitize(&self.custom_draft);
                        if !clean.is_empty() {
                            self.custom_quick.push(clean);
                            self.custom_draft.clear();
                            self.save_prefs();
                            self.dirty = true;
                        }
                    }
                    if let Some(idx) = remove_custom {
                        self.custom_quick.remove(idx);
                        self.save_prefs();
                        self.dirty = true;
                    }
                }

                if self.quick_dock_open && let Some(quick) = self.plan.sections.get(3) {
                    egui::ScrollArea::vertical()
                        .id_salt("strat_quick_dock")
                        .scroll_bar_visibility(ScrollBarVisibility::VisibleWhenNeeded)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing.y = dock_row_gap;
                            self.render_quick_grid(ui, quick, Some(dense_row_h), dock_cols, &mut clicked);
                        });
                }
            });
        }

        // Keyboard shortcuts: non-repeating, guarded against text input and focused widgets.
        let text_editing = ctx.egui_wants_keyboard_input();
        let any_widget_focused = self.had_focus_at_frame_start || ctx.memory(|m| m.focused().is_some());
        let (key_copy, quick_num) = if text_editing {
            (false, None)
        } else {
            ctx.input(|inp| {
                let mut copy_next = false;
                let mut num: Option<usize> = None;
                for ev in &inp.events {
                    if let Event::Key { key, pressed: true, repeat: false, modifiers, .. } = ev {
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
                        }
                    }
                }
                (copy_next, num)
            })
        };

        if let Some((i, from_pointer)) = clicked {
            let repeat = if from_pointer && let Some(pos) = ctx.input(|inp| inp.pointer.interact_pos()) {
                let is_rep = !self.plan.lines[i].repeatable
                    && self.last_card_click.is_some_and(|(t, p)| now - t < 0.5 && p.distance(pos) < 4.0);
                self.last_card_click = Some((now, pos));
                is_rep
            } else {
                false
            };
            if !repeat {
                self.copy(&ctx, i, !from_pointer);
            }
        } else if let Some(q_idx) = quick_num {
            if let Some(quick_sec) = self.plan.sections.get(3) {
                let target = quick_sec.lines.start + q_idx;
                if target < quick_sec.lines.end {
                    self.copy(&ctx, target, true);
                }
            }
        } else if key_copy && let Some(i) = next {
            self.copy(&ctx, i, true);
        }
    }

    fn render_side_controls(&mut self, ui: &mut Ui, compact: bool) {
        if let Some((a_lbl, h_lbl)) = self.map.side_labels() {
            for (side, lbl, accent) in [
                (Side::Alliance, a_lbl, theme::ALLIANCE),
                (Side::Horde, h_lbl, theme::HORDE),
            ] {
                let resp = pill(ui, lbl, self.side == side, accent, if compact { 82.0 } else { 96.0 });
                if resp.clicked() {
                    clear_focus(ui, resp.id);
                    if self.side != side {
                        self.push_undo_labeled("side change", true, false);
                        self.side = side;
                        self.clear_copied_state();
                        self.dirty = true;
                    }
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
        next: Option<usize>,
        scroll_next: Option<bool>,
        allow_collapse: bool,
        dense_quick_h: Option<f32>,
        quick_cols: usize,
        compact_cards: bool,
        clicked: &mut Option<(usize, bool)>,
    ) {
        section_title(ui, &sec.title.to_ascii_uppercase());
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
            self.render_quick_grid(ui, sec, dense_quick_h, quick_cols, clicked);
        } else {
            for i in sec.lines.clone() {
                let line = &self.plan.lines[i];
                let flashing = self.is_flashing(&line.body);
                let in_clipboard = self.last_clipboard.as_ref().is_some_and(|(t, ..)| t == &line.text);
                let is_next = next == Some(i);
                let state = CardState { copied: self.copied[i], flashing, in_clipboard, next: is_next, compact: compact_cards };
                let resp = if (allow_collapse || !self.held_open.contains(&line.body))
                    && state.copied
                    && !state.flashing
                    && !state.next
                {
                    compact_copied_card(ui, line, in_clipboard)
                } else {
                    card(ui, line, state)
                };
                if is_next && let Some(from_kb) = scroll_next {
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
        ui: &Ui,
        sec: &ViewSection,
        avail_w: f32,
        cols: usize,
        dense_h: Option<f32>,
        row_gap: f32,
    ) -> f32 {
        let ids: Vec<usize> = sec.lines.clone().collect();
        if ids.is_empty() {
            return 0.0;
        }
        let gap = 6.0;
        let tile_w = ((avail_w - gap * (cols as f32 - 1.0)) / cols as f32).floor().max(130.0);
        let mut total = 0.0f32;
        for (idx, row) in ids.chunks(cols).enumerate() {
            let row_h = if let Some(dh) = dense_h {
                dh
            } else {
                let mut h = 44.0f32;
                for &i in row {
                    let line = &self.plan.lines[i];
                    let g = ui.painter().layout(line.body.clone(), font(12.5), TEXT, tile_w - 18.0);
                    h = h.max(7.0 + 16.0 + 3.0 + g.size().y + 7.0);
                }
                h
            };
            if idx > 0 {
                total += row_gap;
            }
            total += row_h;
        }
        total
    }

    fn render_quick_grid(
        &self,
        ui: &mut Ui,
        sec: &ViewSection,
        dense_h: Option<f32>,
        cols: usize,
        clicked: &mut Option<(usize, bool)>,
    ) {
        let ids: Vec<usize> = sec.lines.clone().collect();
        let gap = 6.0;
        let tile_w = ((ui.available_width() - gap * (cols as f32 - 1.0)) / cols as f32).floor().max(130.0);
        for (row_idx, row) in ids.chunks(cols).enumerate() {
            let row_h = if let Some(dh) = dense_h {
                dh
            } else {
                let mut h = 44.0f32;
                for &i in row {
                    let line = &self.plan.lines[i];
                    let g = ui.painter().layout(line.body.clone(), font(12.5), TEXT, tile_w - 18.0);
                    h = h.max(7.0 + 16.0 + 3.0 + g.size().y + 7.0);
                }
                h
            };
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for (col_idx, &i) in row.iter().enumerate() {
                    let line = &self.plan.lines[i];
                    let flashing = self.is_flashing(&line.body);
                    let last_copied = self.last_clipboard.as_ref().is_some_and(|(t, ..)| t == &line.text);
                    let num = row_idx * cols + col_idx + 1;
                    let hotkey = (num <= 9).then_some(num);
                    let resp = if dense_h.is_some() {
                        quick_tile_dense(ui, line, tile_w, row_h, flashing, last_copied, hotkey)
                    } else {
                        quick_tile(ui, line, tile_w, row_h, flashing, last_copied, hotkey)
                    };
                    if resp.clicked() {
                        clear_focus(ui, resp.id);
                        *clicked = Some((i, resp.clicked_by(egui::PointerButton::Primary)));
                    }
                }
            });
        }
    }
}

impl BlitzApp {
    fn render_frame(&mut self, ui: &mut Ui) -> (Option<Rect>, Option<Rect>, Rect) {
        // Snapshot widget focus before any panel button can clear focus on Space/Enter activation.
        self.had_focus_at_frame_start = ui.ctx().memory(|m| m.focused().is_some());

        // Poll background update-check events.
        self.updater.poll();
        if self.updater.is_busy() {
            ui.ctx().request_repaint_after(Duration::from_millis(100));
        }

        // Apply pending MinInnerSize on the frame after zoom_factor changed (egui-winit scales by active zoom).
        if self.pending_min_size {
            self.pending_min_size = false;
            let min_sz = if self.match_view { MATCH_MIN_SIZE } else { SETUP_MIN_SIZE };
            ui.ctx().send_viewport_cmd(ViewportCommand::MinInnerSize(min_sz));
        }

        // Persist Match view size dynamically when user resizes and releases mouse.
        if self.match_view && self.persist_prefs {
            let (maximized, cur_sz, pointer_down) = ui.ctx().input(|i| {
                (
                    i.viewport().maximized.unwrap_or(false),
                    i.viewport().inner_rect.map(|r| r.size()),
                    i.pointer.any_down(),
                )
            });
            if !maximized && !pointer_down && let Some(sz) = cur_sz {
                if self.entered_match_maximized {
                    self.entered_match_maximized = false;
                    ui.ctx().send_viewport_cmd(ViewportCommand::InnerSize(self.saved_match_size / self.zoom));
                } else {
                    let unzoomed = sz * self.zoom;
                    let clamped = vec2(unzoomed.x.clamp(MATCH_MIN_SIZE.x, 1200.0), unzoomed.y.clamp(MATCH_MIN_SIZE.y, 1200.0));
                    if (clamped.x - self.saved_match_size.x).abs() > 4.0 || (clamped.y - self.saved_match_size.y).abs() > 4.0 {
                        self.saved_match_size = clamped;
                        self.save_prefs();
                    }
                }
            }
        }

        // Periodic clipboard auto-watch for NBC1 strings copied from NemBlitzBridge.
        if self.auto_watch && self.persist_prefs {
            let now = ui.ctx().input(|i| i.time);
            if now - self.last_clip_poll >= 0.7 {
                self.last_clip_poll = now;
                self.try_import_clipboard(true);
            }
            ui.ctx().request_repaint_after(Duration::from_millis(700));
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
                    Event::Key { key, pressed: true, repeat: false, modifiers, .. } => {
                        if modifiers.command {
                            match key {
                                Key::Z if !modifiers.shift && !modifiers.alt && !text_editing => undo = true,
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
        if do_undo && self.can_undo_now() {
            let ctx = ui.ctx().clone();
            self.undo(&ctx);
        }
        if do_new && (!self.team.is_empty() || self.copied.iter().any(|&c| c)) {
            let ctx = ui.ctx().clone();
            self.new_match(&ctx);
        }
        if do_match_toggle {
            let ctx = ui.ctx().clone();
            self.set_match_view(&ctx, !self.match_view);
        }
        if zoom_delta != 0 {
            let win_sz = ui.ctx().input(|i| {
                i.viewport().inner_rect.map_or(
                    if self.match_view { MATCH_DEFAULT_SIZE } else { vec2(1180.0, 760.0) },
                    |r| r.size(),
                )
            }) * self.zoom;
            let min_sz = if self.match_view { MATCH_MIN_SIZE } else { SETUP_MIN_SIZE };
            let max_z = (win_sz.x / min_sz.x).min(win_sz.y / min_sz.y).clamp(1.0, 1.25);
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

        self.rebuild_if_dirty();

        let top_resp = egui::Panel::top("top")
            .exact_size(52.0)
            .frame(Frame::new().fill(BG_SIDE).inner_margin(Margin::symmetric(14, 8)))
            .show(ui, |ui| self.top_bar(ui));
        let r = top_resp.response.rect;
        ui.painter().line_segment([egui::pos2(r.left(), r.bottom() - 0.5), egui::pos2(r.right(), r.bottom() - 0.5)], Stroke::new(1.0, BORDER));

        let mut update_drawer_rect = None;
        if !self.match_view && self.updater.drawer_open() {
            let upd_resp = egui::Panel::top("update_drawer")
                .frame(Frame::new().fill(BG_SIDE).inner_margin(Margin::symmetric(14, 6)))
                .show(ui, |ui| self.update_drawer(ui));
            let ur = upd_resp.response.rect;
            update_drawer_rect = Some(ur);
            ui.painter().line_segment(
                [egui::pos2(ur.left(), ur.bottom() - 0.5), egui::pos2(ur.right(), ur.bottom() - 0.5)],
                Stroke::new(1.0, BORDER),
            );
        }

        let mut bridge_drawer_rect = None;
        if !self.match_view && self.bridge_drawer_open {
            let drawer_resp = egui::Panel::top("bridge_drawer")
                .frame(Frame::new().fill(BG_SIDE).inner_margin(Margin::symmetric(14, 6)))
                .show(ui, |ui| self.bridge_drawer(ui));
            let dr = drawer_resp.response.rect;
            bridge_drawer_rect = Some(dr);
            ui.painter().line_segment(
                [egui::pos2(dr.left(), dr.bottom() - 0.5), egui::pos2(dr.right(), dr.bottom() - 0.5)],
                Stroke::new(1.0, BORDER),
            );
        }

        if !self.match_view {
            let maps_resp = egui::Panel::left("maps")
                .exact_size(232.0)
                .resizable(false)
                .frame(Frame::new().fill(BG_SIDE).inner_margin(Margin::symmetric(12, 10)))
                .show(ui, |ui| {
                    egui::ScrollArea::vertical()
                        .id_salt("map_scroll")
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing.y = 6.0;
                            self.map_list(ui);
                        });
                });
            let mr = maps_resp.response.rect;
            ui.painter().line_segment([egui::pos2(mr.right() - 0.5, mr.top()), egui::pos2(mr.right() - 0.5, mr.bottom())], Stroke::new(1.0, BORDER));

            let team_w = if ui.available_width() < 860.0 { 384.0 } else { 420.0 };
            let team_resp = egui::Panel::left("team")
                .exact_size(team_w)
                .resizable(false)
                .frame(Frame::new().fill(BG).inner_margin(Margin::symmetric(14, 10)))
                .show(ui, |ui| {
                    let panel_h = ui.available_height();
                    egui::ScrollArea::vertical()
                        .id_salt("team_scroll")
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing.y = 5.0;
                            self.team_builder(ui, panel_h);
                        });
                });
            let tr = team_resp.response.rect;
            ui.painter().line_segment([egui::pos2(tr.right() - 0.5, tr.top()), egui::pos2(tr.right() - 0.5, tr.bottom())], Stroke::new(1.0, BORDER));
        }

        let central_resp = egui::CentralPanel::default()
            .frame(Frame::new().fill(BG).inner_margin(Margin::symmetric(16, 10)))
            .show(ui, |ui| self.strategy(ui));

        if self.dirty {
            ui.ctx().request_repaint();
        }
        (update_drawer_rect, bridge_drawer_rect, central_resp.response.rect)
    }
}

impl eframe::App for BlitzApp {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let _ = self.render_frame(ui);
    }
}

// ------------------------------------------------------------------ widgets

fn clear_focus(ui: &Ui, id: egui::Id) {
    ui.memory_mut(|m| m.surrender_focus(id));
}

fn render_team_summary(ui: &mut Ui, team: &Team) {
    let sm = team.summary();
    let mut job = LayoutJob::default();
    let sep = egui::TextFormat::simple(font(12.0), TEXT_DIM);
    let h_col = if sm.healers > 0 { ROLE_HEALER } else { TEXT_WEAK };
    let t_col = if sm.tanks > 0 { ROLE_TANK } else { TEXT_WEAK };
    let s_col = if sm.stealth > 0 { ACCENT } else { TEXT_WEAK };

    let h_font = if sm.healers > 0 { font_bold(12.0) } else { font(12.0) };
    let t_font = if sm.tanks > 0 { font_bold(12.0) } else { font(12.0) };
    let s_font = if sm.stealth > 0 { font_bold(12.0) } else { font(12.0) };

    job.append(&format!("{} {}", sm.healers, if sm.healers == 1 { "healer" } else { "healers" }), 0.0, egui::TextFormat::simple(h_font, h_col));
    job.append("  ·  ", 0.0, sep.clone());
    job.append(&format!("{} {}", sm.tanks, if sm.tanks == 1 { "tank" } else { "tanks" }), 0.0, egui::TextFormat::simple(t_font, t_col));
    job.append("  ·  ", 0.0, sep.clone());
    job.append(&format!("{} DPS ({}m {}r)", sm.dps, sm.melee, sm.ranged), 0.0, egui::TextFormat::simple(font(12.0), TEXT_WEAK));
    job.append("  ·  ", 0.0, sep);
    job.append(&format!("{} stealth", sm.stealth), 0.0, egui::TextFormat::simple(s_font, s_col));
    ui.label(job);
}

#[derive(Clone, Copy)]
struct CardState {
    copied: bool,
    flashing: bool,
    in_clipboard: bool,
    next: bool,
    compact: bool,
}

fn card(ui: &mut Ui, line: &Line, st: CardState) -> egui::Response {
    let pad = if st.compact { 5.5 } else { 11.0 };
    let header_h = if st.compact { 16.5 } else { 17.0 };
    let body_size = if st.compact { 13.0 } else { 14.0 };
    let width = ui.available_width();
    let text_col = if st.copied && !st.flashing { TEXT_WEAK } else { TEXT };

    let mut job = LayoutJob::default();
    job.wrap.max_width = width - pad * 2.0 - 4.0;
    if line.prefix_len > 0 {
        job.append(&line.text[..line.prefix_len], 0.0, egui::TextFormat::simple(font(body_size), TEXT_DIM));
    }
    job.append(&line.body, 0.0, egui::TextFormat::simple(font(body_size), text_col));
    let galley = ui.painter().layout_job(job);

    let height = pad + header_h + 4.0 + galley.size().y + pad;
    let (rect, resp) = ui.allocate_exact_size(vec2(width, height), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let p = ui.painter();
    let r = CornerRadius::same(theme::RADIUS);

    let fill = if resp.hovered() {
        CARD_HOVER
    } else if st.next && !st.flashing {
        mix(CARD, ACCENT, 0.07)
    } else if st.copied && !st.flashing {
        CARD_DONE
    } else {
        CARD
    };
    p.rect_filled(rect, r, fill);
    let stroke = if st.flashing {
        Stroke::new(2.0, GREEN)
    } else if resp.has_focus() {
        Stroke::new(1.5, Color32::WHITE)
    } else if st.next {
        Stroke::new(1.5, ACCENT)
    } else {
        Stroke::new(1.0, BORDER)
    };
    p.rect_stroke(rect, r, stroke, StrokeKind::Inside);

    if st.flashing || st.next {
        let bar_col = if st.flashing { GREEN } else { ACCENT };
        let bar = Rect::from_min_max(rect.min + vec2(1.0, 4.0), egui::pos2(rect.left() + 4.0, rect.bottom() - 4.0));
        p.rect_filled(bar, CornerRadius::same(2), bar_col);
    }

    let left_x = rect.left() + pad + 4.0;
    let top = rect.top() + pad;
    let mut x = left_x;
    let label = match line.part {
        Some((a, b)) => format!("{}  {a}/{b}", line.label.to_ascii_uppercase()),
        None => line.label.to_ascii_uppercase(),
    };
    let lr = p.text(egui::pos2(x, top), Align2::LEFT_TOP, label, font_bold(11.0), if st.next { ACCENT } else { TEXT_WEAK });
    x = lr.right() + 10.0;
    if st.flashing {
        tag(p, x, top, "COPIED", GREEN);
    } else if st.next {
        tag(p, x, top, "NEXT", ACCENT);
    } else if st.in_clipboard {
        tag(p, x, top, "LAST COPIED", GREEN);
    } else if st.copied {
        tag(p, x, top, "COPIED", TEXT_DIM);
    }

    let (chip_w, chip_h, chip_y, chip_font) = if st.compact {
        (52.0, 19.0, top - 1.5, 11.5)
    } else {
        (56.0, 21.0, top - 3.0, 12.0)
    };
    let chip = Rect::from_min_size(egui::pos2(rect.right() - pad - chip_w, chip_y), vec2(chip_w, chip_h));
    let chip_fill = if st.flashing {
        mix(CARD, GREEN, 0.3)
    } else if resp.hovered() {
        ACCENT_DIM
    } else if st.next {
        mix(CARD, ACCENT, 0.24)
    } else {
        mix(CARD, BORDER, 0.6)
    };
    p.rect_filled(chip, CornerRadius::same(4), chip_fill);
    if st.next && !st.flashing {
        p.rect_stroke(chip, CornerRadius::same(4), Stroke::new(1.0, ACCENT), StrokeKind::Inside);
    }
    let chip_text = if st.flashing { "Copied" } else { "Copy" };
    p.text(chip.center(), Align2::CENTER_CENTER, chip_text, font_bold(chip_font), TEXT);

    let bytes = line.text.len();
    if bytes >= CHAT_LIMIT - 25 || line.part.is_some() {
        let bcol = if bytes > CHAT_LIMIT - 15 { ACCENT } else { TEXT_DIM };
        p.text(
            egui::pos2(chip.left() - 10.0, top),
            Align2::RIGHT_TOP,
            format!("{bytes}/{CHAT_LIMIT}"),
            font(11.0),
            bcol,
        );
    }

    p.galley(egui::pos2(left_x, top + header_h + 4.0), galley, text_col);
    resp
}

/// Collapsed 1-line row for already-copied opener/mid-game cards; click re-copies.
fn compact_copied_card(ui: &mut Ui, line: &Line, in_clipboard: bool) -> egui::Response {
    let width = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 30.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(&line.text);
    let p = ui.painter();
    let r = CornerRadius::same(theme::RADIUS);

    let fill = if resp.hovered() { CARD_HOVER } else { CARD_DONE };
    p.rect_filled(rect, r, fill);
    let stroke = if resp.has_focus() { Stroke::new(1.5, Color32::WHITE) } else { Stroke::new(1.0, BORDER) };
    p.rect_stroke(rect, r, stroke, StrokeKind::Inside);

    let pad = 12.0;
    let label = match line.part {
        Some((a, b)) => format!("{} {a}/{b}", line.label.to_ascii_uppercase()),
        None => line.label.to_ascii_uppercase(),
    };
    let lr = p.text(egui::pos2(rect.left() + pad, rect.center().y), Align2::LEFT_CENTER, label, font_bold(10.5), TEXT_DIM);
    let tag_x = lr.right() + 8.0;
    let (badge_lbl, badge_col) = if in_clipboard {
        ("LAST COPIED", GREEN)
    } else {
        ("COPIED", TEXT_DIM)
    };
    let tag_rect = tag(p, tag_x, rect.center().y - 7.5, badge_lbl, badge_col);

    let preview_x = tag_rect.right() + 8.0;
    let right_pad = if resp.hovered() { 68.0 } else { 14.0 };
    let max_w = (rect.right() - right_pad - preview_x).max(0.0);
    if max_w > 40.0 {
        let mut job = LayoutJob::single_section(line.body.clone(), egui::TextFormat::simple(font(12.0), TEXT_DIM));
        job.wrap.max_width = max_w;
        job.wrap.max_rows = 1;
        job.wrap.break_anywhere = true;
        let galley = p.layout_job(job);
        p.galley(egui::pos2(preview_x, rect.center().y - galley.size().y * 0.5), galley, TEXT_DIM);
    }

    if resp.hovered() {
        let chip = Rect::from_min_size(egui::pos2(rect.right() - pad - 54.0, rect.center().y - 10.0), vec2(54.0, 20.0));
        p.rect_filled(chip, CornerRadius::same(4), ACCENT_DIM);
        p.text(chip.center(), Align2::CENTER_CENTER, "Copy", font_bold(11.5), TEXT);
    }
    resp
}

fn quick_tile(
    ui: &mut Ui,
    line: &Line,
    width: f32,
    height: f32,
    flashing: bool,
    last_copied: bool,
    hotkey: Option<usize>,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(width, height), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let p = ui.painter();
    let r = CornerRadius::same(theme::RADIUS);

    let fill = if flashing {
        mix(CARD, GREEN, 0.16)
    } else if resp.hovered() {
        CARD_HOVER
    } else {
        CARD
    };
    p.rect_filled(rect, r, fill);
    let stroke = if flashing {
        Stroke::new(2.0, GREEN)
    } else if resp.has_focus() {
        Stroke::new(1.5, Color32::WHITE)
    } else if resp.hovered() {
        Stroke::new(1.5, ACCENT)
    } else if last_copied {
        Stroke::new(1.2, mix(BORDER, GREEN, 0.65))
    } else {
        Stroke::new(1.0, BORDER)
    };
    p.rect_stroke(rect, r, stroke, StrokeKind::Inside);

    let pad = 9.0;
    let top = rect.top() + pad - 2.0;
    let mut label_x = rect.left() + pad;
    if let Some(n) = hotkey {
        let key_rect = Rect::from_min_size(egui::pos2(label_x, top - 0.5), vec2(15.0, 15.0));
        p.rect_filled(key_rect, CornerRadius::same(3), BG_SIDE);
        let key_col = if flashing || last_copied { GREEN } else if resp.hovered() { ACCENT } else { BORDER };
        let num_col = if flashing || last_copied { GREEN } else if resp.hovered() { ACCENT } else { TEXT_WEAK };
        p.rect_stroke(key_rect, CornerRadius::same(3), Stroke::new(1.0, key_col), StrokeKind::Inside);
        p.text(key_rect.center(), Align2::CENTER_CENTER, format!("{n}"), font_bold(10.0), num_col);
        label_x = key_rect.right() + 6.0;
    }

    let label_col = if flashing { GREEN } else if resp.hovered() { ACCENT } else { TEXT_WEAK };
    // In 2-line mode, show the concise left segment before " - " as the uppercase header tag
    // so it scans cleanly above the full action body without repeating it.
    let header_tag = line.label.split(" - ").next().unwrap_or(line.label);
    let status_w = if flashing { 46.0 } else if last_copied { 36.0 } else { 0.0 };
    let header_max_w = (rect.right() - pad - label_x - status_w).max(20.0);
    let mut header_job = LayoutJob::single_section(
        header_tag.to_ascii_uppercase(),
        egui::TextFormat::simple(font_bold(10.5), label_col),
    );
    header_job.wrap.max_width = header_max_w;
    header_job.wrap.max_rows = 1;
    let header_g = p.layout_job(header_job);
    p.galley(egui::pos2(label_x, top), header_g, label_col);
    if flashing {
        p.text(egui::pos2(rect.right() - pad, top), Align2::RIGHT_TOP, "COPIED", font_bold(10.0), GREEN);
    } else if last_copied {
        p.text(egui::pos2(rect.right() - pad, top), Align2::RIGHT_TOP, "LAST", font_bold(10.0), GREEN);
    }
    let galley = p.layout(line.body.clone(), font(12.5), TEXT, width - pad * 2.0);
    p.galley(egui::pos2(rect.left() + pad, top + 16.5), galley, TEXT);
    resp
}

/// Dense 1-line Quick Call tile for compact viewports (960x620 and 420x480): `[1] Inc DR - need 2`.
fn quick_tile_dense(
    ui: &mut Ui,
    line: &Line,
    width: f32,
    height: f32,
    flashing: bool,
    last_copied: bool,
    hotkey: Option<usize>,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(width, height), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(&line.text);
    let p = ui.painter();
    let r = CornerRadius::same(theme::RADIUS);

    let fill = if flashing {
        mix(CARD, GREEN, 0.18)
    } else if resp.hovered() {
        CARD_HOVER
    } else {
        CARD
    };
    p.rect_filled(rect, r, fill);
    let stroke = if flashing {
        Stroke::new(2.0, GREEN)
    } else if resp.has_focus() {
        Stroke::new(1.5, Color32::WHITE)
    } else if resp.hovered() {
        Stroke::new(1.5, ACCENT)
    } else if last_copied {
        Stroke::new(1.2, mix(BORDER, GREEN, 0.65))
    } else {
        Stroke::new(1.0, BORDER)
    };
    p.rect_stroke(rect, r, stroke, StrokeKind::Inside);

    let pad = 7.0;
    let mut x = rect.left() + pad;
    if let Some(n) = hotkey {
        let key_rect = Rect::from_min_size(egui::pos2(x, rect.center().y - 8.0), vec2(16.0, 16.0));
        p.rect_filled(key_rect, CornerRadius::same(3), BG_SIDE);
        let key_col = if flashing || last_copied { GREEN } else if resp.hovered() { ACCENT } else { BORDER };
        let num_col = if flashing || last_copied { GREEN } else if resp.hovered() { ACCENT } else { TEXT_WEAK };
        p.rect_stroke(key_rect, CornerRadius::same(3), Stroke::new(1.0, key_col), StrokeKind::Inside);
        p.text(key_rect.center(), Align2::CENTER_CENTER, format!("{n}"), font_bold(11.0), num_col);
        x = key_rect.right() + 6.0;
    }

    let right_badge_w = if last_copied && !flashing { 12.0 } else { 0.0 };
    let max_w = (rect.right() - pad - right_badge_w - x).max(20.0);
    let col = if flashing { GREEN } else { TEXT };
    // Uniform semibold action labels across every dense tile (full /bg message stays in tooltip & clipboard).
    // Step down font size if a long label would otherwise truncate when the last-copied dot is shown.
    let mut g = p.layout_no_wrap(line.label.to_string(), font_bold(11.5), col);
    if g.size().x > max_w {
        g = p.layout_no_wrap(line.label.to_string(), font_bold(10.5), col);
    }
    if g.size().x > max_w {
        let mut job = LayoutJob::single_section(line.label.to_string(), egui::TextFormat::simple(font_bold(9.8), col));
        job.wrap.max_width = max_w;
        job.wrap.max_rows = 1;
        g = p.layout_job(job);
    }
    p.galley(egui::pos2(x, rect.center().y - g.size().y * 0.5), g, col);
    if last_copied && !flashing {
        p.circle_filled(egui::pos2(rect.right() - pad - 3.0, rect.center().y), 3.0, GREEN);
    }
    resp
}

fn waiting_note(ui: &mut Ui, note: &str) {
    let width = ui.available_width();
    let pad = 12.0;
    let galley = ui.painter().layout(note.to_string(), font(13.0), TEXT_WEAK, (width - pad * 2.0).max(80.0));
    let height = (galley.size().y + pad * 2.0).max(40.0);
    let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(theme::RADIUS), BG_SIDE);
    let stroke = Stroke::new(1.0, BORDER);
    let dash = 6.0;
    let gap = 5.0;
    let mut x = rect.left() + 6.0;
    while x < rect.right() - 6.0 {
        let x2 = (x + dash).min(rect.right() - 6.0);
        p.line_segment([egui::pos2(x, rect.top() + 0.5), egui::pos2(x2, rect.top() + 0.5)], stroke);
        p.line_segment([egui::pos2(x, rect.bottom() - 0.5), egui::pos2(x2, rect.bottom() - 0.5)], stroke);
        x += dash + gap;
    }
    let mut y = rect.top() + 6.0;
    while y < rect.bottom() - 6.0 {
        let y2 = (y + dash).min(rect.bottom() - 6.0);
        p.line_segment([egui::pos2(rect.left() + 0.5, y), egui::pos2(rect.left() + 0.5, y2)], stroke);
        p.line_segment([egui::pos2(rect.right() - 0.5, y), egui::pos2(rect.right() - 0.5, y2)], stroke);
        y += dash + gap;
    }
    p.galley(egui::pos2(rect.left() + pad, rect.center().y - galley.size().y * 0.5), galley, TEXT_WEAK);
}

/// Borderless soft-tinted read-only badge (clearly distinct from interactive/disabled buttons).
fn status_badge(ui: &mut Ui, text: &str, col: Color32) -> egui::Response {
    let g = ui.painter().layout_no_wrap(text.to_string(), font(12.0), col);
    let (rect, resp) = ui.allocate_exact_size(vec2(g.size().x + 14.0, 24.0), Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(4), mix(BG, CARD, 0.75));
    p.text(rect.center(), Align2::CENTER_CENTER, text, font(12.0), col);
    resp
}

fn tag(p: &egui::Painter, x: f32, top: f32, text: &str, col: Color32) -> Rect {
    let g = p.layout_no_wrap(text.to_string(), font_bold(10.0), col);
    let r = Rect::from_min_size(egui::pos2(x, top - 1.0), g.size() + vec2(10.0, 3.0));
    p.rect_stroke(r, CornerRadius::same(3), Stroke::new(1.0, col), StrokeKind::Inside);
    p.galley(r.min + vec2(5.0, 1.5), g, col);
    r
}

fn pill(ui: &mut Ui, text: &str, selected: bool, accent: Color32, min_w: f32) -> egui::Response {
    let g = ui.painter().layout_no_wrap(text.to_string(), font(12.5), TEXT);
    let w = (g.size().x + 16.0).max(min_w);
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 28.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let p = ui.painter();
    let r = CornerRadius::same(theme::RADIUS);
    let fill = if selected {
        mix(BG, accent, 0.30)
    } else if resp.hovered() {
        CARD_HOVER
    } else {
        CARD
    };
    p.rect_filled(rect, r, fill);
    let stroke = if resp.has_focus() {
        Stroke::new(1.5, Color32::WHITE)
    } else if selected {
        Stroke::new(1.5, accent)
    } else {
        Stroke::new(1.0, BORDER)
    };
    p.rect_stroke(rect, r, stroke, StrokeKind::Inside);
    // Live unselected pills use crisp TEXT so they clearly read as enabled vs. disabled buttons.
    let col = if selected { Color32::WHITE } else { TEXT };
    p.text(rect.center(), Align2::CENTER_CENTER, text, font(12.5), col);
    resp
}

/// Top-bar action pill matching the 28px height and radius of `pill`.
fn action_pill(ui: &mut Ui, text: &str, enabled: bool, min_w: f32) -> egui::Response {
    let g = ui.painter().layout_no_wrap(text.to_string(), font(12.5), TEXT);
    let w = (g.size().x + 16.0).max(min_w);
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 28.0), if enabled { Sense::click() } else { Sense::hover() });
    let hovered = enabled && resp.hovered();
    let p = ui.painter();
    let r = CornerRadius::same(theme::RADIUS);
    let fill = if hovered {
        ACCENT_DIM
    } else if enabled {
        CARD
    } else {
        BG_SIDE
    };
    let border = if enabled && resp.has_focus() {
        Stroke::new(1.5, Color32::WHITE)
    } else if hovered {
        Stroke::new(1.5, ACCENT)
    } else if enabled {
        Stroke::new(1.0, BORDER)
    } else {
        Stroke::new(1.0, mix(BG, BORDER, 0.45))
    };
    p.rect_filled(rect, r, fill);
    p.rect_stroke(rect, r, border, StrokeKind::Inside);
    p.text(rect.center(), Align2::CENTER_CENTER, text, font(12.5), if enabled { TEXT } else { TEXT_DIM });
    if enabled { resp.on_hover_cursor(CursorIcon::PointingHand) } else { resp }
}

/// Top-bar Bridge addon status pill (Setup view only, left of Paste comp).
fn bridge_top_pill(ui: &mut Ui, status: &BridgeStatus, drawer_open: bool) -> egui::Response {
    let (label, tip) = match status {
        BridgeStatus::NotInstalled => (
            "Bridge: Install".to_string(),
            "NemBlitzBridge addon not installed — click to install".to_string(),
        ),
        BridgeStatus::UpdateAvailable { installed, bundled } => (
            "Bridge: Update".to_string(),
            format!("NemBlitzBridge v{installed} -> v{bundled} update available"),
        ),
        BridgeStatus::Installed { version } => (
            "Bridge".to_string(),
            format!("NemBlitzBridge v{version} installed — click to manage"),
        ),
    };
    let installed = matches!(status, BridgeStatus::Installed { .. });
    let g = ui.painter().layout_no_wrap(label.clone(), font(12.5), TEXT);
    let w = if installed {
        (g.size().x + 28.0).max(76.0)
    } else {
        (g.size().x + 16.0).max(76.0)
    };
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 28.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(tip);
    let p = ui.painter();
    let r = CornerRadius::same(theme::RADIUS);

    let fill = if !installed {
        if resp.hovered() {
            mix(ACCENT_DIM, ACCENT, 0.25)
        } else {
            ACCENT_DIM
        }
    } else if resp.hovered() || drawer_open {
        CARD_HOVER
    } else {
        CARD
    };
    let stroke = if resp.has_focus() {
        Stroke::new(1.5, Color32::WHITE)
    } else if !installed {
        Stroke::new(1.0, ACCENT)
    } else if drawer_open {
        Stroke::new(1.0, mix(BORDER, GREEN, 0.6))
    } else {
        Stroke::new(1.0, BORDER)
    };
    p.rect_filled(rect, r, fill);
    p.rect_stroke(rect, r, stroke, StrokeKind::Inside);

    if installed {
        let g = p.layout_no_wrap("Bridge".to_string(), font(12.5), TEXT_WEAK);
        let dot_r = 3.0;
        let gap = 6.0;
        let content_w = dot_r * 2.0 + gap + g.size().x;
        let start_x = rect.center().x - content_w * 0.5;
        p.circle_filled(egui::pos2(start_x + dot_r, rect.center().y), dot_r, GREEN);
        p.galley(
            egui::pos2(start_x + dot_r * 2.0 + gap, rect.center().y - g.size().y * 0.5),
            g,
            TEXT_WEAK,
        );
    } else {
        p.text(rect.center(), Align2::CENTER_CENTER, &label, font(12.5), TEXT);
    }
    resp
}

fn status_dot(ui: &mut Ui, col: Color32) {
    let (rect, _) = ui.allocate_exact_size(vec2(8.0, 14.0), Sense::hover());
    ui.painter().circle_filled(rect.center(), 3.0, col);
}

fn bridge_status_chip(ui: &mut Ui, status: &BridgeStatus) {
    let (label, fill, border, text_col) = match status {
        BridgeStatus::NotInstalled => ("Not Installed".to_string(), ACCENT_DIM, ACCENT, TEXT),
        BridgeStatus::UpdateAvailable { .. } => ("Update Available".to_string(), ACCENT_DIM, ACCENT, TEXT),
        BridgeStatus::Installed { version } => {
            (format!("Installed v{version}"), mix(CARD, GREEN, 0.14), GREEN, GREEN)
        }
    };
    let g = ui.painter().layout_no_wrap(label.clone(), font_bold(11.0), text_col);
    let (rect, _) = ui.allocate_exact_size(vec2(g.size().x + 14.0, 22.0), Sense::hover());
    let p = ui.painter();
    let r = CornerRadius::same(4);
    p.rect_filled(rect, r, fill);
    p.rect_stroke(rect, r, Stroke::new(1.0, border), StrokeKind::Inside);
    p.text(rect.center(), Align2::CENTER_CENTER, &label, font_bold(11.0), text_col);
}

fn bridge_primary_button(ui: &mut Ui, text: &str) -> egui::Response {
    let fg = text_on(ACCENT);
    let g = ui.painter().layout_no_wrap(text.to_string(), font_bold(12.5), fg);
    let (rect, resp) = ui.allocate_exact_size(vec2(g.size().x + 18.0, 26.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let p = ui.painter();
    let r = CornerRadius::same(theme::RADIUS);
    let fill = if resp.hovered() { mix(ACCENT, Color32::WHITE, 0.12) } else { ACCENT };
    p.rect_filled(rect, r, fill);
    if resp.has_focus() {
        p.rect_stroke(rect, r, Stroke::new(1.5, Color32::WHITE), StrokeKind::Inside);
    }
    p.text(rect.center(), Align2::CENTER_CENTER, text, font_bold(12.5), fg);
    resp
}

fn bridge_secondary_button(ui: &mut Ui, text: &str) -> egui::Response {
    let g = ui.painter().layout_no_wrap(text.to_string(), font(12.5), TEXT);
    let (rect, resp) = ui.allocate_exact_size(vec2(g.size().x + 16.0, 26.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let p = ui.painter();
    let r = CornerRadius::same(theme::RADIUS);
    let fill = if resp.hovered() { CARD_HOVER } else { mix(CARD, CARD_HOVER, 0.45) };
    let border = if resp.has_focus() {
        Stroke::new(1.5, Color32::WHITE)
    } else if resp.hovered() {
        Stroke::new(1.0, ACCENT)
    } else {
        Stroke::new(1.0, BORDER)
    };
    p.rect_filled(rect, r, fill);
    p.rect_stroke(rect, r, border, StrokeKind::Inside);
    p.text(rect.center(), Align2::CENTER_CENTER, text, font(12.5), TEXT);
    resp
}

fn bridge_dismiss_button(ui: &mut Ui) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(24.0, 24.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let p = ui.painter();
    if resp.hovered() {
        p.rect_filled(rect, CornerRadius::same(4), CARD_HOVER);
    }
    if resp.has_focus() {
        p.rect_stroke(rect, CornerRadius::same(4), Stroke::new(1.5, Color32::WHITE), StrokeKind::Inside);
    }
    let col = if resp.hovered() { TEXT } else { TEXT_DIM };
    p.text(rect.center(), Align2::CENTER_CENTER, "×", font_bold(15.0), col);
    resp
}

/// Top-bar app-update trigger pill (Setup view only, 6px left of Bridge pill).
fn update_top_pill(ui: &mut Ui, label: &str, drawer_open: bool) -> egui::Response {
    let g = ui.painter().layout_no_wrap(label.to_string(), font_bold(12.5), TEXT);
    let w = g.size().x + 28.0;
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 26.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let p = ui.painter();
    let r = CornerRadius::same(theme::RADIUS);

    let fill = if resp.hovered() || drawer_open {
        mix(ACCENT_DIM, ACCENT, 0.25)
    } else {
        ACCENT_DIM
    };
    let stroke = if resp.has_focus() {
        Stroke::new(1.5, Color32::WHITE)
    } else {
        Stroke::new(1.0, ACCENT)
    };
    p.rect_filled(rect, r, fill);
    p.rect_stroke(rect, r, stroke, StrokeKind::Inside);

    // Leading 4px ACCENT indicator dot.
    let dot_center = egui::pos2(rect.left() + 10.0, rect.center().y);
    p.circle_filled(dot_center, 2.5, ACCENT);
    p.galley(
        egui::pos2(dot_center.x + 7.0, rect.center().y - g.size().y * 0.5),
        g,
        TEXT,
    );
    resp
}

fn version_transition_chip(ui: &mut Ui, from_ver: &str, to_ver: &str) {
    let mut job = LayoutJob::default();
    let mono = FontId::new(12.0, FontFamily::Monospace);
    job.append(&format!("v{from_ver} -> "), 0.0, egui::TextFormat::simple(mono.clone(), TEXT_WEAK));
    job.append(&format!("v{to_ver}"), 0.0, egui::TextFormat::simple(mono, ACCENT));
    let galley = ui.painter().layout_job(job);
    let (rect, _) = ui.allocate_exact_size(vec2(galley.size().x + 12.0, 22.0), Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(4), BG_SIDE);
    p.rect_stroke(rect, CornerRadius::same(4), Stroke::new(1.0, BORDER), StrokeKind::Inside);
    p.galley(rect.center() - galley.size() * 0.5, galley, TEXT);
}

fn update_primary_button(ui: &mut Ui, text: &str) -> egui::Response {
    let fg = text_on(ACCENT);
    let g = ui.painter().layout_no_wrap(text.to_string(), font_bold(12.5), fg);
    let (rect, resp) = ui.allocate_exact_size(vec2(g.size().x + 20.0, 28.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let p = ui.painter();
    let r = CornerRadius::same(theme::RADIUS);
    let fill = if resp.hovered() { mix(ACCENT, Color32::WHITE, 0.12) } else { ACCENT };
    p.rect_filled(rect, r, fill);
    if resp.has_focus() {
        p.rect_stroke(rect, r, Stroke::new(1.5, Color32::WHITE), StrokeKind::Inside);
    }
    p.text(rect.center(), Align2::CENTER_CENTER, text, font_bold(12.5), fg);
    resp
}

fn update_link_button(ui: &mut Ui, text: &str) -> egui::Response {
    let g = ui.painter().layout_no_wrap(text.to_string(), font(12.0), ACCENT);
    let (rect, resp) = ui.allocate_exact_size(vec2(g.size().x + 4.0, 22.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let p = ui.painter();
    let col = if resp.hovered() { mix(ACCENT, Color32::WHITE, 0.18) } else { ACCENT };
    let text_pos = egui::pos2(rect.left() + 2.0, rect.center().y - g.size().y * 0.5);
    p.text(egui::pos2(text_pos.x, rect.center().y), Align2::LEFT_CENTER, text, font(12.0), col);
    if resp.hovered() {
        let y = rect.center().y + g.size().y * 0.5 + 1.0;
        p.line_segment([egui::pos2(rect.left() + 2.0, y), egui::pos2(rect.right() - 2.0, y)], Stroke::new(1.0, col));
    }
    resp
}

fn small_button(ui: &mut Ui, text: &str, enabled: bool) -> egui::Response {
    let g = ui.painter().layout_no_wrap(text.to_string(), font(12.5), TEXT);
    let (rect, resp) = ui.allocate_exact_size(vec2(g.size().x + 16.0, 25.0), if enabled { Sense::click() } else { Sense::hover() });
    let hovered = enabled && resp.hovered();
    let p = ui.painter();
    let r = CornerRadius::same(5);
    let fill = if hovered {
        ACCENT_DIM
    } else if enabled {
        CARD
    } else {
        BG_SIDE
    };
    let border = if enabled && resp.has_focus() {
        Stroke::new(1.5, Color32::WHITE)
    } else if hovered {
        Stroke::new(1.5, ACCENT)
    } else if enabled {
        Stroke::new(1.0, BORDER)
    } else {
        Stroke::new(1.0, mix(BG, BORDER, 0.45))
    };
    p.rect_filled(rect, r, fill);
    p.rect_stroke(rect, r, border, StrokeKind::Inside);
    p.text(rect.center(), Align2::CENTER_CENTER, text, font(12.5), if enabled { TEXT } else { TEXT_DIM });
    if enabled { resp.on_hover_cursor(CursorIcon::PointingHand) } else { resp }
}

fn section_title(ui: &mut Ui, text: &str) {
    ui.label(egui::RichText::new(text).font(font_bold(11.5)).color(TEXT_WEAK).extra_letter_spacing(1.1));
    section_rule(ui);
}

fn section_title_inline(ui: &mut Ui, text: &str) {
    ui.label(egui::RichText::new(text).font(font_bold(11.5)).color(TEXT_WEAK).extra_letter_spacing(1.1));
}

fn section_rule(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::ZERO, BORDER);
    ui.add_space(2.0);
}

#[cfg(test)]
mod state_tests {
    use super::*;

    fn test_app(map: Map, side: Side) -> (egui::Context, BlitzApp) {
        let ctx = egui::Context::default();
        let mut team = Team::new();
        for id in [8u8, 5, 9, 27, 32, 38, 17, 13] {
            team.add(id);
        }
        let plan = Plan::build(map, side, &team, Prefix::Bg, &[]);
        let n = plan.lines.len();
        let brand_tex = ctx.load_texture(
            "test_icon",
            ColorImage::new([1, 1], vec![Color32::TRANSPARENT]),
            TextureOptions::NEAREST,
        );
        let app = BlitzApp {
            map,
            built_map: map,
            side,
            prefix: Prefix::Bg,
            team,
            undo_stack: Vec::new(),
            on_top: false,
            auto_watch: false,
            last_clip_poll: 0.0,
            last_imported_nbc: None,
            match_view: false,
            quick_dock_open: true,
            custom_editor_open: false,
            custom_draft: String::new(),
            my_spec: None,
            custom_quick: Vec::new(),
            saved_setup_size: None,
            saved_match_size: MATCH_DEFAULT_SIZE,
            entered_match_maximized: false,
            zoom: 1.0,
            persist_prefs: false,
            plan,
            dirty: false,
            copied: vec![false; n],
            copied_bodies: HashSet::new(),
            flash: None,
            last_clipboard: None,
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
            custom_addons_dir: None,
            detected_addons_dir: None,
            bridge_status: BridgeStatus::NotInstalled,
            bridge_banner_dismissed: false,
            bridge_drawer_open: false,
            bridge_notice: None,
            updater: UpdaterController::new(),
        };
        (ctx, app)
    }

    #[test]
    fn new_match_undo_restores_map_side_team_and_copied() {
        let (ctx, mut app) = test_app(Map::Eots, Side::Horde);
        app.copy(&ctx, 0, true);
        assert!(app.copied[0]);
        app.new_match(&ctx);
        app.map = Map::Ab;
        app.side = Side::Alliance;
        app.dirty = true;
        app.rebuild_if_dirty();
        assert!(app.team.is_empty());

        app.undo(&ctx);
        app.rebuild_if_dirty();
        assert_eq!(app.map, Map::Eots);
        assert_eq!(app.side, Side::Horde);
        assert_eq!(app.team.len(), 8);
        assert!(app.copied[0]);
    }

    #[test]
    fn prefix_change_undo_is_atomic() {
        let (ctx, mut app) = test_app(Map::Eots, Side::Alliance);
        app.copy(&ctx, 0, true);
        let orig_text = app.plan.lines[0].text.clone();
        assert_eq!(app.last_clipboard.as_ref().map(|(t, ..)| t.as_str()), Some(orig_text.as_str()));

        app.push_undo(true);
        app.prefix = Prefix::Instance;
        app.clear_copied_state();
        app.dirty = true;
        app.rebuild_if_dirty();
        assert!(!app.copied[0]);
        assert!(app.last_clipboard.is_none());

        app.undo(&ctx);
        app.rebuild_if_dirty();
        assert_eq!(app.prefix, Prefix::Bg);
        assert!(app.copied[0]);
    }

    #[test]
    fn collapsed_quick_call_retains_last_label_after_flash() {
        let (ctx, mut app) = test_app(Map::Eots, Side::Alliance);
        app.quick_dock_open = false;
        let q_idx = app.plan.sections[3].lines.start;
        let q_lbl = app.plan.lines[q_idx].label;
        app.copy(&ctx, q_idx, true);
        assert_eq!(app.quick_flash_label(), Some(q_lbl));
        app.flash = None;
        assert_eq!(app.quick_flash_label(), None);
        assert!(matches!(app.last_clipboard, Some((_, lbl, true)) if lbl == q_lbl));
        assert_eq!(app.active_quick_last_label(), Some(q_lbl));

        // Switching side suppresses side-specific Quick Call feedback from the previous side.
        app.push_undo(true);
        app.side = Side::Horde;
        app.dirty = true;
        app.rebuild_if_dirty();
        assert_eq!(app.active_quick_last_label(), None);
        assert_eq!(app.active_last_clipboard(), None);
        assert_eq!(app.quick_flash_label(), None);

        // Undoing the side switch restores Alliance cleanly.
        app.undo(&ctx);
        app.rebuild_if_dirty();
        assert_eq!(app.side, Side::Alliance);
    }

    #[test]
    fn map_switch_undo_restores_previous_map_and_copied() {
        let (ctx, mut app) = test_app(Map::Ab, Side::Alliance);
        app.copy(&ctx, 0, true);
        assert!(app.copied[0]);

        app.push_undo(true);
        app.map = Map::Eots;
        app.dirty = true;
        app.rebuild_if_dirty();
        assert!(!app.copied[0]);

        app.undo(&ctx);
        app.rebuild_if_dirty();
        assert_eq!(app.map, Map::Ab);
        assert!(app.copied[0]);
    }

    #[test]
    fn side_round_trip_clears_stale_copied_and_undo_restores() {
        let (ctx, mut app) = test_app(Map::Eots, Side::Alliance);
        app.copy(&ctx, 0, true);
        assert!(app.copied[0]);

        app.push_undo_labeled("side change", true, false);
        app.side = Side::Horde;
        app.clear_copied_state();
        app.dirty = true;
        app.rebuild_if_dirty();
        assert!(!app.copied[0]);

        // Switching back explicitly starts clean (does not revive stale Alliance markers).
        app.push_undo_labeled("side change", true, false);
        app.side = Side::Alliance;
        app.clear_copied_state();
        app.dirty = true;
        app.rebuild_if_dirty();
        assert!(!app.copied[0]);

        // Two Ctrl+Z steps restore Horde then original Alliance with copied state intact.
        app.undo(&ctx);
        app.rebuild_if_dirty();
        assert_eq!(app.side, Side::Horde);
        app.undo(&ctx);
        app.rebuild_if_dirty();
        assert_eq!(app.side, Side::Alliance);
        assert!(app.copied[0]);
    }

    #[test]
    fn match_view_blocks_setup_undo_but_allows_match_view_undo() {
        let (ctx, mut app) = test_app(Map::Eots, Side::Alliance);
        // Setup-view map change (match_view = false on snapshot) must NOT undo inside Match view.
        app.push_undo_labeled("map change", true, false);
        app.match_view = true;
        app.copy(&ctx, 0, true);
        assert!(app.copied[0]);
        assert!(!app.can_undo_now());

        // Reset copied inside Match view (match_view = true on snapshot) IS undoable.
        app.reset_copied();
        assert!(app.can_undo_now());
        app.undo(&ctx);
        app.rebuild_if_dirty();
        assert!(app.copied[0]);
        assert_eq!(app.team.len(), 8);
    }

    #[test]
    fn my_spec_refills_on_new_match() {
        let (ctx, mut app) = test_app(Map::Ab, Side::Alliance);
        app.my_spec = Some(30); // Sub Rogue
        app.new_match(&ctx);
        app.rebuild_if_dirty();
        assert_eq!(app.team.ids(), &[30]);

        app.undo(&ctx);
        app.rebuild_if_dirty();
        assert_eq!(app.team.len(), 8);
    }

    #[test]
    fn custom_quick_calls_append_to_quick_section() {
        let (_ctx, mut app) = test_app(Map::Wsg, Side::Alliance);
        let base_quick = app.plan.sections[3].lines.len();
        app.custom_quick.push("Focus enemy healers first".to_string());
        app.dirty = true;
        app.rebuild_if_dirty();
        assert_eq!(app.plan.sections[3].lines.len(), base_quick + 1);
        let last = app.plan.lines.last().unwrap();
        assert_eq!(last.label, "Custom");
        assert_eq!(last.text, "/bg Focus enemy healers first");
        assert!(last.repeatable);
    }

    #[test]
    fn prefs_round_trips_addons_dir_and_bridge_banner_dismissed() {
        let orig = Prefs {
            on_top: true,
            auto_watch: false,
            prefix: Prefix::Instance,
            match_size: vec2(540.0, 700.0),
            zoom: 1.1,
            my_spec: Some(30),
            custom_quick: vec!["Peel healers".to_string()],
            addons_dir: Some(PathBuf::from(r"D:\Blizzard\World of Warcraft\_retail_\Interface\AddOns")),
            bridge_banner_dismissed: true,
        };
        let serialized = orig.serialize();
        assert!(serialized.contains(r"addons_dir=D:\Blizzard\World of Warcraft\_retail_\Interface\AddOns"));
        assert!(serialized.contains("bridge_banner_dismissed=1"));

        let parsed = Prefs::parse(&serialized);
        assert_eq!(parsed, orig);

        // Legacy prefs.txt without bridge keys still parses with clean defaults.
        let legacy = "on_top=1\nauto_watch=1\nprefix=bg\nmatch_w=520\nmatch_h=680\nzoom=1.00\n";
        let legacy_parsed = Prefs::parse(legacy);
        assert!(legacy_parsed.on_top);
        assert_eq!(legacy_parsed.addons_dir, None);
        assert!(!legacy_parsed.bridge_banner_dismissed);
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
            summary: Some("Compact drawer layout fix and bridge status indicator polish.".to_string()),
            release_url: "https://github.com/Nemreaper/Nem-Blitz-Caller/releases/tag/v0.4.2".to_string(),
        }
    }

    #[test]
    fn bridge_drawer_layout_is_compact_at_960x620() {
        let (ctx, mut app) = test_app(Map::Eots, Side::Alliance);
        theme::install(&ctx);
        app.bridge_drawer_open = true;
        app.custom_addons_dir = Some(PathBuf::from(r"C:\Program Files (x86)\World of Warcraft\_retail_\Interface\AddOns"));

        let statuses = [
            (BridgeStatus::NotInstalled, None),
            (
                BridgeStatus::Installed { version: "1.0.0".to_string() },
                Some(BridgeNotice::Installed),
            ),
            (
                BridgeStatus::UpdateAvailable {
                    installed: "0.9.0".to_string(),
                    bundled: "1.0.0".to_string(),
                },
                None,
            ),
        ];

        for (status, notice) in statuses {
            app.bridge_status = status;
            app.bridge_notice = notice;
            let (upd_rect, bridge_rect, content_rect) = run_setup_frame(&ctx, &mut app, SETUP_MIN_SIZE);
            assert!(upd_rect.is_none());
            let br = bridge_rect.expect("bridge drawer should render");
            println!(
                "[layout] bridge_drawer status={:?}: height={:.1}px, content={:.1}px",
                app.bridge_status,
                br.height(),
                content_rect.height()
            );
            assert!(
                br.height() > 24.0 && br.height() < 150.0,
                "bridge drawer expanded unexpectedly: height={:.1}",
                br.height()
            );
            assert!(
                content_rect.height() > 300.0,
                "setup content area squeezed below bridge drawer: height={:.1}",
                content_rect.height()
            );
        }
    }

    #[test]
    fn updater_drawer_layout_is_compact_across_all_states_at_960x620() {
        let (ctx, mut app) = test_app(Map::Eots, Side::Alliance);
        theme::install(&ctx);
        let info = sample_release_info();

        let states: Vec<(&str, UpdaterState)> = vec![
            ("Available", UpdaterState::Available(info)),
            (
                "Error",
                UpdaterState::Error {
                    message: updater::MSG_CHECK_FAILED.to_string(),
                    release_url: updater::GITHUB_RELEASES_URL.to_string(),
                },
            ),
        ];

        for (name, st) in states {
            app.updater.set_test_state(st, true);
            let (upd_rect, bridge_rect, content_rect) = run_setup_frame(&ctx, &mut app, SETUP_MIN_SIZE);
            assert!(bridge_rect.is_none());
            let ur = upd_rect.unwrap_or_else(|| panic!("updater drawer should render in {name}"));
            println!(
                "[layout] update_drawer state={name}: height={:.1}px, content={:.1}px",
                ur.height(),
                content_rect.height()
            );
            assert!(
                ur.height() > 24.0 && ur.height() < 150.0,
                "updater drawer ({name}) expanded unexpectedly: height={:.1}",
                ur.height()
            );
            assert!(
                content_rect.height() > 300.0,
                "setup content area squeezed below updater drawer ({name}): height={:.1}",
                content_rect.height()
            );
        }
    }

    #[test]
    fn both_drawers_open_simultaneously_stay_compact_at_960x620() {
        let (ctx, mut app) = test_app(Map::Eots, Side::Alliance);
        theme::install(&ctx);
        app.bridge_status = BridgeStatus::Installed { version: "1.0.0".to_string() };
        app.bridge_drawer_open = true;
        app.updater.set_test_state(UpdaterState::Available(sample_release_info()), true);

        let (upd_rect, bridge_rect, content_rect) = run_setup_frame(&ctx, &mut app, SETUP_MIN_SIZE);
        let ur = upd_rect.expect("updater drawer should render");
        let br = bridge_rect.expect("bridge drawer should render");
        println!(
            "[layout] both_open: update_drawer={:.1}px, bridge_drawer={:.1}px, content={:.1}px",
            ur.height(),
            br.height(),
            content_rect.height()
        );

        assert!(
            ur.height() > 24.0 && ur.height() < 150.0,
            "updater drawer height out of bounds: {:.1}",
            ur.height()
        );
        assert!(
            br.height() > 24.0 && br.height() < 150.0,
            "bridge drawer height out of bounds: {:.1}",
            br.height()
        );
        assert!(
            content_rect.height() > 300.0,
            "setup content area squeezed when both drawers are open: {:.1}",
            content_rect.height()
        );
        assert!(ur.bottom() <= br.top() + 1.0, "drawers overlap vertically");
        assert!(br.bottom() <= content_rect.top() + 1.0, "bridge drawer overlaps content");
    }

    #[test]
    fn ui_and_updater_contain_no_unsupported_symbol_glyphs() {
        // Forbidden glyphs known to render as missing-glyph tofu boxes on Windows Segoe UI / egui defaults.
        const FORBIDDEN: &[char] = &['\u{2713}', '\u{2714}', '\u{2717}', '\u{2715}', '\u{2197}', '\u{2192}'];
        for (name, src) in [("src/ui.rs", include_str!("ui.rs")), ("src/updater.rs", include_str!("updater.rs"))] {
            let prod = src.split("#[cfg(test)]").next().unwrap_or(src);
            for (idx, line) in prod.lines().enumerate() {
                let trimmed = line.trim_start();
                if trimmed.starts_with("//") {
                    continue;
                }
                for &ch in FORBIDDEN {
                    assert!(
                        !line.contains(ch),
                        "{name}:{} contains forbidden UI glyph U+{:04X}: {trimmed}",
                        idx + 1,
                        ch as u32
                    );
                }
            }
        }
    }
}
