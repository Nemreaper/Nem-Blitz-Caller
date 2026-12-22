//! Embedded one-click installer and updater for the `NemBlitzBridge` WoW addon.

use std::fs;
use std::path::{Path, PathBuf};

use crate::platform;

pub const ADDON_DIR_NAME: &str = "NemBlitzBridge";
pub const TOC_FILE_NAME: &str = "NemBlitzBridge.toc";
pub const LUA_FILE_NAME: &str = "NemBlitzBridge.lua";

/// Canonical embedded addon files sourced directly from `addon/NemBlitzBridge/`.
pub const EMBEDDED_TOC: &str = include_str!("../addon/NemBlitzBridge/NemBlitzBridge.toc");
pub const EMBEDDED_LUA: &str = include_str!("../addon/NemBlitzBridge/NemBlitzBridge.lua");

/// Ordered for safe publish: runtime payload files first, versioned `.toc` last so a failed
/// payload write never leaves a newer `.toc` paired with stale Lua bytes.
pub const EMBEDDED_FILES: &[(&str, &str)] = &[
    (LUA_FILE_NAME, EMBEDDED_LUA),
    (TOC_FILE_NAME, EMBEDDED_TOC),
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BridgeStatus {
    NotInstalled,
    Installed { version: String },
    UpdateAvailable { installed: String, bundled: String },
    Newer { installed: String, bundled: String },
}

/// Extracts the `## Version:` metadata value from a WoW `.toc` file.
pub fn parse_toc_version(toc: &str) -> Option<String> {
    for line in toc.lines() {
        let trimmed = line.trim_start_matches('\u{feff}').trim();
        let Some(rest) = trimmed.strip_prefix("##") else { continue };
        let Some((key, val)) = rest.trim().split_once(':') else { continue };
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

fn parse_numeric_version(v: &str) -> Option<Vec<u32>> {
    let core = v.trim().trim_start_matches('v').split(['-', '+']).next()?;
    let mut parts = Vec::new();
    for seg in core.split('.') {
        parts.push(seg.parse::<u32>().ok()?);
    }
    (!parts.is_empty()).then_some(parts)
}

fn is_update_needed(installed: &str, bundled: &str) -> bool {
    if installed == bundled {
        return false;
    }
    match (parse_numeric_version(installed), parse_numeric_version(bundled)) {
        (Some(mut a), Some(mut b)) => {
            let len = a.len().max(b.len());
            a.resize(len, 0);
            b.resize(len, 0);
            a < b
        }
        _ => true,
    }
}

fn is_same_version(installed: &str, bundled: &str) -> bool {
    if installed == bundled {
        return true;
    }
    match (parse_numeric_version(installed), parse_numeric_version(bundled)) {
        (Some(mut a), Some(mut b)) => {
            let len = a.len().max(b.len());
            a.resize(len, 0);
            b.resize(len, 0);
            a == b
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

fn payloads_match_bundled(target_dir: &Path) -> bool {
    EMBEDDED_FILES
        .iter()
        .filter(|(name, _)| *name != TOC_FILE_NAME)
        .all(|(file_name, expected)| {
            fs::read(target_dir.join(file_name))
                .map(|bytes| eq_ignoring_cr(&bytes, expected.as_bytes()))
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

/// Atomically installs or updates all embedded `NemBlitzBridge` files into
/// `<addons_dir>/NemBlitzBridge/`. Validates that `addons_dir` targets an
/// existing WoW flavor directory and refuses to downgrade a newer installed
/// addon. Publishes non-`.toc` runtime files first and the versioned `.toc`
/// last so a failed payload write never leaves a mixed-version install.
/// Returns the installed bundled version.
pub fn install_to(addons_dir: &Path) -> Result<String, String> {
    if !platform::is_valid_wow_addons_dir(addons_dir) {
        return Err(
            "Not a valid World of Warcraft AddOns folder. Select your World of Warcraft or _retail_/Interface/AddOns folder."
                .to_string(),
        );
    }
    if let BridgeStatus::Newer { installed, bundled } = detect_status(addons_dir) {
        return Err(format!(
            "Installed NemBlitzBridge v{installed} is newer than bundled v{bundled}; refusing to downgrade."
        ));
    }

    let target_dir = addons_dir.join(ADDON_DIR_NAME);
    fs::create_dir_all(&target_dir)
        .map_err(|e| format!("Failed to create {}: {e}", target_dir.display()))?;

    for (file_name, contents) in EMBEDDED_FILES.iter().filter(|(name, _)| *name != TOC_FILE_NAME) {
        platform::write_file_atomic(&target_dir, file_name, contents.as_bytes())?;
    }
    for (file_name, contents) in EMBEDDED_FILES.iter().filter(|(name, _)| *name == TOC_FILE_NAME) {
        platform::write_file_atomic(&target_dir, file_name, contents.as_bytes())?;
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
    dialog.pick_folder().map(|p| platform::normalize_addons_choice(&p))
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
        let addons = platform::wow_retail_addons_dir(&root);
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
        assert_eq!(EMBEDDED_FILES.len(), 2);
        assert_eq!(EMBEDDED_FILES.last().map(|(name, _)| *name), Some(TOC_FILE_NAME));
        assert!(EMBEDDED_TOC.contains("## Interface:"));
        assert!(EMBEDDED_TOC.contains("NemBlitzBridge.lua"));
        assert!(EMBEDDED_LUA.contains(r#"local PREFIX = "NBC1""#));
        let ver = parse_toc_version(EMBEDDED_TOC).expect("bundled .toc must declare ## Version:");
        assert_eq!(ver, "1.0.1");
        assert_eq!(bundled_version(), "1.0.1");
    }

    #[test]
    fn parse_toc_version_handles_bom_case_and_missing_field() {
        assert_eq!(parse_toc_version("\u{feff}## Version: 1.2.3\n"), Some("1.2.3".to_string()));
        assert_eq!(parse_toc_version("## version : 2.0.1 \r\n"), Some("2.0.1".to_string()));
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
            BridgeStatus::Installed { version: bundled_version() }
        );
        let addon_dir = addons.join(ADDON_DIR_NAME);
        assert_eq!(fs::read_to_string(addon_dir.join(TOC_FILE_NAME)).unwrap(), EMBEDDED_TOC);
        assert_eq!(fs::read_to_string(addon_dir.join(LUA_FILE_NAME)).unwrap(), EMBEDDED_LUA);
        for entry in fs::read_dir(&addon_dir).unwrap() {
            let name = entry.unwrap().file_name().to_string_lossy().into_owned();
            assert!(!name.contains(".tmp."), "unexpected temp file left behind: {name}");
        }

        // 3. Older .toc -> UpdateAvailable, and re-running install_to updates atomically
        let old_toc = EMBEDDED_TOC.replace(&bundled_version(), "1.0.0");
        fs::write(addon_dir.join(TOC_FILE_NAME), old_toc).unwrap();
        assert_eq!(
            detect_status(&addons),
            BridgeStatus::UpdateAvailable {
                installed: "1.0.0".to_string(),
                bundled: bundled_version(),
            }
        );
        install_to(&addons).expect("update should succeed");
        assert_eq!(
            detect_status(&addons),
            BridgeStatus::Installed { version: bundled_version() }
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
            let ver = install_to(&addons)
                .unwrap_or_else(|e| panic!("install attempt {i} failed: {e}"));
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
                assert!(!name.contains(".tmp."), "unexpected temp file left behind: {name}");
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

        let old_toc = EMBEDDED_TOC.replace(&bundled_version(), "1.0.0");
        let old_lua = "-- old 1.0.0 NemBlitzBridge lua\n";
        let toc_path = addon_dir.join(TOC_FILE_NAME);
        let lua_path = addon_dir.join(LUA_FILE_NAME);
        fs::write(&toc_path, &old_toc).unwrap();
        fs::write(&lua_path, old_lua).unwrap();

        assert_eq!(
            detect_status(&addons),
            BridgeStatus::UpdateAvailable {
                installed: "1.0.0".to_string(),
                bundled: bundled_version(),
            }
        );

        let lock = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .share_mode(0)
            .open(&lua_path)
            .expect("should lock existing lua file");

        let err = install_to(&addons)
            .expect_err("install_to must fail while lua is exclusively locked");
        assert!(
            err.contains(LUA_FILE_NAME),
            "error should reference locked lua file, got: {err}"
        );

        assert_eq!(fs::read_to_string(&toc_path).unwrap(), old_toc);
        assert_eq!(
            parse_toc_version(&fs::read_to_string(&toc_path).unwrap()),
            Some("1.0.0".to_string())
        );
        assert_eq!(
            detect_status(&addons),
            BridgeStatus::UpdateAvailable {
                installed: "1.0.0".to_string(),
                bundled: bundled_version(),
            }
        );
        for entry in fs::read_dir(&addon_dir).unwrap() {
            let name = entry.unwrap().file_name().to_string_lossy().into_owned();
            assert!(!name.contains(".tmp."), "unexpected temp file left behind: {name}");
        }

        drop(lock);
        assert_eq!(fs::read_to_string(&lua_path).unwrap(), old_lua);

        let ver = install_to(&addons).expect("retry after dropping lock should succeed");
        assert_eq!(ver, "1.0.1");
        assert_eq!(fs::read_to_string(&toc_path).unwrap(), EMBEDDED_TOC);
        assert_eq!(fs::read_to_string(&lua_path).unwrap(), EMBEDDED_LUA);
        assert_eq!(
            detect_status(&addons),
            BridgeStatus::Installed {
                version: "1.0.1".to_string(),
            }
        );
        for entry in fs::read_dir(&addon_dir).unwrap() {
            let name = entry.unwrap().file_name().to_string_lossy().into_owned();
            assert!(!name.contains(".tmp."), "unexpected temp file left behind: {name}");
        }

        cleanup_temp_addons(&addons);
    }

    #[test]
    fn same_version_toc_with_stale_lua_reports_update_available() {
        let addons = unique_temp_dir("same_ver_stale_lua");
        let addon_dir = addons.join(ADDON_DIR_NAME);
        fs::create_dir_all(&addon_dir).unwrap();

        fs::write(addon_dir.join(TOC_FILE_NAME), EMBEDDED_TOC).unwrap();
        fs::write(addon_dir.join(LUA_FILE_NAME), "-- stale 1.0.1 NemBlitzBridge lua\n").unwrap();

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

        let stale_lua = "-- stale locked 1.0.1 NemBlitzBridge lua\n";
        let toc_path = addon_dir.join(TOC_FILE_NAME);
        let lua_path = addon_dir.join(LUA_FILE_NAME);
        fs::write(&toc_path, EMBEDDED_TOC).unwrap();
        fs::write(&lua_path, stale_lua).unwrap();

        assert_eq!(
            detect_status(&addons),
            BridgeStatus::UpdateAvailable {
                installed: "1.0.1".to_string(),
                bundled: "1.0.1".to_string(),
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
                installed: "1.0.1".to_string(),
                bundled: "1.0.1".to_string(),
            }
        );
        for entry in fs::read_dir(&addon_dir).unwrap() {
            let name = entry.unwrap().file_name().to_string_lossy().into_owned();
            assert!(!name.contains(".tmp."), "unexpected temp file left behind: {name}");
        }

        drop(lock);
        assert_eq!(fs::read_to_string(&lua_path).unwrap(), stale_lua);

        let ver = install_to(&addons).expect("retry after dropping lock should succeed");
        assert_eq!(ver, "1.0.1");
        assert_eq!(fs::read_to_string(&toc_path).unwrap(), EMBEDDED_TOC);
        assert_eq!(fs::read_to_string(&lua_path).unwrap(), EMBEDDED_LUA);
        assert_eq!(
            detect_status(&addons),
            BridgeStatus::Installed {
                version: "1.0.1".to_string(),
            }
        );
        for entry in fs::read_dir(&addon_dir).unwrap() {
            let name = entry.unwrap().file_name().to_string_lossy().into_owned();
            assert!(!name.contains(".tmp."), "unexpected temp file left behind: {name}");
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
        let normalized = platform::normalize_addons_choice(&empty);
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
        assert!(err.contains("9.9.9"), "error should mention newer installed version: {err}");
        assert_eq!(fs::read_to_string(&toc_path).unwrap(), newer_toc);
        assert_eq!(fs::read_to_string(&lua_path).unwrap(), newer_lua);

        cleanup_temp_addons(&addons);
    }

    #[test]
    fn crlf_and_lf_lua_payloads_both_report_installed() {
        let addons = unique_temp_dir("eol_norm");
        let addon_dir = addons.join(ADDON_DIR_NAME);
        fs::create_dir_all(&addon_dir).unwrap();

        let lf_lua = EMBEDDED_LUA.replace("\r\n", "\n");
        let crlf_lua = lf_lua.replace('\n', "\r\n");
        assert_ne!(lf_lua.as_bytes(), crlf_lua.as_bytes());

        fs::write(addon_dir.join(TOC_FILE_NAME), EMBEDDED_TOC).unwrap();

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
}
