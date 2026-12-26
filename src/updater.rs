//! Pure-Rust HTTPS GitHub Release update checker for Nem: Blitz Caller (Windows + macOS).
//!
//! Security model (Notify + Open GitHub Release):
//! - Non-blocking startup or manual HTTPS check against GitHub Releases (`rustls` + `ring`,
//!   WebPKI roots, zero OpenSSL/AWS-LC).
//! - Manual hop-by-hop redirect validation against a strict host allowlist (`api.github.com`,
//!   `github.com`; HTTPS only, max 5 hops, no userinfo, no IP literals, no non-default ports).
//! - Strict 3-component ASCII SemVer comparison ignoring drafts and prereleases, with a 64 KiB
//!   metadata response cap.
//! - Strict GitHub release URL validation before opening the user's default browser.

use std::io::{self, Read};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use serde::Deserialize;
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
use url::{Host, Url};

pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const GITHUB_LATEST_RELEASE_API: &str =
    "https://api.github.com/repos/Nemreaper/Nem-Blitz-Caller/releases/latest";
pub const GITHUB_RELEASES_PREFIX: &str = "https://github.com/Nemreaper/Nem-Blitz-Caller/releases/";
pub const GITHUB_RELEASES_URL: &str =
    "https://github.com/Nemreaper/Nem-Blitz-Caller/releases/latest";

pub const ALLOWED_HOSTS: &[&str] = &["api.github.com", "github.com"];

pub const MAX_REDIRECT_HOPS: usize = 5;
pub const MAX_METADATA_BYTES: u64 = 64 * 1024;

pub const SOCKET_READ_TIMEOUT: Duration = Duration::from_secs(2);
pub const METADATA_TIMEOUT: Duration = Duration::from_secs(15);

pub const MSG_CHECK_FAILED: &str =
    "Couldn't check for updates. Check your connection and try again, or open GitHub Releases.";

// ------------------------------------------------------------------ SemVer

/// Strict 3-component ASCII SemVer (`X.Y.Z`), rejecting prerelease/build suffixes and non-ASCII digits.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct SemVer {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
}

impl SemVer {
    pub fn parse_strict(s: &str) -> Option<Self> {
        let mut parts = s.split('.');
        let major = parse_ascii_u64(parts.next()?)?;
        let minor = parse_ascii_u64(parts.next()?)?;
        let patch = parse_ascii_u64(parts.next()?)?;
        if parts.next().is_some() {
            return None;
        }
        Some(Self {
            major,
            minor,
            patch,
        })
    }

    /// Parses a GitHub release tag of the form `vX.Y.Z` (strict 3-component ASCII SemVer).
    pub fn parse_release_tag(tag: &str) -> Option<Self> {
        let bare = tag.strip_prefix('v')?;
        Self::parse_strict(bare)
    }

    #[cfg(test)]
    pub fn is_newer_than(&self, current: &Self) -> bool {
        self > current
    }

    /// True when this stable release version (`self`) is newer than the running `current` build.
    /// An equal stable release (e.g. `0.9.0`) is newer than a prerelease build (`0.9.0-rc.1`).
    pub fn is_newer_than_build(&self, current: &BuildVersion) -> bool {
        *self > current.core || (current.is_prerelease && *self == current.core)
    }
}

/// Parsed running build version: strict 3-component ASCII core plus prerelease marker.
/// Optional `+build` metadata is accepted and ignored during precedence comparison.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BuildVersion {
    pub core: SemVer,
    pub is_prerelease: bool,
}

impl BuildVersion {
    pub fn parse(s: &str) -> Option<Self> {
        let without_build = match s.split_once('+') {
            Some((left, build)) => {
                if !is_valid_semver_suffix(build) {
                    return None;
                }
                left
            }
            None => s,
        };
        let (core_str, is_prerelease) = match without_build.split_once('-') {
            Some((core, pre)) => {
                if !is_valid_semver_suffix(pre) {
                    return None;
                }
                (core, true)
            }
            None => (without_build, false),
        };
        let core = SemVer::parse_strict(core_str)?;
        Some(Self {
            core,
            is_prerelease,
        })
    }
}

fn is_valid_semver_suffix(suffix: &str) -> bool {
    !suffix.is_empty()
        && suffix
            .split('.')
            .all(|id| !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'))
}

impl std::fmt::Display for SemVer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

fn parse_ascii_u64(part: &str) -> Option<u64> {
    if part.is_empty() || !part.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    if part.len() > 1 && part.starts_with('0') {
        return None;
    }
    part.parse::<u64>().ok()
}

// ---------------------------------------------------------- Release metadata

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReleaseInfo {
    pub version: String,
    pub summary: Option<String>,
    pub release_url: String,
}

#[derive(Deserialize)]
struct GhRelease {
    tag_name: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    html_url: String,
    #[serde(default)]
    body: Option<String>,
}

const MAX_SUMMARY_CHARS: usize = 200;

fn summarize_release_body(body: Option<&str>) -> Option<String> {
    let raw = body?;
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with("<!--") {
            continue;
        }
        let cleaned = trimmed
            .trim_start_matches(['-', '*', '•', ' '])
            .replace("**", "")
            .replace('`', "");
        let collapsed: String = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
        if !collapsed.is_empty() {
            let mut chars = collapsed.chars();
            let head: String = chars.by_ref().take(MAX_SUMMARY_CHARS).collect();
            if chars.next().is_some() {
                let mut clipped: String = head.chars().take(MAX_SUMMARY_CHARS - 1).collect();
                clipped.push('…');
                return Some(clipped);
            }
            return Some(head);
        }
    }
    None
}

#[cfg(test)]
fn evaluate_release_json(
    json_bytes: &[u8],
    current: &SemVer,
) -> Result<Option<ReleaseInfo>, String> {
    evaluate_release_json_for_build(
        json_bytes,
        &BuildVersion {
            core: *current,
            is_prerelease: false,
        },
    )
}

#[cfg(test)]
fn evaluate_release_json_for_version(
    json_bytes: &[u8],
    current_version: &str,
) -> Result<Option<ReleaseInfo>, String> {
    let current = BuildVersion::parse(current_version)
        .ok_or_else(|| format!("unparseable current version: {current_version:?}"))?;
    evaluate_release_json_for_build(json_bytes, &current)
}

fn evaluate_release_json_for_build(
    json_bytes: &[u8],
    current: &BuildVersion,
) -> Result<Option<ReleaseInfo>, String> {
    let release: GhRelease =
        serde_json::from_slice(json_bytes).map_err(|e| format!("invalid release JSON: {e}"))?;

    if release.draft || release.prerelease {
        return Ok(None);
    }

    let Some(latest) = SemVer::parse_release_tag(&release.tag_name) else {
        return Ok(None);
    };

    if !latest.is_newer_than_build(current) {
        return Ok(None);
    }

    let canonical_tag_url = format!("{GITHUB_RELEASES_PREFIX}tag/v{latest}");
    let release_url =
        if !release.html_url.is_empty() && validate_release_url(&release.html_url).is_ok() {
            release.html_url
        } else {
            canonical_tag_url
        };

    Ok(Some(ReleaseInfo {
        version: latest.to_string(),
        summary: summarize_release_body(release.body.as_deref()),
        release_url,
    }))
}

// -------------------------------------------------- URL & redirect security

/// Validates an updater API/redirect URL against strict HTTPS + allowlist + anti-SSRF rules.
pub fn validate_https_url(raw: &str) -> Result<Url, String> {
    if raw.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err("URL contains control or whitespace characters".to_string());
    }
    let url = Url::parse(raw).map_err(|e| format!("invalid URL: {e}"))?;
    if url.scheme() != "https" {
        return Err(format!("disallowed scheme: {}", url.scheme()));
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err("URL userinfo is not allowed".to_string());
    }
    if url.port().is_some() {
        return Err("non-default port is not allowed".to_string());
    }
    let host = match url.host() {
        Some(Host::Domain(domain)) => domain.to_ascii_lowercase(),
        Some(Host::Ipv4(_) | Host::Ipv6(_)) => {
            return Err("IP literal hosts are not allowed".to_string());
        }
        None => return Err("URL missing host".to_string()),
    };
    if !ALLOWED_HOSTS.contains(&host.as_str()) {
        return Err(format!("disallowed host: {host}"));
    }
    Ok(url)
}

/// Validates a browser-facing GitHub release URL strictly against this repository's releases path.
pub fn validate_release_url(raw: &str) -> Result<Url, String> {
    if raw.is_empty()
        || !raw
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b':' | b'/' | b'.' | b'-' | b'_'))
    {
        return Err("release URL contains disallowed characters".to_string());
    }
    let url = validate_https_url(raw)?;
    if url.query().is_some() || url.fragment().is_some() {
        return Err("release URL must not contain query or fragment".to_string());
    }
    if !url.as_str().starts_with(GITHUB_RELEASES_PREFIX) {
        return Err("release URL must point to Nem-Blitz-Caller GitHub Releases".to_string());
    }
    if raw.split('/').any(|seg| seg == "..") {
        return Err("release URL contains path traversal".to_string());
    }
    Ok(url)
}

/// Resolves a redirect `Location` header relative to `current` and validates it against the allowlist.
pub fn resolve_redirect_url(current: &Url, location: &str) -> Result<Url, String> {
    let next = current
        .join(location.trim())
        .map_err(|e| format!("invalid redirect location: {e}"))?;
    validate_https_url(next.as_str())
}

// ------------------------------------------------------------ HTTP transport

struct HttpResponse {
    status: u16,
    location: Option<String>,
    content_length: Option<u64>,
    body: Box<dyn Read>,
}

trait HttpTransport {
    fn get(
        &self,
        url: &Url,
        user_agent: &str,
        accept: Option<&str>,
        timeout: Duration,
    ) -> Result<HttpResponse, String>;
}

impl HttpTransport for ureq::Agent {
    fn get(
        &self,
        url: &Url,
        user_agent: &str,
        accept: Option<&str>,
        timeout: Duration,
    ) -> Result<HttpResponse, String> {
        let mut req = self.get(url.as_str()).header("User-Agent", user_agent);
        if let Some(accept_val) = accept {
            req = req.header("Accept", accept_val);
        }
        let resp = req
            .config()
            .timeout_global(Some(timeout))
            .build()
            .call()
            .map_err(|e| e.to_string())?;
        let status = resp.status().as_u16();
        let location = resp
            .headers()
            .get("location")
            .and_then(|v| v.to_str().ok())
            .map(str::to_string);
        let content_length = resp
            .headers()
            .get("content-length")
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.parse::<u64>().ok());
        let body: Box<dyn Read> = Box::new(resp.into_body().into_reader());
        Ok(HttpResponse {
            status,
            location,
            content_length,
            body,
        })
    }
}

fn build_http_agent() -> ureq::Agent {
    // Intentionally use pure-Rust `ring` rather than `aws-lc-rs` so macOS Universal builds stay
    // free of CMake / aws-lc-sys / OpenSSL native build dependencies.
    #[allow(deprecated)]
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let tls = TlsConfig::builder()
        .provider(TlsProvider::Rustls)
        .root_certs(RootCerts::WebPki)
        .unversioned_rustls_crypto_provider(provider)
        .build();

    ureq::Agent::config_builder()
        .tls_config(tls)
        .max_redirects(0)
        .max_redirects_will_error(false)
        .http_status_as_error(false)
        .timeout_resolve(Some(Duration::from_secs(5)))
        .timeout_connect(Some(Duration::from_secs(5)))
        .timeout_per_read(Some(SOCKET_READ_TIMEOUT))
        .timeout_per_write(Some(SOCKET_READ_TIMEOUT))
        .timeout_recv_response(Some(METADATA_TIMEOUT))
        .timeout_recv_body(Some(METADATA_TIMEOUT))
        .build()
        .into()
}

fn is_retryable_read_timeout(err: &io::Error) -> bool {
    if matches!(
        err.kind(),
        io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
    ) {
        return true;
    }
    matches!(
        err.get_ref().and_then(|e| e.downcast_ref::<ureq::Error>()),
        Some(ureq::Error::Timeout(ureq::Timeout::PerRead))
    )
}

fn fetch_with_manual_redirects<T: HttpTransport>(
    transport: &T,
    initial_url: &str,
    deadline: Instant,
) -> Result<HttpResponse, String> {
    let mut current = validate_https_url(initial_url)?;
    let user_agent = format!("Nem-Blitz-Caller/{CURRENT_VERSION}");

    for hop in 0..=MAX_REDIRECT_HOPS {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err("request timed out".to_string());
        }
        let accept =
            (current.host_str() == Some("api.github.com")).then_some("application/vnd.github+json");
        let resp = transport.get(&current, &user_agent, accept, remaining)?;
        if matches!(resp.status, 301 | 302 | 303 | 307 | 308) {
            if hop == MAX_REDIRECT_HOPS {
                return Err("too many redirects".to_string());
            }
            let loc = resp
                .location
                .as_deref()
                .ok_or_else(|| "redirect missing Location header".to_string())?;
            current = resolve_redirect_url(&current, loc)?;
            continue;
        }
        if resp.status == 200 {
            return Ok(resp);
        }
        return Err(format!("unexpected HTTP status {}", resp.status));
    }

    Err("too many redirects".to_string())
}

fn read_bounded_from_reader<R: Read>(
    reader: &mut R,
    max_bytes: u64,
    deadline: Instant,
) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let mut buf = [0u8; 8 * 1024];
    let mut total: u64 = 0;

    loop {
        if Instant::now() >= deadline {
            return Err("request timed out".to_string());
        }
        let n = match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => n,
            Err(err) if is_retryable_read_timeout(&err) => {
                if Instant::now() >= deadline {
                    return Err("request timed out".to_string());
                }
                continue;
            }
            Err(err) => return Err(err.to_string()),
        };
        total = total.saturating_add(n as u64);
        if total > max_bytes {
            return Err("response exceeds size cap".to_string());
        }
        out.extend_from_slice(&buf[..n]);
    }

    Ok(out)
}

fn read_bounded_bytes(
    mut resp: HttpResponse,
    max_bytes: u64,
    deadline: Instant,
) -> Result<Vec<u8>, String> {
    if let Some(len) = resp.content_length
        && len > max_bytes
    {
        return Err("response exceeds size cap".to_string());
    }

    read_bounded_from_reader(&mut resp.body, max_bytes, deadline)
}

fn fetch_and_evaluate<T: HttpTransport>(
    transport: &T,
    initial_url: &str,
    current: &BuildVersion,
    deadline: Instant,
) -> Result<Option<ReleaseInfo>, String> {
    let resp = fetch_with_manual_redirects(transport, initial_url, deadline)?;
    let body = read_bounded_bytes(resp, MAX_METADATA_BYTES, deadline)?;
    evaluate_release_json_for_build(&body, current)
}

// ------------------------------------------------------------ Browser launch

/// Opens a validated Nem-Blitz-Caller GitHub Releases URL in the user's default browser.
pub fn open_url_in_browser(raw_url: &str) {
    let Ok(url) = validate_release_url(raw_url) else {
        return;
    };
    let s = url.as_str();
    #[cfg(windows)]
    {
        use std::ffi::OsStr;
        use std::os::windows::ffi::OsStrExt;
        use std::ptr;

        const SW_SHOWNORMAL: i32 = 1;

        // SAFETY: Declares Win32 `ShellExecuteW` from `shell32.dll` using the Windows `system` ABI
        // (`HWND`, `PCWSTR`, `PCWSTR`, `PCWSTR`, `PCWSTR`, `INT` -> `HINSTANCE`) matching ShellAPI.h.
        #[link(name = "shell32")]
        unsafe extern "system" {
            fn ShellExecuteW(
                hwnd: *mut core::ffi::c_void,
                operation: *const u16,
                file: *const u16,
                parameters: *const u16,
                directory: *const u16,
                show_cmd: i32,
            ) -> isize;
        }

        let op: Vec<u16> = OsStr::new("open")
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let target: Vec<u16> = OsStr::new(s)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        // SAFETY: `op` and `target` are NUL-terminated UTF-16 strings that outlive the FFI call.
        unsafe {
            let _ = ShellExecuteW(
                ptr::null_mut(),
                op.as_ptr(),
                target.as_ptr(),
                ptr::null(),
                ptr::null(),
                SW_SHOWNORMAL,
            );
        }
    }
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("open").arg(s).spawn();
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let _ = std::process::Command::new("xdg-open").arg(s).spawn();
    }
}

// ------------------------------------------------ Background worker & state

enum WorkerEvent {
    CheckDone {
        manual: bool,
        result: Result<Option<ReleaseInfo>, ()>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UpdaterState {
    Idle,
    Checking {
        manual: bool,
    },
    UpToDate {
        manual: bool,
    },
    Available(ReleaseInfo),
    Error {
        message: String,
        release_url: String,
    },
}

pub struct UpdaterController {
    state: UpdaterState,
    drawer_open: bool,
    snoozed_version: Option<String>,
    rx: Option<Receiver<WorkerEvent>>,
}

impl UpdaterController {
    pub fn new() -> Self {
        Self {
            state: UpdaterState::Idle,
            drawer_open: false,
            snoozed_version: None,
            rx: None,
        }
    }

    pub fn state(&self) -> &UpdaterState {
        &self.state
    }

    pub fn drawer_open(&self) -> bool {
        self.drawer_open
    }

    pub fn is_busy(&self) -> bool {
        matches!(self.state, UpdaterState::Checking { .. })
    }

    /// Label for the Setup-view top-bar pill.
    /// Hidden when up-to-date, offline, idle, or snoozed for this session.
    pub fn top_pill_label(&self) -> Option<String> {
        match &self.state {
            UpdaterState::Available(info) => {
                if self.snoozed_version.as_deref() == Some(info.version.as_str()) {
                    None
                } else {
                    Some(format!("Update v{}", info.version))
                }
            }
            _ => None,
        }
    }

    pub fn toggle_drawer(&mut self) {
        self.drawer_open = !self.drawer_open;
    }

    #[cfg(test)]
    pub fn set_test_state(&mut self, state: UpdaterState, drawer_open: bool) {
        self.state = state;
        self.drawer_open = drawer_open;
    }

    pub fn dismiss_drawer(&mut self) {
        if let UpdaterState::Available(info) = &self.state {
            self.snoozed_version = Some(info.version.clone());
        } else if matches!(self.state, UpdaterState::Error { .. }) {
            self.state = UpdaterState::Idle;
        }
        self.drawer_open = false;
    }

    pub fn start_check<W>(&mut self, manual: bool, on_wake: W)
    where
        W: FnOnce() + Send + 'static,
    {
        self.start_check_with(manual, on_wake, run_release_check, |f| {
            std::thread::Builder::new()
                .name("nbc-updater".to_string())
                .spawn(f)
                .map(|_| ())
        });
    }

    fn start_check_with<W, F, S>(&mut self, manual: bool, on_wake: W, work: F, spawn: S)
    where
        W: FnOnce() + Send + 'static,
        F: FnOnce() -> Result<Option<ReleaseInfo>, ()> + Send + 'static,
        S: FnOnce(Box<dyn FnOnce() + Send>) -> io::Result<()>,
    {
        if matches!(self.state, UpdaterState::Checking { .. }) {
            return;
        }

        if manual {
            self.snoozed_version = None;
        }
        self.state = UpdaterState::Checking { manual };
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);

        struct WakeOnDrop<C: FnOnce()>(Option<C>);
        impl<C: FnOnce()> Drop for WakeOnDrop<C> {
            fn drop(&mut self) {
                if let Some(cb) = self.0.take() {
                    cb();
                }
            }
        }

        let job: Box<dyn FnOnce() + Send> = Box::new(move || {
            // Drop order is reverse of declaration: `tx` drops before `_wake_guard`,
            // so even on a worker panic unwind the UI wakes immediately to see Disconnected.
            let _wake_guard = WakeOnDrop(Some(on_wake));
            let tx = tx;
            let result = work();
            let _ = tx.send(WorkerEvent::CheckDone { manual, result });
        });

        if spawn(job).is_err() {
            self.rx = None;
            if manual {
                self.state = UpdaterState::Error {
                    message: MSG_CHECK_FAILED.to_string(),
                    release_url: GITHUB_RELEASES_URL.to_string(),
                };
                self.drawer_open = true;
            } else {
                self.state = UpdaterState::Idle;
            }
        }
    }

    pub fn poll(&mut self) {
        let mut clear_rx = false;
        let mut disconnected = false;
        if let Some(rx) = &self.rx {
            loop {
                match rx.try_recv() {
                    Ok(WorkerEvent::CheckDone { manual, result }) => {
                        clear_rx = true;
                        match result {
                            Ok(Some(info)) => {
                                if manual {
                                    self.snoozed_version = None;
                                    self.drawer_open = true;
                                }
                                self.state = UpdaterState::Available(info);
                            }
                            Ok(None) => {
                                self.state = UpdaterState::UpToDate { manual };
                                if manual {
                                    self.drawer_open = false;
                                }
                            }
                            Err(()) => {
                                if manual {
                                    self.state = UpdaterState::Error {
                                        message: MSG_CHECK_FAILED.to_string(),
                                        release_url: GITHUB_RELEASES_URL.to_string(),
                                    };
                                    self.drawer_open = true;
                                } else {
                                    // Background check fails silently so offline users see zero noise.
                                    self.state = UpdaterState::Idle;
                                }
                            }
                        }
                    }
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        clear_rx = true;
                        disconnected = true;
                        break;
                    }
                }
            }
        }
        if disconnected && let UpdaterState::Checking { manual } = self.state {
            if manual {
                self.state = UpdaterState::Error {
                    message: MSG_CHECK_FAILED.to_string(),
                    release_url: GITHUB_RELEASES_URL.to_string(),
                };
                self.drawer_open = true;
            } else {
                self.state = UpdaterState::Idle;
            }
        }
        if clear_rx {
            self.rx = None;
        }
    }
}

fn run_release_check() -> Result<Option<ReleaseInfo>, ()> {
    let current = BuildVersion::parse(CURRENT_VERSION).ok_or(())?;
    let agent = build_http_agent();
    let deadline = Instant::now() + METADATA_TIMEOUT;
    fetch_and_evaluate(&agent, GITHUB_LATEST_RELEASE_API, &current, deadline).map_err(|_| ())
}

// ---------------------------------------------------------------- unit tests

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_parsing_and_comparison() {
        let cur = SemVer::parse_strict("0.3.0").unwrap();
        let newer_patch = SemVer::parse_release_tag("v0.3.1").unwrap();
        let newer_minor = SemVer::parse_release_tag("v0.4.0").unwrap();
        let newer_major = SemVer::parse_release_tag("v1.0.0").unwrap();
        let same = SemVer::parse_release_tag("v0.3.0").unwrap();
        let older = SemVer::parse_release_tag("v0.2.9").unwrap();

        assert!(newer_patch.is_newer_than(&cur));
        assert!(newer_minor.is_newer_than(&cur));
        assert!(newer_major.is_newer_than(&cur));
        assert!(!same.is_newer_than(&cur));
        assert!(!older.is_newer_than(&cur));

        for bad in [
            "0.4.0",
            "v0.4",
            "v0.4.0.1",
            "v0.4.0-rc.1",
            "v0.4.0+build123",
            "vv0.4.0",
            "v0.4.a",
            "v+0.4.0",
            "v0.4.0 ",
            "v01.2.3",
            "v1.02.3",
            "v1.2.03",
            "v00.3.0",
            "",
        ] {
            assert_eq!(
                SemVer::parse_release_tag(bad),
                None,
                "expected reject for {bad:?}"
            );
        }

        for bad in ["01.2.3", "1.02.3", "1.2.03", "00.0.0", "0.00.0", "0.0.00"] {
            assert_eq!(
                SemVer::parse_strict(bad),
                None,
                "expected reject for {bad:?}"
            );
        }
        assert!(SemVer::parse_strict("0.3.0").is_some());
        assert!(SemVer::parse_strict("0.0.0").is_some());
        assert!(SemVer::parse_strict("10.20.30").is_some());
    }

    #[test]
    fn evaluate_release_rejects_draft_prerelease_and_malformed_tags() {
        let current = SemVer::parse_strict("0.3.0").unwrap();

        let draft = br#"{
            "tag_name": "v0.4.0",
            "draft": true,
            "prerelease": false,
            "html_url": "https://github.com/Nemreaper/Nem-Blitz-Caller/releases/tag/v0.4.0",
            "body": "- Draft release"
        }"#;
        assert_eq!(evaluate_release_json(draft, &current).unwrap(), None);

        let pre = br#"{
            "tag_name": "v0.4.0",
            "draft": false,
            "prerelease": true,
            "html_url": "https://github.com/Nemreaper/Nem-Blitz-Caller/releases/tag/v0.4.0"
        }"#;
        assert_eq!(evaluate_release_json(pre, &current).unwrap(), None);

        let bad_tag = br#"{
            "tag_name": "v0.4.0-beta.1",
            "draft": false,
            "prerelease": false,
            "html_url": "https://github.com/Nemreaper/Nem-Blitz-Caller/releases/tag/v0.4.0-beta.1"
        }"#;
        assert_eq!(evaluate_release_json(bad_tag, &current).unwrap(), None);

        let valid = br###"{
            "tag_name": "v0.4.1",
            "draft": false,
            "prerelease": false,
            "html_url": "https://github.com/Nemreaper/Nem-Blitz-Caller/releases/tag/v0.4.1",
            "body": "## What's new\n- **Compact drawers** and clean indicators\n"
        }"###;
        let info = evaluate_release_json(valid, &current)
            .unwrap()
            .expect("expected update");
        assert_eq!(info.version, "0.4.1");
        assert_eq!(
            info.summary.as_deref(),
            Some("Compact drawers and clean indicators")
        );
        assert_eq!(
            info.release_url,
            "https://github.com/Nemreaper/Nem-Blitz-Caller/releases/tag/v0.4.1"
        );

        // Untrusted html_url falls back to the canonical tag URL for this repo.
        let spoofed_html = br#"{
            "tag_name": "v0.4.2",
            "draft": false,
            "prerelease": false,
            "html_url": "https://evil.example/releases/tag/v0.4.2",
            "body": "Fix"
        }"#;
        let info2 = evaluate_release_json(spoofed_html, &current)
            .unwrap()
            .expect("expected canonical fallback");
        assert_eq!(
            info2.release_url,
            "https://github.com/Nemreaper/Nem-Blitz-Caller/releases/tag/v0.4.2"
        );
    }

    struct RecordedRequest {
        url: String,
        user_agent: String,
        accept: Option<String>,
    }

    struct StubReply {
        status: u16,
        location: Option<String>,
        content_length: Option<u64>,
        body: Vec<u8>,
    }

    impl StubReply {
        fn redirect(status: u16, location: Option<&str>) -> Self {
            Self {
                status,
                location: location.map(str::to_string),
                content_length: None,
                body: Vec::new(),
            }
        }

        fn ok_json(body: &[u8]) -> Self {
            Self {
                status: 200,
                location: None,
                content_length: Some(body.len() as u64),
                body: body.to_vec(),
            }
        }
    }

    struct StubTransport {
        replies: std::cell::RefCell<std::collections::VecDeque<StubReply>>,
        requests: std::cell::RefCell<Vec<RecordedRequest>>,
    }

    impl StubTransport {
        fn new(replies: Vec<StubReply>) -> Self {
            Self {
                replies: std::cell::RefCell::new(replies.into()),
                requests: std::cell::RefCell::new(Vec::new()),
            }
        }

        fn recorded(&self) -> std::cell::Ref<'_, Vec<RecordedRequest>> {
            self.requests.borrow()
        }
    }

    impl HttpTransport for StubTransport {
        fn get(
            &self,
            url: &Url,
            user_agent: &str,
            accept: Option<&str>,
            _timeout: Duration,
        ) -> Result<HttpResponse, String> {
            self.requests.borrow_mut().push(RecordedRequest {
                url: url.to_string(),
                user_agent: user_agent.to_string(),
                accept: accept.map(str::to_string),
            });
            let reply = self
                .replies
                .borrow_mut()
                .pop_front()
                .ok_or_else(|| "unexpected extra HTTP request".to_string())?;
            Ok(HttpResponse {
                status: reply.status,
                location: reply.location,
                content_length: reply.content_length,
                body: Box::new(io::Cursor::new(reply.body)),
            })
        }
    }

    #[test]
    fn url_validation_and_real_redirect_loop_enforce_security_and_headers() {
        assert!(validate_https_url(GITHUB_LATEST_RELEASE_API).is_ok());
        assert!(validate_https_url(GITHUB_RELEASES_URL).is_ok());

        for bad in [
            "http://api.github.com/repos/Nemreaper/Nem-Blitz-Caller/releases/latest",
            "https://evil.example/release.json",
            "https://objects.githubusercontent.com/some-asset",
            "https://user:pass@api.github.com/repos/x",
            "https://api.github.com:8443/repos/x",
            "https://127.0.0.1/latest",
            "https://[::1]/latest",
            "https://api.github.com/repos\n/evil",
            "https://api.github.com/repos /evil",
        ] {
            assert!(
                validate_https_url(bad).is_err(),
                "expected reject for {bad:?}"
            );
        }

        let current = BuildVersion::parse("0.8.0").unwrap();
        let release_json = br#"{
            "tag_name": "v0.9.5",
            "draft": false,
            "prerelease": false,
            "html_url": "https://github.com/Nemreaper/Nem-Blitz-Caller/releases/tag/v0.9.5",
            "body": "- Real redirect loop test"
        }"#;
        let deadline = Instant::now() + Duration::from_secs(5);

        // 1. Multi-hop 301/302/307/308 redirects across api.github.com -> github.com strip Accept off api.github.com.
        let transport = StubTransport::new(vec![
            StubReply::redirect(
                301,
                Some("/repos/Nemreaper/Nem-Blitz-Caller/releases/latest?v=1"),
            ),
            StubReply::redirect(
                302,
                Some("https://github.com/Nemreaper/Nem-Blitz-Caller/releases/latest"),
            ),
            StubReply::redirect(307, Some("/Nemreaper/Nem-Blitz-Caller/releases/tag/v0.9.5")),
            StubReply::redirect(
                308,
                Some("https://api.github.com/repos/Nemreaper/Nem-Blitz-Caller/releases/latest"),
            ),
            StubReply::ok_json(release_json),
        ]);
        let info = fetch_and_evaluate(&transport, GITHUB_LATEST_RELEASE_API, &current, deadline)
            .expect("valid redirect chain should succeed")
            .expect("v0.9.5 should be newer than 0.8.0");
        assert_eq!(info.version, "0.9.5");
        let reqs = transport.recorded();
        assert_eq!(reqs.len(), 5);
        assert_eq!(reqs[0].url, GITHUB_LATEST_RELEASE_API);
        assert_eq!(
            reqs[1].url,
            "https://api.github.com/repos/Nemreaper/Nem-Blitz-Caller/releases/latest?v=1"
        );
        assert_eq!(reqs[2].url, GITHUB_RELEASES_URL);
        assert_eq!(
            reqs[3].url,
            "https://github.com/Nemreaper/Nem-Blitz-Caller/releases/tag/v0.9.5"
        );
        assert_eq!(reqs[4].url, GITHUB_LATEST_RELEASE_API);
        assert!(reqs[0].user_agent.starts_with("Nem-Blitz-Caller/"));
        assert_eq!(
            reqs[0].accept.as_deref(),
            Some("application/vnd.github+json")
        );
        assert_eq!(
            reqs[1].accept.as_deref(),
            Some("application/vnd.github+json")
        );
        assert_eq!(
            reqs[2].accept, None,
            "Accept header must be stripped on github.com hop"
        );
        assert_eq!(
            reqs[3].accept, None,
            "Accept header must stay stripped on relative github.com hop"
        );
        assert_eq!(
            reqs[4].accept.as_deref(),
            Some("application/vnd.github+json")
        );

        // 2. Missing Location header on redirect fails immediately.
        let missing_loc = StubTransport::new(vec![StubReply::redirect(302, None)]);
        let err = fetch_and_evaluate(&missing_loc, GITHUB_LATEST_RELEASE_API, &current, deadline)
            .unwrap_err();
        assert!(err.contains("missing Location"), "unexpected err: {err}");

        // 3. Redirect to disallowed evil host fails before making a second request.
        let evil_hop = StubTransport::new(vec![StubReply::redirect(
            302,
            Some("https://evil.example/payload.json"),
        )]);
        let err = fetch_and_evaluate(&evil_hop, GITHUB_LATEST_RELEASE_API, &current, deadline)
            .unwrap_err();
        assert!(err.contains("disallowed host"), "unexpected err: {err}");
        assert_eq!(
            evil_hop.recorded().len(),
            1,
            "must never issue request to evil host"
        );

        // 4. Exceeding MAX_REDIRECT_HOPS fails cleanly.
        let too_many = StubTransport::new(
            (0..=MAX_REDIRECT_HOPS)
                .map(|_| StubReply::redirect(301, Some(GITHUB_RELEASES_URL)))
                .collect(),
        );
        let err = fetch_and_evaluate(&too_many, GITHUB_LATEST_RELEASE_API, &current, deadline)
            .unwrap_err();
        assert!(err.contains("too many redirects"), "unexpected err: {err}");

        // 5. HTTP 403 rate limit fails cleanly without parsing body.
        let rate_limited = StubTransport::new(vec![StubReply {
            status: 403,
            location: None,
            content_length: Some(25),
            body: b"API rate limit exceeded!!".to_vec(),
        }]);
        let err = fetch_and_evaluate(&rate_limited, GITHUB_LATEST_RELEASE_API, &current, deadline)
            .unwrap_err();
        assert!(err.contains("403"), "unexpected rate-limit err: {err}");

        // 6. Oversized Content-Length header rejected before reading body.
        let big_cl = StubTransport::new(vec![StubReply {
            status: 200,
            location: None,
            content_length: Some(MAX_METADATA_BYTES + 1),
            body: b"{}".to_vec(),
        }]);
        let err =
            fetch_and_evaluate(&big_cl, GITHUB_LATEST_RELEASE_API, &current, deadline).unwrap_err();
        assert!(
            err.contains("size cap"),
            "expected size cap err for Content-Length, got: {err}"
        );

        // 7. Oversized streaming body without Content-Length rejected by bounded reader.
        let big_stream = StubTransport::new(vec![StubReply {
            status: 200,
            location: None,
            content_length: None,
            body: vec![b' '; (MAX_METADATA_BYTES as usize) + 1],
        }]);
        let err = fetch_and_evaluate(&big_stream, GITHUB_LATEST_RELEASE_API, &current, deadline)
            .unwrap_err();
        assert!(
            err.contains("size cap"),
            "expected size cap err for stream, got: {err}"
        );
    }

    #[test]
    fn release_url_validation_enforces_github_releases_prefix_and_safe_chars() {
        assert!(validate_release_url(GITHUB_RELEASES_URL).is_ok());
        assert!(
            validate_release_url(
                "https://github.com/Nemreaper/Nem-Blitz-Caller/releases/tag/v0.4.1"
            )
            .is_ok()
        );

        for bad in [
            "http://github.com/Nemreaper/Nem-Blitz-Caller/releases/tag/v0.4.1",
            "https://github.com/OtherUser/Nem-Blitz-Caller/releases/tag/v0.4.1",
            "https://api.github.com/repos/Nemreaper/Nem-Blitz-Caller/releases/latest",
            "https://github.com/Nemreaper/Nem-Blitz-Caller/releases/tag/v0.4.1?foo=bar",
            "https://github.com/Nemreaper/Nem-Blitz-Caller/releases/tag/v0.4.1#frag",
            "https://github.com/Nemreaper/Nem-Blitz-Caller/releases/../../other",
            "https://github.com/Nemreaper/Nem-Blitz-Caller/releases/tag/v0.4.1\"&calc",
            "https://github.com/Nemreaper/Nem-Blitz-Caller/releases/tag/v0.4.1 calc",
            "",
        ] {
            assert!(
                validate_release_url(bad).is_err(),
                "expected reject for {bad:?}"
            );
        }
    }

    #[test]
    fn controller_snooze_and_pill_visibility_rules() {
        let mut ctrl = UpdaterController::new();
        assert_eq!(ctrl.top_pill_label(), None);

        let info = ReleaseInfo {
            version: "0.4.1".to_string(),
            summary: Some("Compact drawers".to_string()),
            release_url: "https://github.com/Nemreaper/Nem-Blitz-Caller/releases/tag/v0.4.1"
                .to_string(),
        };

        ctrl.state = UpdaterState::Available(info);
        assert_eq!(ctrl.top_pill_label().as_deref(), Some("Update v0.4.1"));

        ctrl.toggle_drawer();
        assert!(ctrl.drawer_open());

        // Dismissing snoozes this version for the current session and hides the pill.
        ctrl.dismiss_drawer();
        assert!(!ctrl.drawer_open());
        assert_eq!(ctrl.top_pill_label(), None);
    }

    #[test]
    fn stalled_read_timeout_loop_enforces_deadline() {
        struct StallingReader;
        impl Read for StallingReader {
            fn read(&mut self, _buf: &mut [u8]) -> io::Result<usize> {
                std::thread::sleep(Duration::from_millis(5));
                Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "simulated read timeout",
                ))
            }
        }

        let mut reader = StallingReader;
        let deadline = Instant::now() + Duration::from_millis(30);
        let err = read_bounded_from_reader(&mut reader, MAX_METADATA_BYTES, deadline).unwrap_err();
        assert!(err.contains("timed out"), "unexpected error: {err}");
    }

    #[test]
    fn read_bounded_from_reader_rejects_oversized_body_and_io_errors() {
        let oversized = vec![b'a'; (MAX_METADATA_BYTES as usize) + 1];
        let mut cursor = io::Cursor::new(oversized);
        let deadline = Instant::now() + Duration::from_secs(2);
        let err = read_bounded_from_reader(&mut cursor, MAX_METADATA_BYTES, deadline).unwrap_err();
        assert!(
            err.contains("size cap"),
            "expected size cap error, got: {err}"
        );

        struct RefusedReader;
        impl Read for RefusedReader {
            fn read(&mut self, _buf: &mut [u8]) -> io::Result<usize> {
                Err(io::Error::new(io::ErrorKind::ConnectionRefused, "offline"))
            }
        }
        let mut refused = RefusedReader;
        let err = read_bounded_from_reader(&mut refused, MAX_METADATA_BYTES, deadline).unwrap_err();
        assert!(
            err.contains("offline"),
            "expected immediate non-retryable error, got: {err}"
        );
    }

    #[test]
    fn evaluate_release_json_handles_empty_corrupt_truncated_and_overflow_tag() {
        let current = SemVer::parse_strict("0.8.0").unwrap();
        assert!(evaluate_release_json(b"", &current).is_err());
        assert!(evaluate_release_json(&[0xFF, 0xFE, 0x00], &current).is_err());
        assert!(evaluate_release_json(br#"{"tag_name":"v1"#, &current).is_err());
        assert!(evaluate_release_json(br#"{"draft":false}"#, &current).is_err());

        let overflow_tag = br#"{"tag_name":"v99999999999999999999999999.0.0"}"#;
        assert_eq!(evaluate_release_json(overflow_tag, &current).unwrap(), None);

        // Single huge release-body line must be capped for UI safety.
        let huge_line = "x".repeat(4096);
        let huge_body_json = format!(
            r#"{{"tag_name":"v0.9.0","html_url":"https://github.com/Nemreaper/Nem-Blitz-Caller/releases/tag/v0.9.0","body":"{huge_line}"}}"#
        );
        let info = evaluate_release_json(huge_body_json.as_bytes(), &current)
            .unwrap()
            .expect("valid v0.9.0 release");
        let summary = info.summary.expect("expected summary");
        assert!(
            summary.chars().count() <= 200,
            "summary must be bounded for UI tooltips, got {} chars",
            summary.chars().count()
        );
    }

    #[test]
    fn controller_poll_transitions_on_error_and_disconnected_worker() {
        // Background error -> Idle (silent, drawer stays closed).
        let mut ctrl = UpdaterController::new();
        let (tx, rx) = mpsc::channel();
        ctrl.state = UpdaterState::Checking { manual: false };
        ctrl.rx = Some(rx);
        tx.send(WorkerEvent::CheckDone {
            manual: false,
            result: Err(()),
        })
        .unwrap();
        ctrl.poll();
        assert_eq!(ctrl.state(), &UpdaterState::Idle);
        assert!(!ctrl.drawer_open());

        // Manual error -> Error (drawer opens), dismiss -> Idle.
        let (tx, rx) = mpsc::channel();
        ctrl.state = UpdaterState::Checking { manual: true };
        ctrl.rx = Some(rx);
        tx.send(WorkerEvent::CheckDone {
            manual: true,
            result: Err(()),
        })
        .unwrap();
        ctrl.poll();
        assert!(matches!(ctrl.state(), UpdaterState::Error { .. }));
        assert!(ctrl.drawer_open());
        ctrl.dismiss_drawer();
        assert_eq!(ctrl.state(), &UpdaterState::Idle);
        assert!(!ctrl.drawer_open());

        // Disconnected worker (simulated panic) must NOT leave controller stuck in Checking.
        let (tx, rx) = mpsc::channel::<WorkerEvent>();
        ctrl.state = UpdaterState::Checking { manual: true };
        ctrl.rx = Some(rx);
        drop(tx);
        ctrl.poll();
        assert!(
            !ctrl.is_busy(),
            "disconnected worker must clear Checking state"
        );
        assert!(matches!(ctrl.state(), UpdaterState::Error { .. }));
    }

    #[test]
    fn prerelease_builds_see_equal_and_newer_stable_releases_and_reject_unparseable_current() {
        let release_090 = br#"{
            "tag_name": "v0.9.0",
            "draft": false,
            "prerelease": false,
            "html_url": "https://github.com/Nemreaper/Nem-Blitz-Caller/releases/tag/v0.9.0",
            "body": "Stable release"
        }"#;

        // Equal stable release IS newer than a prerelease build (0.9.0 > 0.9.0-rc.1).
        let info = evaluate_release_json_for_version(release_090, "0.9.0-rc.1")
            .expect("prerelease current version should parse")
            .expect("stable v0.9.0 should be newer than 0.9.0-rc.1");
        assert_eq!(info.version, "0.9.0");

        // Prerelease with build metadata also sees equal stable release.
        let info_meta = evaluate_release_json_for_version(release_090, "0.9.0-beta.2+sha.abc123")
            .unwrap()
            .expect("stable v0.9.0 should be newer than 0.9.0-beta.2+sha.abc123");
        assert_eq!(info_meta.version, "0.9.0");

        // Newer stable release is also seen from an older prerelease build.
        let info_newer = evaluate_release_json_for_version(release_090, "0.8.9-rc.1")
            .unwrap()
            .expect("v0.9.0 should be newer than 0.8.9-rc.1");
        assert_eq!(info_newer.version, "0.9.0");

        // Older stable release is NOT offered to a newer prerelease build.
        assert_eq!(
            evaluate_release_json_for_version(release_090, "0.9.1-rc.1").unwrap(),
            None
        );

        // Stable build with build metadata is equal to stable release (not older).
        assert_eq!(
            evaluate_release_json_for_version(release_090, "0.9.0+build.42").unwrap(),
            None
        );

        // Unparseable current version returns Err (never silently Ok(None)).
        for bad in [
            "",
            "not-a-version",
            "0.9",
            "0.9.0-",
            "0.9.0+",
            "0.9.0-rc..1",
            "01.0.0-rc.1",
        ] {
            assert!(
                evaluate_release_json_for_version(release_090, bad).is_err(),
                "expected Err for unparseable current version {bad:?}"
            );
        }
    }

    #[test]
    fn start_check_maps_thread_spawn_errors_cleanly_and_recovers_from_worker_panic() {
        use std::sync::atomic::{AtomicBool, Ordering};

        // Manual check spawn error -> Error state with drawer open, not stuck in Checking.
        let mut ctrl = UpdaterController::new();
        ctrl.start_check_with(
            true,
            || {},
            || Ok(None),
            |_job| Err(io::Error::new(io::ErrorKind::WouldBlock, "os thread limit")),
        );
        assert!(!ctrl.is_busy());
        assert!(matches!(ctrl.state(), UpdaterState::Error { .. }));
        assert!(ctrl.drawer_open());

        // Background check spawn error -> Idle silently, drawer stays closed.
        let mut bg = UpdaterController::new();
        bg.start_check_with(
            false,
            || {},
            || Ok(None),
            |_job| Err(io::Error::new(io::ErrorKind::WouldBlock, "os thread limit")),
        );
        assert!(!bg.is_busy());
        assert_eq!(bg.state(), &UpdaterState::Idle);
        assert!(!bg.drawer_open());

        // Real worker thread panic unwinds cleanly (requires panic = "unwind"), fires wake callback, and poll() recovers.
        let mut panic_ctrl = UpdaterController::new();
        let (done_tx, done_rx) = mpsc::channel();
        let woke = Arc::new(AtomicBool::new(false));
        let woke_t = Arc::clone(&woke);
        panic_ctrl.start_check_with(
            true,
            move || woke_t.store(true, Ordering::Release),
            move || -> Result<Option<ReleaseInfo>, ()> {
                struct Signal(mpsc::Sender<()>);
                impl Drop for Signal {
                    fn drop(&mut self) {
                        let _ = self.0.send(());
                    }
                }
                let _sig = Signal(done_tx);
                panic!("simulated updater worker panic");
            },
            |job| {
                std::thread::Builder::new()
                    .name("nbc-updater-panic-test".to_string())
                    .spawn(job)
                    .map(|_| ())
            },
        );
        done_rx
            .recv_timeout(Duration::from_secs(2))
            .expect("panicking worker should unwind");
        let deadline = Instant::now() + Duration::from_secs(2);
        while (panic_ctrl.is_busy() || !woke.load(Ordering::Acquire)) && Instant::now() < deadline {
            panic_ctrl.poll();
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(
            !panic_ctrl.is_busy(),
            "controller must recover from panicking worker"
        );
        assert!(
            woke.load(Ordering::Acquire),
            "wake callback must fire even on worker panic unwind"
        );
        assert!(matches!(panic_ctrl.state(), UpdaterState::Error { .. }));
        assert!(panic_ctrl.drawer_open());

        // Release profile must configure panic = "unwind" so worker crash recovery works in release builds.
        let cargo_toml = include_str!("../Cargo.toml");
        assert!(
            cargo_toml.contains("panic = \"unwind\""),
            "Cargo.toml [profile.release] must use panic = \"unwind\""
        );
        assert!(
            !cargo_toml.contains("panic = \"abort\""),
            "Cargo.toml must not use panic = \"abort\""
        );
    }
}
