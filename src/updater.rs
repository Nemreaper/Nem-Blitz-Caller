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

use eframe::egui;
use serde::Deserialize;
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
use url::{Host, Url};

pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const GITHUB_LATEST_RELEASE_API: &str =
    "https://api.github.com/repos/Nemreaper/Nem-Blitz-Caller/releases/latest";
pub const GITHUB_RELEASES_PREFIX: &str =
    "https://github.com/Nemreaper/Nem-Blitz-Caller/releases/";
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
        Some(Self { major, minor, patch })
    }

    /// Parses a GitHub release tag of the form `vX.Y.Z` (strict 3-component ASCII SemVer).
    pub fn parse_release_tag(tag: &str) -> Option<Self> {
        let bare = tag.strip_prefix('v')?;
        Self::parse_strict(bare)
    }

    pub fn is_newer_than(&self, current: &Self) -> bool {
        self > current
    }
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

fn evaluate_release_json(json_bytes: &[u8], current: &SemVer) -> Result<Option<ReleaseInfo>, String> {
    let release: GhRelease =
        serde_json::from_slice(json_bytes).map_err(|e| format!("invalid release JSON: {e}"))?;

    if release.draft || release.prerelease {
        return Ok(None);
    }

    let Some(latest) = SemVer::parse_release_tag(&release.tag_name) else {
        return Ok(None);
    };

    if !latest.is_newer_than(current) {
        return Ok(None);
    }

    let canonical_tag_url = format!("{GITHUB_RELEASES_PREFIX}tag/v{latest}");
    let release_url = if !release.html_url.is_empty() && validate_release_url(&release.html_url).is_ok() {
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

/// Pure helper that walks a sequence of redirect hops to verify hop-limit and allowlist enforcement.
#[allow(dead_code)]
pub fn validate_redirect_chain(start: &str, locations: &[&str]) -> Result<Url, String> {
    let mut current = validate_https_url(start)?;
    for (idx, loc) in locations.iter().enumerate() {
        if idx >= MAX_REDIRECT_HOPS {
            return Err("too many redirects".to_string());
        }
        current = resolve_redirect_url(&current, loc)?;
    }
    Ok(current)
}

// ------------------------------------------------------------ HTTP transport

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

fn fetch_with_manual_redirects(
    agent: &ureq::Agent,
    initial_url: &str,
    deadline: Instant,
) -> Result<ureq::http::Response<ureq::Body>, String> {
    let mut current = validate_https_url(initial_url)?;
    let user_agent = format!("Nem-Blitz-Caller/{CURRENT_VERSION}");

    for hop in 0..=MAX_REDIRECT_HOPS {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err("request timed out".to_string());
        }
        let mut req = agent.get(current.as_str()).header("User-Agent", &user_agent);
        if current.host_str() == Some("api.github.com") {
            req = req.header("Accept", "application/vnd.github+json");
        }
        let resp = req
            .config()
            .timeout_global(Some(remaining))
            .build()
            .call()
            .map_err(|e| e.to_string())?;
        let status = resp.status().as_u16();
        if matches!(status, 301 | 302 | 303 | 307 | 308) {
            if hop == MAX_REDIRECT_HOPS {
                return Err("too many redirects".to_string());
            }
            let loc = resp
                .headers()
                .get("location")
                .and_then(|v| v.to_str().ok())
                .ok_or_else(|| "redirect missing Location header".to_string())?;
            current = resolve_redirect_url(&current, loc)?;
            continue;
        }
        if status == 200 {
            return Ok(resp);
        }
        return Err(format!("unexpected HTTP status {status}"));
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
    mut resp: ureq::http::Response<ureq::Body>,
    max_bytes: u64,
    deadline: Instant,
) -> Result<Vec<u8>, String> {
    if let Some(len) = resp
        .headers()
        .get("content-length")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.parse::<u64>().ok())
        && len > max_bytes
    {
        return Err("response exceeds size cap".to_string());
    }

    let mut reader = resp.body_mut().as_reader();
    read_bounded_from_reader(&mut reader, max_bytes, deadline)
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

        let op: Vec<u16> = OsStr::new("open").encode_wide().chain(std::iter::once(0)).collect();
        let target: Vec<u16> = OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect();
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

    pub fn start_check(&mut self, manual: bool, ctx: egui::Context) {
        if matches!(self.state, UpdaterState::Checking { .. }) {
            return;
        }

        if manual {
            self.snoozed_version = None;
        }
        self.state = UpdaterState::Checking { manual };
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);

        std::thread::spawn(move || {
            let result = run_release_check();
            let _ = tx.send(WorkerEvent::CheckDone { manual, result });
            ctx.request_repaint();
        });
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
    let Some(current) = SemVer::parse_strict(CURRENT_VERSION) else {
        return Ok(None);
    };
    let agent = build_http_agent();
    let deadline = Instant::now() + METADATA_TIMEOUT;
    let resp = fetch_with_manual_redirects(&agent, GITHUB_LATEST_RELEASE_API, deadline).map_err(|_| ())?;
    let body = read_bounded_bytes(resp, MAX_METADATA_BYTES, deadline).map_err(|_| ())?;
    evaluate_release_json(&body, &current).map_err(|_| ())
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
            assert_eq!(SemVer::parse_release_tag(bad), None, "expected reject for {bad:?}");
        }

        for bad in ["01.2.3", "1.02.3", "1.2.03", "00.0.0", "0.00.0", "0.0.00"] {
            assert_eq!(SemVer::parse_strict(bad), None, "expected reject for {bad:?}");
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
        let info = evaluate_release_json(valid, &current).unwrap().expect("expected update");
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

    #[test]
    fn url_validation_and_redirect_allowlist() {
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
            assert!(validate_https_url(bad).is_err(), "expected reject for {bad:?}");
        }

        // Redirect chain within allowlist & hop cap succeeds.
        assert!(
            validate_redirect_chain(
                GITHUB_LATEST_RELEASE_API,
                &["https://github.com/Nemreaper/Nem-Blitz-Caller/releases/latest"]
            )
            .is_ok()
        );

        // Redirect to disallowed host fails.
        assert!(
            validate_redirect_chain(GITHUB_LATEST_RELEASE_API, &["https://evil.example/payload"]).is_err()
        );

        // Exceeding MAX_REDIRECT_HOPS fails.
        let six_hops = [GITHUB_RELEASES_URL; 6];
        assert!(validate_redirect_chain(GITHUB_LATEST_RELEASE_API, &six_hops).is_err());
    }

    #[test]
    fn release_url_validation_enforces_github_releases_prefix_and_safe_chars() {
        assert!(validate_release_url(GITHUB_RELEASES_URL).is_ok());
        assert!(
            validate_release_url("https://github.com/Nemreaper/Nem-Blitz-Caller/releases/tag/v0.4.1").is_ok()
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
            assert!(validate_release_url(bad).is_err(), "expected reject for {bad:?}");
        }
    }

    #[test]
    fn controller_snooze_and_pill_visibility_rules() {
        let mut ctrl = UpdaterController::new();
        assert_eq!(ctrl.top_pill_label(), None);

        let info = ReleaseInfo {
            version: "0.4.1".to_string(),
            summary: Some("Compact drawers".to_string()),
            release_url: "https://github.com/Nemreaper/Nem-Blitz-Caller/releases/tag/v0.4.1".to_string(),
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
                Err(io::Error::new(io::ErrorKind::TimedOut, "simulated read timeout"))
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
        assert!(err.contains("size cap"), "expected size cap error, got: {err}");

        struct RefusedReader;
        impl Read for RefusedReader {
            fn read(&mut self, _buf: &mut [u8]) -> io::Result<usize> {
                Err(io::Error::new(io::ErrorKind::ConnectionRefused, "offline"))
            }
        }
        let mut refused = RefusedReader;
        let err = read_bounded_from_reader(&mut refused, MAX_METADATA_BYTES, deadline).unwrap_err();
        assert!(err.contains("offline"), "expected immediate non-retryable error, got: {err}");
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
        tx.send(WorkerEvent::CheckDone { manual: false, result: Err(()) }).unwrap();
        ctrl.poll();
        assert_eq!(ctrl.state(), &UpdaterState::Idle);
        assert!(!ctrl.drawer_open());

        // Manual error -> Error (drawer opens), dismiss -> Idle.
        let (tx, rx) = mpsc::channel();
        ctrl.state = UpdaterState::Checking { manual: true };
        ctrl.rx = Some(rx);
        tx.send(WorkerEvent::CheckDone { manual: true, result: Err(()) }).unwrap();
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
        assert!(!ctrl.is_busy(), "disconnected worker must clear Checking state");
        assert!(matches!(ctrl.state(), UpdaterState::Error { .. }));
    }
}
