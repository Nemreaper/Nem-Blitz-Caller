//! Persistent user preferences (`prefs.txt`), corrupt-file backup-once recovery,
//! atomic saves, and 500ms debounced Match-view resize persistence.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::chat::Prefix;
use crate::platform;
use crate::session::{MAX_CUSTOM_QUICK, clean_custom_quick};
use crate::specs::SPEC_COUNT;

pub const MATCH_SIZE_SAVE_DEBOUNCE: Duration = Duration::from_millis(500);
pub const MATCH_MIN_W: f32 = 420.0;
pub const MATCH_MIN_H: f32 = 480.0;
pub const MATCH_DEFAULT_SIZE: [f32; 2] = [520.0, 680.0];
const MAX_PREFS_BYTES: u64 = 64 * 1024;

/// Lightweight persisted user settings (`%LOCALAPPDATA%\NemBlitzCaller\prefs.txt` on Windows,
/// `~/Library/Application Support/NemBlitzCaller/prefs.txt` on macOS).
#[derive(Clone, Debug, PartialEq)]
pub struct Prefs {
    pub on_top: bool,
    pub auto_watch: bool,
    pub prefix: Prefix,
    pub match_size: [f32; 2],
    pub zoom: f32,
    pub my_spec: Option<u8>,
    pub custom_quick: Vec<String>,
    pub addons_dir: Option<PathBuf>,
    pub bridge_banner_dismissed: bool,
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

pub fn clamp_match_size(sz: [f32; 2]) -> [f32; 2] {
    [
        sz[0].clamp(MATCH_MIN_W, 1200.0),
        sz[1].clamp(MATCH_MIN_H, 1200.0),
    ]
}

impl Prefs {
    pub fn parse_checked(raw: &str) -> (Self, bool) {
        let raw = raw.strip_prefix('\u{feff}').unwrap_or(raw);
        let mut prefs = Self::default();
        let mut had_error = false;
        let (mut mw, mut mh) = (prefs.match_size[0], prefs.match_size[1]);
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
                        mw = x.clamp(MATCH_MIN_W, 1200.0);
                    } else {
                        had_error = true;
                    }
                }
                "match_h" => {
                    if let Ok(y) = v.trim().parse::<f32>()
                        && y.is_finite()
                    {
                        mh = y.clamp(MATCH_MIN_H, 1200.0);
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
                    if let Ok(id) = v.trim().parse::<usize>()
                        && id < SPEC_COUNT
                    {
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
        prefs.match_size = [mw, mh];
        (prefs, had_error)
    }

    #[cfg(test)]
    pub fn parse(raw: &str) -> Self {
        Self::parse_checked(raw).0
    }

    pub fn serialize(&self) -> String {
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
            self.match_size[0],
            self.match_size[1],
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
    pub fn load_from_with_backup(path: &Path) -> (Self, bool) {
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
    pub fn load_from(path: &Path) -> Self {
        Self::load_from_with_backup(path).0
    }

    fn backup_prefs_file(
        dir: &Path,
        file_name: &str,
        path: &Path,
        kind: &str,
    ) -> Result<(), String> {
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

    pub fn save_to_with_backup(&self, path: &Path, backup_existing: bool) -> Result<(), String> {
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
    pub fn save_to(&self, path: &Path) -> Result<(), String> {
        self.save_to_with_backup(path, false)
    }
}

/// Self-contained preferences persistence controller owning file path, one-time corrupt backup
/// state, saved Match-view window size, and 500ms resize debouncing.
pub struct PrefsStore {
    path: Option<PathBuf>,
    backup_needed: bool,
    saved_match_size: [f32; 2],
    pending_match_size_save: Option<Instant>,
}

impl PrefsStore {
    /// Opens an explicit preferences file path, loading defaults safely and flagging corrupt
    /// files for one-time backup before the first overwrite.
    pub fn open(path: PathBuf) -> (Prefs, Self) {
        let (prefs, backup_needed) = Prefs::load_from_with_backup(&path);
        let store = Self {
            path: Some(path),
            backup_needed,
            saved_match_size: prefs.match_size,
            pending_match_size_save: None,
        };
        (prefs, store)
    }

    /// Opens the OS-default preferences location when `persist` is true, or returns an in-memory
    /// disabled store when `persist` is false (demo mode).
    pub fn open_default(persist: bool) -> (Prefs, Self) {
        if !persist {
            return (Prefs::default(), Self::disabled());
        }
        match platform::prefs_path() {
            Some(path) => Self::open(path),
            None => (Prefs::default(), Self::disabled()),
        }
    }

    /// In-memory no-op store (demo mode and non-persisting tests).
    pub fn disabled() -> Self {
        Self {
            path: None,
            backup_needed: false,
            saved_match_size: MATCH_DEFAULT_SIZE,
            pending_match_size_save: None,
        }
    }

    pub fn is_enabled(&self) -> bool {
        self.path.is_some()
    }

    pub fn match_size(&self) -> [f32; 2] {
        self.saved_match_size
    }

    pub fn set_match_size_immediate(&mut self, sz: [f32; 2]) -> [f32; 2] {
        let clamped = clamp_match_size(sz);
        self.saved_match_size = clamped;
        self.pending_match_size_save = None;
        clamped
    }

    pub fn save(&mut self, prefs: &Prefs) -> bool {
        let Some(path) = &self.path else {
            return false;
        };
        if prefs.save_to_with_backup(path, self.backup_needed).is_ok() {
            self.backup_needed = false;
            true
        } else {
            false
        }
    }

    pub fn schedule_match_size_save(&mut self, raw: [f32; 2], now: Instant) -> bool {
        let clamped = clamp_match_size(raw);
        if (clamped[0] - self.saved_match_size[0]).abs() > 4.0
            || (clamped[1] - self.saved_match_size[1]).abs() > 4.0
        {
            self.saved_match_size = clamped;
            self.pending_match_size_save = Some(now);
            true
        } else {
            false
        }
    }

    pub fn flush_pending_match_size_save(&mut self, now: Instant, prefs: &Prefs) -> bool {
        let Some(since) = self.pending_match_size_save else {
            return false;
        };
        if now.saturating_duration_since(since) >= MATCH_SIZE_SAVE_DEBOUNCE {
            self.pending_match_size_save = None;
            self.save(prefs);
            true
        } else {
            false
        }
    }

    /// Immediately persists any pending debounced match-size save (used on app shutdown).
    pub fn flush_pending_match_size_save_now(&mut self, prefs: &Prefs) -> bool {
        if self.pending_match_size_save.take().is_some() {
            self.save(prefs);
            true
        } else {
            false
        }
    }

    pub fn pending_save_remaining(&self, now: Instant) -> Option<Duration> {
        let since = self.pending_match_size_save?;
        let rem = MATCH_SIZE_SAVE_DEBOUNCE.saturating_sub(now.saturating_duration_since(since));
        Some(rem.max(Duration::from_millis(16)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::MAX_CUSTOM_QUICK_LEN;

    fn unique_temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "nbc_prefs_{tag}_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn prefs_round_trips_addons_dir_and_bridge_banner_dismissed() {
        let orig = Prefs {
            on_top: true,
            auto_watch: false,
            prefix: Prefix::Instance,
            match_size: [540.0, 700.0],
            zoom: 1.1,
            my_spec: Some(30),
            custom_quick: vec!["Peel healers".to_string()],
            addons_dir: Some(PathBuf::from(
                r"D:\Blizzard\World of Warcraft\_retail_\Interface\AddOns",
            )),
            bridge_banner_dismissed: true,
        };
        let serialized = orig.serialize();
        assert!(
            serialized
                .contains(r"addons_dir=D:\Blizzard\World of Warcraft\_retail_\Interface\AddOns")
        );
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
        let dir = unique_temp_dir("debounce");
        let path = dir.join("prefs.txt");
        let (mut prefs, mut store) = PrefsStore::open(path.clone());
        let t0 = Instant::now();

        assert!(store.schedule_match_size_save([600.0, 720.0], t0));
        prefs.match_size = store.match_size();
        assert!(!store.flush_pending_match_size_save(t0 + Duration::from_millis(300), &prefs));
        assert!(!path.exists());

        // Another drag tick at 300ms resets the 500ms window.
        assert!(store.schedule_match_size_save([640.0, 740.0], t0 + Duration::from_millis(300)));
        prefs.match_size = store.match_size();
        assert!(!store.flush_pending_match_size_save(t0 + Duration::from_millis(700), &prefs));
        assert!(
            store
                .pending_save_remaining(t0 + Duration::from_millis(700))
                .is_some()
        );

        // 500ms after the second change, the save flushes to disk.
        assert!(store.flush_pending_match_size_save(t0 + Duration::from_millis(800), &prefs));
        assert!(
            store
                .pending_save_remaining(t0 + Duration::from_millis(800))
                .is_none()
        );
        assert_eq!(store.match_size(), [640.0, 740.0]);
        assert_eq!(Prefs::load_from(&path).match_size, [640.0, 740.0]);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn flush_pending_match_size_save_now_writes_immediately() {
        let dir = unique_temp_dir("flush_now");
        let path = dir.join("prefs.txt");
        let (mut prefs, mut store) = PrefsStore::open(path.clone());

        let t0 = Instant::now();
        assert!(store.schedule_match_size_save([612.0, 734.0], t0));
        prefs.match_size = store.match_size();
        assert!(!path.exists());

        assert!(store.flush_pending_match_size_save_now(&prefs));
        assert!(store.pending_save_remaining(t0).is_none());
        let saved_raw = std::fs::read_to_string(&path).expect("flush_now must write prefs.txt");
        assert_eq!(Prefs::parse(&saved_raw).match_size, [612.0, 734.0]);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn prefs_atomic_save_preserves_existing_file_on_write_error() {
        let dir = unique_temp_dir("atomic");
        let prefs_path = dir.join("prefs.txt");

        let original = Prefs {
            on_top: true,
            zoom: 1.15,
            ..Prefs::default()
        };
        original
            .save_to(&prefs_path)
            .expect("initial atomic prefs save should succeed");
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
                assert!(
                    !name.contains(".tmp."),
                    "unexpected temp file left behind: {name}"
                );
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
    fn prefs_parse_handles_utf8_bom_out_of_range_and_unknown_version_keys() {
        let raw = "\u{feff}on_top=1\nauto_watch=0\nprefix=invalid_v99\nmatch_w=10\nmatch_h=99999\nzoom=-5.0\nmy_spec=99\nversion=99\nunknown_future_key=xyz\nquick_1=Call 1\nquick_2=Call 2\nquick_3=Call 3\nquick_4=Call 4\nquick_4=Call 5\n";
        let parsed = Prefs::parse(raw);
        assert!(
            parsed.on_top,
            "UTF-8 BOM must not break first key in prefs.txt"
        );
        assert!(!parsed.auto_watch);
        assert_eq!(parsed.prefix, Prefix::Bg);
        assert_eq!(parsed.match_size[0], MATCH_MIN_W);
        assert_eq!(parsed.match_size[1], 1200.0);
        assert_eq!(parsed.zoom, 0.9);
        assert_eq!(parsed.my_spec, None);
        assert_eq!(parsed.custom_quick.len(), MAX_CUSTOM_QUICK);
    }

    #[test]
    fn prefs_save_to_preserves_existing_file_on_readonly_target() {
        let dir = unique_temp_dir("readonly");
        let prefs_path = dir.join("prefs.txt");

        let original = Prefs {
            on_top: true,
            zoom: 1.10,
            ..Prefs::default()
        };
        original.save_to(&prefs_path).unwrap();
        let original_bytes = std::fs::read(&prefs_path).unwrap();

        let updated = Prefs {
            on_top: false,
            zoom: 0.95,
            ..Prefs::default()
        };

        #[cfg(windows)]
        {
            let mut perms = std::fs::metadata(&prefs_path).unwrap().permissions();
            perms.set_readonly(true);
            std::fs::set_permissions(&prefs_path, perms).unwrap();

            assert!(updated.save_to(&prefs_path).is_err());
            assert_eq!(std::fs::read(&prefs_path).unwrap(), original_bytes);
            for entry in std::fs::read_dir(&dir).unwrap() {
                let name = entry.unwrap().file_name().to_string_lossy().into_owned();
                assert!(
                    !name.contains(".tmp."),
                    "unexpected temp file left behind: {name}"
                );
            }

            let mut perms = std::fs::metadata(&prefs_path).unwrap().permissions();
            #[allow(clippy::permissions_set_readonly_false)]
            perms.set_readonly(false);
            std::fs::set_permissions(&prefs_path, perms).unwrap();
            updated
                .save_to(&prefs_path)
                .expect("retry after clearing readonly should succeed");
        }

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;

            std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o555)).unwrap();
            let res = updated.save_to(&prefs_path);
            let still_original = std::fs::read(&prefs_path).unwrap();
            std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();

            if res.is_err() {
                assert_eq!(still_original, original_bytes);
                for entry in std::fs::read_dir(&dir).unwrap() {
                    let name = entry.unwrap().file_name().to_string_lossy().into_owned();
                    assert!(
                        !name.contains(".tmp."),
                        "unexpected temp file left behind: {name}"
                    );
                }
            }
            updated
                .save_to(&prefs_path)
                .expect("retry after restoring dir permissions should succeed");
        }

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn prefs_load_from_handles_missing_empty_corrupt_binary_truncated_and_oversized() {
        let dir = unique_temp_dir("load_edge");
        let def = Prefs::default();

        // Missing file -> default
        assert_eq!(Prefs::load_from(&dir.join("missing.txt")), def);

        // Empty file -> default
        let empty = dir.join("empty.txt");
        std::fs::write(&empty, b"").unwrap();
        assert_eq!(Prefs::load_from(&empty), def);

        // Corrupt binary / invalid UTF-8 -> default
        let corrupt = dir.join("corrupt.txt");
        std::fs::write(&corrupt, [0xFF, 0xFE, 0x00, 0x80, 0xC3]).unwrap();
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
        let dir = unique_temp_dir("oversized_bak");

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
        assert!(
            backup_path.is_file(),
            "oversized backup file must be created"
        );
        assert_eq!(
            std::fs::read(&backup_path).unwrap(),
            oversized_payload.as_bytes(),
            "oversized backup must preserve original bytes intact"
        );
        assert_eq!(Prefs::load_from(&oversized_path), Prefs::default());

        let normal_dir = dir.join("normal");
        std::fs::create_dir_all(&normal_dir).unwrap();
        let normal_path = normal_dir.join("prefs.txt");
        let p1 = Prefs {
            on_top: true,
            ..Prefs::default()
        };
        p1.save_to(&normal_path).unwrap();
        let p2 = Prefs {
            on_top: false,
            ..Prefs::default()
        };
        p2.save_to(&normal_path).unwrap();
        assert!(
            !normal_dir.join("prefs.txt.oversized.bak").exists(),
            "normal prefs saves must not create .oversized.bak clutter"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn prefs_save_to_preserves_second_oversized_file_when_default_backup_exists() {
        let dir = unique_temp_dir("oversized_second");
        let prefs_path = dir.join("prefs.txt");

        let mut first_oversized = String::from("on_top=1\n#first\n");
        first_oversized.push_str(&"a".repeat((MAX_PREFS_BYTES as usize) + 128));
        std::fs::write(&prefs_path, first_oversized.as_bytes()).unwrap();
        Prefs::default()
            .save_to(&prefs_path)
            .expect("first oversized save should succeed");

        let default_bak = dir.join("prefs.txt.oversized.bak");
        assert_eq!(
            std::fs::read(&default_bak).unwrap(),
            first_oversized.as_bytes()
        );

        let mut second_oversized = String::from("on_top=0\n#second\n");
        second_oversized.push_str(&"b".repeat((MAX_PREFS_BYTES as usize) + 256));
        std::fs::write(&prefs_path, second_oversized.as_bytes()).unwrap();

        let updated = Prefs {
            on_top: true,
            zoom: 1.15,
            ..Prefs::default()
        };
        updated
            .save_to(&prefs_path)
            .expect("second oversized save should succeed with unique backup");

        assert_eq!(
            std::fs::read(&default_bak).unwrap(),
            first_oversized.as_bytes(),
            "original prefs.txt.oversized.bak must remain untouched"
        );

        let extra_backups: Vec<PathBuf> = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| {
                p != &prefs_path
                    && p != &default_bak
                    && p.file_name().and_then(|n| n.to_str()).is_some_and(|n| {
                        n.starts_with("prefs.txt.oversized.") && n.ends_with(".bak")
                    })
            })
            .collect();
        assert_eq!(extra_backups.len(), 1);
        assert_eq!(
            std::fs::read(&extra_backups[0]).unwrap(),
            second_oversized.as_bytes()
        );
        assert_eq!(Prefs::load_from(&prefs_path), updated);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn prefs_save_to_backs_up_oversized_file_when_default_backup_is_a_directory() {
        let dir = unique_temp_dir("oversized_dir");
        let prefs_path = dir.join("prefs.txt");

        let dir_obstacle = dir.join("prefs.txt.oversized.bak");
        std::fs::create_dir_all(&dir_obstacle).unwrap();

        let mut oversized_payload = String::from("on_top=1\n#dir_obstacle\n");
        oversized_payload.push_str(&"c".repeat((MAX_PREFS_BYTES as usize) + 300));
        std::fs::write(&prefs_path, oversized_payload.as_bytes()).unwrap();

        let updated = Prefs {
            on_top: true,
            zoom: 1.05,
            ..Prefs::default()
        };
        updated
            .save_to(&prefs_path)
            .expect("oversized save must succeed even if prefs.txt.oversized.bak is a directory");

        assert!(dir_obstacle.is_dir());
        let sibling_backups: Vec<PathBuf> = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| {
                p.is_file()
                    && p != &prefs_path
                    && p.file_name().and_then(|n| n.to_str()).is_some_and(|n| {
                        n.starts_with("prefs.txt.oversized.") && n.ends_with(".bak")
                    })
            })
            .collect();
        assert_eq!(sibling_backups.len(), 1);
        assert_eq!(
            std::fs::read(&sibling_backups[0]).unwrap(),
            oversized_payload.as_bytes()
        );
        assert_eq!(Prefs::load_from(&prefs_path), updated);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn prefs_save_to_normal_and_boundary_size_creates_zero_backups() {
        let dir = unique_temp_dir("normal_no_bak");
        let prefs_path = dir.join("prefs.txt");

        let boundary_payload = vec![b'x'; MAX_PREFS_BYTES as usize];
        std::fs::write(&prefs_path, &boundary_payload).unwrap();

        let p1 = Prefs {
            on_top: true,
            ..Prefs::default()
        };
        p1.save_to(&prefs_path)
            .expect("boundary-size save should succeed");
        let p2 = Prefs {
            on_top: false,
            zoom: 1.2,
            ..Prefs::default()
        };
        p2.save_to(&prefs_path)
            .expect("normal overwrite save should succeed");

        let entries: Vec<String> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(entries, vec!["prefs.txt".to_string()]);
        assert_eq!(Prefs::load_from(&prefs_path), p2);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn unreadable_and_corrupt_prefs_backed_up_once_while_not_found_is_clean() {
        let dir = unique_temp_dir("f6_backup");

        // 1. Missing file -> clean default, backup_needed = false.
        let missing_path = dir.join("missing_prefs.txt");
        let (loaded_missing, store_missing) = PrefsStore::open(missing_path);
        assert_eq!(loaded_missing, Prefs::default());
        assert!(!store_missing.backup_needed);

        // 2. Corrupt binary / invalid UTF-8 -> backed up once on first save.
        let corrupt_dir = dir.join("corrupt");
        std::fs::create_dir_all(&corrupt_dir).unwrap();
        let corrupt_path = corrupt_dir.join("prefs.txt");
        let corrupt_bytes = vec![0xFF, 0xFE, 0x00, 0x80, 0xC3, b'x'];
        std::fs::write(&corrupt_path, &corrupt_bytes).unwrap();

        let (mut loaded_corrupt, mut store) = PrefsStore::open(corrupt_path.clone());
        assert_eq!(loaded_corrupt, Prefs::default());
        assert!(store.backup_needed);

        loaded_corrupt.on_top = true;
        assert!(store.save(&loaded_corrupt));
        assert!(!store.backup_needed);

        let bak_path = corrupt_dir.join("prefs.txt.unreadable.bak");
        assert!(bak_path.is_file());
        assert_eq!(std::fs::read(&bak_path).unwrap(), corrupt_bytes);
        assert!(Prefs::load_from(&corrupt_path).on_top);

        // Subsequent normal save creates NO second backup.
        loaded_corrupt.on_top = false;
        assert!(store.save(&loaded_corrupt));
        assert!(!corrupt_dir.join("prefs.txt.unreadable.1.bak").exists());

        // 3. Parse-error prefs.txt -> unique numbered backup.
        let parse_err_bytes = b"on_top=1\ncorrupted_line_without_equals\nzoom=not_a_float\n";
        std::fs::write(&corrupt_path, parse_err_bytes).unwrap();
        let (loaded_parse, mut store_parse) = PrefsStore::open(corrupt_path.clone());
        assert!(loaded_parse.on_top);
        assert!(store_parse.backup_needed);
        assert!(store_parse.save(&loaded_parse));
        let bak_1 = corrupt_dir.join("prefs.txt.unreadable.1.bak");
        assert!(bak_1.is_file());
        assert_eq!(std::fs::read(&bak_1).unwrap(), parse_err_bytes);

        // 4. Windows transient sharing lock at load time -> backed up once unlocked.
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
            let (loaded_locked, mut store_locked) = PrefsStore::open(lock_path.clone());
            assert_eq!(loaded_locked, Prefs::default());
            assert!(store_locked.backup_needed);
            drop(guard);

            assert!(store_locked.save(&loaded_locked));
            assert_eq!(
                std::fs::read(lock_dir.join("prefs.txt.unreadable.bak")).unwrap(),
                orig_bytes
            );
        }

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn custom_quick_calls_are_capped_at_251_bytes_in_parse_add_and_serialize() {
        let giant = "a".repeat(100_000);
        let raw = format!("quick_1={giant}\nquick_2={giant}\nquick_3={giant}\nquick_4={giant}\n");
        let parsed = Prefs::parse(&raw);
        assert_eq!(parsed.custom_quick.len(), MAX_CUSTOM_QUICK);
        for q in &parsed.custom_quick {
            assert_eq!(q.len(), MAX_CUSTOM_QUICK_LEN);
        }

        let bloated = Prefs {
            custom_quick: vec!["z".repeat(40_000); MAX_CUSTOM_QUICK],
            ..Prefs::default()
        };
        let serialized = bloated.serialize();
        assert!((serialized.len() as u64) < MAX_PREFS_BYTES);
        let round_trip = Prefs::parse(&serialized);
        assert_eq!(round_trip.custom_quick.len(), MAX_CUSTOM_QUICK);
        for q in &round_trip.custom_quick {
            assert_eq!(q.len(), MAX_CUSTOM_QUICK_LEN);
        }

        let drafted = format!("{} tail", "word ".repeat(80));
        let cleaned = clean_custom_quick(&drafted);
        assert!(cleaned.len() <= MAX_CUSTOM_QUICK_LEN);
        assert!(!cleaned.ends_with(' '));
    }
}
