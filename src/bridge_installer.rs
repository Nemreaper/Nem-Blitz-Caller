//! Embedded one-click installer, WoW AddOns discovery/validation, and `BridgeController`
//! for the `NemBlitzBridge` WoW addon.

use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};

use crate::platform;

pub const ADDON_DIR_NAME: &str = "NemBlitzBridge";
pub const TOC_FILE_NAME: &str = "NemBlitzBridge.toc";
pub const LUA_FILE_NAME: &str = "NemBlitzBridge.lua";
pub const ICON_FILE_NAME: &str = "Media/logo.tga";

/// Canonical embedded addon files sourced directly from `addon/NemBlitzBridge/`.
pub const EMBEDDED_TOC: &str = include_str!("../addon/NemBlitzBridge/NemBlitzBridge.toc");
pub const EMBEDDED_LUA: &str = include_str!("../addon/NemBlitzBridge/NemBlitzBridge.lua");
pub const EMBEDDED_ICON: &[u8] = include_bytes!("../addon/NemBlitzBridge/Media/logo.tga");

/// Ordered for safe publish: runtime payload files first, versioned `.toc` last so a failed
/// payload write never leaves a newer `.toc` paired with stale Lua or media bytes.
pub const EMBEDDED_FILES: &[(&str, &[u8])] = &[
    (LUA_FILE_NAME, EMBEDDED_LUA.as_bytes()),
    (ICON_FILE_NAME, EMBEDDED_ICON),
    (TOC_FILE_NAME, EMBEDDED_TOC.as_bytes()),
];

const INVALID_ADDONS_DIR_MSG: &str = "Not a valid World of Warcraft AddOns folder. Select your World of Warcraft or _retail_/Interface/AddOns folder.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BridgeStatus {
    NotInstalled,
    Installed { version: String },
    UpdateAvailable { installed: String, bundled: String },
    Newer { installed: String, bundled: String },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BridgeNotice {
    Installed,
    Error(String),
}

// ------------------------------------------------ WoW AddOns path discovery

fn non_empty_os(val: Option<&OsStr>) -> Option<&OsStr> {
    val.filter(|v| !v.is_empty())
}

/// Standard Windows World of Warcraft install roots.
#[allow(dead_code)]
pub fn wow_install_candidates_windows() -> Vec<PathBuf> {
    vec![
        PathBuf::from(r"C:\Program Files (x86)\World of Warcraft"),
        PathBuf::from(r"C:\Program Files\World of Warcraft"),
        PathBuf::from(r"C:\Blizzard\World of Warcraft"),
        PathBuf::from(r"D:\World of Warcraft"),
        PathBuf::from(r"D:\Program Files (x86)\World of Warcraft"),
        PathBuf::from(r"D:\Blizzard\World of Warcraft"),
        PathBuf::from(r"D:\Games\World of Warcraft"),
        PathBuf::from(r"E:\World of Warcraft"),
        PathBuf::from(r"E:\Blizzard\World of Warcraft"),
        PathBuf::from(r"E:\Games\World of Warcraft"),
        PathBuf::from(r"F:\World of Warcraft"),
        PathBuf::from(r"F:\Blizzard\World of Warcraft"),
    ]
}

/// Standard macOS World of Warcraft install roots (`/Applications` and `~/Applications`).
#[allow(dead_code)]
pub fn wow_install_candidates_macos(home: Option<&OsStr>) -> Vec<PathBuf> {
    let mut paths = vec![PathBuf::from("/Applications/World of Warcraft")];
    if let Some(home) = non_empty_os(home) {
        paths.push(
            PathBuf::from(home)
                .join("Applications")
                .join("World of Warcraft"),
        );
    }
    paths
}

/// Standard World of Warcraft install roots for the active OS.
#[allow(dead_code)]
pub fn wow_install_candidates() -> Vec<PathBuf> {
    #[cfg(windows)]
    {
        wow_install_candidates_windows()
    }
    #[cfg(target_os = "macos")]
    {
        wow_install_candidates_macos(std::env::var_os("HOME").as_deref())
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        Vec::new()
    }
}

/// Retail AddOns directory for a given World of Warcraft install root.
pub fn wow_retail_addons_dir(wow_root: &Path) -> PathBuf {
    wow_root.join("_retail_").join("Interface").join("AddOns")
}

/// Returns true if a directory name looks like a WoW client flavor folder (`_retail_`, `_ptr_`, etc.).
fn is_wow_flavor_name(name: &str) -> bool {
    name.len() >= 3 && name.starts_with('_') && name.ends_with('_')
}

/// Normalizes any folder picked by the user into a WoW `Interface/AddOns` directory.
///
/// Accepts:
/// - `<wow>` (WoW install root -> `<wow>/_retail_/Interface/AddOns`)
/// - `<wow>/_retail_` or any `_<flavor>_` folder (or a folder containing `Interface`)
/// - `<wow>/_retail_/Interface`
/// - `<wow>/_retail_/Interface/AddOns`
/// - `<wow>/_retail_/Interface/AddOns/NemBlitzBridge`
pub fn normalize_addons_choice(path: &Path) -> PathBuf {
    let last = path.file_name().and_then(|s| s.to_str()).unwrap_or("");
    if last.eq_ignore_ascii_case("NemBlitzBridge")
        && let Some(parent) = path.parent()
        && parent
            .file_name()
            .and_then(|s| s.to_str())
            .is_some_and(|n| n.eq_ignore_ascii_case("AddOns"))
    {
        return parent.to_path_buf();
    }
    if last.eq_ignore_ascii_case("AddOns") {
        return path.to_path_buf();
    }
    if last.eq_ignore_ascii_case("Interface") {
        return path.join("AddOns");
    }
    if is_wow_flavor_name(last) || path.join("Interface").is_dir() {
        return path.join("Interface").join("AddOns");
    }
    wow_retail_addons_dir(path)
}

/// Validates that `addons_dir` points to a real WoW `Interface/AddOns` target:
/// - path must end with `Interface/AddOns` (case-insensitive), AND
/// - the parent of `Interface` (the WoW flavor directory, e.g. `_retail_`) must already exist,
///   and either have a WoW flavor name (`_retail_`, `_ptr_`, etc.) or already contain `Interface`.
pub fn is_valid_wow_addons_dir(addons_dir: &Path) -> bool {
    let is_addons = addons_dir
        .file_name()
        .and_then(|s| s.to_str())
        .is_some_and(|n| n.eq_ignore_ascii_case("AddOns"));
    if !is_addons {
        return false;
    }
    let Some(interface_dir) = addons_dir.parent() else {
        return false;
    };
    let is_interface = interface_dir
        .file_name()
        .and_then(|s| s.to_str())
        .is_some_and(|n| n.eq_ignore_ascii_case("Interface"));
    if !is_interface {
        return false;
    }
    let Some(flavor_dir) = interface_dir.parent() else {
        return false;
    };
    if !flavor_dir.is_dir() {
        return false;
    }
    let has_flavor_name = flavor_dir
        .file_name()
        .and_then(|s| s.to_str())
        .is_some_and(is_wow_flavor_name);
    has_flavor_name || interface_dir.is_dir()
}

/// Resolves the first existing Retail `Interface/AddOns` directory from a list of WoW install roots.
/// Prefers an existing `AddOns` folder; falls back to an existing `_retail_` folder whose `AddOns`
/// directory can be created on install.
pub fn detect_wow_retail_addons_dir_from(candidates: &[PathBuf]) -> Option<PathBuf> {
    for root in candidates {
        let addons = wow_retail_addons_dir(root);
        if addons.is_dir() {
            return Some(addons);
        }
    }
    for root in candidates {
        if root.join("_retail_").is_dir() {
            return Some(wow_retail_addons_dir(root));
        }
    }
    None
}

/// Auto-detects the Retail `Interface/AddOns` directory on the active OS.
pub fn detect_wow_retail_addons_dir() -> Option<PathBuf> {
    let candidates = wow_install_candidates();
    detect_wow_retail_addons_dir_from(&candidates)
}

/// Extracts the `## Version:` metadata value from a WoW `.toc` file.
pub fn parse_toc_version(toc: &str) -> Option<String> {
    for line in toc.lines() {
        let trimmed = line.trim_start_matches('\u{feff}').trim();
        let Some(rest) = trimmed.strip_prefix("##") else {
            continue;
        };
        let Some((key, val)) = rest.trim().split_once(':') else {
            continue;
        };
        if key.trim().eq_ignore_ascii_case("Version") {
            let ver = val.trim();
            if !ver.is_empty() {
                return Some(ver.to_string());
            }
        }
    }
    None
}

/// Returns the version declared in the embedded `NemBlitzBridge.toc`.
pub fn bundled_version() -> String {
    parse_toc_version(EMBEDDED_TOC).unwrap_or_else(|| "0.0.0".to_string())
}

const MAX_ADDON_FILE_BYTES: u64 = 256 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
struct ParsedVersion {
    core: Vec<u32>,
    is_prerelease: bool,
}

fn parse_numeric_version(v: &str) -> Option<ParsedVersion> {
    let trimmed = v.trim().trim_start_matches('v');
    if trimmed.is_empty() {
        return None;
    }
    let without_build = trimmed.split('+').next()?;
    let (core_str, is_prerelease) = match without_build.split_once('-') {
        Some((core, pre)) if !pre.is_empty() => (core, true),
        Some(_) => return None,
        None => (without_build, false),
    };
    let mut parts = Vec::new();
    for seg in core_str.split('.') {
        parts.push(seg.parse::<u32>().ok()?);
    }
    (!parts.is_empty()).then_some(ParsedVersion {
        core: parts,
        is_prerelease,
    })
}

fn is_update_needed(installed: &str, bundled: &str) -> bool {
    if installed == bundled {
        return false;
    }
    match (
        parse_numeric_version(installed),
        parse_numeric_version(bundled),
    ) {
        (Some(mut a), Some(mut b)) => {
            let len = a.core.len().max(b.core.len());
            a.core.resize(len, 0);
            b.core.resize(len, 0);
            match a.core.cmp(&b.core) {
                std::cmp::Ordering::Less => true,
                std::cmp::Ordering::Greater => false,
                std::cmp::Ordering::Equal => a.is_prerelease && !b.is_prerelease,
            }
        }
        _ => true,
    }
}

fn is_same_version(installed: &str, bundled: &str) -> bool {
    if installed == bundled {
        return true;
    }
    match (
        parse_numeric_version(installed),
        parse_numeric_version(bundled),
    ) {
        (Some(mut a), Some(mut b)) => {
            let len = a.core.len().max(b.core.len());
            a.core.resize(len, 0);
            b.core.resize(len, 0);
            a.core == b.core && a.is_prerelease == b.is_prerelease
        }
        _ => false,
    }
}

fn eq_ignoring_cr(a: &[u8], b: &[u8]) -> bool {
    a.iter()
        .copied()
        .filter(|&c| c != b'\r')
        .eq(b.iter().copied().filter(|&c| c != b'\r'))
}

fn is_text_addon_file(rel_path: &str) -> bool {
    rel_path.ends_with(".lua") || rel_path.ends_with(".toc")
}

fn payloads_match_bundled(target_dir: &Path) -> bool {
    EMBEDDED_FILES
        .iter()
        .filter(|(name, _)| *name != TOC_FILE_NAME)
        .all(|(file_name, expected)| {
            let path = target_dir.join(file_name);
            let Ok(meta) = fs::metadata(&path) else {
                return false;
            };
            if meta.len() > MAX_ADDON_FILE_BYTES {
                return false;
            }
            fs::read(&path)
                .map(|bytes| {
                    if is_text_addon_file(file_name) {
                        eq_ignoring_cr(&bytes, expected)
                    } else {
                        bytes.as_slice() == *expected
                    }
                })
                .unwrap_or(false)
        })
}

/// Inspects `<addons_dir>/NemBlitzBridge/` and determines installation status.
pub fn detect_status(addons_dir: &Path) -> BridgeStatus {
    let target_dir = addons_dir.join(ADDON_DIR_NAME);
    let toc_path = target_dir.join(TOC_FILE_NAME);
    let lua_path = target_dir.join(LUA_FILE_NAME);

    if !lua_path.is_file() {
        return BridgeStatus::NotInstalled;
    }
    let Ok(toc_meta) = fs::metadata(&toc_path) else {
        return BridgeStatus::NotInstalled;
    };
    if toc_meta.len() > MAX_ADDON_FILE_BYTES {
        return BridgeStatus::UpdateAvailable {
            installed: "unknown".to_string(),
            bundled: bundled_version(),
        };
    }
    let Ok(toc_raw) = fs::read_to_string(&toc_path) else {
        return BridgeStatus::NotInstalled;
    };

    let bundled = bundled_version();
    match parse_toc_version(&toc_raw) {
        Some(installed) if is_same_version(&installed, &bundled) => {
            if payloads_match_bundled(&target_dir) {
                BridgeStatus::Installed { version: installed }
            } else {
                BridgeStatus::UpdateAvailable { installed, bundled }
            }
        }
        Some(installed) if !is_update_needed(&installed, &bundled) => {
            BridgeStatus::Newer { installed, bundled }
        }
        Some(installed) => BridgeStatus::UpdateAvailable { installed, bundled },
        None => BridgeStatus::UpdateAvailable {
            installed: "unknown".to_string(),
            bundled,
        },
    }
}

fn write_embedded_addon_file(
    target_dir: &Path,
    rel_path: &str,
    contents: &[u8],
) -> Result<(), String> {
    let rel = Path::new(rel_path);
    let dest_dir = match rel.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => target_dir.join(parent),
        _ => target_dir.to_path_buf(),
    };
    fs::create_dir_all(&dest_dir)
        .map_err(|e| format!("Failed to create {}: {e}", dest_dir.display()))?;
    let leaf = rel
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(|| format!("Invalid embedded addon file path: {rel_path}"))?;
    platform::write_file_atomic(&dest_dir, leaf, contents)
}

/// Atomically installs or updates all embedded `NemBlitzBridge` files into
/// `<addons_dir>/NemBlitzBridge/`. Validates that `addons_dir` targets an
/// existing WoW flavor directory and refuses to downgrade a newer installed
/// addon. Publishes non-`.toc` runtime files first and the versioned `.toc`
/// last so a failed payload write never leaves a mixed-version install.
/// Returns the installed bundled version.
pub fn install_to(addons_dir: &Path) -> Result<String, String> {
    if !is_valid_wow_addons_dir(addons_dir) {
        return Err(INVALID_ADDONS_DIR_MSG.to_string());
    }
    if let BridgeStatus::Newer { installed, bundled } = detect_status(addons_dir) {
        return Err(format!(
            "Installed NemBlitzBridge v{installed} is newer than bundled v{bundled}; refusing to downgrade."
        ));
    }

    let target_dir = addons_dir.join(ADDON_DIR_NAME);
    fs::create_dir_all(&target_dir)
        .map_err(|e| format!("Failed to create {}: {e}", target_dir.display()))?;

    for (file_name, contents) in EMBEDDED_FILES
        .iter()
        .filter(|(name, _)| *name != TOC_FILE_NAME)
    {
        write_embedded_addon_file(&target_dir, file_name, contents)?;
    }
    for (file_name, contents) in EMBEDDED_FILES
        .iter()
        .filter(|(name, _)| *name == TOC_FILE_NAME)
    {
        write_embedded_addon_file(&target_dir, file_name, contents)?;
    }
    Ok(bundled_version())
}

/// Opens a native folder picker and normalizes the chosen path to `Interface/AddOns`.
pub fn pick_wow_addons_folder(initial: Option<&Path>) -> Option<PathBuf> {
    let mut dialog = rfd::FileDialog::new().set_title("Select World of Warcraft or AddOns folder");
    if let Some(dir) = initial
        && dir.is_dir()
    {
        dialog = dialog.set_directory(dir);
    }
    dialog.pick_folder().map(|p| normalize_addons_choice(&p))
}

/// Middle-truncates a path string to at most `max_chars` characters for compact UI readouts.
pub fn truncate_path_middle(path: &Path, max_chars: usize) -> String {
    let s = path.to_string_lossy();
    let chars: Vec<char> = s.chars().collect();
    if chars.len() <= max_chars || max_chars < 7 {
        return s.into_owned();
    }
    let keep = max_chars - 1; // 1 char for '…'
    let head = keep / 3;
    let tail = keep - head;
    let mut out = String::with_capacity(max_chars + 2);
    for &c in &chars[..head] {
        out.push(c);
    }
    out.push('…');
    for &c in &chars[chars.len() - tail..] {
        out.push(c);
    }
    out
}

// --------------------------------------------------------- BridgeController

pub type FolderPicker = Box<dyn Fn(Option<&Path>) -> Option<PathBuf>>;

enum StartupProbeResult {
    SavedValid {
        dir: PathBuf,
        status: BridgeStatus,
    },
    Detected {
        dir: Option<PathBuf>,
        status: BridgeStatus,
    },
}

/// Owns bridge addon status, selected/detected paths, notices, drawer state, folder picker,
/// and non-blocking cold-start auto-detection.
pub struct BridgeController {
    saved_addons_dir: Option<PathBuf>,
    custom_addons_dir: Option<PathBuf>,
    detected_addons_dir: Option<PathBuf>,
    status: BridgeStatus,
    banner_dismissed: bool,
    drawer_open: bool,
    notice: Option<BridgeNotice>,
    detect_rx: Option<Receiver<StartupProbeResult>>,
    picker: FolderPicker,
}

impl BridgeController {
    pub fn disabled() -> Self {
        Self {
            saved_addons_dir: None,
            custom_addons_dir: None,
            detected_addons_dir: None,
            status: BridgeStatus::NotInstalled,
            banner_dismissed: true,
            drawer_open: false,
            notice: None,
            detect_rx: None,
            picker: Box::new(pick_wow_addons_folder),
        }
    }

    pub fn new<W>(saved_addons_dir: Option<PathBuf>, banner_dismissed: bool, on_wake: W) -> Self
    where
        W: FnOnce() + Send + 'static,
    {
        Self::new_with_deps(
            saved_addons_dir,
            banner_dismissed,
            detect_wow_retail_addons_dir,
            on_wake,
            Box::new(pick_wow_addons_folder),
        )
    }

    /// Creates a `BridgeController` with injected detection, wake callback, and folder picker.
    /// Startup folder validation (including saved paths on sleeping/unplugged/UNC drives) and
    /// cold-start fallback auto-detection run once on a background thread so the UI thread never
    /// blocks on filesystem I/O at launch, while preserving `saved_addons_dir` across preferences
    /// saves.
    pub fn new_with_deps<D, W>(
        saved_addons_dir: Option<PathBuf>,
        banner_dismissed: bool,
        detect: D,
        on_wake: W,
        picker: FolderPicker,
    ) -> Self
    where
        D: FnOnce() -> Option<PathBuf> + Send + 'static,
        W: FnOnce() + Send + 'static,
    {
        let (tx, rx) = mpsc::channel();
        struct WakeOnDrop<F: FnOnce()>(Option<F>);
        impl<F: FnOnce()> Drop for WakeOnDrop<F> {
            fn drop(&mut self) {
                if let Some(f) = self.0.take() {
                    f();
                }
            }
        }

        let saved_for_probe = saved_addons_dir.clone();
        let spawned = std::thread::Builder::new()
            .name("nbc-wow-detect".to_string())
            .spawn(move || {
                // Reverse drop order: `tx` drops before `_wake_guard` so the UI wakes after
                // the channel settles even on panic unwind.
                let _wake_guard = WakeOnDrop(Some(on_wake));
                let tx = tx;
                let result = if let Some(dir) = saved_for_probe
                    && is_valid_wow_addons_dir(&dir)
                {
                    let status = detect_status(&dir);
                    StartupProbeResult::SavedValid { dir, status }
                } else {
                    let dir = detect();
                    let status = dir
                        .as_deref()
                        .map(detect_status)
                        .unwrap_or(BridgeStatus::NotInstalled);
                    StartupProbeResult::Detected { dir, status }
                };
                let _ = tx.send(result);
            })
            .is_ok();

        let (detect_rx, drawer_open) = if spawned {
            (Some(rx), false)
        } else {
            (None, !banner_dismissed)
        };

        Self {
            saved_addons_dir,
            custom_addons_dir: None,
            detected_addons_dir: None,
            status: BridgeStatus::NotInstalled,
            banner_dismissed,
            drawer_open,
            notice: None,
            detect_rx,
            picker,
        }
    }

    pub fn status(&self) -> &BridgeStatus {
        &self.status
    }

    pub fn notice(&self) -> Option<&BridgeNotice> {
        self.notice.as_ref()
    }

    pub fn drawer_open(&self) -> bool {
        self.drawer_open
    }

    pub fn banner_dismissed(&self) -> bool {
        self.banner_dismissed
    }

    pub fn is_detecting(&self) -> bool {
        self.detect_rx.is_some()
    }

    pub fn active_addons_dir(&self) -> Option<&Path> {
        self.custom_addons_dir
            .as_deref()
            .or(self.detected_addons_dir.as_deref())
    }

    /// Saved path for `prefs.txt`: preserves a temporarily unplugged saved drive path until the
    /// user explicitly selects a different valid folder.
    pub fn prefs_addons_dir(&self) -> Option<PathBuf> {
        self.custom_addons_dir
            .clone()
            .or_else(|| self.saved_addons_dir.clone())
    }

    /// Polls background startup validation / cold-start detection. When detection finishes and
    /// no custom folder was chosen in the meantime, applies the off-thread status without
    /// re-probing the filesystem on the UI thread and triggers first-run drawer auto-open if
    /// needed.
    pub fn poll(&mut self) {
        let mut finished: Option<StartupProbeResult> = None;
        if let Some(rx) = &self.detect_rx {
            match rx.try_recv() {
                Ok(res) => finished = Some(res),
                Err(mpsc::TryRecvError::Empty) => {}
                Err(mpsc::TryRecvError::Disconnected) => {
                    finished = Some(StartupProbeResult::Detected {
                        dir: None,
                        status: BridgeStatus::NotInstalled,
                    });
                }
            }
        }
        if let Some(result) = finished {
            self.detect_rx = None;
            if self.custom_addons_dir.is_none() {
                match result {
                    StartupProbeResult::SavedValid { dir, status } => {
                        self.custom_addons_dir = Some(dir);
                        self.status = status;
                    }
                    StartupProbeResult::Detected { dir, status } => {
                        self.detected_addons_dir = dir;
                        self.status = status;
                    }
                }
                if !self.banner_dismissed
                    && matches!(
                        self.status,
                        BridgeStatus::NotInstalled | BridgeStatus::UpdateAvailable { .. }
                    )
                {
                    self.drawer_open = true;
                }
            }
        }
    }

    pub fn toggle_drawer(&mut self) {
        self.drawer_open = !self.drawer_open;
        if self.drawer_open {
            self.refresh_status();
        }
    }

    /// Closes the bridge drawer and marks the first-run banner dismissed.
    /// Returns `true` when preferences should be saved.
    pub fn dismiss_drawer(&mut self) -> bool {
        self.drawer_open = false;
        if !self.banner_dismissed {
            self.banner_dismissed = true;
            true
        } else {
            false
        }
    }

    pub fn refresh_status(&mut self) {
        if self.custom_addons_dir.is_none()
            && let Some(saved) = &self.saved_addons_dir
            && is_valid_wow_addons_dir(saved)
        {
            self.custom_addons_dir = Some(saved.clone());
        }
        self.status = self
            .active_addons_dir()
            .map(detect_status)
            .unwrap_or(BridgeStatus::NotInstalled);
    }

    /// Invokes the folder picker and validates the selected folder.
    /// Returns `true` when preferences should be saved.
    pub fn browse_folder(&mut self) -> bool {
        let Some(chosen) = (self.picker)(self.active_addons_dir()) else {
            return false;
        };
        if is_valid_wow_addons_dir(&chosen) {
            self.saved_addons_dir = Some(chosen.clone());
            self.custom_addons_dir = Some(chosen);
            self.notice = None;
            self.refresh_status();
            true
        } else {
            self.notice = Some(BridgeNotice::Error(INVALID_ADDONS_DIR_MSG.to_string()));
            false
        }
    }

    /// Installs or updates `NemBlitzBridge` into the active AddOns folder (or prompts the folder
    /// picker when no folder is known yet). Returns `true` when preferences should be saved.
    pub fn install(&mut self) -> bool {
        let mut prefs_dirty = false;
        let target_dir = match self.active_addons_dir().map(Path::to_path_buf) {
            Some(dir) => dir,
            None => match (self.picker)(None) {
                Some(chosen) => {
                    if is_valid_wow_addons_dir(&chosen) {
                        self.saved_addons_dir = Some(chosen.clone());
                        self.custom_addons_dir = Some(chosen.clone());
                        prefs_dirty = true;
                    }
                    chosen
                }
                None => return false,
            },
        };

        match install_to(&target_dir) {
            Ok(_) => {
                self.refresh_status();
                self.notice = Some(BridgeNotice::Installed);
                self.banner_dismissed = true;
                true
            }
            Err(err) => {
                self.notice = Some(BridgeNotice::Error(err));
                prefs_dirty
            }
        }
    }

    #[cfg(test)]
    pub fn set_test_state(
        &mut self,
        status: BridgeStatus,
        notice: Option<BridgeNotice>,
        drawer_open: bool,
        custom_dir: Option<PathBuf>,
    ) {
        self.status = status;
        self.notice = notice;
        self.drawer_open = drawer_open;
        self.custom_addons_dir = custom_dir;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unique_temp_dir(tag: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!(
            "nbc_bridge_test_{tag}_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let addons = wow_retail_addons_dir(&root);
        fs::create_dir_all(&addons).unwrap();
        addons
    }

    fn cleanup_temp_addons(addons: &Path) {
        // Walk up from `<root>/_retail_/Interface/AddOns` to `<root>` when present.
        let target = addons
            .parent()
            .and_then(Path::parent)
            .and_then(Path::parent)
            .unwrap_or(addons);
        let _ = fs::remove_dir_all(target);
    }

    #[test]
    fn embedded_addon_files_are_non_empty_and_declare_clean_version() {
        const EXPECTED_ICON_TEXTURE: &str = r"Interface\AddOns\NemBlitzBridge\Media\logo";
        assert_eq!(EMBEDDED_FILES.len(), 3);
        assert_eq!(
            EMBEDDED_FILES.last().map(|(name, _)| *name),
            Some(TOC_FILE_NAME)
        );
        assert!(EMBEDDED_TOC.contains("## Interface:"));
        assert!(EMBEDDED_TOC.contains("NemBlitzBridge.lua"));
        assert!(
            EMBEDDED_TOC
                .lines()
                .any(|line| { line.trim() == format!("## IconTexture: {EXPECTED_ICON_TEXTURE}") }),
            "bundled .toc must declare ## IconTexture: {EXPECTED_ICON_TEXTURE}"
        );
        assert!(EMBEDDED_LUA.contains(r#"local PREFIX = "NBC1""#));
        let ver = parse_toc_version(EMBEDDED_TOC).expect("bundled .toc must declare ## Version:");
        assert_eq!(ver, "1.0.2");
        assert_eq!(bundled_version(), "1.0.2");
    }

    #[test]
    fn embedded_icon_is_valid_uncompressed_32bit_64x64_tga() {
        assert!(
            EMBEDDED_ICON.len() >= 18 + 64 * 64 * 4,
            "TGA payload too small: {} bytes",
            EMBEDDED_ICON.len()
        );
        let id_len = EMBEDDED_ICON[0];
        let cmap_type = EMBEDDED_ICON[1];
        let img_type = EMBEDDED_ICON[2];
        let width = u16::from_le_bytes([EMBEDDED_ICON[12], EMBEDDED_ICON[13]]);
        let height = u16::from_le_bytes([EMBEDDED_ICON[14], EMBEDDED_ICON[15]]);
        let bpp = EMBEDDED_ICON[16];
        let desc = EMBEDDED_ICON[17];
        assert_eq!(id_len, 0, "expected zero TGA ID length");
        assert_eq!(cmap_type, 0, "expected no color map");
        assert_eq!(img_type, 2, "expected uncompressed true-color TGA (type 2)");
        assert_eq!(width, 64, "expected 64px TGA width");
        assert_eq!(height, 64, "expected 64px TGA height");
        assert_eq!(bpp, 32, "expected 32-bit RGBA TGA");
        assert_eq!(desc & 0x0f, 8, "expected 8 alpha channel bits");
    }

    #[test]
    fn parse_toc_version_handles_bom_case_and_missing_field() {
        assert_eq!(
            parse_toc_version("\u{feff}## Version: 1.2.3\n"),
            Some("1.2.3".to_string())
        );
        assert_eq!(
            parse_toc_version("## version : 2.0.1 \r\n"),
            Some("2.0.1".to_string())
        );
        assert_eq!(parse_toc_version("## Title: No Version\n"), None);
        assert_eq!(parse_toc_version("## Version:   \n"), None);
    }

    #[test]
    fn detect_status_and_atomic_install_update_cycle() {
        let addons = unique_temp_dir("cycle");

        // 1. Empty AddOns dir -> NotInstalled
        assert_eq!(detect_status(&addons), BridgeStatus::NotInstalled);

        // 2. Atomic install writes exact embedded files with no leftover .tmp files
        let installed_ver = install_to(&addons).expect("install should succeed");
        assert_eq!(installed_ver, bundled_version());
        assert_eq!(
            detect_status(&addons),
            BridgeStatus::Installed {
                version: bundled_version()
            }
        );
        let addon_dir = addons.join(ADDON_DIR_NAME);
        assert_eq!(
            fs::read_to_string(addon_dir.join(TOC_FILE_NAME)).unwrap(),
            EMBEDDED_TOC
        );
        assert_eq!(
            fs::read_to_string(addon_dir.join(LUA_FILE_NAME)).unwrap(),
            EMBEDDED_LUA
        );
        assert_eq!(
            fs::read(addon_dir.join(ICON_FILE_NAME)).unwrap(),
            EMBEDDED_ICON
        );
        for entry in fs::read_dir(&addon_dir).unwrap() {
            let name = entry.unwrap().file_name().to_string_lossy().into_owned();
            assert!(
                !name.contains(".tmp."),
                "unexpected temp file left behind: {name}"
            );
        }
        for entry in fs::read_dir(addon_dir.join("Media")).unwrap() {
            let name = entry.unwrap().file_name().to_string_lossy().into_owned();
            assert!(
                !name.contains(".tmp."),
                "unexpected temp file left behind in Media/: {name}"
            );
        }

        // 3. Older .toc -> UpdateAvailable, and re-running install_to updates atomically
        let old_toc = EMBEDDED_TOC.replace(&bundled_version(), "1.0.1");
        fs::write(addon_dir.join(TOC_FILE_NAME), old_toc).unwrap();
        assert_eq!(
            detect_status(&addons),
            BridgeStatus::UpdateAvailable {
                installed: "1.0.1".to_string(),
                bundled: bundled_version(),
            }
        );
        install_to(&addons).expect("update should succeed");
        assert_eq!(
            detect_status(&addons),
            BridgeStatus::Installed {
                version: bundled_version()
            }
        );

        // 4. Missing NemBlitzBridge.lua -> NotInstalled even if .toc exists
        fs::remove_file(addon_dir.join(LUA_FILE_NAME)).unwrap();
        assert_eq!(detect_status(&addons), BridgeStatus::NotInstalled);

        cleanup_temp_addons(&addons);
    }

    #[test]
    fn repeated_atomic_overwrites_on_existing_files() {
        let addons = unique_temp_dir("repeated_overwrite");
        let addon_dir = addons.join(ADDON_DIR_NAME);
        let toc_path = addon_dir.join(TOC_FILE_NAME);
        let lua_path = addon_dir.join(LUA_FILE_NAME);

        for i in 0..5 {
            let ver =
                install_to(&addons).unwrap_or_else(|e| panic!("install attempt {i} failed: {e}"));
            assert_eq!(ver, bundled_version());
            assert_eq!(fs::read_to_string(&toc_path).unwrap(), EMBEDDED_TOC);
            assert_eq!(fs::read_to_string(&lua_path).unwrap(), EMBEDDED_LUA);
            assert_eq!(
                detect_status(&addons),
                BridgeStatus::Installed {
                    version: bundled_version(),
                }
            );
            for entry in fs::read_dir(&addon_dir).unwrap() {
                let name = entry.unwrap().file_name().to_string_lossy().into_owned();
                assert!(
                    !name.contains(".tmp."),
                    "unexpected temp file left behind: {name}"
                );
            }
        }

        cleanup_temp_addons(&addons);
    }

    #[cfg(windows)]
    #[test]
    fn failed_lua_replace_preserves_old_toc_and_lua_until_retry() {
        use std::os::windows::fs::OpenOptionsExt;

        let addons = unique_temp_dir("mixed_version_guard");
        let addon_dir = addons.join(ADDON_DIR_NAME);
        fs::create_dir_all(&addon_dir).unwrap();

        let old_toc = EMBEDDED_TOC.replace(&bundled_version(), "1.0.1");
        let old_lua = "-- old 1.0.1 NemBlitzBridge lua\n";
        let toc_path = addon_dir.join(TOC_FILE_NAME);
        let lua_path = addon_dir.join(LUA_FILE_NAME);
        fs::write(&toc_path, &old_toc).unwrap();
        fs::write(&lua_path, old_lua).unwrap();

        assert_eq!(
            detect_status(&addons),
            BridgeStatus::UpdateAvailable {
                installed: "1.0.1".to_string(),
                bundled: bundled_version(),
            }
        );

        let lock = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .share_mode(0)
            .open(&lua_path)
            .expect("should lock existing lua file");

        let err =
            install_to(&addons).expect_err("install_to must fail while lua is exclusively locked");
        assert!(
            err.contains(LUA_FILE_NAME),
            "error should reference locked lua file, got: {err}"
        );

        assert_eq!(fs::read_to_string(&toc_path).unwrap(), old_toc);
        assert_eq!(
            parse_toc_version(&fs::read_to_string(&toc_path).unwrap()),
            Some("1.0.1".to_string())
        );
        assert_eq!(
            detect_status(&addons),
            BridgeStatus::UpdateAvailable {
                installed: "1.0.1".to_string(),
                bundled: bundled_version(),
            }
        );
        for entry in fs::read_dir(&addon_dir).unwrap() {
            let name = entry.unwrap().file_name().to_string_lossy().into_owned();
            assert!(
                !name.contains(".tmp."),
                "unexpected temp file left behind: {name}"
            );
        }

        drop(lock);
        assert_eq!(fs::read_to_string(&lua_path).unwrap(), old_lua);

        let ver = install_to(&addons).expect("retry after dropping lock should succeed");
        assert_eq!(ver, "1.0.2");
        assert_eq!(fs::read_to_string(&toc_path).unwrap(), EMBEDDED_TOC);
        assert_eq!(fs::read_to_string(&lua_path).unwrap(), EMBEDDED_LUA);
        assert_eq!(
            detect_status(&addons),
            BridgeStatus::Installed {
                version: "1.0.2".to_string(),
            }
        );
        for entry in fs::read_dir(&addon_dir).unwrap() {
            let name = entry.unwrap().file_name().to_string_lossy().into_owned();
            assert!(
                !name.contains(".tmp."),
                "unexpected temp file left behind: {name}"
            );
        }

        cleanup_temp_addons(&addons);
    }

    #[test]
    fn same_version_toc_with_stale_lua_reports_update_available() {
        let addons = unique_temp_dir("same_ver_stale_lua");
        let addon_dir = addons.join(ADDON_DIR_NAME);
        fs::create_dir_all(&addon_dir).unwrap();

        fs::write(addon_dir.join(TOC_FILE_NAME), EMBEDDED_TOC).unwrap();
        fs::write(
            addon_dir.join(LUA_FILE_NAME),
            "-- stale 1.0.2 NemBlitzBridge lua\n",
        )
        .unwrap();

        assert_eq!(
            detect_status(&addons),
            BridgeStatus::UpdateAvailable {
                installed: bundled_version(),
                bundled: bundled_version(),
            }
        );

        cleanup_temp_addons(&addons);
    }

    #[cfg(windows)]
    #[test]
    fn failed_same_version_reinstall_over_locked_stale_lua_stays_update_available_until_retry() {
        use std::os::windows::fs::OpenOptionsExt;

        let addons = unique_temp_dir("same_ver_locked_lua");
        let addon_dir = addons.join(ADDON_DIR_NAME);
        fs::create_dir_all(&addon_dir).unwrap();

        let stale_lua = "-- stale locked 1.0.2 NemBlitzBridge lua\n";
        let toc_path = addon_dir.join(TOC_FILE_NAME);
        let lua_path = addon_dir.join(LUA_FILE_NAME);
        fs::write(&toc_path, EMBEDDED_TOC).unwrap();
        fs::write(&lua_path, stale_lua).unwrap();

        assert_eq!(
            detect_status(&addons),
            BridgeStatus::UpdateAvailable {
                installed: "1.0.2".to_string(),
                bundled: "1.0.2".to_string(),
            }
        );

        let lock = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .share_mode(0)
            .open(&lua_path)
            .expect("should lock stale lua file");

        let err = install_to(&addons)
            .expect_err("install_to must fail while stale lua is exclusively locked");
        assert!(
            err.contains(LUA_FILE_NAME),
            "error should reference locked lua file, got: {err}"
        );
        assert_eq!(
            detect_status(&addons),
            BridgeStatus::UpdateAvailable {
                installed: "1.0.2".to_string(),
                bundled: "1.0.2".to_string(),
            }
        );
        for entry in fs::read_dir(&addon_dir).unwrap() {
            let name = entry.unwrap().file_name().to_string_lossy().into_owned();
            assert!(
                !name.contains(".tmp."),
                "unexpected temp file left behind: {name}"
            );
        }

        drop(lock);
        assert_eq!(fs::read_to_string(&lua_path).unwrap(), stale_lua);

        let ver = install_to(&addons).expect("retry after dropping lock should succeed");
        assert_eq!(ver, "1.0.2");
        assert_eq!(fs::read_to_string(&toc_path).unwrap(), EMBEDDED_TOC);
        assert_eq!(fs::read_to_string(&lua_path).unwrap(), EMBEDDED_LUA);
        assert_eq!(
            detect_status(&addons),
            BridgeStatus::Installed {
                version: "1.0.2".to_string(),
            }
        );
        for entry in fs::read_dir(&addon_dir).unwrap() {
            let name = entry.unwrap().file_name().to_string_lossy().into_owned();
            assert!(
                !name.contains(".tmp."),
                "unexpected temp file left behind: {name}"
            );
        }

        cleanup_temp_addons(&addons);
    }

    #[test]
    fn truncate_path_middle_preserves_ends_within_limit() {
        let p = Path::new(r"C:\Program Files (x86)\World of Warcraft\_retail_\Interface\AddOns");
        let short = truncate_path_middle(p, 36);
        assert!(short.chars().count() <= 36);
        assert!(short.contains('…'));
        assert!(short.ends_with(r"Interface\AddOns"));
        assert_eq!(truncate_path_middle(Path::new("/a/b"), 36), "/a/b");
    }

    #[test]
    fn install_to_rejects_non_wow_directory_and_creates_nothing() {
        let empty = std::env::temp_dir().join(format!(
            "nbc_bridge_empty_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&empty).unwrap();

        // Direct empty temp dir must fail and leave directory empty.
        assert!(install_to(&empty).is_err());
        assert_eq!(fs::read_dir(&empty).unwrap().count(), 0);

        // Normalized non-WoW path (`<empty>/_retail_/Interface/AddOns`) must also fail and create nothing.
        let normalized = normalize_addons_choice(&empty);
        assert!(install_to(&normalized).is_err());
        assert_eq!(fs::read_dir(&empty).unwrap().count(), 0);

        let _ = fs::remove_dir_all(&empty);
    }

    #[test]
    fn newer_installed_addon_reports_newer_and_refuses_downgrade() {
        let addons = unique_temp_dir("newer_guard");
        let addon_dir = addons.join(ADDON_DIR_NAME);
        fs::create_dir_all(&addon_dir).unwrap();

        let newer_toc = EMBEDDED_TOC.replace(&bundled_version(), "9.9.9");
        let newer_lua = "-- future 9.9.9 NemBlitzBridge lua\n";
        let toc_path = addon_dir.join(TOC_FILE_NAME);
        let lua_path = addon_dir.join(LUA_FILE_NAME);
        fs::write(&toc_path, &newer_toc).unwrap();
        fs::write(&lua_path, newer_lua).unwrap();

        assert_eq!(
            detect_status(&addons),
            BridgeStatus::Newer {
                installed: "9.9.9".to_string(),
                bundled: bundled_version(),
            }
        );

        let err = install_to(&addons).expect_err("install_to must refuse to downgrade newer addon");
        assert!(
            err.contains("9.9.9"),
            "error should mention newer installed version: {err}"
        );
        assert_eq!(fs::read_to_string(&toc_path).unwrap(), newer_toc);
        assert_eq!(fs::read_to_string(&lua_path).unwrap(), newer_lua);

        cleanup_temp_addons(&addons);
    }

    #[test]
    fn missing_or_corrupt_icon_reports_update_available_and_repairs_on_install() {
        let addons = unique_temp_dir("icon_parity");
        install_to(&addons).expect("initial install should succeed");
        let icon_path = addons.join(ADDON_DIR_NAME).join(ICON_FILE_NAME);
        assert_eq!(fs::read(&icon_path).unwrap(), EMBEDDED_ICON);

        // 1. Missing icon with matching .toc + .lua -> UpdateAvailable.
        fs::remove_file(&icon_path).unwrap();
        assert_eq!(
            detect_status(&addons),
            BridgeStatus::UpdateAvailable {
                installed: bundled_version(),
                bundled: bundled_version(),
            }
        );

        // 2. Corrupt icon bytes -> UpdateAvailable (exact binary match, not CR-stripped).
        let mut mutated = EMBEDDED_ICON.to_vec();
        mutated[18] ^= 0xFF;
        fs::write(&icon_path, &mutated).unwrap();
        assert_eq!(
            detect_status(&addons),
            BridgeStatus::UpdateAvailable {
                installed: bundled_version(),
                bundled: bundled_version(),
            }
        );

        // 3. Re-running install_to restores exact embedded icon bytes.
        install_to(&addons).expect("repair install should succeed");
        assert_eq!(fs::read(&icon_path).unwrap(), EMBEDDED_ICON);
        assert_eq!(
            detect_status(&addons),
            BridgeStatus::Installed {
                version: bundled_version(),
            }
        );

        cleanup_temp_addons(&addons);
    }

    #[test]
    fn crlf_and_lf_lua_payloads_both_report_installed() {
        let addons = unique_temp_dir("eol_norm");
        let addon_dir = addons.join(ADDON_DIR_NAME);
        fs::create_dir_all(addon_dir.join("Media")).unwrap();

        let lf_lua = EMBEDDED_LUA.replace("\r\n", "\n");
        let crlf_lua = lf_lua.replace('\n', "\r\n");
        assert_ne!(lf_lua.as_bytes(), crlf_lua.as_bytes());

        fs::write(addon_dir.join(TOC_FILE_NAME), EMBEDDED_TOC).unwrap();
        fs::write(addon_dir.join(ICON_FILE_NAME), EMBEDDED_ICON).unwrap();

        // LF payload -> Installed
        fs::write(addon_dir.join(LUA_FILE_NAME), lf_lua.as_bytes()).unwrap();
        assert_eq!(
            detect_status(&addons),
            BridgeStatus::Installed {
                version: bundled_version(),
            }
        );

        // CRLF payload -> Installed
        fs::write(addon_dir.join(LUA_FILE_NAME), crlf_lua.as_bytes()).unwrap();
        assert_eq!(
            detect_status(&addons),
            BridgeStatus::Installed {
                version: bundled_version(),
            }
        );

        cleanup_temp_addons(&addons);
    }

    #[test]
    fn bridge_installer_prerelease_toc_version_offers_update() {
        let addons = unique_temp_dir("prerelease_toc");
        let addon_dir = addons.join(ADDON_DIR_NAME);
        fs::create_dir_all(&addon_dir).unwrap();

        // 1. Same core tuple prerelease (1.0.2-beta.1 vs stable 1.0.2) -> UpdateAvailable.
        let same_pre_toc = EMBEDDED_TOC.replace(&bundled_version(), "1.0.2-beta.1");
        fs::write(addon_dir.join(TOC_FILE_NAME), &same_pre_toc).unwrap();
        fs::write(addon_dir.join(LUA_FILE_NAME), EMBEDDED_LUA).unwrap();
        assert_eq!(
            detect_status(&addons),
            BridgeStatus::UpdateAvailable {
                installed: "1.0.2-beta.1".to_string(),
                bundled: bundled_version(),
            },
            "prerelease .toc version of same core tuple must offer stable update"
        );

        // 2. Older core tuple prerelease (1.0.1-beta.1 vs stable 1.0.2) -> UpdateAvailable.
        let older_pre_toc = EMBEDDED_TOC.replace(&bundled_version(), "1.0.1-beta.1");
        fs::write(addon_dir.join(TOC_FILE_NAME), &older_pre_toc).unwrap();
        assert_eq!(
            detect_status(&addons),
            BridgeStatus::UpdateAvailable {
                installed: "1.0.1-beta.1".to_string(),
                bundled: bundled_version(),
            },
            "older prerelease .toc version must offer stable update"
        );

        // 3. Newer core tuple prerelease (1.1.0-beta.1 vs stable 1.0.2) -> Newer, and refuses downgrade.
        let newer_pre_toc = EMBEDDED_TOC.replace(&bundled_version(), "1.1.0-beta.1");
        let newer_lua = "-- future 1.1.0-beta.1 lua\n";
        fs::write(addon_dir.join(TOC_FILE_NAME), &newer_pre_toc).unwrap();
        fs::write(addon_dir.join(LUA_FILE_NAME), newer_lua).unwrap();
        assert_eq!(
            detect_status(&addons),
            BridgeStatus::Newer {
                installed: "1.1.0-beta.1".to_string(),
                bundled: bundled_version(),
            },
            "newer prerelease .toc version must be reported as Newer, never UpdateAvailable"
        );
        let err =
            install_to(&addons).expect_err("install_to must refuse to downgrade newer prerelease");
        assert!(
            err.contains("1.1.0-beta.1"),
            "unexpected downgrade err: {err}"
        );
        assert_eq!(
            fs::read_to_string(addon_dir.join(TOC_FILE_NAME)).unwrap(),
            newer_pre_toc
        );
        assert_eq!(
            fs::read_to_string(addon_dir.join(LUA_FILE_NAME)).unwrap(),
            newer_lua
        );

        cleanup_temp_addons(&addons);
    }

    #[test]
    fn bridge_installer_handles_unicode_spaces_special_chars_in_path() {
        let root = std::env::temp_dir().join(format!(
            "nbc_unicode_Wörld of Wärcraft (Test) 日本語_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let addons = wow_retail_addons_dir(&root);
        fs::create_dir_all(&addons).unwrap();

        let ver = install_to(&addons).expect("install into Unicode path should succeed");
        assert_eq!(ver, bundled_version());
        assert_eq!(
            detect_status(&addons),
            BridgeStatus::Installed {
                version: bundled_version()
            }
        );

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn bridge_installer_rejects_file_blocking_interface_or_addon_dir() {
        let root = std::env::temp_dir().join(format!(
            "nbc_file_blocker_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let retail = root.join("_retail_");
        fs::create_dir_all(&retail).unwrap();
        // Regular file at `_retail_/Interface` blocks directory creation cleanly.
        fs::write(retail.join("Interface"), b"not a dir").unwrap();
        let addons = wow_retail_addons_dir(&root);
        assert!(install_to(&addons).is_err());

        // Now remove blocking file, create AddOns, and place a regular file at `AddOns/NemBlitzBridge`.
        fs::remove_file(retail.join("Interface")).unwrap();
        fs::create_dir_all(&addons).unwrap();
        fs::write(addons.join(ADDON_DIR_NAME), b"file blocking addon dir").unwrap();
        assert!(install_to(&addons).is_err());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn bridge_installer_recovers_from_corrupt_binary_toc_and_leftover_tmp_files() {
        let addons = unique_temp_dir("corrupt_and_tmp");
        let addon_dir = addons.join(ADDON_DIR_NAME);
        fs::create_dir_all(&addon_dir).unwrap();

        // Corrupt invalid-UTF-8 .toc, truncated .lua, and leftover .tmp from a crashed install.
        fs::write(addon_dir.join(TOC_FILE_NAME), [0xFF, 0xFE, 0x00, 0x80]).unwrap();
        fs::write(addon_dir.join(LUA_FILE_NAME), b"-- truncated").unwrap();
        fs::write(
            addon_dir.join(".NemBlitzBridge.lua.tmp.99999.0"),
            b"partial crash",
        )
        .unwrap();

        assert_eq!(detect_status(&addons), BridgeStatus::NotInstalled);
        let ver = install_to(&addons).expect("install should repair corrupt files");
        assert_eq!(ver, bundled_version());
        assert_eq!(
            detect_status(&addons),
            BridgeStatus::Installed {
                version: bundled_version()
            }
        );

        cleanup_temp_addons(&addons);
    }

    #[cfg(windows)]
    #[test]
    fn bridge_installer_handles_readonly_addon_files_safely() {
        let addons = unique_temp_dir("readonly_guard");
        let addon_dir = addons.join(ADDON_DIR_NAME);
        fs::create_dir_all(&addon_dir).unwrap();

        let old_toc = EMBEDDED_TOC.replace(&bundled_version(), "1.0.1");
        let old_lua = "-- readonly 1.0.1 lua\n";
        let toc_path = addon_dir.join(TOC_FILE_NAME);
        let lua_path = addon_dir.join(LUA_FILE_NAME);
        fs::write(&toc_path, &old_toc).unwrap();
        fs::write(&lua_path, old_lua).unwrap();

        let mut perms = fs::metadata(&lua_path).unwrap().permissions();
        perms.set_readonly(true);
        fs::set_permissions(&lua_path, perms).unwrap();

        let err = install_to(&addons).expect_err("readonly lua file must fail cleanly on Windows");
        assert!(err.contains(LUA_FILE_NAME), "unexpected err: {err}");
        assert_eq!(fs::read_to_string(&toc_path).unwrap(), old_toc);
        assert_eq!(fs::read_to_string(&lua_path).unwrap(), old_lua);
        for entry in fs::read_dir(&addon_dir).unwrap() {
            let name = entry.unwrap().file_name().to_string_lossy().into_owned();
            assert!(
                !name.contains(".tmp."),
                "unexpected temp file left behind: {name}"
            );
        }

        // Clearing read-only allows clean recovery.
        let mut perms = fs::metadata(&lua_path).unwrap().permissions();
        #[allow(clippy::permissions_set_readonly_false)]
        perms.set_readonly(false);
        fs::set_permissions(&lua_path, perms).unwrap();
        install_to(&addons).expect("retry after clearing readonly should succeed");
        assert_eq!(
            detect_status(&addons),
            BridgeStatus::Installed {
                version: bundled_version()
            }
        );

        cleanup_temp_addons(&addons);
    }

    #[cfg(windows)]
    #[test]
    fn bridge_installer_recovers_when_toc_replace_fails_after_lua_succeeds() {
        use std::os::windows::fs::OpenOptionsExt;

        let addons = unique_temp_dir("toc_fail_after_lua");
        let addon_dir = addons.join(ADDON_DIR_NAME);
        fs::create_dir_all(&addon_dir).unwrap();

        let old_toc = EMBEDDED_TOC.replace(&bundled_version(), "1.0.1");
        let toc_path = addon_dir.join(TOC_FILE_NAME);
        let lua_path = addon_dir.join(LUA_FILE_NAME);
        fs::write(&toc_path, &old_toc).unwrap();
        fs::write(&lua_path, "-- old lua\n").unwrap();

        let lock = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .share_mode(0)
            .open(&toc_path)
            .expect("lock .toc");

        let err = install_to(&addons).expect_err("install_to must fail when .toc is locked");
        assert!(err.contains(TOC_FILE_NAME), "unexpected err: {err}");
        drop(lock);

        // .lua updated, .toc still old -> detect_status still reports UpdateAvailable so retry recovers.
        assert_eq!(
            detect_status(&addons),
            BridgeStatus::UpdateAvailable {
                installed: "1.0.1".to_string(),
                bundled: bundled_version(),
            }
        );
        install_to(&addons).expect("retry after unlocking .toc should succeed");
        assert_eq!(
            detect_status(&addons),
            BridgeStatus::Installed {
                version: bundled_version()
            }
        );

        cleanup_temp_addons(&addons);
    }

    #[test]
    fn bridge_installer_handles_oversized_toc_and_lua_without_oom() {
        let addons = unique_temp_dir("oversized_addon");
        let addon_dir = addons.join(ADDON_DIR_NAME);
        fs::create_dir_all(&addon_dir).unwrap();

        let huge = vec![b'#'; (MAX_ADDON_FILE_BYTES as usize) + 64];
        fs::write(addon_dir.join(TOC_FILE_NAME), &huge).unwrap();
        fs::write(addon_dir.join(LUA_FILE_NAME), &huge).unwrap();

        assert_eq!(
            detect_status(&addons),
            BridgeStatus::UpdateAvailable {
                installed: "unknown".to_string(),
                bundled: bundled_version(),
            }
        );
        install_to(&addons).expect("install_to should cleanly replace oversized addon files");
        assert_eq!(
            detect_status(&addons),
            BridgeStatus::Installed {
                version: bundled_version()
            }
        );

        cleanup_temp_addons(&addons);
    }

    #[test]
    fn macos_wow_candidates_include_system_and_user_applications() {
        let candidates = wow_install_candidates_macos(Some(OsStr::new("/Users/player")));
        assert_eq!(
            candidates,
            vec![
                PathBuf::from("/Applications/World of Warcraft"),
                PathBuf::from("/Users/player")
                    .join("Applications")
                    .join("World of Warcraft"),
            ]
        );
        assert_eq!(
            wow_retail_addons_dir(&candidates[1]),
            PathBuf::from("/Users/player")
                .join("Applications")
                .join("World of Warcraft")
                .join("_retail_")
                .join("Interface")
                .join("AddOns")
        );
        assert_eq!(
            wow_install_candidates_macos(None),
            vec![PathBuf::from("/Applications/World of Warcraft")]
        );
    }

    #[test]
    fn windows_wow_candidates_include_standard_paths() {
        let candidates = wow_install_candidates_windows();
        assert!(candidates.contains(&PathBuf::from(r"C:\Program Files (x86)\World of Warcraft")));
        assert!(candidates.contains(&PathBuf::from(r"C:\Program Files\World of Warcraft")));
        assert!(candidates.contains(&PathBuf::from(r"D:\Blizzard\World of Warcraft")));
    }

    #[test]
    fn normalize_addons_choice_handles_all_wow_folder_levels() {
        let expected_win = PathBuf::from(r"D:\Blizzard\World of Warcraft")
            .join("_retail_")
            .join("Interface")
            .join("AddOns");
        assert_eq!(
            normalize_addons_choice(Path::new(r"D:\Blizzard\World of Warcraft")),
            expected_win
        );
        assert_eq!(
            normalize_addons_choice(
                &PathBuf::from(r"D:\Blizzard\World of Warcraft").join("_retail_")
            ),
            expected_win
        );
        assert_eq!(
            normalize_addons_choice(
                &PathBuf::from(r"D:\Blizzard\World of Warcraft")
                    .join("_retail_")
                    .join("Interface")
            ),
            expected_win
        );
        assert_eq!(normalize_addons_choice(&expected_win), expected_win);
        assert_eq!(
            normalize_addons_choice(&expected_win.join("NemBlitzBridge")),
            expected_win
        );

        let expected_ptr = PathBuf::from("/Applications/World of Warcraft")
            .join("_ptr_")
            .join("Interface")
            .join("AddOns");
        assert_eq!(
            normalize_addons_choice(
                &PathBuf::from("/Applications/World of Warcraft").join("_ptr_")
            ),
            expected_ptr
        );

        let expected_mac = PathBuf::from("/Applications/World of Warcraft")
            .join("_retail_")
            .join("Interface")
            .join("AddOns");
        assert_eq!(
            normalize_addons_choice(Path::new("/Applications/World of Warcraft")),
            expected_mac
        );
        assert_eq!(
            normalize_addons_choice(&expected_mac.join("nemblitzbridge")),
            expected_mac
        );
    }

    #[test]
    fn detect_wow_retail_addons_dir_prefers_existing_addons_over_bare_retail() {
        let base = std::env::temp_dir().join(format!(
            "nbc_bridge_detect_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let root_a = base.join("WoW_A");
        let root_b = base.join("WoW_B");
        std::fs::create_dir_all(root_a.join("_retail_")).unwrap();
        let b_addons = wow_retail_addons_dir(&root_b);
        std::fs::create_dir_all(&b_addons).unwrap();

        let detected = detect_wow_retail_addons_dir_from(&[root_a.clone(), root_b.clone()]);
        assert_eq!(detected, Some(b_addons));

        let detected_bare = detect_wow_retail_addons_dir_from(std::slice::from_ref(&root_a));
        assert_eq!(detected_bare, Some(wow_retail_addons_dir(&root_a)));

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn is_valid_wow_addons_dir_requires_existing_flavor_folder() {
        let base = std::env::temp_dir().join(format!(
            "nbc_bridge_valid_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&base).unwrap();

        assert!(!is_valid_wow_addons_dir(&base));
        assert!(!is_valid_wow_addons_dir(&normalize_addons_choice(&base)));

        let wow_root = base.join("WoW");
        std::fs::create_dir_all(wow_root.join("_retail_")).unwrap();
        assert!(is_valid_wow_addons_dir(&wow_retail_addons_dir(&wow_root)));

        std::fs::create_dir_all(wow_root.join("_ptr_")).unwrap();
        assert!(is_valid_wow_addons_dir(
            &wow_root.join("_ptr_").join("Interface").join("AddOns")
        ));

        let custom_root = base.join("CustomWoW");
        std::fs::create_dir_all(custom_root.join("Interface")).unwrap();
        assert!(is_valid_wow_addons_dir(
            &custom_root.join("Interface").join("AddOns")
        ));

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn controller_valid_saved_path_validates_off_thread_and_skips_drive_scan() {
        use std::sync::Arc;
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::time::{Duration, Instant};

        let addons = unique_temp_dir("ctrl_fast");
        let probed = Arc::new(AtomicBool::new(false));
        let probed_t = Arc::clone(&probed);
        let woke = Arc::new(AtomicBool::new(false));
        let woke_t = Arc::clone(&woke);

        let mut ctrl = BridgeController::new_with_deps(
            Some(addons.clone()),
            false,
            move || {
                probed_t.store(true, Ordering::Release);
                None
            },
            move || woke_t.store(true, Ordering::Release),
            Box::new(|_| None),
        );

        assert!(
            ctrl.is_detecting(),
            "saved path validation must run off the UI thread at startup"
        );
        assert!(
            !ctrl.drawer_open(),
            "drawer waits for off-thread validation before auto-opening"
        );

        let deadline = Instant::now() + Duration::from_secs(2);
        while ctrl.is_detecting() && Instant::now() < deadline {
            ctrl.poll();
            std::thread::sleep(Duration::from_millis(5));
        }

        assert!(!ctrl.is_detecting());
        assert!(
            woke.load(Ordering::Acquire),
            "background validation must wake UI"
        );
        assert!(
            !probed.load(Ordering::Acquire),
            "valid saved path must skip fallback multi-drive probing"
        );
        assert_eq!(ctrl.active_addons_dir(), Some(addons.as_path()));
        assert_eq!(ctrl.status(), &BridgeStatus::NotInstalled);
        assert!(
            ctrl.drawer_open(),
            "first-run NotInstalled opens drawer after off-thread validation"
        );

        cleanup_temp_addons(&addons);
    }

    #[test]
    fn controller_cold_start_and_unplugged_drive_probe_off_thread_and_auto_open_drawer() {
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::sync::{Arc, Mutex};
        use std::time::{Duration, Instant};

        let base = std::env::temp_dir().join(format!(
            "nbc_bridge_ctrl_bg_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let detected_root = base.join("DetectedWoW");
        let detected_addons = wow_retail_addons_dir(&detected_root);
        fs::create_dir_all(&detected_addons).unwrap();

        let unplugged_addons = base
            .join("ExternalDriveWoW")
            .join("_retail_")
            .join("Interface")
            .join("AddOns");

        let test_tid = std::thread::current().id();
        let probe_tid = Arc::new(Mutex::new(None));
        let probe_tid_t = Arc::clone(&probe_tid);
        let woke = Arc::new(AtomicBool::new(false));
        let woke_t = Arc::clone(&woke);
        let detected_clone = detected_addons.clone();

        let mut ctrl = BridgeController::new_with_deps(
            Some(unplugged_addons.clone()),
            false,
            move || {
                *probe_tid_t.lock().unwrap() = Some(std::thread::current().id());
                Some(detected_clone)
            },
            move || woke_t.store(true, Ordering::Release),
            Box::new(|_| None),
        );

        assert!(
            ctrl.is_detecting(),
            "unplugged saved path must probe in background"
        );
        assert!(
            !ctrl.drawer_open(),
            "drawer waits for background detection before auto-opening"
        );
        assert_eq!(
            ctrl.prefs_addons_dir(),
            Some(unplugged_addons.clone()),
            "unplugged saved path must remain preserved for prefs saves"
        );

        let deadline = Instant::now() + Duration::from_secs(2);
        while ctrl.is_detecting() && Instant::now() < deadline {
            ctrl.poll();
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(!ctrl.is_detecting());
        let observed_tid = *probe_tid.lock().unwrap();
        assert!(
            observed_tid.is_some(),
            "background probe must invoke detect closure"
        );
        assert_ne!(
            observed_tid,
            Some(test_tid),
            "startup probe must execute off the calling UI thread"
        );
        assert!(
            woke.load(Ordering::Acquire),
            "background probe must trigger wake callback"
        );
        assert_eq!(ctrl.active_addons_dir(), Some(detected_addons.as_path()));
        assert_eq!(ctrl.status(), &BridgeStatus::NotInstalled);
        assert!(
            ctrl.drawer_open(),
            "first-run drawer must auto-open after detection finishes"
        );
        assert_eq!(ctrl.prefs_addons_dir(), Some(unplugged_addons.clone()));

        // Once the external drive reconnects, refresh_status re-activates saved_addons_dir.
        fs::create_dir_all(unplugged_addons.parent().unwrap().parent().unwrap()).unwrap();
        ctrl.refresh_status();
        assert_eq!(ctrl.active_addons_dir(), Some(unplugged_addons.as_path()));

        // When background detection finds an already-installed up-to-date addon, drawer stays closed.
        install_to(&detected_addons).unwrap();
        let detected_clone2 = detected_addons.clone();
        let probe_tid2 = Arc::new(Mutex::new(None));
        let probe_tid2_t = Arc::clone(&probe_tid2);
        let mut ctrl_installed = BridgeController::new_with_deps(
            None,
            false,
            move || {
                *probe_tid2_t.lock().unwrap() = Some(std::thread::current().id());
                Some(detected_clone2)
            },
            || {},
            Box::new(|_| None),
        );
        let deadline = Instant::now() + Duration::from_secs(2);
        while ctrl_installed.is_detecting() && Instant::now() < deadline {
            ctrl_installed.poll();
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_ne!(
            *probe_tid2.lock().unwrap(),
            Some(test_tid),
            "cold-start probe must execute off the calling UI thread"
        );
        assert_eq!(
            ctrl_installed.status(),
            &BridgeStatus::Installed {
                version: bundled_version()
            }
        );
        assert!(
            !ctrl_installed.drawer_open(),
            "already-installed addon must not auto-open the drawer"
        );

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn controller_browse_and_install_flows_via_injected_folder_picker() {
        use std::cell::RefCell;
        use std::rc::Rc;

        let base = std::env::temp_dir().join(format!(
            "nbc_bridge_ctrl_picker_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let invalid_dir = base.join("NotWoW");
        fs::create_dir_all(&invalid_dir).unwrap();
        let valid_root = base.join("GoodWoW");
        let valid_addons = wow_retail_addons_dir(&valid_root);
        fs::create_dir_all(&valid_addons).unwrap();

        let next_pick: Rc<RefCell<Option<PathBuf>>> = Rc::new(RefCell::new(None));
        let next_pick_cb = Rc::clone(&next_pick);

        let mut ctrl = BridgeController::new_with_deps(
            None,
            false,
            || None,
            || {},
            Box::new(move |_| next_pick_cb.borrow().clone()),
        );
        // Settle background probe (returns None).
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
        while ctrl.is_detecting() && std::time::Instant::now() < deadline {
            ctrl.poll();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(ctrl.drawer_open());

        // 1. Cancel picker -> no-op.
        *next_pick.borrow_mut() = None;
        assert!(!ctrl.browse_folder());
        assert!(ctrl.notice().is_none());

        // 2. Pick invalid folder -> error notice, prefs unchanged.
        *next_pick.borrow_mut() = Some(normalize_addons_choice(&invalid_dir));
        assert!(!ctrl.browse_folder());
        assert!(matches!(ctrl.notice(), Some(BridgeNotice::Error(_))));
        assert!(ctrl.active_addons_dir().is_none());

        // 3. Install directly when no folder is known yet -> invokes picker, saves valid path, installs!
        *next_pick.borrow_mut() = Some(valid_addons.clone());
        assert!(ctrl.install());
        assert_eq!(ctrl.active_addons_dir(), Some(valid_addons.as_path()));
        assert_eq!(ctrl.prefs_addons_dir(), Some(valid_addons.clone()));
        assert_eq!(
            ctrl.status(),
            &BridgeStatus::Installed {
                version: bundled_version()
            }
        );
        assert_eq!(ctrl.notice(), Some(&BridgeNotice::Installed));
        assert!(ctrl.banner_dismissed());

        // 4. Dismiss drawer when already dismissed returns prefs_dirty = false.
        assert!(!ctrl.dismiss_drawer());
        assert!(!ctrl.drawer_open());

        let _ = fs::remove_dir_all(&base);
    }
}
