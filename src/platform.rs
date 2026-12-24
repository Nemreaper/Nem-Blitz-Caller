//! Cross-platform paths, system font candidates, and OS conventions (Windows & macOS).

use std::ffi::OsStr;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

pub const APP_DIR_NAME: &str = "NemBlitzCaller";
pub const PREFS_FILE_NAME: &str = "prefs.txt";

static TMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Display label for the primary command modifier (`Cmd` on macOS, `Ctrl` elsewhere).
pub const CMD_KEY_LABEL: &str = if cfg!(target_os = "macos") { "Cmd" } else { "Ctrl" };

fn non_empty_os(val: Option<&OsStr>) -> Option<&OsStr> {
    val.filter(|v| !v.is_empty())
}

/// Resolves the Windows persistent app data directory: `%LOCALAPPDATA%\NemBlitzCaller`.
#[allow(dead_code)]
pub fn app_data_dir_windows(local_app_data: Option<&OsStr>) -> Option<PathBuf> {
    let base = non_empty_os(local_app_data)?;
    Some(PathBuf::from(base).join(APP_DIR_NAME))
}

/// Resolves the macOS persistent app data directory: `~/Library/Application Support/NemBlitzCaller`.
/// Never falls back to `/tmp` or a relative working directory.
#[allow(dead_code)]
pub fn app_data_dir_macos(home: Option<&OsStr>) -> Option<PathBuf> {
    let home = non_empty_os(home)?;
    Some(PathBuf::from(home).join("Library").join("Application Support").join(APP_DIR_NAME))
}

/// Resolves the XDG/Unix persistent app data directory without falling back to `/tmp` or CWD.
#[allow(dead_code)]
pub fn app_data_dir_unix(xdg_config_home: Option<&OsStr>, home: Option<&OsStr>) -> Option<PathBuf> {
    if let Some(xdg) = non_empty_os(xdg_config_home) {
        return Some(PathBuf::from(xdg).join(APP_DIR_NAME));
    }
    let home = non_empty_os(home)?;
    Some(PathBuf::from(home).join(".config").join(APP_DIR_NAME))
}

/// Persistent per-user data directory for the active OS.
pub fn app_data_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        app_data_dir_windows(std::env::var_os("LOCALAPPDATA").as_deref())
    }
    #[cfg(target_os = "macos")]
    {
        app_data_dir_macos(std::env::var_os("HOME").as_deref())
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        app_data_dir_unix(
            std::env::var_os("XDG_CONFIG_HOME").as_deref(),
            std::env::var_os("HOME").as_deref(),
        )
    }
}

/// Full path to `prefs.txt` inside the persistent per-user data directory.
pub fn prefs_path() -> Option<PathBuf> {
    app_data_dir().map(|dir| dir.join(PREFS_FILE_NAME))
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
        paths.push(PathBuf::from(home).join("Applications").join("World of Warcraft"));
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
#[allow(dead_code)]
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

/// Resolves startup `(active_custom_addons_dir, detected_addons_dir)`.
/// Keeps `saved` and skips probing fixed drive paths when `saved` already passes validation;
/// otherwise falls back to `detect()` for the active session without requiring callers to erase
/// a temporarily unavailable saved path (e.g. an unplugged drive).
pub fn resolve_startup_addons_dirs<F>(
    saved: Option<PathBuf>,
    detect: F,
) -> (Option<PathBuf>, Option<PathBuf>)
where
    F: FnOnce() -> Option<PathBuf>,
{
    if let Some(dir) = saved
        && is_valid_wow_addons_dir(&dir)
    {
        return (Some(dir), None);
    }
    (None, detect())
}

#[cfg(windows)]
fn replace_file_atomic(tmp: &Path, dest: &Path) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;

    const MOVEFILE_REPLACE_EXISTING: u32 = 0x1;
    const MOVEFILE_WRITE_THROUGH: u32 = 0x8;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn MoveFileExW(
            lp_existing_file_name: *const u16,
            lp_new_file_name: *const u16,
            dw_flags: u32,
        ) -> i32;
    }

    let to_wide = |p: &Path| -> Vec<u16> {
        p.as_os_str().encode_wide().chain(std::iter::once(0)).collect()
    };
    let src = to_wide(tmp);
    let dst = to_wide(dest);

    let ok = unsafe {
        MoveFileExW(
            src.as_ptr(),
            dst.as_ptr(),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    };
    if ok != 0 {
        Ok(())
    } else {
        Err(std::io::Error::last_os_error())
    }
}

#[cfg(not(windows))]
fn replace_file_atomic(tmp: &Path, dest: &Path) -> std::io::Result<()> {
    fs::rename(tmp, dest)
}

/// Internal seam for `write_file_atomic` allowing tests to inject simulated I/O failures
/// (such as `ErrorKind::StorageFull`) without filling real disk space.
pub(crate) fn write_file_atomic_with<W, R>(
    target_dir: &Path,
    file_name: &str,
    contents: &[u8],
    write_tmp: W,
    replace: R,
) -> Result<(), String>
where
    W: FnOnce(&Path, &[u8]) -> std::io::Result<()>,
    R: FnOnce(&Path, &Path) -> std::io::Result<()>,
{
    let dest = target_dir.join(file_name);
    let seq = TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let tmp = target_dir.join(format!(".{file_name}.tmp.{}.{seq}", std::process::id()));

    if let Err(e) = write_tmp(&tmp, contents) {
        let _ = fs::remove_file(&tmp);
        return Err(format!("Failed to write {file_name}: {e}"));
    }

    if let Err(err) = replace(&tmp, &dest) {
        let _ = fs::remove_file(&tmp);
        return Err(format!("Failed to install {file_name}: {err}"));
    }
    Ok(())
}

/// Writes `contents` to a temporary sibling file, flushes it to disk, and atomically replaces
/// `target_dir/file_name`, leaving any existing file untouched on error.
pub fn write_file_atomic(target_dir: &Path, file_name: &str, contents: &[u8]) -> Result<(), String> {
    write_file_atomic_with(
        target_dir,
        file_name,
        contents,
        |tmp, data| {
            let mut f = File::create(tmp)?;
            f.write_all(data)?;
            f.sync_all()?;
            Ok(())
        },
        replace_file_atomic,
    )
}

#[cfg(windows)]
fn map_windows_clipboard_sequence(raw: u32) -> Option<u64> {
    (raw != 0).then_some(u64::from(raw))
}

/// Returns the OS clipboard change counter when supported (`GetClipboardSequenceNumber` on Windows,
/// `NSPasteboard.changeCount` on macOS), or `None` when unavailable.
#[cfg(windows)]
pub fn clipboard_sequence_number() -> Option<u64> {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetClipboardSequenceNumber() -> u32;
    }
    map_windows_clipboard_sequence(unsafe { GetClipboardSequenceNumber() })
}

/// Returns the OS clipboard change counter when supported (`GetClipboardSequenceNumber` on Windows,
/// `NSPasteboard.changeCount` on macOS), or `None` when unavailable.
#[cfg(target_os = "macos")]
pub fn clipboard_sequence_number() -> Option<u64> {
    use std::ffi::{c_char, c_void};

    #[link(name = "AppKit", kind = "framework")]
    #[link(name = "objc")]
    unsafe extern "C" {
        fn objc_getClass(name: *const c_char) -> *mut c_void;
        fn sel_registerName(name: *const c_char) -> *mut c_void;
        fn objc_msgSend();
    }

    unsafe {
        let cls = objc_getClass(c"NSPasteboard".as_ptr());
        if cls.is_null() {
            return None;
        }
        let sel_general = sel_registerName(c"generalPasteboard".as_ptr());
        let msg_ptr: unsafe extern "C" fn(*mut c_void, *mut c_void) -> *mut c_void =
            std::mem::transmute(objc_msgSend as *const ());
        let pb = msg_ptr(cls, sel_general);
        if pb.is_null() {
            return None;
        }
        let sel_count = sel_registerName(c"changeCount".as_ptr());
        let msg_int: unsafe extern "C" fn(*mut c_void, *mut c_void) -> isize =
            std::mem::transmute(objc_msgSend as *const ());
        Some(msg_int(pb, sel_count) as u64)
    }
}

/// Returns the OS clipboard change counter when supported (`GetClipboardSequenceNumber` on Windows,
/// `NSPasteboard.changeCount` on macOS), or `None` when unavailable.
#[cfg(not(any(windows, target_os = "macos")))]
pub fn clipboard_sequence_number() -> Option<u64> {
    None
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

/// Retail WTF directory (SavedVariables) for a given World of Warcraft install root.
#[allow(dead_code)]
pub fn wow_retail_wtf_dir(wow_root: &Path) -> PathBuf {
    wow_root.join("_retail_").join("WTF")
}

/// Retail Logs directory for a given World of Warcraft install root.
#[allow(dead_code)]
pub fn wow_retail_logs_dir(wow_root: &Path) -> PathBuf {
    wow_root.join("_retail_").join("Logs")
}

/// Ordered `(regular, bold)` system font candidates for Windows.
#[allow(dead_code)]
pub fn system_font_candidates_windows() -> (&'static [&'static str], &'static [&'static str]) {
    (&[r"C:\Windows\Fonts\segoeui.ttf"], &[r"C:\Windows\Fonts\seguisb.ttf"])
}

/// Ordered `(regular, bold)` system font candidates for macOS.
#[allow(dead_code)]
pub fn system_font_candidates_macos() -> (&'static [&'static str], &'static [&'static str]) {
    (
        &[
            "/System/Library/Fonts/SFNS.ttf",
            "/System/Library/Fonts/Supplemental/Arial.ttf",
        ],
        &["/System/Library/Fonts/Supplemental/Arial Bold.ttf"],
    )
}

/// Ordered `(regular, bold)` system font candidates for the active OS.
pub fn system_font_candidates() -> (&'static [&'static str], &'static [&'static str]) {
    #[cfg(windows)]
    {
        system_font_candidates_windows()
    }
    #[cfg(target_os = "macos")]
    {
        system_font_candidates_macos()
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        (&[], &[])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_app_data_dir_resolves_canonical_folder() {
        let dir = app_data_dir_windows(Some(OsStr::new(r"C:\Users\Player\AppData\Local"))).unwrap();
        assert_eq!(dir, PathBuf::from(r"C:\Users\Player\AppData\Local").join("NemBlitzCaller"));
        assert_eq!(app_data_dir_windows(None), None);
        assert_eq!(app_data_dir_windows(Some(OsStr::new(""))), None);
    }

    #[test]
    fn macos_app_data_dir_uses_application_support_and_never_tmp() {
        let dir = app_data_dir_macos(Some(OsStr::new("/Users/player"))).unwrap();
        assert_eq!(
            dir,
            PathBuf::from("/Users/player")
                .join("Library")
                .join("Application Support")
                .join("NemBlitzCaller")
        );
        assert_eq!(
            dir.join(PREFS_FILE_NAME),
            PathBuf::from("/Users/player")
                .join("Library")
                .join("Application Support")
                .join("NemBlitzCaller")
                .join("prefs.txt")
        );
        assert_eq!(app_data_dir_macos(None), None);
        assert_eq!(app_data_dir_macos(Some(OsStr::new(""))), None);
    }

    #[test]
    fn unix_app_data_dir_prefers_xdg_and_never_falls_back_to_tmp() {
        let xdg = app_data_dir_unix(
            Some(OsStr::new("/home/player/.xdg")),
            Some(OsStr::new("/home/player")),
        )
        .unwrap();
        assert_eq!(xdg, PathBuf::from("/home/player/.xdg").join("NemBlitzCaller"));

        let fallback = app_data_dir_unix(None, Some(OsStr::new("/home/player"))).unwrap();
        assert_eq!(
            fallback,
            PathBuf::from("/home/player").join(".config").join("NemBlitzCaller")
        );
        assert_eq!(app_data_dir_unix(None, None), None);
    }

    #[test]
    fn macos_wow_candidates_include_system_and_user_applications() {
        let candidates = wow_install_candidates_macos(Some(OsStr::new("/Users/player")));
        assert_eq!(
            candidates,
            vec![
                PathBuf::from("/Applications/World of Warcraft"),
                PathBuf::from("/Users/player").join("Applications").join("World of Warcraft"),
            ]
        );
        assert_eq!(
            wow_retail_wtf_dir(&candidates[0]),
            PathBuf::from("/Applications/World of Warcraft").join("_retail_").join("WTF")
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
            wow_retail_logs_dir(&candidates[0]),
            PathBuf::from("/Applications/World of Warcraft").join("_retail_").join("Logs")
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
            normalize_addons_choice(&PathBuf::from(r"D:\Blizzard\World of Warcraft").join("_retail_")),
            expected_win
        );
        assert_eq!(
            normalize_addons_choice(
                &PathBuf::from(r"D:\Blizzard\World of Warcraft").join("_retail_").join("Interface")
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
            normalize_addons_choice(&PathBuf::from("/Applications/World of Warcraft").join("_ptr_")),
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
            "nbc_platform_detect_{}_{}",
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

        // If only bare `_retail_` exists, still resolves its AddOns path.
        let detected_bare = detect_wow_retail_addons_dir_from(std::slice::from_ref(&root_a));
        assert_eq!(detected_bare, Some(wow_retail_addons_dir(&root_a)));

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn is_valid_wow_addons_dir_requires_existing_flavor_folder() {
        let base = std::env::temp_dir().join(format!(
            "nbc_platform_valid_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&base).unwrap();

        // Empty non-WoW directory and its normalized path must both fail.
        assert!(!is_valid_wow_addons_dir(&base));
        assert!(!is_valid_wow_addons_dir(&normalize_addons_choice(&base)));

        // Existing `_retail_` folder passes even before `Interface/AddOns` is created.
        let wow_root = base.join("WoW");
        std::fs::create_dir_all(wow_root.join("_retail_")).unwrap();
        assert!(is_valid_wow_addons_dir(&wow_retail_addons_dir(&wow_root)));

        // Existing `_ptr_` folder also passes.
        std::fs::create_dir_all(wow_root.join("_ptr_")).unwrap();
        assert!(is_valid_wow_addons_dir(
            &wow_root.join("_ptr_").join("Interface").join("AddOns")
        ));

        // Legacy/custom folder with an existing `Interface` dir passes.
        let custom_root = base.join("CustomWoW");
        std::fs::create_dir_all(custom_root.join("Interface")).unwrap();
        assert!(is_valid_wow_addons_dir(
            &custom_root.join("Interface").join("AddOns")
        ));

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn resolve_startup_addons_dirs_skips_probe_when_saved_valid_and_falls_back_when_stale() {
        let base = std::env::temp_dir().join(format!(
            "nbc_platform_startup_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let valid_root = base.join("ValidWoW");
        std::fs::create_dir_all(valid_root.join("_retail_")).unwrap();
        let valid_addons = wow_retail_addons_dir(&valid_root);

        let detected_root = base.join("DetectedWoW");
        std::fs::create_dir_all(detected_root.join("_retail_")).unwrap();
        let detected_addons = wow_retail_addons_dir(&detected_root);

        // Valid saved path skips auto-detection probe (B16).
        let mut probed = false;
        let (custom, detected) = resolve_startup_addons_dirs(Some(valid_addons.clone()), || {
            probed = true;
            Some(detected_addons.clone())
        });
        assert!(!probed, "valid saved path must skip drive probing");
        assert_eq!(custom, Some(valid_addons));
        assert_eq!(detected, None);

        // Stale saved path falls back to auto-detection (B5).
        let stale = base.join("MissingWoW").join("_retail_").join("Interface").join("AddOns");
        let mut probed_stale = false;
        let (custom, detected) = resolve_startup_addons_dirs(Some(stale), || {
            probed_stale = true;
            Some(detected_addons.clone())
        });
        assert!(probed_stale, "stale saved path must trigger auto-detection fallback");
        assert_eq!(custom, None);
        assert_eq!(detected, Some(detected_addons));

        let _ = std::fs::remove_dir_all(&base);
    }

    #[cfg(windows)]
    #[test]
    fn windows_clipboard_sequence_number_is_available() {
        assert_eq!(map_windows_clipboard_sequence(0), None);
        assert_eq!(map_windows_clipboard_sequence(42), Some(42));
        assert_eq!(map_windows_clipboard_sequence(u32::MAX), Some(u64::from(u32::MAX)));

        let seq = clipboard_sequence_number();
        if let Some(n) = seq {
            assert!(n > 0);
        }
        // Interactive Windows desktops return a non-zero sequence number; headless CI service
        // sessions without WINSTA_ACCESSCLIPBOARD legitimately return 0 (`None`).
        let is_ci = std::env::var_os("CI").is_some()
            || std::env::var_os("GITHUB_ACTIONS").is_some();
        if !is_ci {
            assert!(
                seq.is_some(),
                "GetClipboardSequenceNumber should return non-zero on interactive Windows desktop"
            );
        }
    }

    #[test]
    fn system_font_candidates_are_populated_for_windows_and_macos() {
        let (win_reg, win_bold) = system_font_candidates_windows();
        assert!(!win_reg.is_empty());
        assert!(!win_bold.is_empty());

        let (mac_reg, mac_bold) = system_font_candidates_macos();
        assert!(!mac_reg.is_empty());
        assert!(!mac_bold.is_empty());
    }

    #[test]
    fn write_file_atomic_with_handles_simulated_storage_full_and_cleans_tmp() {
        let dir = std::env::temp_dir().join(format!(
            "nbc_platform_storage_full_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        let dest = dir.join("prefs.txt");
        let original = b"on_top=1\nzoom=1.10\n";
        fs::write(&dest, original).unwrap();

        // 1. Simulated partial write followed by StorageFull during temp write.
        let err = write_file_atomic_with(
            &dir,
            "prefs.txt",
            b"on_top=0\nzoom=0.90\n",
            |tmp, data| {
                let mut f = File::create(tmp)?;
                f.write_all(&data[..4])?;
                Err(std::io::Error::new(
                    std::io::ErrorKind::StorageFull,
                    "simulated disk full during write",
                ))
            },
            replace_file_atomic,
        )
        .expect_err("simulated StorageFull must return Err");
        assert!(err.contains("prefs.txt"), "unexpected err: {err}");
        assert_eq!(fs::read(&dest).unwrap(), original, "existing file must remain untouched");
        for entry in fs::read_dir(&dir).unwrap() {
            let name = entry.unwrap().file_name().to_string_lossy().into_owned();
            assert!(!name.contains(".tmp."), "temp file must be cleaned up on write error: {name}");
        }

        // 2. Simulated StorageFull during atomic replace after temp file was written.
        let err = write_file_atomic_with(
            &dir,
            "prefs.txt",
            b"on_top=0\nzoom=0.90\n",
            |tmp, data| {
                let mut f = File::create(tmp)?;
                f.write_all(data)?;
                Ok(())
            },
            |_tmp, _dest| {
                Err(std::io::Error::new(
                    std::io::ErrorKind::StorageFull,
                    "simulated disk full during replace",
                ))
            },
        )
        .expect_err("simulated replace StorageFull must return Err");
        assert!(err.contains("prefs.txt"), "unexpected err: {err}");
        assert_eq!(fs::read(&dest).unwrap(), original, "existing file must remain untouched");
        for entry in fs::read_dir(&dir).unwrap() {
            let name = entry.unwrap().file_name().to_string_lossy().into_owned();
            assert!(!name.contains(".tmp."), "temp file must be cleaned up on replace error: {name}");
        }

        let _ = fs::remove_dir_all(&dir);
    }
}
