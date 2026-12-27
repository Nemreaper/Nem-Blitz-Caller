//! Cross-platform paths, system font candidates, and OS conventions (Windows & macOS).

use std::ffi::OsStr;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

pub const APP_DIR_NAME: &str = "NemBlitzCaller";
pub const PREFS_FILE_NAME: &str = "prefs.txt";
pub const PLANS_DIR_NAME: &str = "plans";

static TMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Display label for the primary command modifier (`Cmd` on macOS, `Ctrl` elsewhere).
pub const CMD_KEY_LABEL: &str = if cfg!(target_os = "macos") {
    "Cmd"
} else {
    "Ctrl"
};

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
    Some(
        PathBuf::from(home)
            .join("Library")
            .join("Application Support")
            .join(APP_DIR_NAME),
    )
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

/// Resolves the Blitz plans directory with precedence:
/// `--plans-dir` > `NEM_BLITZ_PLANS_DIR` > `app_data_dir()/plans`.
pub fn resolve_plans_dir(
    cli_plans_dir: Option<&OsStr>,
    env_plans_dir: Option<&OsStr>,
    app_data: Option<PathBuf>,
) -> Option<PathBuf> {
    if let Some(cli) = non_empty_os(cli_plans_dir) {
        return Some(PathBuf::from(cli));
    }
    if let Some(env) = non_empty_os(env_plans_dir) {
        return Some(PathBuf::from(env));
    }
    app_data.map(|dir| dir.join(PLANS_DIR_NAME))
}

/// Persistent Blitz plans directory for the active OS and overrides.
pub fn plans_dir(cli_plans_dir: Option<&Path>) -> Option<PathBuf> {
    resolve_plans_dir(
        cli_plans_dir.map(Path::as_os_str),
        std::env::var_os("NEM_BLITZ_PLANS_DIR").as_deref(),
        app_data_dir(),
    )
}

#[cfg(windows)]
fn replace_file_atomic(tmp: &Path, dest: &Path) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;

    const MOVEFILE_REPLACE_EXISTING: u32 = 0x1;
    const MOVEFILE_WRITE_THROUGH: u32 = 0x8;

    // SAFETY: Declares Win32 `MoveFileExW` from `kernel32.dll` using the Windows `system` ABI
    // (`PCWSTR`, `PCWSTR`, `DWORD` -> `BOOL`) matching Microsoft's WinBase.h signature.
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn MoveFileExW(
            lp_existing_file_name: *const u16,
            lp_new_file_name: *const u16,
            dw_flags: u32,
        ) -> i32;
    }

    let to_wide = |p: &Path| -> Vec<u16> {
        p.as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    };
    let src = to_wide(tmp);
    let dst = to_wide(dest);

    // SAFETY: `src` and `dst` are valid, NUL-terminated UTF-16 buffers that remain live and
    // immutable for the duration of the synchronous `MoveFileExW` call.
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
pub fn write_file_atomic(
    target_dir: &Path,
    file_name: &str,
    contents: &[u8],
) -> Result<(), String> {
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
    // SAFETY: Declares Win32 `GetClipboardSequenceNumber` from `user32.dll` using the Windows
    // `system` ABI (`() -> DWORD`) matching Microsoft's WinUser.h signature.
    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetClipboardSequenceNumber() -> u32;
    }
    // SAFETY: `GetClipboardSequenceNumber` takes no pointers or shared state, is thread-safe,
    // and returns `0` when the window station lacks clipboard access.
    map_windows_clipboard_sequence(unsafe { GetClipboardSequenceNumber() })
}

/// Returns the OS clipboard change counter when supported (`GetClipboardSequenceNumber` on Windows,
/// `NSPasteboard.changeCount` on macOS), or `None` when unavailable.
///
/// Wraps Objective-C messaging in an explicit autorelease pool so calling from the background
/// clipboard watcher thread never leaks autoreleased objects or requires the main RunLoop.
#[cfg(target_os = "macos")]
pub fn clipboard_sequence_number() -> Option<u64> {
    use std::ffi::{c_char, c_void};

    // SAFETY: Declares Apple Objective-C runtime symbols (`objc_getClass`, `sel_registerName`,
    // `objc_msgSend`, `objc_autoreleasePoolPush`, `objc_autoreleasePoolPop`) linked from
    // `libobjc` and `AppKit.framework` with their documented C ABI signatures.
    #[link(name = "AppKit", kind = "framework")]
    #[link(name = "objc")]
    unsafe extern "C" {
        fn objc_getClass(name: *const c_char) -> *mut c_void;
        fn sel_registerName(name: *const c_char) -> *mut c_void;
        fn objc_msgSend();
        fn objc_autoreleasePoolPush() -> *mut c_void;
        fn objc_autoreleasePoolPop(pool: *mut c_void);
    }

    struct AutoreleasePool(*mut c_void);
    impl Drop for AutoreleasePool {
        fn drop(&mut self) {
            // SAFETY: `self.0` is the opaque pool token returned by `objc_autoreleasePoolPush`
            // on this thread and is popped exactly once in LIFO order when `AutoreleasePool` drops.
            unsafe {
                objc_autoreleasePoolPop(self.0);
            }
        }
    }

    // SAFETY: All Objective-C runtime calls execute inside a balanced `AutoreleasePool` on this
    // thread; class and selector literals (`c"..."`) are valid NUL-terminated C strings; both
    // `cls` and `pb` are null-checked before messaging; each `objc_msgSend` cast matches the
    // exact target selector ABI signature.
    unsafe {
        let _pool = AutoreleasePool(objc_autoreleasePoolPush());
        let cls = objc_getClass(c"NSPasteboard".as_ptr());
        if cls.is_null() {
            return None;
        }
        let sel_general = sel_registerName(c"generalPasteboard".as_ptr());
        // SAFETY: `objc_msgSend` must be cast to the exact target method signature
        // (`(Class, SEL) -> id`) before calling `+[NSPasteboard generalPasteboard]` so
        // ARM64 and x86_64 calling conventions match.
        let msg_ptr: unsafe extern "C" fn(*mut c_void, *mut c_void) -> *mut c_void =
            std::mem::transmute(objc_msgSend as *const ());
        let pb = msg_ptr(cls, sel_general);
        if pb.is_null() {
            return None;
        }
        let sel_count = sel_registerName(c"changeCount".as_ptr());
        // SAFETY: `objc_msgSend` must be cast to `(id, SEL) -> NSInteger` (`isize` on 64-bit
        // macOS) to match `-[NSPasteboard changeCount]`'s exact Objective-C ABI signature.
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

/// Ordered `(regular, bold)` system font candidates for Windows.
#[allow(dead_code)]
pub fn system_font_candidates_windows() -> (&'static [&'static str], &'static [&'static str]) {
    (
        &[r"C:\Windows\Fonts\segoeui.ttf"],
        &[r"C:\Windows\Fonts\seguisb.ttf"],
    )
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
        assert_eq!(
            dir,
            PathBuf::from(r"C:\Users\Player\AppData\Local").join("NemBlitzCaller")
        );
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
        assert_eq!(
            xdg,
            PathBuf::from("/home/player/.xdg").join("NemBlitzCaller")
        );

        let fallback = app_data_dir_unix(None, Some(OsStr::new("/home/player"))).unwrap();
        assert_eq!(
            fallback,
            PathBuf::from("/home/player")
                .join(".config")
                .join("NemBlitzCaller")
        );
        assert_eq!(app_data_dir_unix(None, None), None);
    }

    #[cfg(windows)]
    #[test]
    fn windows_clipboard_sequence_number_is_available() {
        assert_eq!(map_windows_clipboard_sequence(0), None);
        assert_eq!(map_windows_clipboard_sequence(42), Some(42));
        assert_eq!(
            map_windows_clipboard_sequence(u32::MAX),
            Some(u64::from(u32::MAX))
        );

        let seq = clipboard_sequence_number();
        if let Some(n) = seq {
            assert!(n > 0);
        }
        // Interactive Windows desktops return a non-zero sequence number; headless CI service
        // sessions without WINSTA_ACCESSCLIPBOARD legitimately return 0 (`None`).
        let is_ci =
            std::env::var_os("CI").is_some() || std::env::var_os("GITHUB_ACTIONS").is_some();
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
        assert_eq!(
            fs::read(&dest).unwrap(),
            original,
            "existing file must remain untouched"
        );
        for entry in fs::read_dir(&dir).unwrap() {
            let name = entry.unwrap().file_name().to_string_lossy().into_owned();
            assert!(
                !name.contains(".tmp."),
                "temp file must be cleaned up on write error: {name}"
            );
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
        assert_eq!(
            fs::read(&dest).unwrap(),
            original,
            "existing file must remain untouched"
        );
        for entry in fs::read_dir(&dir).unwrap() {
            let name = entry.unwrap().file_name().to_string_lossy().into_owned();
            assert!(
                !name.contains(".tmp."),
                "temp file must be cleaned up on replace error: {name}"
            );
        }

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn resolve_plans_dir_follows_cli_env_app_data_precedence() {
        let app = Some(PathBuf::from(
            r"C:\Users\Player\AppData\Local\NemBlitzCaller",
        ));

        // 1. CLI `--plans-dir` beats env and app_data_dir.
        assert_eq!(
            resolve_plans_dir(
                Some(OsStr::new("/tmp/cli-plans")),
                Some(OsStr::new("/tmp/env-plans")),
                app.clone(),
            ),
            Some(PathBuf::from("/tmp/cli-plans"))
        );

        // 2. Empty CLI falls through to `NEM_BLITZ_PLANS_DIR`.
        assert_eq!(
            resolve_plans_dir(
                Some(OsStr::new("")),
                Some(OsStr::new("/tmp/env-plans")),
                app.clone(),
            ),
            Some(PathBuf::from("/tmp/env-plans"))
        );

        // 3. Empty env falls through to `app_data_dir()/plans`.
        assert_eq!(
            resolve_plans_dir(None, Some(OsStr::new("")), app.clone()),
            Some(PathBuf::from(r"C:\Users\Player\AppData\Local\NemBlitzCaller").join("plans"))
        );

        // 4. Missing all sources yields None (disabled).
        assert_eq!(resolve_plans_dir(None, None, None), None);
    }
}
