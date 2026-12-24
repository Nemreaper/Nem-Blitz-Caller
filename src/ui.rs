//! The interface: top bar, map list, team builder, strategy cards, and pinned quick-call dock.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
#[cfg(any(windows, test))]
use std::sync::{
    Arc, Condvar, Mutex,
    atomic::{AtomicBool, AtomicU64, Ordering},
};
use std::time::{Duration, Instant};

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
const CLIP_POLL_INTERVAL: Duration = Duration::from_millis(700);
const MATCH_SIZE_SAVE_DEBOUNCE: Duration = Duration::from_millis(500);
const STATUS_NOTICE_DURATION: Duration = Duration::from_secs(4);
const MAX_UNDO: usize = 32;
const MAX_CUSTOM_QUICK: usize = 4;
const MAX_CUSTOM_QUICK_LEN: usize = CHAT_LIMIT - 4;
const SETUP_MIN_SIZE: Vec2 = vec2(960.0, 620.0);
const MATCH_MIN_SIZE: Vec2 = vec2(420.0, 480.0);
const MATCH_DEFAULT_SIZE: Vec2 = vec2(520.0, 680.0);
#[cfg(test)]
const MATCH_ENEMY_BAR_BOTTOM_GAP: f32 = 6.0;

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

const MAX_PREFS_BYTES: u64 = 64 * 1024;

/// Sanitizes and caps a custom quick call to `MAX_CUSTOM_QUICK_LEN` (251) ASCII bytes
/// so each custom call fits one `/bg ` chat line and cannot bloat `prefs.txt`.
fn clean_custom_quick(raw: &str) -> String {
    let mut clean = sanitize(raw);
    if clean.len() > MAX_CUSTOM_QUICK_LEN {
        clean.truncate(MAX_CUSTOM_QUICK_LEN);
        while clean.ends_with(' ') {
            clean.pop();
        }
    }
    clean
}

impl Prefs {
    fn path() -> Option<PathBuf> {
        platform::prefs_path()
    }

    fn parse_checked(raw: &str) -> (Self, bool) {
        let raw = raw.strip_prefix('\u{feff}').unwrap_or(raw);
        let mut prefs = Self::default();
        let mut had_error = false;
        let (mut mw, mut mh) = (prefs.match_size.x, prefs.match_size.y);
        for line in raw.lines() {
            let trimmed_line = line.trim();
            if trimmed_line.is_empty() || trimmed_line.starts_with('#') {
                continue;
            }
            let Some((k, v)) = line.split_once('=') else {
                had_error = true;
                continue;
            };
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
                    if let Ok(x) = v.trim().parse::<f32>()
                        && x.is_finite()
                    {
                        mw = x.clamp(MATCH_MIN_SIZE.x, 1200.0);
                    } else {
                        had_error = true;
                    }
                }
                "match_h" => {
                    if let Ok(y) = v.trim().parse::<f32>()
                        && y.is_finite()
                    {
                        mh = y.clamp(MATCH_MIN_SIZE.y, 1200.0);
                    } else {
                        had_error = true;
                    }
                }
                "zoom" => {
                    if let Ok(z) = v.trim().parse::<f32>()
                        && z.is_finite()
                    {
                        prefs.zoom = z.clamp(0.9, 1.25);
                    } else {
                        had_error = true;
                    }
                }
                "my_spec" => {
                    if let Ok(id) = v.trim().parse::<usize>() && id < SPEC_COUNT {
                        prefs.my_spec = Some(id as u8);
                    } else {
                        had_error = true;
                    }
                }
                "quick_1" | "quick_2" | "quick_3" | "quick_4" => {
                    let clean = clean_custom_quick(v);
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
        (prefs, had_error)
    }

    #[cfg(test)]
    fn parse(raw: &str) -> Self {
        Self::parse_checked(raw).0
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
            let clean = clean_custom_quick(q);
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

    /// Loads preferences from `path` and returns `(prefs, needs_backup_before_save)`.
    /// Only `ErrorKind::NotFound` is treated as a clean default; all other read, size,
    /// or parse errors mark `needs_backup_before_save = true` so the existing file is
    /// backed up before the first overwrite.
    fn load_from_with_backup(path: &Path) -> (Self, bool) {
        let meta = match std::fs::metadata(path) {
            Ok(m) => m,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return (Self::default(), false),
            Err(_) => return (Self::default(), true),
        };
        if meta.len() > MAX_PREFS_BYTES {
            return (Self::default(), true);
        }
        let raw = match std::fs::read_to_string(path) {
            Ok(s) => s,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return (Self::default(), false),
            Err(_) => return (Self::default(), true),
        };
        Self::parse_checked(&raw)
    }

    #[cfg(test)]
    fn load_from(path: &Path) -> Self {
        Self::load_from_with_backup(path).0
    }

    fn load() -> (Self, bool) {
        let Some(p) = Self::path() else { return (Self::default(), false) };
        Self::load_from_with_backup(&p)
    }

    fn backup_prefs_file(dir: &Path, file_name: &str, path: &Path, kind: &str) -> Result<(), String> {
        let mut src = std::fs::File::open(path)
            .map_err(|e| format!("Failed to read {kind} {}: {e}", path.display()))?;

        let mut created = None;
        for idx in 0u32..=10_000 {
            let candidate = if idx == 0 {
                dir.join(format!("{file_name}.{kind}.bak"))
            } else {
                dir.join(format!("{file_name}.{kind}.{idx}.bak"))
            };
            match std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&candidate)
            {
                Ok(file) => {
                    created = Some((file, candidate));
                    break;
                }
                Err(e)
                    if e.kind() == std::io::ErrorKind::AlreadyExists
                        || matches!(
                            e.kind(),
                            std::io::ErrorKind::PermissionDenied | std::io::ErrorKind::IsADirectory
                        ) && std::fs::symlink_metadata(&candidate).is_ok() =>
                {
                    continue;
                }
                Err(e) => {
                    return Err(format!(
                        "Failed to create backup {} for {kind} {}: {e}",
                        candidate.display(),
                        path.display()
                    ));
                }
            }
        }

        let Some((mut dst, backup_path)) = created else {
            return Err(format!(
                "Failed to allocate unique backup path for {kind} {}",
                path.display()
            ));
        };

        if let Err(e) = std::io::copy(&mut src, &mut dst).and_then(|_| dst.sync_all()) {
            drop(dst);
            let _ = std::fs::remove_file(&backup_path);
            return Err(format!(
                "Failed to back up {kind} {} to {}: {e}",
                path.display(),
                backup_path.display()
            ));
        }
        Ok(())
    }

    fn save_to_with_backup(&self, path: &Path, backup_existing: bool) -> Result<(), String> {
        let dir = path
            .parent()
            .ok_or_else(|| format!("Invalid preferences path: {}", path.display()))?;
        let file_name = path
            .file_name()
            .and_then(|s| s.to_str())
            .ok_or_else(|| format!("Invalid preferences file name: {}", path.display()))?;
        std::fs::create_dir_all(dir)
            .map_err(|e| format!("Failed to create {}: {e}", dir.display()))?;
        match std::fs::metadata(path) {
            Ok(meta) if meta.is_file() => {
                if meta.len() > MAX_PREFS_BYTES {
                    Self::backup_prefs_file(dir, file_name, path, "oversized")?;
                } else if backup_existing || std::fs::read_to_string(path).is_err() {
                    Self::backup_prefs_file(dir, file_name, path, "unreadable")?;
                }
            }
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => {
                return Err(format!("Failed to inspect {}: {e}", path.display()));
            }
        }
        platform::write_file_atomic(dir, file_name, self.serialize().as_bytes())
    }

    #[cfg(test)]
    fn save_to(&self, path: &Path) -> Result<(), String> {
        self.save_to_with_backup(path, false)
    }

    fn save(&self, backup_existing: bool) -> Result<(), String> {
        let Some(p) = Self::path() else { return Ok(()) };
        self.save_to_with_backup(&p, backup_existing)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ClipboardImportOutcome {
    Imported,
    NotImported,
    Busy,
}

#[cfg(any(windows, test))]
struct ClipWatcher {
    enabled: Arc<AtomicBool>,
    changed: Arc<AtomicBool>,
    seq_unavailable: Arc<AtomicBool>,
    last_seen_seq: Arc<AtomicU64>,
    stop: Arc<(Mutex<bool>, Condvar)>,
    handle: Option<std::thread::JoinHandle<()>>,
}

#[cfg(any(windows, test))]
impl ClipWatcher {
    #[cfg(windows)]
    fn spawn(ctx: egui::Context, enabled: bool) -> Option<Self> {
        Self::spawn_with(
            ctx,
            enabled,
            CLIP_POLL_INTERVAL,
            platform::clipboard_sequence_number,
        )
    }

    fn spawn_with<F>(
        ctx: egui::Context,
        enabled: bool,
        interval: Duration,
        mut seq_fn: F,
    ) -> Option<Self>
    where
        F: FnMut() -> Option<u64> + Send + 'static,
    {
        let initial_seq = seq_fn();
        let enabled_flag = Arc::new(AtomicBool::new(enabled));
        let changed_flag = Arc::new(AtomicBool::new(false));
        let seq_unavail = Arc::new(AtomicBool::new(initial_seq.is_none()));
        let last_seen = Arc::new(AtomicU64::new(initial_seq.unwrap_or(0)));
        let stop = Arc::new((Mutex::new(false), Condvar::new()));

        let t_enabled = Arc::clone(&enabled_flag);
        let t_changed = Arc::clone(&changed_flag);
        let t_unavail = Arc::clone(&seq_unavail);
        let t_last_seen = Arc::clone(&last_seen);
        let t_stop = Arc::clone(&stop);

        let handle = std::thread::Builder::new()
            .name("nbc-clip-watch".to_string())
            .spawn(move || {
                let (lock, cvar) = &*t_stop;
                let mut stopped = lock.lock().unwrap_or_else(|e| e.into_inner());
                loop {
                    if *stopped {
                        break;
                    }
                    let (guard, _) = cvar
                        .wait_timeout(stopped, interval)
                        .unwrap_or_else(|e| e.into_inner());
                    stopped = guard;
                    if *stopped {
                        break;
                    }
                    drop(stopped);

                    if t_enabled.load(Ordering::Acquire) {
                        match seq_fn() {
                            Some(seq) => {
                                t_unavail.store(false, Ordering::Release);
                                let prev = t_last_seen.load(Ordering::Acquire);
                                if seq != prev {
                                    t_last_seen.store(seq, Ordering::Release);
                                    t_changed.store(true, Ordering::Release);
                                    ctx.request_repaint();
                                }
                            }
                            None => {
                                if !t_unavail.swap(true, Ordering::AcqRel) {
                                    ctx.request_repaint();
                                }
                            }
                        }
                    }

                    stopped = lock.lock().unwrap_or_else(|e| e.into_inner());
                }
            })
            .ok()?;

        Some(Self {
            enabled: enabled_flag,
            changed: changed_flag,
            seq_unavailable: seq_unavail,
            last_seen_seq: last_seen,
            stop,
            handle: Some(handle),
        })
    }

    fn set_enabled(&self, on: bool) {
        self.enabled.store(on, Ordering::Release);
    }

    fn is_seq_unavailable(&self) -> bool {
        self.seq_unavailable.load(Ordering::Acquire)
    }

    fn take_changed(&self) -> bool {
        self.changed.swap(false, Ordering::AcqRel)
    }

    fn sync_seq(&self, seq: u64) {
        self.last_seen_seq.store(seq, Ordering::Release);
    }
}

#[cfg(any(windows, test))]
impl Drop for ClipWatcher {
    fn drop(&mut self) {
        let (lock, cvar) = &*self.stop;
        if let Ok(mut stopped) = lock.lock() {
            *stopped = true;
            cvar.notify_all();
        }
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

enum ClipboardRead {
    Text(String),
    Empty,
}

trait ClipboardBackend {
    fn sequence_number(&mut self) -> Option<u64>;
    fn get_text(&mut self) -> Result<ClipboardRead, String>;
    fn set_text(&mut self, text: &str) -> Result<(), String>;
}

struct SystemClipboard {
    inner: Option<arboard::Clipboard>,
}

impl SystemClipboard {
    fn new() -> Self {
        Self {
            inner: arboard::Clipboard::new().ok(),
        }
    }

    fn ensure(&mut self) -> Result<&mut arboard::Clipboard, String> {
        if self.inner.is_none() {
            self.inner = Some(arboard::Clipboard::new().map_err(|e| e.to_string())?);
        }
        Ok(self.inner.as_mut().expect("clipboard initialized"))
    }
}

impl ClipboardBackend for SystemClipboard {
    fn sequence_number(&mut self) -> Option<u64> {
        platform::clipboard_sequence_number()
    }

    fn get_text(&mut self) -> Result<ClipboardRead, String> {
        match self.ensure()?.get_text() {
            Ok(text) => Ok(ClipboardRead::Text(text)),
            Err(arboard::Error::ContentNotAvailable) => Ok(ClipboardRead::Empty),
            Err(err) => Err(err.to_string()),
        }
    }

    fn set_text(&mut self, text: &str) -> Result<(), String> {
        self.ensure()?.set_text(text.to_string()).map_err(|e| e.to_string())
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
    /// Zero-based personal custom quick-call slot (`0..MAX_CUSTOM_QUICK`) on the primary line of a custom call.
    custom_slot: Option<usize>,
}

impl Line {
    /// Label drawn inside 1-line dense Quick Call tiles and compact status readouts.
    /// Built-in calls use their concise action label; custom calls display their own text.
    fn dense_label(&self) -> &str {
        if self.label == "Custom" { &self.body } else { self.label }
    }
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    let mut chars = s.chars();
    let head: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        let trimmed: String = head.chars().take(max_chars.saturating_sub(1)).collect();
        format!("{trimmed}…")
    } else {
        head
    }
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
                        custom_slot: None,
                    });
                }
            }
            if is_quick {
                for (slot_idx, raw) in custom_quick.iter().take(MAX_CUSTOM_QUICK).enumerate() {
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
                            custom_slot: (i == 0).then_some(slot_idx),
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
    last_clip_poll: Option<Instant>,
    last_clip_seq: Option<u64>,
    last_imported_nbc: Option<String>,
    clip_retry_at: Option<Instant>,
    #[cfg(any(windows, test))]
    clip_watcher: Option<ClipWatcher>,
    clipboard: Box<dyn ClipboardBackend>,
    /// `(message, is_error, created_at)` shown briefly for clipboard errors or partial imports.
    status_notice: Option<(String, bool, Instant)>,
    /// Held partial same-map/same-side auto-watch export waiting for explicit user Replace/Dismiss.
    pending_partial_import: Option<(bridge::BridgeImport, String)>,
    pending_match_size_save: Option<Instant>,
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
    prefs_backup_needed: bool,
    #[cfg(test)]
    prefs_path_override: Option<PathBuf>,
    #[cfg(test)]
    last_top_bar_gap: Option<f32>,
    #[cfg(test)]
    last_custom_editor_rendered: bool,
    #[cfg(test)]
    last_setup_enemy_strip_rect: Option<Rect>,
    #[cfg(test)]
    last_setup_team_panel_rect: Option<Rect>,
    #[cfg(test)]
    last_setup_team_content_size: Option<Vec2>,
    #[cfg(test)]
    last_setup_team_viewport_size: Option<Vec2>,
    #[cfg(test)]
    last_match_enemy_bar_rect: Option<Rect>,
    #[cfg(test)]
    last_match_enemy_bar_text: Option<String>,
    #[cfg(test)]
    last_match_card_viewport_h: Option<f32>,
    plan: Plan,
    dirty: bool,
    copied: Vec<bool>,
    copied_bodies: HashSet<String>,
    /// `(body, label, timestamp, is_opener, is_quick)` — keyed by body so roster edits cannot flash
    /// the wrong index, `label` feeds collapsed-dock confirmation, `is_opener` tracks opener flashes,
    /// and `is_quick` restricts hidden Quick Calls confirmation strictly to repeatable Quick Calls.
    flash: Option<(String, String, f64, bool, bool)>,
    /// `(full_text, label, is_quick)` of the line most recently written to the system clipboard,
    /// matched against full prefixed text so changing `/bg` to `/i` never mislabels an old copy.
    last_clipboard: Option<(String, String, bool)>,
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
    /// User's saved custom AddOns path from prefs, preserved even when its drive is temporarily unavailable.
    saved_addons_dir: Option<PathBuf>,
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
        let (prefs, prefs_backup_needed) = if persist_prefs {
            Prefs::load()
        } else {
            (Prefs::default(), false)
        };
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
        let (saved_addons_dir, custom_addons_dir, detected_addons_dir, bridge_status, bridge_banner_dismissed, bridge_drawer_open) =
            if persist_prefs {
                let saved = prefs.addons_dir.clone();
                let (custom, detected) = platform::resolve_startup_addons_dirs(
                    prefs.addons_dir,
                    platform::detect_wow_retail_addons_dir,
                );
                let status = custom
                    .as_deref()
                    .or(detected.as_deref())
                    .map(bridge_installer::detect_status)
                    .unwrap_or(BridgeStatus::NotInstalled);
                let dismissed = prefs.bridge_banner_dismissed;
                let open = !dismissed
                    && matches!(status, BridgeStatus::NotInstalled | BridgeStatus::UpdateAvailable { .. });
                (saved, custom, detected, status, dismissed, open)
            } else {
                (None, None, None, BridgeStatus::NotInstalled, true, false)
            };
        let mut updater = UpdaterController::new();
        if persist_prefs {
            updater.start_check(false, cc.egui_ctx.clone());
        }
        #[cfg(windows)]
        let clip_watcher = if persist_prefs {
            ClipWatcher::spawn(cc.egui_ctx.clone(), prefs.auto_watch)
        } else {
            None
        };
        #[cfg(all(not(windows), test))]
        let clip_watcher = None;
        Self {
            map,
            built_map: map,
            side,
            prefix: prefs.prefix,
            team,
            undo_stack: Vec::new(),
            on_top: prefs.on_top,
            auto_watch: prefs.auto_watch,
            last_clip_poll: None,
            last_clip_seq: None,
            last_imported_nbc: None,
            clip_retry_at: None,
            #[cfg(any(windows, test))]
            clip_watcher,
            clipboard: Box::new(SystemClipboard::new()),
            status_notice: None,
            pending_partial_import: None,
            pending_match_size_save: None,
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
            prefs_backup_needed,
            #[cfg(test)]
            prefs_path_override: None,
            #[cfg(test)]
            last_top_bar_gap: None,
            #[cfg(test)]
            last_custom_editor_rendered: false,
            #[cfg(test)]
            last_setup_enemy_strip_rect: None,
            #[cfg(test)]
            last_setup_team_panel_rect: None,
            #[cfg(test)]
            last_setup_team_content_size: None,
            #[cfg(test)]
            last_setup_team_viewport_size: None,
            #[cfg(test)]
            last_match_enemy_bar_rect: None,
            #[cfg(test)]
            last_match_enemy_bar_text: None,
            #[cfg(test)]
            last_match_card_viewport_h: None,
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
            saved_addons_dir,
            custom_addons_dir,
            detected_addons_dir,
            bridge_status,
            bridge_banner_dismissed,
            bridge_drawer_open,
            bridge_notice: None,
            updater,
        }
    }

    fn current_prefs(&self) -> Prefs {
        Prefs {
            on_top: self.on_top,
            auto_watch: self.auto_watch,
            prefix: self.prefix,
            match_size: self.saved_match_size,
            zoom: self.zoom,
            my_spec: self.my_spec,
            custom_quick: self.custom_quick.clone(),
            addons_dir: self
                .custom_addons_dir
                .clone()
                .or_else(|| self.saved_addons_dir.clone()),
            bridge_banner_dismissed: self.bridge_banner_dismissed,
        }
    }

    fn save_prefs(&mut self) {
        if !self.persist_prefs {
            return;
        }
        let backup = self.prefs_backup_needed;
        #[cfg(test)]
        if let Some(path) = &self.prefs_path_override {
            if self.current_prefs().save_to_with_backup(path, backup).is_ok() {
                self.prefs_backup_needed = false;
            }
            return;
        }
        if self.current_prefs().save(backup).is_ok() {
            self.prefs_backup_needed = false;
        }
    }

    fn active_addons_dir(&self) -> Option<&Path> {
        self.custom_addons_dir
            .as_deref()
            .or(self.detected_addons_dir.as_deref())
    }

    fn refresh_bridge_status(&mut self) {
        if self.custom_addons_dir.is_none()
            && let Some(saved) = &self.saved_addons_dir
            && platform::is_valid_wow_addons_dir(saved)
        {
            self.custom_addons_dir = Some(saved.clone());
        }
        self.bridge_status = self
            .active_addons_dir()
            .map(bridge_installer::detect_status)
            .unwrap_or(BridgeStatus::NotInstalled);
    }

    fn browse_wow_addons_folder(&mut self) {
        if let Some(chosen) = bridge_installer::pick_wow_addons_folder(self.active_addons_dir()) {
            if platform::is_valid_wow_addons_dir(&chosen) {
                self.saved_addons_dir = Some(chosen.clone());
                self.custom_addons_dir = Some(chosen);
                self.bridge_notice = None;
                self.refresh_bridge_status();
                self.save_prefs();
            } else {
                self.bridge_notice = Some(BridgeNotice::Error(
                    "Not a valid World of Warcraft AddOns folder. Select your World of Warcraft or _retail_/Interface/AddOns folder."
                        .to_string(),
                ));
            }
        }
    }

    fn install_bridge_addon(&mut self) {
        let target_dir = match self.active_addons_dir().map(Path::to_path_buf) {
            Some(dir) => dir,
            None => match bridge_installer::pick_wow_addons_folder(None) {
                Some(chosen) => {
                    if platform::is_valid_wow_addons_dir(&chosen) {
                        self.saved_addons_dir = Some(chosen.clone());
                        self.custom_addons_dir = Some(chosen.clone());
                        self.save_prefs();
                    }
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

    fn set_status_notice(&mut self, msg: String, is_error: bool, now: Instant) {
        self.status_notice = Some((msg, is_error, now));
    }

    fn apply_bridge_import(&mut self, mut imp: bridge::BridgeImport, raw: &str) {
        let same_context = self.map == imp.map && self.side == imp.side;
        if same_context
            && self.team.same_roster(&imp.team)
            && imp.team.enemy_specs.is_empty()
            && imp.team.enemy_stealth == 0
            && imp.team.enemy_knocks == 0
        {
            imp.team.enemy_specs = self.team.enemy_specs.clone();
            imp.team.enemy_stealth = self.team.enemy_stealth;
            imp.team.enemy_knocks = self.team.enemy_knocks;
        }
        let unchanged = same_context && self.team == imp.team;
        if !unchanged {
            self.push_undo_labeled("bridge import", true, false);
        }
        let imported_count = imp.team.len();
        let skipped = imp.skipped;
        self.map = imp.map;
        self.side = imp.side;
        self.team = imp.team;
        self.pending_partial_import = None;
        if !same_context {
            self.clear_copied_state();
        }
        self.last_imported_nbc = Some(raw.trim().to_string());
        self.dirty = true;
        if skipped > 0 {
            let noun = if skipped == 1 { "unknown spec" } else { "unknown specs" };
            self.set_status_notice(
                format!("Imported {imported_count}/{MAX_TEAM}, {skipped} {noun}"),
                false,
                Instant::now(),
            );
        } else {
            self.status_notice = None;
        }
    }

    fn try_import_text_with_origin(&mut self, raw: &str, from_watch: bool) -> bool {
        let Some(imp) = bridge::parse(raw) else {
            if !from_watch {
                self.set_status_notice("No valid Blitz Bridge comp on clipboard".to_string(), true, Instant::now());
            }
            return false;
        };
        if from_watch
            && imp.map == self.map
            && imp.side == self.side
            && imp.team.len() < self.team.len()
            && imp.team.is_roster_subset_of(&self.team)
        {
            let trimmed = raw.trim().to_string();
            self.last_imported_nbc = Some(trimmed.clone());
            self.pending_partial_import = Some((imp, trimmed));
            return false;
        }
        self.apply_bridge_import(imp, raw);
        true
    }

    fn try_import_text(&mut self, raw: &str) -> bool {
        self.try_import_text_with_origin(raw, false)
    }

    fn try_import_clipboard_outcome(&mut self, only_if_new: bool) -> ClipboardImportOutcome {
        let seq = self.clipboard.sequence_number();
        if only_if_new
            && let Some(cur_seq) = seq
            && self.last_clip_seq == Some(cur_seq)
        {
            return ClipboardImportOutcome::NotImported;
        }

        let text = match self.clipboard.get_text() {
            Ok(ClipboardRead::Text(t)) => {
                if let Some(cur_seq) = seq {
                    self.last_clip_seq = Some(cur_seq);
                    #[cfg(any(windows, test))]
                    if let Some(w) = &self.clip_watcher {
                        w.sync_seq(cur_seq);
                    }
                }
                t
            }
            Ok(ClipboardRead::Empty) => {
                if let Some(cur_seq) = seq {
                    self.last_clip_seq = Some(cur_seq);
                    #[cfg(any(windows, test))]
                    if let Some(w) = &self.clip_watcher {
                        w.sync_seq(cur_seq);
                    }
                }
                if !only_if_new {
                    self.set_status_notice(
                        "Clipboard is empty — copy a comp from NemBlitzBridge first".to_string(),
                        true,
                        Instant::now(),
                    );
                }
                return ClipboardImportOutcome::NotImported;
            }
            Err(_) => {
                if !only_if_new {
                    self.set_status_notice("Clipboard busy, try again".to_string(), true, Instant::now());
                }
                return ClipboardImportOutcome::Busy;
            }
        };

        let trimmed = text.trim();
        if !trimmed.starts_with("NBC1|") {
            if !only_if_new {
                self.set_status_notice("No valid Blitz Bridge comp on clipboard".to_string(), true, Instant::now());
            }
            return ClipboardImportOutcome::NotImported;
        }
        if only_if_new && seq.is_none() && self.last_imported_nbc.as_deref() == Some(trimmed) {
            return ClipboardImportOutcome::NotImported;
        }
        if self.try_import_text_with_origin(trimmed, only_if_new) {
            ClipboardImportOutcome::Imported
        } else {
            ClipboardImportOutcome::NotImported
        }
    }

    fn try_import_clipboard(&mut self, only_if_new: bool) -> bool {
        self.try_import_clipboard_outcome(only_if_new) == ClipboardImportOutcome::Imported
    }

    fn poll_auto_watch(&mut self, ctx: &egui::Context, now: Instant) {
        if !self.auto_watch || !self.persist_prefs {
            #[cfg(any(windows, test))]
            if let Some(w) = &self.clip_watcher {
                w.set_enabled(false);
            }
            self.clip_retry_at = None;
            return;
        }

        #[cfg(any(windows, test))]
        let (watcher_active, woken_by_watcher) = if let Some(w) = &self.clip_watcher {
            w.set_enabled(true);
            (!w.is_seq_unavailable(), w.take_changed())
        } else {
            (false, false)
        };
        #[cfg(not(any(windows, test)))]
        let (watcher_active, woken_by_watcher) = (false, false);

        let retry_due = self.clip_retry_at.is_some_and(|t| now >= t);
        let should_poll = if woken_by_watcher || retry_due {
            true
        } else if watcher_active {
            self.last_clip_poll.is_none()
        } else {
            self.last_clip_poll
                .is_none_or(|prev| now.saturating_duration_since(prev) >= CLIP_POLL_INTERVAL)
        };

        if should_poll {
            self.last_clip_poll = Some(now);
            match self.try_import_clipboard_outcome(true) {
                ClipboardImportOutcome::Imported => {
                    self.clip_retry_at = None;
                    self.rebuild_if_dirty();
                    ctx.request_repaint();
                }
                ClipboardImportOutcome::NotImported => {
                    self.clip_retry_at = None;
                }
                ClipboardImportOutcome::Busy => {
                    self.clip_retry_at = Some(now + CLIP_POLL_INTERVAL);
                }
            }
        }

        if let Some(retry_at) = self.clip_retry_at {
            let rem = retry_at.saturating_duration_since(now).max(Duration::from_millis(16));
            ctx.request_repaint_after(rem);
        } else if !watcher_active {
            ctx.request_repaint_after(CLIP_POLL_INTERVAL);
        }
    }

    fn schedule_match_size_save(&mut self, clamped: Vec2, now: Instant) -> bool {
        if (clamped.x - self.saved_match_size.x).abs() > 4.0
            || (clamped.y - self.saved_match_size.y).abs() > 4.0
        {
            self.saved_match_size = clamped;
            self.pending_match_size_save = Some(now);
            true
        } else {
            false
        }
    }

    fn flush_pending_match_size_save(&mut self, now: Instant) -> bool {
        let Some(since) = self.pending_match_size_save else {
            return false;
        };
        if now.saturating_duration_since(since) >= MATCH_SIZE_SAVE_DEBOUNCE {
            self.pending_match_size_save = None;
            self.save_prefs();
            true
        } else {
            false
        }
    }

    /// Immediately persists any pending debounced match-size save (used on app shutdown).
    fn flush_pending_match_size_save_now(&mut self) -> bool {
        if self.pending_match_size_save.take().is_some() {
            self.save_prefs();
            true
        } else {
            false
        }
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
                self.pending_match_size_save = None;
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
            self.pending_partial_import = None;
        } else {
            // Prune obsolete bodies whenever the plan changes so an A -> B -> A roster edit
            // cannot revive stale copied marks without a fresh copy.
            self.copied_bodies
                .retain(|b| self.plan.lines.iter().any(|l| !l.repeatable && l.body == *b));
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

    fn can_clear_team(&self) -> bool {
        !self.team.is_empty()
    }

    fn clear_team(&mut self) -> bool {
        if !self.can_clear_team() {
            return false;
        }
        self.push_undo_labeled("clear team", false, false);
        self.team.clear();
        self.dirty = true;
        true
    }

    fn can_reset_match(&self) -> bool {
        !self.team.is_empty() || self.team.has_enemy_intel() || self.copied.iter().any(|&c| c)
    }

    fn inc_enemy_stealth(&mut self) -> bool {
        if self.team.enemy_stealth >= MAX_TEAM as u8 {
            return false;
        }
        self.push_undo_labeled("enemy intel", false, false);
        let changed = self.team.adjust_enemy_stealth(1);
        debug_assert!(changed);
        self.dirty = true;
        true
    }

    fn dec_enemy_stealth(&mut self) -> bool {
        if self.team.enemy_stealth == 0 {
            return false;
        }
        self.push_undo_labeled("enemy intel", false, false);
        let changed = self.team.adjust_enemy_stealth(-1);
        debug_assert!(changed);
        self.dirty = true;
        true
    }

    fn inc_enemy_knocks(&mut self) -> bool {
        if self.team.enemy_knocks >= MAX_TEAM as u8 {
            return false;
        }
        self.push_undo_labeled("enemy intel", false, false);
        let changed = self.team.adjust_enemy_knocks(1);
        debug_assert!(changed);
        self.dirty = true;
        true
    }

    fn dec_enemy_knocks(&mut self) -> bool {
        if self.team.enemy_knocks == 0 {
            return false;
        }
        self.push_undo_labeled("enemy intel", false, false);
        let changed = self.team.adjust_enemy_knocks(-1);
        debug_assert!(changed);
        self.dirty = true;
        true
    }

    fn reset_enemy_intel(&mut self) -> bool {
        if !self.team.has_enemy_intel() {
            return false;
        }
        self.push_undo_labeled("clear enemy intel", false, false);
        self.team.clear_enemy_intel();
        self.dirty = true;
        true
    }

    fn new_match(&mut self, ctx: &egui::Context) {
        self.push_undo_labeled("new match", true, true);
        self.team.clear();
        if let Some(id) = self.my_spec {
            self.team.add(id);
        }
        self.pending_partial_import = None;
        self.clear_copied_state();
        if self.match_view {
            self.set_match_view(ctx, false);
        }
        self.dirty = true;
    }

    fn custom_quick_line_index(&self, slot: usize) -> Option<usize> {
        let quick_sec = self.plan.sections.get(3)?;
        quick_sec
            .lines
            .clone()
            .find(|&idx| self.plan.lines[idx].custom_slot == Some(slot))
    }

    fn handle_card_click(
        &mut self,
        ctx: &egui::Context,
        i: usize,
        from_pointer: bool,
        pos: Option<egui::Pos2>,
        now: f64,
    ) -> bool {
        let repeat = if from_pointer && let Some(p) = pos {
            !self.plan.lines[i].repeatable
                && self.last_card_click.is_some_and(|(t, prev)| now - t < 0.5 && prev.distance(p) < 4.0)
        } else {
            false
        };
        if repeat {
            return false;
        }
        let ok = self.copy(ctx, i, !from_pointer);
        if ok && from_pointer && let Some(p) = pos {
            self.last_card_click = Some((now, p));
        }
        ok
    }

    /// Next uncopied line inside Pre-gate + Assignments only.
    fn next_opener_line(&self) -> Option<usize> {
        (0..self.plan.opener_end).find(|&i| !self.copied[i])
    }

    fn copy(&mut self, ctx: &egui::Context, i: usize, from_keyboard: bool) -> bool {
        let text = self.plan.lines[i].text.clone();
        if self.clipboard.set_text(&text).is_err() {
            self.set_status_notice("Clipboard busy, try again".to_string(), true, Instant::now());
            return false;
        }
        self.last_clip_seq = self.clipboard.sequence_number();
        #[cfg(any(windows, test))]
        if let (Some(w), Some(s)) = (&self.clip_watcher, self.last_clip_seq) {
            w.sync_seq(s);
        }
        if self.status_notice.as_ref().is_some_and(|(_, is_err, _)| *is_err) {
            self.status_notice = None;
        }
        let line = &self.plan.lines[i];
        let body = line.body.clone();
        let label = truncate_chars(line.dense_label(), 26);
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
        self.last_clipboard = Some((text, label.clone(), is_quick));
        self.flash = Some((body, label, ctx.input(|inp| inp.time), is_opener, is_quick));
        true
    }

    fn is_flashing(&self, body: &str) -> bool {
        self.flash.as_ref().is_some_and(|(b, ..)| b == body)
    }

    fn opener_flashing(&self) -> bool {
        self.flash.as_ref().is_some_and(|(_, _, _, is_op, _)| *is_op)
    }

    fn quick_flash_label(&self) -> Option<&str> {
        self.flash.as_ref().and_then(|(b, lbl, _, _, is_q)| {
            (*is_q && self.plan.lines.iter().any(|l| l.repeatable && l.body == *b)).then_some(lbl.as_str())
        })
    }

    fn active_quick_last_label(&self) -> Option<&str> {
        self.last_clipboard.as_ref().and_then(|(t, lbl, is_q)| {
            (*is_q && self.plan.lines.iter().any(|l| l.repeatable && l.text == *t)).then_some(lbl.as_str())
        })
    }

    fn active_last_clipboard(&self) -> Option<(&str, bool)> {
        self.last_clipboard.as_ref().and_then(|(t, lbl, is_q)| {
            self.plan.lines.iter().any(|l| l.text == *t).then_some((lbl.as_str(), *is_q))
        })
    }

    // ---------------------------------------------------------------- top bar

    fn top_bar(&mut self, ui: &mut Ui) {
        let avail_w = ui.available_width();
        let compact = self.match_view && avail_w < 720.0;
        let update_pill = (!self.match_view).then(|| self.updater.top_pill_label()).flatten();
        let tight_setup = !self.match_view && avail_w < 1060.0 && update_pill.is_some();
        let mut brand_right = 0.0f32;
        let mut leftmost_pill = f32::INFINITY;
        ui.horizontal_centered(|ui| {
            let icon_resp = ui.add(egui::Image::new(&self.brand_tex).fit_to_exact_size(vec2(26.0, 26.0)));
            brand_right = icon_resp.rect.right();
            if !compact {
                ui.add_space(6.0);
                let title_resp = ui.label(egui::RichText::new("Nem: Blitz Caller").font(font_bold(18.0)).color(ACCENT));
                brand_right = title_resp.rect.right();
            }

            if self.match_view {
                ui.add_space(if compact { 6.0 } else { 14.0 });
                let mut parts = vec![self.map.code().to_string()];
                if !self.team.is_empty() {
                    let s = self.team.summary();
                    parts.push(format!("{}H {}T {}D", s.healers, s.tanks, s.dps));
                }
                let summary = parts.join(" · ");
                let badge_resp = status_badge(ui, &summary, TEXT);
                brand_right = badge_resp.rect.right();
            }

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = if compact || tight_setup { 4.0 } else { 6.0 };

                let on_top_label = if compact {
                    if self.on_top { "Pin: ON" } else { "Pin" }
                } else if tight_setup {
                    if self.on_top { "Pin: ON" } else { "Pin: off" }
                } else if self.on_top {
                    "On top: ON"
                } else {
                    "On top: off"
                };
                let pin_min_w = if compact { 38.0 } else if tight_setup { 54.0 } else { 92.0 };
                let pin_resp = pill(ui, on_top_label, self.on_top, ACCENT, pin_min_w)
                    .on_hover_text("Keep window above WoW (always on top)");
                leftmost_pill = leftmost_pill.min(pin_resp.rect.left());
                if pin_resp.clicked() {
                    clear_focus(ui, pin_resp.id);
                    self.on_top = !self.on_top;
                    let level = if self.on_top { WindowLevel::AlwaysOnTop } else { WindowLevel::Normal };
                    ui.ctx().send_viewport_cmd(ViewportCommand::WindowLevel(level));
                    self.save_prefs();
                }

                let chat_label = if compact || tight_setup {
                    self.prefix.label().to_string()
                } else {
                    format!("Chat: {}", self.prefix.label())
                };
                let chat_min_w = if compact { 36.0 } else if tight_setup { 38.0 } else { 86.0 };
                let chat_resp = pill(ui, &chat_label, self.prefix != Prefix::Bg, ACCENT, chat_min_w)
                    .on_hover_text(format!("Click to cycle chat prefix (/bg, /i, /p, /ra, none); resets copied markers ({CMD_KEY_LABEL}+Z undoes). Right-click for /bg."));
                leftmost_pill = leftmost_pill.min(chat_resp.rect.left());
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
                } else if tight_setup {
                    "Match"
                } else {
                    "Match view"
                };
                let mv_min_w = if compact { 40.0 } else if tight_setup { 54.0 } else { 92.0 };
                let mv_resp = action_pill(ui, mv_label, true, mv_min_w)
                    .on_hover_text(format!("Toggle compact match overlay (M · {CMD_KEY_LABEL} +/- adjusts text size)"));
                leftmost_pill = leftmost_pill.min(mv_resp.rect.left());
                if mv_resp.clicked() {
                    clear_focus(ui, mv_resp.id);
                    let ctx = ui.ctx().clone();
                    self.set_match_view(&ctx, !self.match_view);
                }

                // Visually separate destructive "New" from "Edit" with a subtle divider.
                ui.add_space(if compact || tight_setup { 4.0 } else { 6.0 });
                let (div, _) = ui.allocate_exact_size(vec2(1.0, 18.0), Sense::hover());
                ui.painter().rect_filled(div, CornerRadius::ZERO, BORDER);
                ui.add_space(if compact || tight_setup { 4.0 } else { 6.0 });

                let can_reset = self.can_reset_match();
                let new_label = if compact || tight_setup { "New" } else { "New match" };
                let new_min_w = if compact { 38.0 } else if tight_setup { 44.0 } else { 86.0 };
                let new_resp = action_pill(ui, new_label, can_reset, new_min_w)
                    .on_hover_text(format!("Clear team and copied state for the next queue ({CMD_KEY_LABEL}+N · {CMD_KEY_LABEL}+Z restores)"));
                leftmost_pill = leftmost_pill.min(new_resp.rect.left());
                if new_resp.clicked() {
                    clear_focus(ui, new_resp.id);
                    let ctx = ui.ctx().clone();
                    self.new_match(&ctx);
                }

                if !compact {
                    let watch_lbl = if self.auto_watch { "Watch: ON" } else { "Watch: off" };
                    let w_resp = pill(ui, watch_lbl, self.auto_watch, GREEN, if tight_setup { 72.0 } else { 82.0 })
                        .on_hover_text("Auto-import NBC1 comp strings copied from NemBlitzBridge in WoW");
                    leftmost_pill = leftmost_pill.min(w_resp.rect.left());
                    if w_resp.clicked() {
                        clear_focus(ui, w_resp.id);
                        self.auto_watch = !self.auto_watch;
                        if self.auto_watch {
                            self.last_clip_poll = None;
                        } else {
                            self.clip_retry_at = None;
                        }
                        #[cfg(any(windows, test))]
                        if let Some(w) = &self.clip_watcher {
                            w.set_enabled(self.auto_watch);
                        }
                        self.save_prefs();
                    }

                    let paste_lbl = if tight_setup { "Paste" } else { "Paste comp" };
                    let paste_resp = action_pill(ui, paste_lbl, true, if tight_setup { 50.0 } else { 84.0 })
                        .on_hover_text(format!("Import an NBC1 comp string from clipboard ({CMD_KEY_LABEL}+V)"));
                    leftmost_pill = leftmost_pill.min(paste_resp.rect.left());
                    if paste_resp.clicked() {
                        clear_focus(ui, paste_resp.id);
                        self.try_import_clipboard(false);
                    }

                    if !self.match_view {
                        let bridge_resp = bridge_top_pill(
                            ui,
                            &self.bridge_status,
                            self.bridge_drawer_open,
                            self.bridge_banner_dismissed,
                        );
                        leftmost_pill = leftmost_pill.min(bridge_resp.rect.left());
                        if bridge_resp.clicked() {
                            clear_focus(ui, bridge_resp.id);
                            self.bridge_drawer_open = !self.bridge_drawer_open;
                            if self.bridge_drawer_open {
                                self.refresh_bridge_status();
                            }
                        }

                        if let Some(pill_label) = update_pill {
                            let upd_resp = update_top_pill(ui, &pill_label, self.updater.drawer_open());
                            leftmost_pill = leftmost_pill.min(upd_resp.rect.left());
                            if upd_resp.clicked() {
                                clear_focus(ui, upd_resp.id);
                                self.updater.toggle_drawer();
                            }
                        }
                    }
                }
            });
        });
        #[cfg(test)]
        {
            self.last_top_bar_gap = (leftmost_pill.is_finite()).then_some(leftmost_pill - brand_right);
        }
        let _ = (brand_right, leftmost_pill);
    }

    // --------------------------------------------------------- bridge drawer

    fn bridge_drawer(&mut self, ui: &mut Ui) {
        let quiet_border = matches!(
            self.bridge_status,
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

                        match &self.bridge_status {
                            BridgeStatus::NotInstalled => {
                                let cta_resp = bridge_primary_button(ui, "Install addon");
                                if cta_resp.clicked() {
                                    clear_focus(ui, cta_resp.id);
                                    self.install_bridge_addon();
                                }
                            }
                            BridgeStatus::UpdateAvailable { .. } => {
                                let cta_resp = bridge_primary_button(ui, "Update addon");
                                if cta_resp.clicked() {
                                    clear_focus(ui, cta_resp.id);
                                    self.install_bridge_addon();
                                }
                            }
                            BridgeStatus::Installed { .. } => {
                                let cta_resp = bridge_secondary_button(ui, "Reinstall");
                                if cta_resp.clicked() {
                                    clear_focus(ui, cta_resp.id);
                                    self.install_bridge_addon();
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
                                        let (rect, resp) = ui.allocate_exact_size(vec2(avail_w, 20.0), Sense::hover());
                                        let mut job = LayoutJob::single_section(
                                            summary.clone(),
                                            egui::TextFormat::simple(font(12.0), TEXT_WEAK),
                                        );
                                        job.wrap.max_width = avail_w;
                                        job.wrap.max_rows = 1;
                                        job.wrap.break_anywhere = true;
                                        let galley = ui.painter().layout_job(job);
                                        ui.painter().galley(
                                            egui::pos2(rect.left(), rect.center().y - galley.size().y * 0.5),
                                            galley,
                                            TEXT_WEAK,
                                        );
                                        resp.on_hover_text(summary);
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
                let clear_resp = small_button(ui, "Clear", self.can_clear_team());
                if clear_resp.clicked() {
                    clear_focus(ui, clear_resp.id);
                    self.clear_team();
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
        ui.add_space(4.0);
        self.render_setup_enemy_strip(ui);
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
        let enemy_extra = if self.team.enemy_specs.is_empty() { 208.0 } else { 236.0 };
        let row_h = ((panel_h - enemy_extra) / 13.0 - 5.0).clamp(22.0, 28.0).floor();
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

                    // 3px left-edge role accent bar; dimmed when roster is full so it doesn't overpower text.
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

                    // Legible disabled contrast on dark classes (DK, DH, Shaman, Warlock).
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

                    let stealth_resp = enemy_counter_chip(
                        ui,
                        "Stealth",
                        self.team.enemy_stealth,
                        self.team.enemy_stealth >= 2,
                    )
                    .on_hover_text(
                        "Enemy stealth count (0-8). Left-click +1, right-click -1. Warns in Notes at 2+ stealth unless a higher-priority enemy warning on this map takes the single Notes slot.",
                    );
                    if stealth_resp.clicked() {
                        clear_focus(ui, stealth_resp.id);
                        self.inc_enemy_stealth();
                    } else if stealth_resp.secondary_clicked() {
                        clear_focus(ui, stealth_resp.id);
                        self.dec_enemy_stealth();
                    }

                    let knocks_resp = enemy_counter_chip(
                        ui,
                        "Knocks",
                        self.team.enemy_knocks,
                        self.team.enemy_knocks >= 2,
                    )
                    .on_hover_text(
                        "Enemy knockback count (0-8). Left-click +1, right-click -1. Warns in Notes at 2+ knocks on AB, DHR, EOTS, SSM, and TP unless a higher-priority enemy warning on this map takes the single Notes slot.",
                    );
                    if knocks_resp.clicked() {
                        clear_focus(ui, knocks_resp.id);
                        self.inc_enemy_knocks();
                    } else if knocks_resp.secondary_clicked() {
                        clear_focus(ui, knocks_resp.id);
                        self.dec_enemy_knocks();
                    }

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let reset_resp = small_button_sized(
                            ui,
                            "Reset enemy",
                            self.team.has_enemy_intel(),
                            22.0,
                        )
                        .on_hover_text(format!(
                            "Clear enemy stealth, knocks, and imported enemy specs while keeping your ally roster ({CMD_KEY_LABEL}+Z undoes)"
                        ));
                        if reset_resp.clicked() {
                            clear_focus(ui, reset_resp.id);
                            self.reset_enemy_intel();
                        }
                    });
                });

                if !self.team.enemy_specs.is_empty() {
                    let es = self.team.enemy_summary();
                    let labels = es.threat_labels();
                    let tip = format_enemy_intel_tooltip(&self.team);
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
            self.last_setup_enemy_strip_rect = Some(strip_resp.response.rect);
        }
        let _ = strip_resp;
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
        if let Some((_, _, created)) = &self.status_notice {
            let elapsed = Instant::now().saturating_duration_since(*created);
            if elapsed >= STATUS_NOTICE_DURATION {
                self.status_notice = None;
            } else {
                ctx.request_repaint_after(STATUS_NOTICE_DURATION - elapsed);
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

        if self.match_view && self.team.has_enemy_intel() {
            self.render_match_enemy_bar(ui, header_w);
        }

        if let Some((imp, _)) = self.pending_partial_import.as_ref() {
            let incoming = imp.team.len();
            let current = self.team.len();
            let mut do_replace = false;
            let mut do_dismiss = false;
            ui.allocate_ui(vec2(header_w, 0.0), |ui| {
                Frame::new()
                    .fill(mix(CARD, ACCENT, 0.14))
                    .stroke(Stroke::new(1.0, ACCENT))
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
                            ui.label(egui::RichText::new(label).font(font_bold(11.5)).color(TEXT));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.spacing_mut().item_spacing.x = 4.0;
                                let dismiss_resp = bridge_dismiss_button(ui).on_hover_text("Keep current team");
                                if dismiss_resp.clicked() {
                                    clear_focus(ui, dismiss_resp.id);
                                    do_dismiss = true;
                                }
                                let replace_resp = small_button_sized(ui, "Replace", true, 22.0).on_hover_text(
                                    format!("Replace current roster with the {incoming}/{MAX_TEAM} import ({CMD_KEY_LABEL}+V also imports)"),
                                );
                                if replace_resp.clicked() {
                                    clear_focus(ui, replace_resp.id);
                                    do_replace = true;
                                }
                            });
                        });
                    });
            });
            ui.add_space(4.0);
            if do_replace && let Some((pending_imp, pending_raw)) = self.pending_partial_import.take() {
                self.apply_bridge_import(pending_imp, &pending_raw);
            } else if do_dismiss {
                self.pending_partial_import = None;
            }
        }

        if let Some((msg, is_err, _)) = &self.status_notice {
            let col = if *is_err { HORDE } else { ACCENT };
            Frame::new()
                .fill(mix(CARD, col, 0.14))
                .stroke(Stroke::new(1.0, col))
                .corner_radius(CornerRadius::same(4))
                .inner_margin(Margin::symmetric(8, 3))
                .show(ui, |ui| {
                    ui.label(egui::RichText::new(msg).font(font_bold(11.5)).color(TEXT));
                });
            ui.add_space(4.0);
        }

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
            let left_w = ((avail_w - gap) * 0.48).floor();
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
                    let sa_out = sa.show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 6.0;
                        for (s_idx, sec) in self.plan.sections.iter().take(2).enumerate() {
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
                                &mut clicked,
                            );
                        }
                        ui.add_space(10.0);
                    });
                    if sa_out.content_size.y > sa_out.inner_rect.height() + 2.0
                        && sa_out.state.clamped_offset().y + sa_out.inner_rect.height() < sa_out.content_size.y - 2.0
                    {
                        paint_bottom_scroll_fade(ui.painter(), sa_out.inner_rect);
                    }
                });

                // Right column: Quick calls pinned at top + Rules & mid-game scrolling cleanly below.
                ui.allocate_ui_with_layout(vec2(right_w, ui.available_height()), Layout::top_down(Align::Min), |ui| {
                    if self.plan.sections.len() > 3 {
                        ui.horizontal(|ui| {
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
                            self.rebuild_if_dirty();
                            ui.add_space(4.0);
                        }
                        if let Some(quick) = self.plan.sections.get(3) {
                            let q_cols = if right_w >= 680.0 { 3 } else { 2 };
                            let right_dense = if ui.available_height() < 560.0 { 26.0 } else { 28.0 };
                            self.render_quick_grid(ui, quick, right_dense, q_cols, &mut clicked);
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
                        if let Some(mid) = self.plan.sections.get(2) {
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
                                &mut clicked,
                            );
                        }
                        ui.add_space(10.0);
                    });
                    if sa_out.content_size.y > sa_out.inner_rect.height() + 2.0
                        && sa_out.state.clamped_offset().y + sa_out.inner_rect.height() < sa_out.content_size.y - 2.0
                    {
                        paint_bottom_scroll_fade(ui.painter(), sa_out.inner_rect);
                    }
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
                .map(|q| self.measure_quick_grid_height(q, dock_cols, dense_row_h, dock_row_gap))
                .unwrap_or(0.0);
            let editor_h = if self.quick_dock_open && self.custom_editor_open {
                let chip_rows = if self.custom_quick.is_empty() {
                    0.0
                } else if self.custom_quick.len() > 2 && dock_w < 460.0 {
                    60.0
                } else {
                    30.0
                };
                32.0 + chip_rows
            } else {
                0.0
            };
            let dock_btn_h = if compact_cards { 21.0 } else { 25.0 };
            let dock_chrome = if compact_cards { 30.0 } else { 36.0 };
            let sep_h = if compact_cards { 15.0 } else { 19.0 };
            let max_dock_h = if self.custom_editor_open {
                (total_h * 0.66).max(196.0).min((total_h - sep_h - 110.0).max(162.0))
            } else {
                (total_h * 0.56).max(162.0)
            };
            let dock_h = if self.quick_dock_open {
                (dock_chrome + editor_h + measured_grid_h + 4.0).min(max_dock_h)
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
                let sa_out = sa.show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = if compact_cards { 4.0 } else if medium_match { 4.5 } else { 6.0 };
                    for (pos, idx) in top_order.into_iter().enumerate() {
                        if let Some(sec) = self.plan.sections.get(idx) {
                            if pos > 0 {
                                ui.add_space(if compact_cards || medium_match { 2.0 } else { 4.0 });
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
                                &mut clicked,
                            );
                        }
                    }
                    ui.add_space(6.0);
                });
                #[cfg(test)]
                if self.match_view {
                    self.last_match_card_viewport_h = Some(sa_out.inner_rect.height());
                }
                if sa_out.content_size.y > sa_out.inner_rect.height() + 2.0
                    && sa_out.state.clamped_offset().y + sa_out.inner_rect.height() < sa_out.content_size.y - 2.0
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
                ui.painter().rect_filled(sep, CornerRadius::ZERO, BORDER);
                ui.add_space(sep_pad);
            });

            ui.allocate_ui_with_layout(vec2(dock_w, ui.available_height()), Layout::top_down(Align::Min), |ui| {
                ui.spacing_mut().item_spacing.y = if compact_cards { 4.0 } else { 5.0 };
                ui.scope(|ui| {
                    ui.spacing_mut().interact_size.y = dock_btn_h;
                    ui.horizontal(|ui| {
                        section_title_inline(ui, "QUICK CALLS");
                        ui.add_space(6.0);
                        if !self.quick_dock_open && let Some(lbl) = self.quick_flash_label() {
                            let shown = if dock_w < 340.0 { truncate_chars(lbl, 14) } else { lbl.to_string() };
                            ui.label(egui::RichText::new(format!("Copied: {shown}")).font(font_bold(11.0)).color(GREEN))
                                .on_hover_text(lbl);
                        } else if !self.quick_dock_open
                            && let Some(lbl) = self.active_quick_last_label()
                        {
                            let shown = if dock_w < 340.0 { truncate_chars(lbl, 14) } else { lbl.to_string() };
                            ui.label(
                                egui::RichText::new(format!("Last: {shown}"))
                                    .font(font(11.0))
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
                            ui.label(egui::RichText::new(hint).font(font(11.0)).color(TEXT_DIM));
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let toggle_lbl = if self.quick_dock_open { "Hide" } else { "Show" };
                            let resp = small_button_sized(ui, toggle_lbl, true, dock_btn_h);
                            if resp.clicked() {
                                clear_focus(ui, resp.id);
                                self.quick_dock_open = !self.quick_dock_open;
                            }
                            let custom_lbl = if self.custom_editor_open { "Done" } else { "Custom" };
                            let c_resp = small_button_sized(ui, custom_lbl, true, dock_btn_h).on_hover_text(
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
                    self.rebuild_if_dirty();
                }

                if self.quick_dock_open && let Some(quick) = self.plan.sections.get(3) {
                    egui::ScrollArea::vertical()
                        .id_salt("strat_quick_dock")
                        .scroll_bar_visibility(ScrollBarVisibility::VisibleWhenNeeded)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing.y = dock_row_gap;
                            self.render_quick_grid(ui, quick, dense_row_h, dock_cols, &mut clicked);
                        });
                }
            });
        }

        // Keyboard shortcuts: non-repeating, guarded against text input and focused widgets.
        let text_editing = ctx.egui_wants_keyboard_input();
        let any_widget_focused = self.had_focus_at_frame_start || ctx.memory(|m| m.focused().is_some());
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
            let pos = if from_pointer { ctx.input(|inp| inp.pointer.interact_pos()) } else { None };
            self.handle_card_click(&ctx, i, from_pointer, pos, now);
        } else if let Some(c_slot) = custom_slot {
            if let Some(target) = self.custom_quick_line_index(c_slot) {
                self.copy(&ctx, target, true);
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

    fn render_match_enemy_bar(&mut self, ui: &mut Ui, width: f32) {
        let es = self.team.enemy_summary();
        let labels = es.threat_labels();
        let compact_counts = width < 440.0;

        let mut base_parts: Vec<String> = Vec::new();
        if self.team.enemy_stealth > 0 {
            if compact_counts {
                base_parts.push(format!("{}S", self.team.enemy_stealth));
            } else {
                base_parts.push(format!("{} stealth", self.team.enemy_stealth));
            }
        }
        if self.team.enemy_knocks > 0 {
            if compact_counts {
                base_parts.push(format!("{}K", self.team.enemy_knocks));
            } else {
                base_parts.push(format!("{} knocks", self.team.enemy_knocks));
            }
        }

        let bar_h = 22.0;
        let pad_x = 8.0;
        let prefix_text = "ENEMY";
        let prefix_g = ui.painter().layout_no_wrap(prefix_text.to_string(), font_bold(10.5), ACCENT);
        let body_x_offset = pad_x + prefix_g.size().x + 8.0;
        let max_body_w = (width - body_x_offset - pad_x).max(40.0);
        let body_font = font(11.5);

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
        p.rect_filled(rect, r, mix(CARD, ACCENT, 0.08));
        p.rect_stroke(rect, r, Stroke::new(1.0, ACCENT_DIM), StrokeKind::Inside);
        p.galley(
            egui::pos2(rect.left() + pad_x, rect.center().y - prefix_g.size().y * 0.5),
            prefix_g,
            ACCENT,
        );

        let mut job = LayoutJob::single_section(body_text.clone(), egui::TextFormat::simple(body_font, TEXT));
        job.wrap.max_width = max_body_w;
        job.wrap.max_rows = 1;
        job.wrap.break_anywhere = true;
        let body_g = p.layout_job(job);
        p.galley(
            egui::pos2(rect.left() + body_x_offset, rect.center().y - body_g.size().y * 0.5),
            body_g,
            TEXT,
        );
        resp.on_hover_text(format_enemy_intel_tooltip(&self.team));

        #[cfg(test)]
        {
            self.last_match_enemy_bar_rect = Some(rect);
            self.last_match_enemy_bar_text = Some(body_text);
        }
    }

    fn render_custom_quick_editor(&mut self, ui: &mut Ui, avail_w: f32) {
        #[cfg(test)]
        {
            self.last_custom_editor_rendered = true;
        }
        let mut remove_custom: Option<usize> = None;
        let mut add_custom = false;
        ui.horizontal(|ui| {
            let can_add = self.custom_quick.len() < MAX_CUSTOM_QUICK;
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
            if small_button(ui, "Add", can_add && !clean_custom_quick(&self.custom_draft).is_empty()).clicked() {
                add_custom = true;
            }
        });
        if !self.custom_quick.is_empty() {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
                for (idx, q) in self.custom_quick.iter().enumerate() {
                    let short = format!("{} ×", truncate_chars(q, 24));
                    if small_button(ui, &short, true).on_hover_text(q).clicked() {
                        remove_custom = Some(idx);
                    }
                }
            });
        }
        if add_custom && self.custom_quick.len() < MAX_CUSTOM_QUICK {
            let clean = clean_custom_quick(&self.custom_draft);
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
                        self.pending_partial_import = None;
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
            self.render_quick_grid(ui, sec, opts.dense_quick_h.unwrap_or(28.0), opts.quick_cols, clicked);
        } else {
            for i in sec.lines.clone() {
                let line = &self.plan.lines[i];
                let flashing = self.is_flashing(&line.body);
                let in_clipboard = self.last_clipboard.as_ref().is_some_and(|(t, ..)| t == &line.text);
                let is_next = opts.next == Some(i);
                let state = CardState {
                    copied: self.copied[i],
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
        let ids: Vec<usize> = sec.lines.clone().collect();
        let gap = 6.0;
        let tile_w = ((ui.available_width() - gap * (cols as f32 - 1.0)) / cols as f32).floor().max(130.0);
        for (row_idx, row) in ids.chunks(cols).enumerate() {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for (col_idx, &i) in row.iter().enumerate() {
                    let line = &self.plan.lines[i];
                    let flashing = self.is_flashing(&line.body);
                    let last_copied = self.last_clipboard.as_ref().is_some_and(|(t, ..)| t == &line.text);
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

impl BlitzApp {
    fn render_frame(&mut self, ui: &mut Ui) -> (Option<Rect>, Option<Rect>, Rect) {
        #[cfg(test)]
        {
            self.last_custom_editor_rendered = false;
            self.last_setup_enemy_strip_rect = None;
            self.last_setup_team_panel_rect = None;
            self.last_setup_team_content_size = None;
            self.last_setup_team_viewport_size = None;
            self.last_match_enemy_bar_rect = None;
            self.last_match_enemy_bar_text = None;
            self.last_match_card_viewport_h = None;
        }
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

        // Persist Match view size dynamically, debounced ~500ms after the last size change.
        let now_instant = Instant::now();
        self.flush_pending_match_size_save(now_instant);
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
                    self.schedule_match_size_save(clamped, now_instant);
                }
            }
        }
        if let Some(since) = self.pending_match_size_save {
            let rem = MATCH_SIZE_SAVE_DEBOUNCE.saturating_sub(now_instant.saturating_duration_since(since));
            ui.ctx().request_repaint_after(rem.max(Duration::from_millis(16)));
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
        if do_new && self.can_reset_match() {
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
            let mut team_sa_metrics: Option<(Vec2, Vec2)> = None;
            let team_resp = egui::Panel::left("team")
                .exact_size(team_w)
                .resizable(false)
                .frame(Frame::new().fill(BG).inner_margin(Margin::symmetric(14, 10)))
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
            let tr = team_resp.response.rect;
            #[cfg(test)]
            {
                self.last_setup_team_panel_rect = Some(tr);
                if let Some((content_sz, viewport_sz)) = team_sa_metrics {
                    self.last_setup_team_content_size = Some(content_sz);
                    self.last_setup_team_viewport_size = Some(viewport_sz);
                }
            }
            let _ = team_sa_metrics;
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
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let now = Instant::now();
        self.poll_auto_watch(ctx, now);
        self.flush_pending_match_size_save(now);
    }

    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let _ = self.render_frame(ui);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.flush_pending_match_size_save_now();
    }
}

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

/// 1-line Quick Call tile across all viewports: `[1] Inc DR - need 2` (or `[S1]` for overflow custom slots).
fn quick_tile_dense(
    ui: &mut Ui,
    line: &Line,
    width: f32,
    height: f32,
    flashing: bool,
    last_copied: bool,
    key_badge: Option<&str>,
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
    if let Some(badge) = key_badge {
        let key_w = if badge.len() > 1 { 20.0 } else { 16.0 };
        let key_rect = Rect::from_min_size(egui::pos2(x, rect.center().y - 8.0), vec2(key_w, 16.0));
        p.rect_filled(key_rect, CornerRadius::same(3), BG_SIDE);
        let key_col = if flashing || last_copied { GREEN } else if resp.hovered() { ACCENT } else { BORDER };
        let num_col = if flashing || last_copied { GREEN } else if resp.hovered() { ACCENT } else { TEXT_WEAK };
        p.rect_stroke(key_rect, CornerRadius::same(3), Stroke::new(1.0, key_col), StrokeKind::Inside);
        let badge_font = if badge.len() > 1 { font_bold(9.5) } else { font_bold(11.0) };
        p.text(key_rect.center(), Align2::CENTER_CENTER, badge, badge_font, num_col);
        x = key_rect.right() + 6.0;
    }

    let right_badge_w = if last_copied && !flashing { 12.0 } else { 0.0 };
    let max_w = (rect.right() - pad - right_badge_w - x).max(20.0);
    let col = if flashing { GREEN } else { TEXT };
    let display_label = line.dense_label();
    // Uniform semibold action labels across every dense tile (full /bg message stays in tooltip & clipboard).
    // Step down font size if a long label would otherwise truncate when the last-copied dot is shown.
    let mut g = p.layout_no_wrap(display_label.to_string(), font_bold(11.5), col);
    if g.size().x > max_w {
        g = p.layout_no_wrap(display_label.to_string(), font_bold(10.5), col);
    }
    if g.size().x > max_w {
        let mut job = LayoutJob::single_section(display_label.to_string(), egui::TextFormat::simple(font_bold(9.8), col));
        job.wrap.max_width = max_w;
        job.wrap.max_rows = 1;
        job.wrap.break_anywhere = true;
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
fn bridge_top_pill(
    ui: &mut Ui,
    status: &BridgeStatus,
    drawer_open: bool,
    banner_dismissed: bool,
) -> egui::Response {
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
        BridgeStatus::Newer { installed, bundled } => (
            "Bridge".to_string(),
            format!("NemBlitzBridge v{installed} installed (newer than bundled v{bundled}) — click to manage"),
        ),
    };
    let installed = matches!(status, BridgeStatus::Installed { .. } | BridgeStatus::Newer { .. });
    let highlight_cta = !installed && (drawer_open || !banner_dismissed);
    let show_dot = installed || !highlight_cta;
    let g = ui.painter().layout_no_wrap(label.clone(), font(12.5), TEXT);
    let w = if show_dot {
        (g.size().x + 28.0).max(76.0)
    } else {
        (g.size().x + 16.0).max(76.0)
    };
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 28.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(tip);
    let p = ui.painter();
    let r = CornerRadius::same(theme::RADIUS);

    let fill = if highlight_cta {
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
    } else if highlight_cta {
        Stroke::new(1.0, ACCENT)
    } else if drawer_open {
        Stroke::new(1.0, mix(BORDER, GREEN, 0.6))
    } else if !installed && resp.hovered() {
        Stroke::new(1.0, ACCENT_DIM)
    } else {
        Stroke::new(1.0, BORDER)
    };
    p.rect_filled(rect, r, fill);
    p.rect_stroke(rect, r, stroke, StrokeKind::Inside);

    if show_dot {
        let text_col = if resp.hovered() { TEXT } else { TEXT_WEAK };
        let g = p.layout_no_wrap(label, font(12.5), text_col);
        let dot_col = if installed { GREEN } else { ACCENT };
        let dot_r = 3.0;
        let gap = 6.0;
        let content_w = dot_r * 2.0 + gap + g.size().x;
        let start_x = rect.center().x - content_w * 0.5;
        p.circle_filled(egui::pos2(start_x + dot_r, rect.center().y), dot_r, dot_col);
        p.galley(
            egui::pos2(start_x + dot_r * 2.0 + gap, rect.center().y - g.size().y * 0.5),
            g,
            text_col,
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
        BridgeStatus::Newer { installed, .. } => {
            (format!("Newer v{installed}"), mix(CARD, GREEN, 0.14), GREEN, GREEN)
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

fn bridge_disabled_button(ui: &mut Ui, text: &str) -> egui::Response {
    let g = ui.painter().layout_no_wrap(text.to_string(), font(12.5), TEXT_DIM);
    let (rect, resp) = ui.allocate_exact_size(vec2(g.size().x + 16.0, 26.0), Sense::hover());
    let p = ui.painter();
    let r = CornerRadius::same(theme::RADIUS);
    p.rect_filled(rect, r, BG_SIDE);
    p.rect_stroke(rect, r, Stroke::new(1.0, mix(BG, BORDER, 0.45)), StrokeKind::Inside);
    p.text(rect.center(), Align2::CENTER_CENTER, text, font(12.5), TEXT_DIM);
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
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 28.0), Sense::click());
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

/// Paints a subtle bottom fade gradient inside an overflowing scroll viewport to signal more cards below.
fn paint_bottom_scroll_fade(painter: &egui::Painter, rect: Rect) {
    let fade_h = 18.0f32.min(rect.height() * 0.25);
    if fade_h <= 1.0 || rect.width() <= 1.0 {
        return;
    }
    let top_y = rect.bottom() - fade_h;
    let transparent = Color32::from_rgba_unmultiplied(BG.r(), BG.g(), BG.b(), 0);
    let opaque = Color32::from_rgba_unmultiplied(BG.r(), BG.g(), BG.b(), 235);
    let mut mesh = egui::Mesh::default();
    let uv = egui::epaint::WHITE_UV;
    mesh.vertices.push(egui::epaint::Vertex { pos: egui::pos2(rect.left(), top_y), uv, color: transparent });
    mesh.vertices.push(egui::epaint::Vertex { pos: egui::pos2(rect.right(), top_y), uv, color: transparent });
    mesh.vertices.push(egui::epaint::Vertex { pos: egui::pos2(rect.right(), rect.bottom()), uv, color: opaque });
    mesh.vertices.push(egui::epaint::Vertex { pos: egui::pos2(rect.left(), rect.bottom()), uv, color: opaque });
    mesh.indices.extend_from_slice(&[0, 1, 2, 0, 2, 3]);
    painter.add(egui::Shape::mesh(mesh));
}

fn format_enemy_intel_tooltip(team: &Team) -> String {
    let mut lines = Vec::new();
    let es = team.enemy_summary();
    let labels = es.threat_labels();
    if !labels.is_empty() {
        lines.push(format!("Threats: {}", labels.join(" · ")));
    }
    lines.push(format!("Stealth: {} · Knocks: {}", team.enemy_stealth, team.enemy_knocks));
    if !team.enemy_specs.is_empty() {
        let mut counts: Vec<(u8, usize)> = Vec::new();
        for &id in &team.enemy_specs {
            if let Some((_, c)) = counts.iter_mut().find(|(k, _)| *k == id) {
                *c += 1;
            } else {
                counts.push((id, 1));
            }
        }
        let spec_list: Vec<String> = counts
            .into_iter()
            .map(|(id, n)| {
                let name = spec(id).short;
                if n > 1 { format!("{n}x {name}") } else { name.to_string() }
            })
            .collect();
        lines.push(format!("Specs ({}/{MAX_TEAM}): {}", es.known, spec_list.join(", ")));
    }
    lines.join("\n")
}

fn enemy_threat_badge(ui: &mut Ui, text: &str, highlight: bool) -> egui::Response {
    let f = if highlight { font_bold(11.0) } else { font(11.0) };
    let text_col = if highlight { ACCENT } else { TEXT_WEAK };
    let g = ui.painter().layout_no_wrap(text.to_string(), f.clone(), text_col);
    let (rect, resp) = ui.allocate_exact_size(vec2(g.size().x + 12.0, 20.0), Sense::hover());
    let p = ui.painter();
    let r = CornerRadius::same(4);
    let fill = if highlight { mix(BG, ACCENT, 0.16) } else { BG_SIDE };
    let border = if highlight { ACCENT_DIM } else { BORDER };
    p.rect_filled(rect, r, fill);
    p.rect_stroke(rect, r, Stroke::new(1.0, border), StrokeKind::Inside);
    p.text(rect.center(), Align2::CENTER_CENTER, text, f, text_col);
    resp
}

fn enemy_counter_chip(ui: &mut Ui, label: &str, count: u8, active: bool) -> egui::Response {
    let text = format!("{label} {count}");
    let f = if active { font_bold(12.0) } else { font(12.0) };
    let g = ui.painter().layout_no_wrap(text.clone(), f.clone(), TEXT);
    let (rect, resp) = ui.allocate_exact_size(vec2((g.size().x + 14.0).max(68.0), 22.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let p = ui.painter();
    let r = CornerRadius::same(4);
    let fill = if active {
        if resp.hovered() {
            mix(BG, ACCENT, 0.36)
        } else {
            mix(BG, ACCENT, 0.24)
        }
    } else if resp.hovered() {
        CARD_HOVER
    } else {
        BG_SIDE
    };
    let stroke = if resp.has_focus() {
        Stroke::new(1.5, Color32::WHITE)
    } else if active {
        Stroke::new(1.2, ACCENT)
    } else if resp.hovered() {
        Stroke::new(1.0, ACCENT_DIM)
    } else {
        Stroke::new(1.0, BORDER)
    };
    p.rect_filled(rect, r, fill);
    p.rect_stroke(rect, r, stroke, StrokeKind::Inside);
    let text_col = if active || resp.hovered() { Color32::WHITE } else { TEXT_WEAK };
    p.text(rect.center(), Align2::CENTER_CENTER, &text, f, text_col);
    resp
}

fn small_button(ui: &mut Ui, text: &str, enabled: bool) -> egui::Response {
    small_button_sized(ui, text, enabled, 25.0)
}

fn small_button_sized(ui: &mut Ui, text: &str, enabled: bool, height: f32) -> egui::Response {
    let font_sz = if height <= 22.0 { 11.5 } else { 12.5 };
    let pad_x = if height <= 22.0 { 12.0 } else { 16.0 };
    let g = ui.painter().layout_no_wrap(text.to_string(), font(font_sz), TEXT);
    let (rect, resp) = ui.allocate_exact_size(vec2(g.size().x + pad_x, height), if enabled { Sense::click() } else { Sense::hover() });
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
    p.text(rect.center(), Align2::CENTER_CENTER, text, font(font_sz), if enabled { TEXT } else { TEXT_DIM });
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
    use std::cell::RefCell;
    use std::rc::Rc;

    #[derive(Default)]
    struct FakeClipState {
        seq: Option<u64>,
        text: Option<String>,
        fail_read: bool,
        fail_write: bool,
        read_calls: usize,
        written: Vec<String>,
    }

    struct FakeClipboard(Rc<RefCell<FakeClipState>>);

    impl ClipboardBackend for FakeClipboard {
        fn sequence_number(&mut self) -> Option<u64> {
            self.0.borrow().seq
        }

        fn get_text(&mut self) -> Result<ClipboardRead, String> {
            let mut st = self.0.borrow_mut();
            st.read_calls += 1;
            if st.fail_read {
                return Err("clipboard busy".to_string());
            }
            match &st.text {
                Some(t) => Ok(ClipboardRead::Text(t.clone())),
                None => Ok(ClipboardRead::Empty),
            }
        }

        fn set_text(&mut self, text: &str) -> Result<(), String> {
            let mut st = self.0.borrow_mut();
            if st.fail_write {
                return Err("clipboard busy".to_string());
            }
            st.text = Some(text.to_string());
            if let Some(s) = st.seq.as_mut() {
                *s += 1;
            }
            st.written.push(text.to_string());
            Ok(())
        }
    }

    fn test_app_with_clip(
        map: Map,
        side: Side,
    ) -> (egui::Context, BlitzApp, Rc<RefCell<FakeClipState>>) {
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
        let clip_state = Rc::new(RefCell::new(FakeClipState {
            seq: Some(1),
            ..Default::default()
        }));
        let app = BlitzApp {
            map,
            built_map: map,
            side,
            prefix: Prefix::Bg,
            team,
            undo_stack: Vec::new(),
            on_top: false,
            auto_watch: false,
            last_clip_poll: None,
            last_clip_seq: None,
            last_imported_nbc: None,
            clip_retry_at: None,
            clip_watcher: None,
            clipboard: Box::new(FakeClipboard(Rc::clone(&clip_state))),
            status_notice: None,
            pending_partial_import: None,
            pending_match_size_save: None,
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
            prefs_backup_needed: false,
            prefs_path_override: None,
            last_top_bar_gap: None,
            last_custom_editor_rendered: false,
            last_setup_enemy_strip_rect: None,
            last_setup_team_panel_rect: None,
            last_setup_team_content_size: None,
            last_setup_team_viewport_size: None,
            last_match_enemy_bar_rect: None,
            last_match_enemy_bar_text: None,
            last_match_card_viewport_h: None,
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
            saved_addons_dir: None,
            custom_addons_dir: None,
            detected_addons_dir: None,
            bridge_status: BridgeStatus::NotInstalled,
            bridge_banner_dismissed: false,
            bridge_drawer_open: false,
            bridge_notice: None,
            updater: UpdaterController::new(),
        };
        (ctx, app, clip_state)
    }

    fn test_app(map: Map, side: Side) -> (egui::Context, BlitzApp) {
        let (ctx, app, _) = test_app_with_clip(map, side);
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
        assert!(matches!(app.last_clipboard, Some((_, ref lbl, true)) if lbl == q_lbl));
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
            (
                BridgeStatus::Newer {
                    installed: "9.9.9".to_string(),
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

    fn production_code_before_test_mod(src: &str) -> Option<&str> {
        let mut offset = 0usize;
        let mut lines = src.split_inclusive('\n').peekable();
        while let Some(line) = lines.next() {
            let trimmed = line.trim_end_matches(['\r', '\n']);
            if trimmed == "#[cfg(test)]"
                && let Some(next_line) = lines.peek()
            {
                let next_trimmed = next_line.trim_end_matches(['\r', '\n']);
                if next_trimmed.starts_with("mod ") {
                    return Some(&src[..offset]);
                }
            }
            offset += line.len();
        }
        None
    }

    #[test]
    fn ui_and_updater_contain_no_unsupported_symbol_glyphs() {
        // Forbidden glyphs known to render as missing-glyph tofu boxes on Windows Segoe UI / egui defaults.
        const FORBIDDEN: &[char] = &['\u{2713}', '\u{2714}', '\u{2717}', '\u{2715}', '\u{2197}', '\u{2192}'];
        for (name, src) in [
            ("src/ui.rs", include_str!("ui.rs")),
            ("src/updater.rs", include_str!("updater.rs")),
            ("src/comp.rs", include_str!("comp.rs")),
        ] {
            let prod = production_code_before_test_mod(src)
                .unwrap_or_else(|| panic!("{name} failed to split at top-level #[cfg(test)] mod"));
            assert!(
                prod.len() < src.len() && !prod.is_empty(),
                "{name} split produced unexpected production slice length"
            );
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

    #[test]
    fn failed_clipboard_write_leaves_copied_and_next_untouched_and_reports_busy() {
        let (ctx, mut app, clip) = test_app_with_clip(Map::Eots, Side::Alliance);
        clip.borrow_mut().fail_write = true;

        assert!(!app.copy(&ctx, 0, true));
        assert!(!app.copied[0]);
        assert_eq!(app.next_opener_line(), Some(0));
        assert!(app.flash.is_none());
        assert!(app.last_clipboard.is_none());
        assert_eq!(
            app.status_notice.as_ref().map(|(m, err, _)| (m.as_str(), *err)),
            Some(("Clipboard busy, try again", true))
        );

        // Once the clipboard is free, retrying succeeds, advances NEXT, and clears the error notice.
        clip.borrow_mut().fail_write = false;
        assert!(app.copy(&ctx, 0, true));
        assert!(app.copied[0]);
        assert_ne!(app.next_opener_line(), Some(0));
        assert!(app.flash.is_some());
        assert!(app.last_clipboard.is_some());
        assert!(app.status_notice.is_none());
    }

    #[test]
    fn bridge_import_preserves_roster_on_empty_and_reports_unknown_specs() {
        let (_ctx, mut app) = test_app(Map::Eots, Side::Horde);
        assert_eq!(app.team.len(), 8);

        // Zero-slot NBC1 must NOT replace the existing roster.
        assert!(!app.try_import_text("NBC1|AB|A||0|0"));
        assert_eq!(app.map, Map::Eots);
        assert_eq!(app.team.len(), 8);

        // Partial import with 7 known + 1 unknown surfaces a clear status notice.
        let partial_7 = "NBC1|AB|A|105:A,256:B,64:C,261:D,103:E,259:F,262:G,9999:H|1|2";
        assert!(app.try_import_text(partial_7));
        assert_eq!(app.map, Map::Ab);
        assert_eq!(app.side, Side::Alliance);
        assert_eq!(app.team.len(), 7);
        assert_eq!(
            app.status_notice.as_ref().map(|(m, err, _)| (m.as_str(), *err)),
            Some(("Imported 7/8, 1 unknown spec", false))
        );

        // Multiple unknown specs pluralize cleanly.
        assert!(app.try_import_text("NBC1|WSG|H|9998:X,9999:Y,64:Jaina|0|0"));
        assert_eq!(app.team.len(), 1);
        assert_eq!(
            app.status_notice.as_ref().map(|(m, _, _)| m.as_str()),
            Some("Imported 1/8, 2 unknown specs")
        );
    }

    #[test]
    fn sequence_gated_clipboard_poll_skips_unchanged_and_reimports_same_text_on_new_sequence() {
        let (ctx, mut app, clip) = test_app_with_clip(Map::Eots, Side::Alliance);
        app.auto_watch = true;
        app.persist_prefs = true;

        let nbc = "NBC1|AB|H|105:Malfurion,64:Jaina|1|1".to_string();
        {
            let mut st = clip.borrow_mut();
            st.seq = Some(42);
            st.text = Some(nbc.clone());
        }

        let t0 = Instant::now();
        app.poll_auto_watch(&ctx, t0);
        assert_eq!(clip.borrow().read_calls, 1);
        assert_eq!(app.map, Map::Ab);
        assert_eq!(app.side, Side::Horde);
        assert_eq!(app.team.len(), 2);

        // Polling again with the same sequence performs ZERO clipboard text reads.
        app.poll_auto_watch(&ctx, t0 + Duration::from_secs(1));
        assert_eq!(clip.borrow().read_calls, 1);

        // After New match / Clear, re-copying the exact same NBC1 text bumps sequence and re-imports.
        app.team.clear();
        app.map = Map::Wsg;
        clip.borrow_mut().seq = Some(43);

        app.poll_auto_watch(&ctx, t0 + Duration::from_secs(2));
        assert_eq!(clip.borrow().read_calls, 2);
        assert_eq!(app.map, Map::Ab);
        assert_eq!(app.side, Side::Horde);
        assert_eq!(app.team.len(), 2);
    }

    #[test]
    fn prefs_parse_rejects_non_finite_floats() {
        let raw = "zoom=NaN\nmatch_w=NaN\nmatch_h=inf\n";
        let parsed = Prefs::parse(raw);
        let def = Prefs::default();
        assert_eq!(parsed.zoom, def.zoom);
        assert_eq!(parsed.match_size, def.match_size);

        let raw_neg = "zoom=-inf\nmatch_w=-inf\nmatch_h=-NaN\n";
        let parsed_neg = Prefs::parse(raw_neg);
        assert_eq!(parsed_neg.zoom, def.zoom);
        assert_eq!(parsed_neg.match_size, def.match_size);
    }

    #[test]
    fn match_size_save_debounces_until_500ms_after_last_change() {
        let (_ctx, mut app) = test_app(Map::Eots, Side::Alliance);
        let t0 = Instant::now();

        assert!(app.schedule_match_size_save(vec2(600.0, 720.0), t0));
        assert!(!app.flush_pending_match_size_save(t0 + Duration::from_millis(300)));

        // Another drag tick at 300ms resets the 500ms window.
        assert!(app.schedule_match_size_save(vec2(640.0, 740.0), t0 + Duration::from_millis(300)));
        assert!(!app.flush_pending_match_size_save(t0 + Duration::from_millis(700)));
        assert!(app.pending_match_size_save.is_some());

        // 500ms after the second change, the save flushes.
        assert!(app.flush_pending_match_size_save(t0 + Duration::from_millis(800)));
        assert!(app.pending_match_size_save.is_none());
        assert_eq!(app.saved_match_size, vec2(640.0, 740.0));
    }

    #[test]
    fn on_exit_flushes_pending_debounced_match_size_immediately() {
        let dir = std::env::temp_dir().join(format!(
            "nbc_prefs_on_exit_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let prefs_path = dir.join("prefs.txt");

        let (_ctx, mut app) = test_app(Map::Eots, Side::Alliance);
        app.persist_prefs = true;
        app.prefs_path_override = Some(prefs_path.clone());

        // Arm the 500ms debounce timer without letting it expire.
        let t0 = Instant::now();
        assert!(app.schedule_match_size_save(vec2(612.0, 734.0), t0));
        assert!(app.pending_match_size_save.is_some());
        assert!(!prefs_path.exists());

        // Closing immediately via eframe::App::on_exit must flush to disk and clear the timer.
        eframe::App::on_exit(&mut app, None);
        assert!(app.pending_match_size_save.is_none());
        let saved_raw = std::fs::read_to_string(&prefs_path).expect("on_exit must write prefs.txt");
        let parsed = Prefs::parse(&saved_raw);
        assert_eq!(parsed.match_size, vec2(612.0, 734.0));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn prefs_atomic_save_preserves_existing_file_on_write_error() {
        let dir = std::env::temp_dir().join(format!(
            "nbc_prefs_atomic_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let prefs_path = dir.join("prefs.txt");

        let original = Prefs {
            on_top: true,
            zoom: 1.15,
            ..Prefs::default()
        };
        original.save_to(&prefs_path).expect("initial atomic prefs save should succeed");
        let original_bytes = std::fs::read(&prefs_path).unwrap();

        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;

            let lock = std::fs::OpenOptions::new()
                .read(true)
                .write(true)
                .share_mode(0)
                .open(&prefs_path)
                .expect("should exclusively lock prefs.txt");

            let updated = Prefs {
                on_top: false,
                zoom: 0.95,
                ..Prefs::default()
            };
            assert!(
                updated.save_to(&prefs_path).is_err(),
                "atomic save must fail while prefs.txt is exclusively locked"
            );
            drop(lock);
            assert_eq!(
                std::fs::read(&prefs_path).unwrap(),
                original_bytes,
                "existing prefs.txt must remain intact after failed write"
            );
            for entry in std::fs::read_dir(&dir).unwrap() {
                let name = entry.unwrap().file_name().to_string_lossy().into_owned();
                assert!(!name.contains(".tmp."), "unexpected temp file left behind: {name}");
            }
        }

        // Cross-platform error case: attempting to overwrite a directory path fails cleanly.
        let dir_target = dir.join("not_a_file");
        std::fs::create_dir_all(&dir_target).unwrap();
        assert!(original.save_to(&dir_target).is_err());
        assert_eq!(std::fs::read(&prefs_path).unwrap(), original_bytes);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn custom_quick_calls_show_distinct_dense_labels_and_collapsed_status() {
        let (ctx, mut app) = test_app(Map::Wsg, Side::Alliance);
        app.quick_dock_open = false;
        app.custom_quick.push("Peel healers first".to_string());
        app.custom_quick.push("Swap onto enemy FC now".to_string());
        app.dirty = true;
        app.rebuild_if_dirty();

        let len = app.plan.lines.len();
        let first_idx = len - 2;
        let second_idx = len - 1;
        assert_eq!(app.plan.lines[first_idx].label, "Custom");
        assert_eq!(app.plan.lines[first_idx].dense_label(), "Peel healers first");
        assert_eq!(app.plan.lines[second_idx].dense_label(), "Swap onto enemy FC now");
        assert_ne!(
            app.plan.lines[first_idx].dense_label(),
            app.plan.lines[second_idx].dense_label()
        );

        app.copy(&ctx, first_idx, true);
        assert_eq!(app.quick_flash_label(), Some("Peel healers first"));
        app.flash = None;
        assert_eq!(app.active_quick_last_label(), Some("Peel healers first"));

        app.copy(&ctx, second_idx, true);
        assert_eq!(app.quick_flash_label(), Some("Swap onto enemy FC now"));
    }

    #[test]
    fn manual_paste_reports_empty_invalid_and_busy_clipboard_while_watch_stays_quiet() {
        let (ctx, mut app, clip) = test_app_with_clip(Map::Eots, Side::Alliance);
        app.auto_watch = true;
        app.persist_prefs = true;

        // Auto-watch with normal non-NBC1 text stays silent.
        {
            let mut st = clip.borrow_mut();
            st.seq = Some(10);
            st.text = Some("not a blitz export".to_string());
        }
        let t0 = Instant::now();
        app.poll_auto_watch(&ctx, t0);
        assert!(app.status_notice.is_none());

        // Manual Paste comp on non-NBC1 text surfaces an explicit error notice.
        assert!(!app.try_import_clipboard(false));
        assert_eq!(
            app.status_notice.as_ref().map(|(m, err, _)| (m.as_str(), *err)),
            Some(("No valid Blitz Bridge comp on clipboard", true))
        );

        // Manual Paste comp on empty clipboard surfaces an empty-clipboard notice.
        clip.borrow_mut().text = None;
        assert!(!app.try_import_clipboard(false));
        assert_eq!(
            app.status_notice.as_ref().map(|(m, err, _)| (m.as_str(), *err)),
            Some(("Clipboard is empty — copy a comp from NemBlitzBridge first", true))
        );

        // Manual Paste comp on clipboard read error surfaces a busy notice.
        clip.borrow_mut().fail_read = true;
        assert!(!app.try_import_clipboard(false));
        assert_eq!(
            app.status_notice.as_ref().map(|(m, err, _)| (m.as_str(), *err)),
            Some(("Clipboard busy, try again", true))
        );
    }

    #[test]
    fn same_map_side_bridge_import_preserves_unchanged_copied_lines() {
        let (ctx, mut app) = test_app(Map::Eots, Side::Alliance);
        let initial_rule_idx = app.plan.sections[2].lines.start;
        app.copy(&ctx, initial_rule_idx, true);
        assert!(app.copied[initial_rule_idx]);

        // Re-importing on the same map and side with an updated comp preserves unchanged copied lines.
        let updated = "NBC1|EOTS|A|104:Tank,1480:Dh,105:Heals,258:Spriest,263:Enh,72:Fury,63:Mage,253:Hunt|0|1";
        assert!(app.try_import_text(updated));
        app.rebuild_if_dirty();
        let new_rule_idx = app.plan.sections[2].lines.start;
        assert!(app.copied[new_rule_idx], "unchanged copied line should survive same-map/side re-import");

        // Switching map via bridge import still clears copied state cleanly.
        assert!(app.try_import_text("NBC1|AB|A|104:Tank,105:Heals|0|0"));
        app.rebuild_if_dirty();
        assert!(app.copied.iter().all(|&c| !c));
    }

    #[test]
    fn same_map_side_empty_enemy_import_preserves_only_for_identical_roster() {
        let (ctx, mut app, clip) = test_app_with_clip(Map::Wsg, Side::Alliance);
        app.auto_watch = true;
        app.persist_prefs = true;

        let match_a = "NBC1|WSG|A|105:Malfurion,256:Anduin,64:Jaina|2|1|1468,261,103";
        assert!(app.try_import_text(match_a));
        assert_eq!(app.team.enemy_stealth, 2);
        assert_eq!(app.team.enemy_knocks, 1);
        assert_eq!(app.team.enemy_specs.len(), 3);

        // Identical ally roster re-imported on the same map & side with empty enemy fields preserves intel.
        let same_roster_empty = "NBC1|WSG|A|64:Jaina,105:Malfurion,256:Anduin|0|0|";
        assert!(app.try_import_text(same_roster_empty));
        assert_eq!(app.team.enemy_stealth, 2);
        assert_eq!(app.team.enemy_knocks, 1);
        assert_eq!(app.team.enemy_specs.len(), 3);

        // Different ally roster B on the SAME map & side with empty 7th field must CLEAR stale intel.
        let match_b_empty_7th = "NBC1|WSG|A|105:Tyrande,256:Velen,71:Varian|0|0|";
        assert!(app.try_import_text(match_b_empty_7th));
        assert_eq!(app.team.len(), 3);
        assert_eq!(app.team.enemy_stealth, 0);
        assert_eq!(app.team.enemy_knocks, 0);
        assert!(app.team.enemy_specs.is_empty());

        // Re-populate intel, then test auto-watch import of a different roster with legacy 6-field string.
        assert!(app.try_import_text(match_a));
        assert_eq!(app.team.enemy_specs.len(), 3);
        {
            let mut st = clip.borrow_mut();
            st.seq = Some(91);
            st.text = Some("NBC1|WSG|A|105:Malfurion,256:Anduin,64:Jaina,71:Varian|0|0".to_string());
        }
        app.poll_auto_watch(&ctx, Instant::now());
        assert_eq!(app.team.len(), 4);
        assert_eq!(app.team.enemy_stealth, 0);
        assert_eq!(app.team.enemy_knocks, 0);
        assert!(app.team.enemy_specs.is_empty());
    }

    #[test]
    fn auto_watch_skips_partial_same_map_import_over_fuller_roster_until_manual_paste() {
        let (ctx, mut app, clip) = test_app_with_clip(Map::Eots, Side::Alliance);
        app.auto_watch = true;
        app.persist_prefs = true;
        // test_app roster has unnamed specs [104, 1480, 105, 258, 263, 72, 63, 253].
        assert_eq!(app.team.len(), 8);

        // Subset of current roster (Resto Druid 105 + Fire Mage 63) IS held until manual Paste.
        let partial_subset = "NBC1|EOTS|A|105:Malfurion,63:Jaina|0|0".to_string();
        {
            let mut st = clip.borrow_mut();
            st.seq = Some(77);
            st.text = Some(partial_subset);
        }

        let t0 = Instant::now();
        app.poll_auto_watch(&ctx, t0);
        assert_eq!(app.team.len(), 8);
        assert_eq!(app.pending_partial_import.as_ref().map(|(imp, _)| imp.team.len()), Some(2));

        // F3: New match on the SAME map & side with a non-subset short roster (Frost Mage 64 not in current
        // 8/8 roster) applies IMMEDIATELY and is undoable via Ctrl+Z.
        {
            let mut st = clip.borrow_mut();
            st.seq = Some(78);
            st.text = Some("NBC1|EOTS|A|105:Malfurion,64:Jaina|0|0".to_string());
        }
        app.poll_auto_watch(&ctx, t0 + Duration::from_secs(1));
        assert_eq!(app.side, Side::Alliance);
        assert_eq!(app.team.len(), 2);
        assert!(app.pending_partial_import.is_none());

        // Undo restores the previous 8/8 roster cleanly.
        app.undo(&ctx);
        app.rebuild_if_dirty();
        assert_eq!(app.team.len(), 8);

        // Opposite-side watched import on the same map IS a new match and imports immediately.
        {
            let mut st = clip.borrow_mut();
            st.seq = Some(79);
            st.text = Some("NBC1|EOTS|H|105:Malfurion,63:Jaina|0|0".to_string());
        }
        app.poll_auto_watch(&ctx, t0 + Duration::from_secs(2));
        assert_eq!(app.side, Side::Horde);
        assert_eq!(app.team.len(), 2);
        assert!(app.pending_partial_import.is_none());

        // Restore Alliance 8/8, trigger same-side subset guard again, then verify manual Paste overrides.
        app.undo(&ctx);
        app.rebuild_if_dirty();
        assert_eq!(app.side, Side::Alliance);
        assert_eq!(app.team.len(), 8);
        {
            let mut st = clip.borrow_mut();
            st.seq = Some(80);
            st.text = Some("NBC1|EOTS|A|105:Malfurion,63:Jaina|0|0".to_string());
        }
        app.poll_auto_watch(&ctx, t0 + Duration::from_secs(3));
        assert_eq!(app.team.len(), 8);
        assert!(app.pending_partial_import.is_some());
        assert!(app.try_import_clipboard(false));
        app.rebuild_if_dirty();
        assert_eq!(app.team.len(), 2);
        assert!(app.pending_partial_import.is_none());

        // F3 named-vs-named check: on a full named 8/8 roster, same specs with DIFFERENT player names
        // is a new match (not a subset) and applies immediately, whereas matching names IS held.
        assert!(app.try_import_text(
            "NBC1|EOTS|A|104:BearA,1480:DhA,105:DruidA,258:PriestA,263:ShamA,72:WarA,63:MageA,253:HuntA|0|0"
        ));
        app.rebuild_if_dirty();
        assert_eq!(app.team.len(), 8);

        // Same specs + matching names -> held.
        {
            let mut st = clip.borrow_mut();
            st.seq = Some(81);
            st.text = Some("NBC1|EOTS|A|105:DruidA,63:MageA|0|0".to_string());
        }
        app.poll_auto_watch(&ctx, t0 + Duration::from_secs(4));
        assert_eq!(app.team.len(), 8);
        assert!(app.pending_partial_import.is_some());

        // Same specs + different player names -> new match, applies immediately and is undoable.
        {
            let mut st = clip.borrow_mut();
            st.seq = Some(82);
            st.text = Some("NBC1|EOTS|A|105:NewDruid,63:NewMage|0|0".to_string());
        }
        app.poll_auto_watch(&ctx, t0 + Duration::from_secs(5));
        assert_eq!(app.team.len(), 2);
        assert!(app.pending_partial_import.is_none());
        app.undo(&ctx);
        app.rebuild_if_dirty();
        assert_eq!(app.team.len(), 8);
    }

    #[test]
    fn failed_copy_click_does_not_suppress_immediate_retry_within_500ms() {
        let (ctx, mut app, clip) = test_app_with_clip(Map::Eots, Side::Alliance);
        let click_pos = egui::pos2(200.0, 200.0);

        clip.borrow_mut().fail_write = true;
        assert!(!app.handle_card_click(&ctx, 0, true, Some(click_pos), 10.0));
        assert!(!app.copied[0]);
        assert!(app.last_card_click.is_none());

        // Clipboard recovers 100ms later; clicking the exact same spot must NOT be suppressed.
        clip.borrow_mut().fail_write = false;
        assert!(app.handle_card_click(&ctx, 0, true, Some(click_pos), 10.1));
        assert!(app.copied[0]);
        assert!(app.last_card_click.is_some());

        // A genuine accidental repeat click 100ms after a successful copy IS still suppressed.
        assert!(!app.handle_card_click(&ctx, 0, true, Some(click_pos), 10.2));
    }

    #[test]
    fn roster_a_to_b_to_a_does_not_revive_obsolete_copied_body() {
        let (ctx, mut app) = test_app(Map::Eots, Side::Alliance);
        app.copy(&ctx, 0, true);
        assert!(app.copied[0]);
        let orig_body = app.plan.lines[0].body.clone();

        // Roster B: remove slot 7 (BM Hunter, currently named in OPEN) so line 0 changes.
        let removed_spec = app.team.ids()[7];
        app.team.remove(7);
        app.dirty = true;
        app.rebuild_if_dirty();
        assert_ne!(app.plan.lines[0].body, orig_body);
        assert!(!app.copied[0]);

        // Roster A again without any intervening copy: line 0 must stay fresh/uncopied.
        app.team.add(removed_spec);
        app.dirty = true;
        app.rebuild_if_dirty();
        assert_eq!(app.plan.lines[0].body, orig_body);
        assert!(!app.copied[0], "A -> B -> A edit must not revive obsolete copied state");
    }

    #[test]
    fn shift_1_to_4_targets_all_four_custom_quick_calls_even_on_eots() {
        let (ctx, mut app, clip) = test_app_with_clip(Map::Eots, Side::Alliance);
        theme::install(&ctx);
        // Include a >255-byte first custom call that splits into 2 lines so we also verify
        // split parts never shift later custom slot indices.
        let long_first = format!("Peel healers {}", "now ".repeat(70)).trim().to_string();
        app.custom_quick = vec![
            long_first,
            "Focus enemy FC".to_string(),
            "Watch stealth".to_string(),
            "Hold 2 towers".to_string(),
        ];
        app.dirty = true;
        app.rebuild_if_dirty();

        // Send real egui Event::Key with logical Exclamationmark + physical Num1 (US Shift+1).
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

        // Slots 1..3 resolve directly to their exact custom calls even when slot 0 split across 2 lines.
        for (slot, expected) in [
            (1, "/bg Focus enemy FC"),
            (2, "/bg Watch stealth"),
            (3, "/bg Hold 2 towers"),
        ] {
            let idx = app.custom_quick_line_index(slot).expect("custom slot should resolve");
            assert!(app.copy(&ctx, idx, true));
            assert_eq!(clip.borrow().written.last().map(String::as_str), Some(expected));
        }
    }

    #[test]
    fn top_bar_has_no_overlap_at_960px_with_bridge_and_update_pills() {
        let (ctx, mut app) = test_app(Map::Eots, Side::Alliance);
        theme::install(&ctx);
        app.bridge_status = BridgeStatus::NotInstalled;
        app.updater.set_test_state(UpdaterState::Available(sample_release_info()), false);

        let _ = run_setup_frame(&ctx, &mut app, SETUP_MIN_SIZE);
        let gap = app.last_top_bar_gap.expect("top bar should record title-to-pill gap");
        assert!(
            gap >= 8.0,
            "top bar pills collided with app title at 960px when Bridge + Update pills coexist (gap={gap:.1}px)"
        );
    }

    #[test]
    fn wide_two_col_layout_renders_custom_quick_editor_cleanly() {
        let (ctx, mut app) = test_app(Map::Ab, Side::Alliance);
        theme::install(&ctx);
        app.custom_editor_open = true;
        app.custom_quick.push("Peel healers first".to_string());
        app.dirty = true;
        app.rebuild_if_dirty();

        let (_upd, _bridge, content_rect) = run_setup_frame(&ctx, &mut app, vec2(1600.0, 900.0));
        assert!(content_rect.width() >= 820.0, "expected 2-column wide strategy layout");
        assert!(content_rect.height() >= 800.0);
        assert!(app.last_custom_editor_rendered, "wide 2-column mode must actually render custom editor");
    }

    #[test]
    fn prefs_parse_handles_utf8_bom_out_of_range_and_unknown_version_keys() {
        let raw = "\u{feff}on_top=1\nauto_watch=0\nprefix=invalid_v99\nmatch_w=10\nmatch_h=99999\nzoom=-5.0\nmy_spec=99\nversion=99\nunknown_future_key=xyz\nquick_1=Call 1\nquick_2=Call 2\nquick_3=Call 3\nquick_4=Call 4\nquick_4=Call 5\n";
        let parsed = Prefs::parse(raw);
        assert!(parsed.on_top, "UTF-8 BOM must not break first key in prefs.txt");
        assert!(!parsed.auto_watch);
        assert_eq!(parsed.prefix, Prefix::Bg);
        assert_eq!(parsed.match_size.x, MATCH_MIN_SIZE.x);
        assert_eq!(parsed.match_size.y, 1200.0);
        assert_eq!(parsed.zoom, 0.9);
        assert_eq!(parsed.my_spec, None);
        assert_eq!(parsed.custom_quick.len(), MAX_CUSTOM_QUICK);
    }

    #[test]
    fn prefs_save_to_preserves_existing_file_on_readonly_target() {
        let dir = std::env::temp_dir().join(format!(
            "nbc_prefs_readonly_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let prefs_path = dir.join("prefs.txt");

        let original = Prefs { on_top: true, zoom: 1.10, ..Prefs::default() };
        original.save_to(&prefs_path).unwrap();
        let original_bytes = std::fs::read(&prefs_path).unwrap();

        let updated = Prefs { on_top: false, zoom: 0.95, ..Prefs::default() };

        #[cfg(windows)]
        {
            let mut perms = std::fs::metadata(&prefs_path).unwrap().permissions();
            perms.set_readonly(true);
            std::fs::set_permissions(&prefs_path, perms).unwrap();

            assert!(updated.save_to(&prefs_path).is_err());
            assert_eq!(std::fs::read(&prefs_path).unwrap(), original_bytes);
            for entry in std::fs::read_dir(&dir).unwrap() {
                let name = entry.unwrap().file_name().to_string_lossy().into_owned();
                assert!(!name.contains(".tmp."), "unexpected temp file left behind: {name}");
            }

            let mut perms = std::fs::metadata(&prefs_path).unwrap().permissions();
            perms.set_readonly(false);
            std::fs::set_permissions(&prefs_path, perms).unwrap();
            updated.save_to(&prefs_path).expect("retry after clearing readonly should succeed");
        }

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;

            // On Unix, atomic rename replaces a readonly file unless the parent directory is readonly.
            std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o555)).unwrap();
            let res = updated.save_to(&prefs_path);
            let still_original = std::fs::read(&prefs_path).unwrap();
            std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();

            // Non-root users get PermissionDenied and preserve the existing file with zero leftover tmps.
            if res.is_err() {
                assert_eq!(still_original, original_bytes);
                for entry in std::fs::read_dir(&dir).unwrap() {
                    let name = entry.unwrap().file_name().to_string_lossy().into_owned();
                    assert!(!name.contains(".tmp."), "unexpected temp file left behind: {name}");
                }
            }
            updated.save_to(&prefs_path).expect("retry after restoring dir permissions should succeed");
        }

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn repeated_identical_bridge_import_is_idempotent() {
        let (_ctx, mut app) = test_app(Map::Eots, Side::Alliance);
        let nbc = "NBC1|AB|H|105:Malfurion,64:Jaina,261:Valeera|1|2|1468,103";
        assert!(app.try_import_text(nbc));
        app.rebuild_if_dirty();
        let team_after_first = app.team.clone();
        let lines_after_first: Vec<String> = app.plan.lines.iter().map(|l| l.text.clone()).collect();
        let undo_len_after_first = app.undo_stack.len();

        for _ in 0..4 {
            assert!(app.try_import_text(nbc));
            app.rebuild_if_dirty();
        }
        assert_eq!(app.team, team_after_first);
        let lines_after_repeat: Vec<String> = app.plan.lines.iter().map(|l| l.text.clone()).collect();
        assert_eq!(lines_after_repeat, lines_after_first);
        assert_eq!(
            app.undo_stack.len(),
            undo_len_after_first,
            "identical repeated manual import must not spam undo_stack with no-op snapshots"
        );
    }

    #[test]
    fn prefs_load_from_handles_missing_empty_corrupt_binary_truncated_and_oversized() {
        let dir = std::env::temp_dir().join(format!(
            "nbc_prefs_load_edge_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let def = Prefs::default();

        // Missing file -> default
        assert_eq!(Prefs::load_from(&dir.join("missing.txt")), def);

        // Empty file -> default
        let empty = dir.join("empty.txt");
        std::fs::write(&empty, b"").unwrap();
        assert_eq!(Prefs::load_from(&empty), def);

        // Corrupt binary / invalid UTF-8 -> default
        let corrupt = dir.join("corrupt.txt");
        std::fs::write(&corrupt, &[0xFF, 0xFE, 0x00, 0x80, 0xC3]).unwrap();
        assert_eq!(Prefs::load_from(&corrupt), def);

        // Truncated mid-line -> preserves valid earlier lines, ignores truncated tail
        let trunc = dir.join("trunc.txt");
        std::fs::write(&trunc, b"on_top=1\nzoom=1.").unwrap();
        let parsed_trunc = Prefs::load_from(&trunc);
        assert!(parsed_trunc.on_top);
        assert_eq!(parsed_trunc.zoom, 1.0);

        // Oversized (> 64 KiB) -> rejected safely, falls back to default
        let huge = dir.join("huge.txt");
        let mut payload = String::from("on_top=1\n");
        payload.push_str(&"x".repeat((MAX_PREFS_BYTES as usize) + 128));
        std::fs::write(&huge, payload.as_bytes()).unwrap();
        assert_eq!(Prefs::load_from(&huge), def);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn prefs_save_to_preserves_oversized_file_backup_and_skips_normal_backup() {
        let dir = std::env::temp_dir().join(format!(
            "nbc_prefs_oversized_bak_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();

        // 1. Oversized (> 64 KiB) prefs.txt: load_from returns default, and save_to backs up
        // the original oversized file to prefs.txt.oversized.bak before replacing prefs.txt.
        let oversized_path = dir.join("prefs.txt");
        let mut oversized_payload = String::from("on_top=1\n");
        oversized_payload.push_str(&"x".repeat((MAX_PREFS_BYTES as usize) + 256));
        std::fs::write(&oversized_path, oversized_payload.as_bytes()).unwrap();

        let loaded = Prefs::load_from(&oversized_path);
        assert_eq!(loaded, Prefs::default());
        loaded
            .save_to(&oversized_path)
            .expect("saving over oversized prefs.txt should back up and succeed");

        let backup_path = dir.join("prefs.txt.oversized.bak");
        assert!(backup_path.is_file(), "oversized backup file must be created");
        assert_eq!(
            std::fs::read(&backup_path).unwrap(),
            oversized_payload.as_bytes(),
            "oversized backup must preserve original bytes intact"
        );
        assert_eq!(Prefs::load_from(&oversized_path), Prefs::default());

        // 2. Normal (<= 64 KiB) prefs.txt: save_to must NOT create clutter backup files.
        let normal_dir = dir.join("normal");
        std::fs::create_dir_all(&normal_dir).unwrap();
        let normal_path = normal_dir.join("prefs.txt");
        let p1 = Prefs { on_top: true, ..Prefs::default() };
        p1.save_to(&normal_path).unwrap();
        let p2 = Prefs { on_top: false, ..Prefs::default() };
        p2.save_to(&normal_path).unwrap();
        assert!(
            !normal_dir.join("prefs.txt.oversized.bak").exists(),
            "normal prefs saves must not create .oversized.bak clutter"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn prefs_save_to_preserves_second_oversized_file_when_default_backup_exists() {
        let dir = std::env::temp_dir().join(format!(
            "nbc_prefs_oversized_second_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let prefs_path = dir.join("prefs.txt");

        let mut first_oversized = String::from("on_top=1\n#first\n");
        first_oversized.push_str(&"a".repeat((MAX_PREFS_BYTES as usize) + 128));
        std::fs::write(&prefs_path, first_oversized.as_bytes()).unwrap();
        Prefs::default()
            .save_to(&prefs_path)
            .expect("first oversized save should succeed");

        let default_bak = dir.join("prefs.txt.oversized.bak");
        assert_eq!(std::fs::read(&default_bak).unwrap(), first_oversized.as_bytes());

        let mut second_oversized = String::from("on_top=0\n#second\n");
        second_oversized.push_str(&"b".repeat((MAX_PREFS_BYTES as usize) + 256));
        std::fs::write(&prefs_path, second_oversized.as_bytes()).unwrap();

        let updated = Prefs { on_top: true, zoom: 1.15, ..Prefs::default() };
        updated
            .save_to(&prefs_path)
            .expect("second oversized save should succeed with unique backup");

        // Original backup must remain intact.
        assert_eq!(
            std::fs::read(&default_bak).unwrap(),
            first_oversized.as_bytes(),
            "original prefs.txt.oversized.bak must remain untouched"
        );

        // Second oversized payload must be preserved in a new sibling backup file.
        let extra_backups: Vec<PathBuf> = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| {
                p != &prefs_path
                    && p != &default_bak
                    && p.file_name()
                        .and_then(|n| n.to_str())
                        .is_some_and(|n| n.starts_with("prefs.txt.oversized.") && n.ends_with(".bak"))
            })
            .collect();
        assert_eq!(
            extra_backups.len(),
            1,
            "expected one new numbered oversized backup alongside prefs.txt.oversized.bak, found: {extra_backups:?}"
        );
        assert_eq!(
            std::fs::read(&extra_backups[0]).unwrap(),
            second_oversized.as_bytes(),
            "new backup file must preserve exact bytes of second oversized prefs.txt"
        );
        assert_eq!(Prefs::load_from(&prefs_path), updated);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn prefs_save_to_backs_up_oversized_file_when_default_backup_is_a_directory() {
        let dir = std::env::temp_dir().join(format!(
            "nbc_prefs_oversized_dir_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let prefs_path = dir.join("prefs.txt");

        let dir_obstacle = dir.join("prefs.txt.oversized.bak");
        std::fs::create_dir_all(&dir_obstacle).unwrap();

        let mut oversized_payload = String::from("on_top=1\n#dir_obstacle\n");
        oversized_payload.push_str(&"c".repeat((MAX_PREFS_BYTES as usize) + 300));
        std::fs::write(&prefs_path, oversized_payload.as_bytes()).unwrap();

        let updated = Prefs { on_top: true, zoom: 1.05, ..Prefs::default() };
        updated
            .save_to(&prefs_path)
            .expect("oversized save must succeed even if prefs.txt.oversized.bak is a directory");

        assert!(dir_obstacle.is_dir(), "existing directory obstacle must remain intact");
        let sibling_backups: Vec<PathBuf> = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| {
                p.is_file()
                    && p != &prefs_path
                    && p.file_name()
                        .and_then(|n| n.to_str())
                        .is_some_and(|n| n.starts_with("prefs.txt.oversized.") && n.ends_with(".bak"))
            })
            .collect();
        assert_eq!(
            sibling_backups.len(),
            1,
            "expected one sibling backup file when prefs.txt.oversized.bak is a directory, found: {sibling_backups:?}"
        );
        assert_eq!(
            std::fs::read(&sibling_backups[0]).unwrap(),
            oversized_payload.as_bytes(),
            "sibling backup file must match oversized prefs.txt bytes exactly"
        );
        assert_eq!(Prefs::load_from(&prefs_path), updated);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn prefs_save_to_normal_and_boundary_size_creates_zero_backups() {
        let dir = std::env::temp_dir().join(format!(
            "nbc_prefs_normal_no_bak_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let prefs_path = dir.join("prefs.txt");

        // Exact MAX_PREFS_BYTES boundary (64 KiB) is NOT oversized and must create zero backups.
        let boundary_payload = vec![b'x'; MAX_PREFS_BYTES as usize];
        std::fs::write(&prefs_path, &boundary_payload).unwrap();

        let p1 = Prefs { on_top: true, ..Prefs::default() };
        p1.save_to(&prefs_path).expect("boundary-size save should succeed");
        let p2 = Prefs { on_top: false, zoom: 1.2, ..Prefs::default() };
        p2.save_to(&prefs_path).expect("normal overwrite save should succeed");

        let entries: Vec<String> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            entries,
            vec!["prefs.txt".to_string()],
            "normal <= 64 KiB saves must create zero backup or temp files"
        );
        assert_eq!(Prefs::load_from(&prefs_path), p2);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn f6_unreadable_and_corrupt_prefs_backed_up_before_first_save_while_not_found_is_clean() {
        let dir = std::env::temp_dir().join(format!(
            "nbc_f6_prefs_backup_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();

        // 1. Missing file (ErrorKind::NotFound) -> clean default, needs_backup = false, zero backups created.
        let missing_path = dir.join("missing_prefs.txt");
        let (loaded_missing, needs_backup) = Prefs::load_from_with_backup(&missing_path);
        assert_eq!(loaded_missing, Prefs::default());
        assert!(!needs_backup, "NotFound must be treated as a clean default");

        // 2. Corrupt binary / invalid UTF-8 prefs.txt -> needs_backup = true; first app save backs it up.
        let corrupt_dir = dir.join("corrupt");
        std::fs::create_dir_all(&corrupt_dir).unwrap();
        let corrupt_path = corrupt_dir.join("prefs.txt");
        let corrupt_bytes = vec![0xFF, 0xFE, 0x00, 0x80, 0xC3, b'x'];
        std::fs::write(&corrupt_path, &corrupt_bytes).unwrap();

        let (loaded_corrupt, needs_backup_corrupt) = Prefs::load_from_with_backup(&corrupt_path);
        assert_eq!(loaded_corrupt, Prefs::default());
        assert!(needs_backup_corrupt, "invalid UTF-8 prefs.txt must request backup before first save");

        let (_ctx, mut app) = test_app(Map::Eots, Side::Alliance);
        app.persist_prefs = true;
        app.prefs_backup_needed = needs_backup_corrupt;
        app.prefs_path_override = Some(corrupt_path.clone());
        app.on_top = true;
        app.save_prefs();
        assert!(!app.prefs_backup_needed, "backup flag clears after first successful save");

        let bak_path = corrupt_dir.join("prefs.txt.unreadable.bak");
        assert!(bak_path.is_file(), "corrupt prefs.txt must be backed up before overwrite");
        assert_eq!(std::fs::read(&bak_path).unwrap(), corrupt_bytes);
        assert!(Prefs::load_from(&corrupt_path).on_top);

        // Subsequent normal save does NOT create a second backup.
        app.on_top = false;
        app.save_prefs();
        assert!(!corrupt_dir.join("prefs.txt.unreadable.1.bak").exists());

        // 3. Parse-error prefs.txt (malformed lines without '=') -> needs_backup = true; unique backup created.
        let parse_err_bytes = b"on_top=1\ncorrupted_line_without_equals\nzoom=not_a_float\n";
        std::fs::write(&corrupt_path, parse_err_bytes).unwrap();
        let (loaded_parse, needs_backup_parse) = Prefs::load_from_with_backup(&corrupt_path);
        assert!(loaded_parse.on_top);
        assert!(needs_backup_parse, "malformed prefs lines must trigger backup before overwrite");
        app.prefs_backup_needed = needs_backup_parse;
        app.save_prefs();
        let bak_1 = corrupt_dir.join("prefs.txt.unreadable.1.bak");
        assert!(bak_1.is_file(), "second backup must allocate unique numbered filename");
        assert_eq!(std::fs::read(&bak_1).unwrap(), parse_err_bytes);

        // 4. Windows transient sharing lock at load time -> needs_backup = true; once unlocked, backed up.
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;

            let lock_dir = dir.join("locked");
            std::fs::create_dir_all(&lock_dir).unwrap();
            let lock_path = lock_dir.join("prefs.txt");
            let orig_bytes = b"on_top=1\nzoom=1.20\n";
            std::fs::write(&lock_path, orig_bytes).unwrap();

            let guard = std::fs::OpenOptions::new()
                .read(true)
                .write(true)
                .share_mode(0)
                .open(&lock_path)
                .expect("exclusive lock");
            let (loaded_locked, needs_backup_locked) = Prefs::load_from_with_backup(&lock_path);
            assert_eq!(loaded_locked, Prefs::default());
            assert!(needs_backup_locked, "transient lock error must NOT be treated as NotFound");
            drop(guard);

            let (_ctx2, mut app2) = test_app(Map::Eots, Side::Alliance);
            app2.persist_prefs = true;
            app2.prefs_backup_needed = needs_backup_locked;
            app2.prefs_path_override = Some(lock_path.clone());
            app2.save_prefs();
            assert_eq!(
                std::fs::read(lock_dir.join("prefs.txt.unreadable.bak")).unwrap(),
                orig_bytes
            );
        }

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

        // Startup resolves unavailable saved path to active custom=None, but BlitzApp preserves saved_addons_dir.
        let (active_custom, _detected) =
            platform::resolve_startup_addons_dirs(Some(unplugged_addons.clone()), || None);
        assert_eq!(active_custom, None);

        let (_ctx, mut app) = test_app(Map::Eots, Side::Alliance);
        app.persist_prefs = true;
        app.prefs_path_override = Some(prefs_path.clone());
        app.saved_addons_dir = Some(unplugged_addons.clone());
        app.custom_addons_dir = active_custom;

        // Toggling another setting and saving prefs must preserve the saved AddOns path.
        app.on_top = true;
        app.save_prefs();
        let reloaded = Prefs::load_from(&prefs_path);
        assert!(reloaded.on_top);
        assert_eq!(
            reloaded.addons_dir,
            Some(unplugged_addons.clone()),
            "temporarily unavailable AddOns path must not be deleted on prefs save"
        );

        // Once the drive is plugged back in, refresh_bridge_status re-activates custom_addons_dir.
        std::fs::create_dir_all(unplugged_addons.parent().unwrap().parent().unwrap()).unwrap();
        app.refresh_bridge_status();
        assert_eq!(app.custom_addons_dir, Some(unplugged_addons));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn f8_clip_watcher_wakes_on_change_bypasses_due_retries_on_busy_and_falls_back_on_none() {
        let (ctx, mut app, clip) = test_app_with_clip(Map::Eots, Side::Alliance);
        app.auto_watch = true;
        app.persist_prefs = true;

        // Controllable sequence source: 0 represents `None` (unavailable), >= 1 represents `Some(seq)`.
        let seq_src = Arc::new(AtomicU64::new(10));
        let seq_src_thread = Arc::clone(&seq_src);
        let watcher = ClipWatcher::spawn_with(
            ctx.clone(),
            true,
            Duration::from_millis(10),
            move || {
                let v = seq_src_thread.load(Ordering::Acquire);
                (v != 0).then_some(v)
            },
        )
        .expect("clip watcher thread should spawn");
        app.clip_watcher = Some(watcher);

        {
            let mut st = clip.borrow_mut();
            st.seq = Some(10);
            st.text = Some("ordinary text".to_string());
        }

        // Initial poll reads once and syncs sequence.
        let t0 = Instant::now();
        app.poll_auto_watch(&ctx, t0);
        assert_eq!(clip.borrow().read_calls, 1);
        assert!(app.clip_retry_at.is_none());

        // While idle with unchanged sequence, even after 10s, poll_auto_watch performs ZERO reads.
        app.poll_auto_watch(&ctx, t0 + Duration::from_secs(10));
        assert_eq!(clip.borrow().read_calls, 1);

        // Sequence changes -> watcher signals `changed` -> poll_auto_watch bypasses 700ms due check immediately.
        {
            let mut st = clip.borrow_mut();
            st.seq = Some(11);
            st.text = Some("NBC1|AB|H|105:Malfurion,64:Jaina|1|0".to_string());
        }
        seq_src.store(11, Ordering::Release);
        let wait_deadline = Instant::now() + Duration::from_secs(1);
        while !app.clip_watcher.as_ref().unwrap().changed.load(Ordering::Acquire)
            && Instant::now() < wait_deadline
        {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(
            app.clip_watcher.as_ref().unwrap().changed.load(Ordering::Acquire),
            "watcher thread must signal changed on sequence increment"
        );
        // Call poll_auto_watch only 5ms after the previous poll (well below 700ms) -> must import immediately!
        let t_wake = t0 + Duration::from_millis(5);
        app.last_clip_poll = Some(t0);
        app.poll_auto_watch(&ctx, t_wake);
        assert_eq!(clip.borrow().read_calls, 2);
        assert_eq!(app.map, Map::Ab);
        assert_eq!(app.side, Side::Horde);
        assert_eq!(app.team.len(), 2);

        // Busy clipboard on wake -> schedules 700ms retry, then succeeds once free.
        {
            let mut st = clip.borrow_mut();
            st.seq = Some(12);
            st.text = Some("NBC1|WSG|A|105:Malfurion,64:Jaina,261:Valeera|0|0".to_string());
            st.fail_read = true;
        }
        seq_src.store(12, Ordering::Release);
        let wait_deadline = Instant::now() + Duration::from_secs(1);
        while !app.clip_watcher.as_ref().unwrap().changed.load(Ordering::Acquire)
            && Instant::now() < wait_deadline
        {
            std::thread::sleep(Duration::from_millis(5));
        }
        let t_busy = t_wake + Duration::from_millis(20);
        app.poll_auto_watch(&ctx, t_busy);
        assert_eq!(clip.borrow().read_calls, 3);
        assert_eq!(app.clip_retry_at, Some(t_busy + CLIP_POLL_INTERVAL));
        assert_eq!(app.map, Map::Ab, "failed busy read leaves previous map intact");

        // Before 700ms retry expires -> no premature retry.
        clip.borrow_mut().fail_read = false;
        app.poll_auto_watch(&ctx, t_busy + Duration::from_millis(300));
        assert_eq!(clip.borrow().read_calls, 3);

        // At 700ms retry -> succeeds and clears clip_retry_at.
        app.poll_auto_watch(&ctx, t_busy + CLIP_POLL_INTERVAL);
        assert_eq!(clip.borrow().read_calls, 4);
        assert!(app.clip_retry_at.is_none());
        assert_eq!(app.map, Map::Wsg);
        assert_eq!(app.team.len(), 3);

        // Sequence becomes unavailable (`None`) -> watcher flags seq_unavailable and timer fallback resumes.
        seq_src.store(0, Ordering::Release);
        let wait_deadline = Instant::now() + Duration::from_secs(1);
        while !app.clip_watcher.as_ref().unwrap().is_seq_unavailable() && Instant::now() < wait_deadline {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(app.clip_watcher.as_ref().unwrap().is_seq_unavailable());
        {
            let mut st = clip.borrow_mut();
            st.seq = None;
            st.text = Some("NBC1|BFG|H|105:Malfurion|0|0".to_string());
        }
        let t_fallback = t_busy + CLIP_POLL_INTERVAL * 2;
        app.poll_auto_watch(&ctx, t_fallback);
        assert_eq!(app.map, Map::Bfg);
        assert_eq!(app.side, Side::Horde);
    }

    #[test]
    fn f9_custom_quick_calls_are_capped_at_251_bytes_in_parse_add_and_serialize() {
        // 1. Prefs::parse truncates huge custom quick calls to <= 251 bytes.
        let giant = "a".repeat(100_000);
        let raw = format!("quick_1={giant}\nquick_2={giant}\nquick_3={giant}\nquick_4={giant}\n");
        let parsed = Prefs::parse(&raw);
        assert_eq!(parsed.custom_quick.len(), MAX_CUSTOM_QUICK);
        for q in &parsed.custom_quick {
            assert_eq!(q.len(), MAX_CUSTOM_QUICK_LEN);
        }

        // 2. Prefs::serialize with oversized programmatic custom_quick stays well below 64 KiB.
        let bloated = Prefs {
            custom_quick: vec!["z".repeat(40_000); MAX_CUSTOM_QUICK],
            ..Prefs::default()
        };
        let serialized = bloated.serialize();
        assert!(
            (serialized.len() as u64) < MAX_PREFS_BYTES,
            "serialized prefs must stay well under 64 KiB, got {} bytes",
            serialized.len()
        );
        let round_trip = Prefs::parse(&serialized);
        assert_eq!(round_trip.custom_quick.len(), MAX_CUSTOM_QUICK);
        for q in &round_trip.custom_quick {
            assert_eq!(q.len(), MAX_CUSTOM_QUICK_LEN);
        }

        // 3. clean_custom_quick used on add truncates > 251 chars cleanly without trailing space.
        let drafted = format!("{} tail", "word ".repeat(80));
        let cleaned = clean_custom_quick(&drafted);
        assert!(cleaned.len() <= MAX_CUSTOM_QUICK_LEN);
        assert!(!cleaned.ends_with(' '));
    }

    #[test]
    fn enemy_stealth_and_knocks_controller_updates_notes_prunes_copied_and_handles_undo_and_boundaries() {
        let (ctx, mut app) = test_app(Map::Ab, Side::Alliance);
        assert!(!app.dirty);
        assert!(app.undo_stack.is_empty());

        // Boundary decrement at 0 is a strict no-op: no undo entry, no dirty flag.
        assert!(!app.dec_enemy_stealth());
        assert!(!app.dec_enemy_knocks());
        assert!(!app.dirty);
        assert!(app.undo_stack.is_empty());

        // Increment stealth to 2 on AB -> pushes "enemy intel" undo snapshots and emits stealth Notes.
        assert!(app.inc_enemy_stealth());
        assert!(app.dirty);
        assert_eq!(app.undo_stack.last().map(|s| s.action), Some("enemy intel"));
        app.rebuild_if_dirty();
        assert!(app.inc_enemy_stealth());
        app.rebuild_if_dirty();
        let notes_idx = app
            .plan
            .lines
            .iter()
            .position(|l| l.label == "Notes")
            .expect("AB should emit Notes at 2 stealth");
        assert!(app.plan.lines[notes_idx].text.contains("2 stealth"));
        assert!(app.plan.lines[notes_idx].text.len() <= CHAT_LIMIT);

        // Copy Notes, then increment stealth to 3 -> Notes changes and stale copied marker is pruned.
        assert!(app.copy(&ctx, notes_idx, true));
        assert!(app.copied[notes_idx]);
        assert!(app.inc_enemy_stealth());
        app.rebuild_if_dirty();
        let notes_idx_3 = app
            .plan
            .lines
            .iter()
            .position(|l| l.label == "Notes")
            .expect("Notes after 3 stealth");
        assert!(app.plan.lines[notes_idx_3].text.contains("3 stealth"));
        assert!(!app.copied[notes_idx_3], "stale copied marker must be pruned when Notes changes");

        // EOTS prioritizes knocks over stealth: setting knocks to 2 switches Notes to knocks.
        app.map = Map::Eots;
        app.dirty = true;
        app.rebuild_if_dirty();
        assert!(app.inc_enemy_knocks());
        assert!(app.inc_enemy_knocks());
        app.rebuild_if_dirty();
        let eots_notes = app
            .plan
            .lines
            .iter()
            .find(|l| l.label == "Notes")
            .expect("EOTS Notes");
        assert!(eots_notes.text.contains("2 knocks") && !eots_notes.text.contains("3 stealth"));

        // WSG has no knock clause: knocks >= 2 does not emit a knock warning.
        app.map = Map::Wsg;
        app.team.enemy_stealth = 0;
        app.dirty = true;
        app.rebuild_if_dirty();
        assert!(
            app.plan.lines.iter().all(|l| !l.text.contains("knocks")),
            "WSG must not emit a knock clause"
        );

        // Boundary increment at 8 is a strict no-op: no undo entry, no dirty flag.
        app.team.enemy_stealth = 8;
        app.team.enemy_knocks = 8;
        app.dirty = false;
        let undo_len_before = app.undo_stack.len();
        assert!(!app.inc_enemy_stealth());
        assert!(!app.inc_enemy_knocks());
        assert!(!app.dirty);
        assert_eq!(app.undo_stack.len(), undo_len_before);

        // Ctrl+Z undo reverts manual enemy count changes cleanly.
        assert!(app.dec_enemy_stealth());
        assert_eq!(app.team.enemy_stealth, 7);
        app.undo(&ctx);
        assert_eq!(app.team.enemy_stealth, 8);

        // Clear and New match both clear enemy intel alongside the ally roster.
        assert!(app.can_clear_team());
        assert!(app.clear_team());
        assert_eq!(app.undo_stack.last().map(|s| s.action), Some("clear team"));
        app.rebuild_if_dirty();
        assert!(!app.team.has_enemy_intel());
        assert!(app.team.is_empty());

        // Restore via undo, then verify New match also clears enemy intel alongside the ally roster.
        app.undo(&ctx);
        app.rebuild_if_dirty();
        assert_eq!(app.team.enemy_stealth, 8);
        app.new_match(&ctx);
        app.rebuild_if_dirty();
        assert!(!app.team.has_enemy_intel());
        assert!(app.team.is_empty());
    }

    #[test]
    fn intel_only_empty_team_enables_new_match_and_ctrl_n_while_keeping_clear_disabled() {
        let (ctx, mut app) = test_app(Map::Ab, Side::Alliance);
        theme::install(&ctx);
        app.team.clear();
        app.dirty = true;
        app.rebuild_if_dirty();
        assert!(!app.can_reset_match());
        assert!(!app.can_clear_team());

        // Setting manual enemy counts on an empty team stores counts without orphan Notes.
        assert!(app.inc_enemy_stealth());
        assert!(app.inc_enemy_stealth());
        app.rebuild_if_dirty();
        assert!(
            !app.can_clear_team(),
            "Clear button predicate must stay disabled on intel-only empty-team state"
        );
        assert!(
            !app.clear_team(),
            "clear_team must be a no-op on intel-only empty-team state"
        );
        assert_eq!(app.team.enemy_stealth, 2, "failed clear_team must leave enemy intel intact");
        assert!(app.plan.sections[1].lines.is_empty(), "empty team must not emit orphan Notes");
        assert!(app.plan.sections[1].note.is_some());
        assert!(app.can_reset_match(), "New match pill and Ctrl+N must be enabled on intel-only state");

        // Ctrl+N in render_frame clears intel-only state cleanly.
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
        app.rebuild_if_dirty();
        assert!(!app.team.has_enemy_intel());
        assert!(!app.can_reset_match());

        // Setting manual stealth on empty team then adding an ally immediately activates Notes and enables Clear.
        assert!(app.inc_enemy_stealth());
        assert!(app.inc_enemy_stealth());
        app.team.add(8);
        app.dirty = true;
        app.rebuild_if_dirty();
        assert!(app.can_clear_team(), "Clear must enable once an ally spec is added");
        assert!(
            app.plan.lines.iter().any(|l| l.label == "Notes" && l.text.contains("2 stealth")),
            "Notes should activate as soon as an ally spec is added"
        );
        assert!(app.clear_team());
        app.rebuild_if_dirty();
        assert!(app.team.is_empty() && !app.team.has_enemy_intel());
    }

    #[test]
    fn setup_enemy_strip_layout_fits_without_overflow_at_960x620_including_both_drawers() {
        let (ctx, mut app) = test_app(Map::Eots, Side::Alliance);
        theme::install(&ctx);
        app.inc_enemy_stealth();
        app.inc_enemy_stealth();
        app.inc_enemy_knocks();
        app.inc_enemy_knocks();
        app.rebuild_if_dirty();

        for both_drawers in [false, true] {
            app.bridge_drawer_open = both_drawers;
            if both_drawers {
                app.bridge_status = BridgeStatus::Installed { version: "1.0.0".to_string() };
                app.updater.set_test_state(UpdaterState::Available(sample_release_info()), true);
            } else {
                app.updater.set_test_state(UpdaterState::Idle, false);
            }

            let (_upd, _br, content_rect) = run_setup_frame(&ctx, &mut app, SETUP_MIN_SIZE);
            let gap = app.last_top_bar_gap.expect("top bar gap should be measured");
            assert!(gap >= 8.0, "top bar overlapped (both_drawers={both_drawers}): gap={gap:.1}");

            let strip_rect = app
                .last_setup_enemy_strip_rect
                .expect("Setup enemy strip rect should be recorded");
            let team_rect = app
                .last_setup_team_panel_rect
                .expect("Setup team panel rect should be recorded");
            assert!(
                strip_rect.height() >= 20.0,
                "Setup enemy strip rendered with collapsed height: {:.1}",
                strip_rect.height()
            );
            assert!(
                strip_rect.left() >= team_rect.left() - 0.5 && strip_rect.right() <= team_rect.right() + 0.5,
                "Setup enemy strip overflowed team panel horizontally: strip={strip_rect:?}, team={team_rect:?}"
            );

            let team_content = app
                .last_setup_team_content_size
                .expect("Setup team content size should be recorded");
            let team_viewport = app
                .last_setup_team_viewport_size
                .expect("Setup team viewport size should be recorded");
            assert!(team_viewport.y > 150.0, "Team panel viewport too short: {:.1}", team_viewport.y);
            assert!(
                team_content.x <= team_viewport.x + 1.0,
                "Team panel content overflowed horizontally: content={team_content:?}, viewport={team_viewport:?}"
            );
            assert!(
                content_rect.height() > 300.0,
                "Strategy area squeezed (both_drawers={both_drawers}): {:.1}",
                content_rect.height()
            );
        }
    }

    #[test]
    fn reset_enemy_intel_preserves_named_allies_updates_notes_and_undoes_cleanly() {
        let (ctx, mut app) = test_app(Map::Eots, Side::Alliance);
        let nbc = "NBC1|EOTS|A|105:Malfurion,64:Jaina,256:Anduin,71:Varian,261:Valeera,262:Thrall,104:Ursoc,70:Tirion|2|3|104,1468,256,252,251,72,71";
        assert!(app.try_import_text(nbc));
        app.rebuild_if_dirty();

        let orig_ids = app.team.ids().to_vec();
        let orig_names: Vec<Option<String>> = (0..app.team.len()).map(|i| app.team.name(i).map(str::to_string)).collect();
        let orig_enemy_specs = app.team.enemy_specs.clone();
        assert_eq!(app.team.enemy_stealth, 2);
        assert_eq!(app.team.enemy_knocks, 3);
        assert_eq!(orig_enemy_specs.len(), 7);
        assert!(app.plan.lines.iter().any(|l| l.label == "Notes" && l.text.contains("3 knocks")));

        // Reset enemy clears only enemy intel, preserves allies + names, updates Notes, pushes undo.
        assert!(app.reset_enemy_intel());
        assert!(app.dirty);
        assert_eq!(app.undo_stack.last().map(|s| s.action), Some("clear enemy intel"));
        app.rebuild_if_dirty();

        assert!(!app.team.has_enemy_intel());
        assert_eq!(app.team.enemy_stealth, 0);
        assert_eq!(app.team.enemy_knocks, 0);
        assert!(app.team.enemy_specs.is_empty());
        assert_eq!(app.team.ids(), orig_ids.as_slice());
        let after_names: Vec<Option<String>> = (0..app.team.len()).map(|i| app.team.name(i).map(str::to_string)).collect();
        assert_eq!(after_names, orig_names);
        assert!(app.plan.lines.iter().all(|l| !l.text.contains("3 knocks")));

        // Calling reset_enemy_intel when no enemy intel is set is a strict no-op.
        let undo_len = app.undo_stack.len();
        assert!(!app.reset_enemy_intel());
        assert!(!app.dirty);
        assert_eq!(app.undo_stack.len(), undo_len);

        // Ctrl+Z restores exact prior enemy counts and imported enemy specs.
        app.undo(&ctx);
        app.rebuild_if_dirty();
        assert_eq!(app.team.enemy_stealth, 2);
        assert_eq!(app.team.enemy_knocks, 3);
        assert_eq!(app.team.enemy_specs, orig_enemy_specs);

        // Intel-only empty-team state is also resettable by reset_enemy_intel.
        app.team.clear();
        app.dirty = true;
        app.rebuild_if_dirty();
        assert!(app.inc_enemy_stealth());
        assert!(app.team.has_enemy_intel());
        assert!(app.reset_enemy_intel());
        assert!(!app.team.has_enemy_intel());
    }

    #[test]
    fn enemy_intel_tooltip_lists_threat_labels_counts_and_grouped_specs() {
        let mut team = Team::new();
        team.enemy_stealth = 2;
        team.enemy_knocks = 3;
        let id = |short: &str| crate::specs::SPECS.iter().position(|s| s.short == short).unwrap() as u8;
        team.enemy_specs = vec![
            id("Guardian Druid"),
            id("Unholy DK"),
            id("Unholy DK"),
            id("Frost DK"),
            id("Fury Warrior"),
            id("Pres Evoker"),
            id("Disc Priest"),
        ];
        let tip = format_enemy_intel_tooltip(&team);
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
            assert!(tip.contains(expected), "tooltip missing {expected:?}:\n{tip}");
        }
    }

    #[test]
    fn setup_enemy_strip_wraps_five_simultaneous_threat_labels_without_overflow_at_960x620() {
        let (ctx, mut app) = test_app(Map::Eots, Side::Alliance);
        theme::install(&ctx);
        let id = |short: &str| crate::specs::SPECS.iter().position(|s| s.short == short).unwrap() as u8;

        // Simultaneous 5-label comp
        app.team.enemy_stealth = 2;
        app.team.enemy_knocks = 2;
        app.team.enemy_specs = vec![
            id("Guardian Druid"),
            id("Pres Evoker"),
            id("Disc Priest"),
            id("Unholy DK"),
            id("Frost DK"),
            id("Fury Warrior"),
            id("Arms Warrior"),
        ];
        app.dirty = true;
        app.rebuild_if_dirty();

        let (_upd, _br, content_rect) = run_setup_frame(&ctx, &mut app, SETUP_MIN_SIZE);
        let gap = app.last_top_bar_gap.expect("top bar gap");
        assert!(gap >= 8.0, "top bar overlapped: gap={gap:.1}");
        let strip_rect = app.last_setup_enemy_strip_rect.expect("setup enemy strip rect");
        let team_rect = app.last_setup_team_panel_rect.expect("setup team panel rect");
        assert!(
            strip_rect.left() >= team_rect.left() - 0.5 && strip_rect.right() <= team_rect.right() + 0.5,
            "5-label setup enemy strip overflowed horizontally: strip={strip_rect:?}, team={team_rect:?}"
        );
        assert!(
            strip_rect.height() > 40.0,
            "Row 2 wrapped badges should expand strip height beyond 1 row: {:.1}",
            strip_rect.height()
        );
        let team_content = app.last_setup_team_content_size.expect("team content size");
        let team_viewport = app.last_setup_team_viewport_size.expect("team viewport size");
        assert!(
            team_content.x <= team_viewport.x + 1.0,
            "Team panel overflowed horizontally with 5 labels: content={team_content:?}, viewport={team_viewport:?}"
        );
        assert!(content_rect.height() > 300.0);

        // Non-archetype imported enemy specs -> renders N/8 enemy badge on Row 2 cleanly.
        app.team.enemy_specs = vec![id("Arms Warrior"), id("Frost Mage")];
        app.dirty = true;
        let _ = run_setup_frame(&ctx, &mut app, SETUP_MIN_SIZE);
        let strip_rect_known = app.last_setup_enemy_strip_rect.expect("strip rect for known enemy count");
        assert!(strip_rect_known.height() > 40.0);
        assert!(strip_rect_known.right() <= team_rect.right() + 0.5);
    }

    #[test]
    fn bridge_import_preserves_or_overwrites_manual_enemy_intel_and_keeps_watch_partial_hold() {
        let (ctx, mut app) = test_app(Map::Ab, Side::Alliance);
        let base_nbc = "NBC1|AB|A|105:Malfurion,64:Jaina,256:Anduin,71:Varian|0|0";
        assert!(app.try_import_text(base_nbc));
        app.rebuild_if_dirty();

        // Manually enter enemy stealth=2, knocks=3.
        assert!(app.inc_enemy_stealth());
        assert!(app.inc_enemy_stealth());
        assert!(app.inc_enemy_knocks());
        assert!(app.inc_enemy_knocks());
        assert!(app.inc_enemy_knocks());
        app.rebuild_if_dirty();

        // 1. Empty-enemy re-import of identical ally roster on same map/side preserves manual counts.
        assert!(app.try_import_text(base_nbc));
        assert_eq!(app.team.enemy_stealth, 2);
        assert_eq!(app.team.enemy_knocks, 3);

        // 2. Watch-sourced partial subset import holds in pending_partial_import without overwriting manual intel.
        let partial_nbc = "NBC1|AB|A|105:Malfurion,64:Jaina|1|1|104";
        assert!(!app.try_import_text_with_origin(partial_nbc, true));
        assert!(app.pending_partial_import.is_some());
        assert_eq!(app.team.len(), 4);
        assert_eq!(app.team.enemy_stealth, 2);
        assert_eq!(app.team.enemy_knocks, 3);

        // 3. Non-empty enemy import on same roster overwrites manual intel cleanly and is undoable.
        let enemy_nbc = "NBC1|AB|A|105:Malfurion,64:Jaina,256:Anduin,71:Varian|1|2|104,1468";
        assert!(app.try_import_text(enemy_nbc));
        assert_eq!(app.team.enemy_stealth, 1);
        assert_eq!(app.team.enemy_knocks, 2);
        assert_eq!(app.team.enemy_specs.len(), 2);
        assert_eq!(app.undo_stack.last().map(|s| s.action), Some("bridge import"));

        app.undo(&ctx);
        assert_eq!(app.team.enemy_stealth, 2);
        assert_eq!(app.team.enemy_knocks, 3);
        assert!(app.team.enemy_specs.is_empty());

        // 4. Changed ally roster with empty enemy intel overwrites manual enemy intel cleanly.
        let changed_roster = "NBC1|AB|A|105:Malfurion,64:Jaina,256:Anduin,71:Varian,261:Valeera|0|0";
        assert!(app.try_import_text(changed_roster));
        assert_eq!(app.team.len(), 5);
        assert_eq!(app.team.enemy_stealth, 0);
        assert_eq!(app.team.enemy_knocks, 0);
    }

    #[test]
    fn match_view_enemy_intel_bar_zero_height_when_inactive_and_width_aware_overflow_at_420x480() {
        let (ctx, mut app) = test_app(Map::Eots, Side::Alliance);
        theme::install(&ctx);
        app.match_view = true;

        // 1. Never-set inactive baseline at 420x480.
        let (_upd, _br, content_rect) = run_setup_frame(&ctx, &mut app, MATCH_MIN_SIZE);
        assert!(app.last_match_enemy_bar_rect.is_none(), "inactive match view must not render enemy bar");
        assert!(app.last_match_enemy_bar_text.is_none());
        let baseline_h = app
            .last_match_card_viewport_h
            .expect("match card scroll viewport height should be recorded");
        assert!(
            app.last_top_bar_gap.expect("top bar gap") >= 4.0,
            "match top bar overlapped at 420x480"
        );

        // 2. Counts-only active bar at 420x480.
        app.team.enemy_stealth = 2;
        app.team.enemy_knocks = 3;
        app.dirty = true;
        let (_upd, _br, content_rect_counts) = run_setup_frame(&ctx, &mut app, MATCH_MIN_SIZE);
        let counts_rect = app
            .last_match_enemy_bar_rect
            .expect("counts-only enemy bar should render in Match view");
        let counts_text = app.last_match_enemy_bar_text.as_deref().unwrap_or("");
        assert!(
            counts_text.contains("2S") && counts_text.contains("3K"),
            "narrow match bar should show compact counts: {counts_text}"
        );
        assert!(counts_rect.height() >= 20.0 && counts_rect.height() <= 28.0);
        assert!(counts_rect.right() <= content_rect_counts.right() + 0.5);

        // 3. Simultaneous 5-label enemy comp at 420x480 -> fits width with +N overflow and exact viewport delta.
        let id = |short: &str| crate::specs::SPECS.iter().position(|s| s.short == short).unwrap() as u8;
        app.team.enemy_specs = vec![
            id("Guardian Druid"),
            id("Pres Evoker"),
            id("Disc Priest"),
            id("Unholy DK"),
            id("Frost DK"),
            id("Fury Warrior"),
            id("Arms Warrior"),
        ];
        app.dirty = true;
        let (_upd, _br, content_rect_5) = run_setup_frame(&ctx, &mut app, MATCH_MIN_SIZE);
        let bar_rect = app
            .last_match_enemy_bar_rect
            .expect("5-label enemy bar should render in Match view");
        let bar_text = app.last_match_enemy_bar_text.as_deref().unwrap_or("");
        assert!(
            bar_text.contains('+'),
            "5-label enemy bar at 420px must collapse overflow into +N: {bar_text:?}"
        );
        assert!(
            bar_rect.width() <= MATCH_MIN_SIZE.x && bar_rect.right() <= content_rect_5.right() + 0.5,
            "match enemy bar overflowed horizontally: bar={bar_rect:?}, content={content_rect_5:?}"
        );
        assert!(
            app.last_top_bar_gap.expect("top bar gap with 5-label bar") >= 4.0,
            "match top bar overlapped with 5-label bar"
        );
        let active_h = app
            .last_match_card_viewport_h
            .expect("active card viewport height should be recorded");
        let expected_delta = bar_rect.height() + MATCH_ENEMY_BAR_BOTTOM_GAP;
        let actual_delta = baseline_h - active_h;
        assert!(
            (actual_delta - expected_delta).abs() <= 1.0,
            "active viewport height should equal baseline - (bar_h + gap): baseline={baseline_h:.1}, active={active_h:.1}, bar_h={:.1}, expected_delta={expected_delta:.1}, actual_delta={actual_delta:.1}",
            bar_rect.height()
        );
        assert!(active_h >= 150.0, "match strategy card viewport squeezed: {active_h:.1}");

        // 4. Resetting enemy intel restores exact never-set baseline height (0px parity).
        assert!(app.reset_enemy_intel());
        let (_upd, _br, _cr) = run_setup_frame(&ctx, &mut app, MATCH_MIN_SIZE);
        assert!(app.last_match_enemy_bar_rect.is_none(), "bar must disappear after reset");
        let restored_h = app
            .last_match_card_viewport_h
            .expect("restored card viewport height should be recorded");
        assert!(
            (restored_h - baseline_h).abs() < 0.01,
            "exact zero-height parity failed after reset: baseline={baseline_h:.2}, restored={restored_h:.2}"
        );
        let _ = content_rect;
    }

    #[test]
    fn match_view_blocks_setup_enemy_intel_and_reset_enemy_undo() {
        let (ctx, mut app) = test_app(Map::Eots, Side::Alliance);
        theme::install(&ctx);

        // Setup-only manual enemy edit -> blocked from Ctrl+Z inside Match view.
        assert!(app.inc_enemy_stealth());
        assert_eq!(app.team.enemy_stealth, 1);
        app.match_view = true;
        assert!(!app.can_undo_now());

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
        assert_eq!(app.team.enemy_stealth, 1, "Setup enemy edit must not undo inside Match view");

        // Setup-only Reset enemy -> blocked from Ctrl+Z inside Match view.
        app.match_view = false;
        assert!(app.reset_enemy_intel());
        assert_eq!(app.team.enemy_stealth, 0);
        app.match_view = true;
        assert!(!app.can_undo_now());
        send_ctrl_z(&ctx, &mut app);
        assert_eq!(app.team.enemy_stealth, 0, "Setup Reset enemy must not undo inside Match view");
    }
}
