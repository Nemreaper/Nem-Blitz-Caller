//! Cross-platform paths, system font candidates, and OS conventions (Windows & macOS).

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

pub const APP_DIR_NAME: &str = "NemBlitzCaller";
pub const PREFS_FILE_NAME: &str = "prefs.txt";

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
        let detected_bare = detect_wow_retail_addons_dir_from(&[root_a.clone()]);
        assert_eq!(detected_bare, Some(wow_retail_addons_dir(&root_a)));

        let _ = std::fs::remove_dir_all(&base);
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
}
