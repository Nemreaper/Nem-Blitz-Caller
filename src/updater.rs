//! Pure-Rust HTTPS + SHA-256 in-app auto-updater for Nem: Blitz Caller (Windows + macOS).
//!
//! Security model:
//! - Background or manual HTTPS check against GitHub Releases (`rustls` + `ring`, zero OpenSSL/AWS-LC).
//! - Manual hop-by-hop redirect validation against a strict host allowlist (HTTPS only, max 5 hops,
//!   no userinfo, no IP literals, no non-default ports).
//! - Mandatory fail-closed SHA-256 verification against `SHA256SUMS.txt` from the same release.
//! - Zip-slip, backslash-traversal, absolute-path, drive-prefix, symlink, and size-cap defenses.
//! - Safe atomic OS apply on Windows (`MoveFileExW` + `.old` rollback/cleanup) and macOS
//!   (in-place swap when writable and not App Translocated, otherwise Finder reveal fallback).

use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{self, Cursor, Read, Seek, Write};
use std::path::{Component, Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use eframe::egui;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
use url::{Host, Url};

use crate::platform;

pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const GITHUB_LATEST_RELEASE_API: &str =
    "https://api.github.com/repos/Nemreaper/Nem-Blitz-Caller/releases/latest";
pub const GITHUB_RELEASES_URL: &str =
    "https://github.com/Nemreaper/Nem-Blitz-Caller/releases/latest";
pub const SHA256SUMS_FILENAME: &str = "SHA256SUMS.txt";

pub const ALLOWED_HOSTS: &[&str] = &[
    "api.github.com",
    "github.com",
    "objects.githubusercontent.com",
    "release-assets.githubusercontent.com",
];

pub const MAX_REDIRECT_HOPS: usize = 5;
pub const MAX_METADATA_BYTES: u64 = 64 * 1024;
pub const MAX_ARCHIVE_BYTES: u64 = 100 * 1024 * 1024;
pub const MAX_EXTRACTED_BYTES: u64 = 250 * 1024 * 1024;
pub const MAX_ZIP_ENTRIES: usize = 2048;

pub const SOCKET_READ_TIMEOUT: Duration = Duration::from_secs(2);
pub const METADATA_TIMEOUT: Duration = Duration::from_secs(15);
pub const ARCHIVE_DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(180);

// Verbatim microcopy (3. Publisher)
pub const MSG_CHECK_FAILED: &str =
    "Couldn't check for updates. Check your connection and try again, or open GitHub Releases.";
pub const MSG_DOWNLOAD_FAILED: &str =
    "Download failed. Check your connection and click Retry, or open GitHub Releases.";
pub const MSG_SHA256_MISMATCH: &str =
    "Update aborted: SHA-256 checksum didn't match the release manifest. Nothing was changed.";
pub const MSG_MACOS_PERMISSION_DENIED: &str = "Couldn't replace the app in /Applications due to permissions. Click Show in Finder and drag the new app into Applications manually.";
pub const MSG_CANCELLED: &str = "Update cancelled.";
pub const MSG_MACOS_GATEKEEPER_NOTE: &str =
    "Note: macOS may ask for Open Anyway once on the new version.";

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
    pub asset_name: String,
    pub asset_url: String,
    pub asset_size: Option<u64>,
    pub checksum_url: Option<String>,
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
    #[serde(default)]
    assets: Vec<GhAsset>,
}

#[derive(Deserialize)]
struct GhAsset {
    name: String,
    browser_download_url: String,
    #[serde(default)]
    size: u64,
}

pub fn expected_asset_name_for_platform(version: &SemVer, is_macos: bool) -> String {
    if is_macos {
        format!("NemBlitzCaller-v{version}-macOS-Universal.zip")
    } else {
        "NemBlitzCaller-win64.zip".to_string()
    }
}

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
            return Some(collapsed);
        }
    }
    None
}

fn evaluate_release_json(
    json_bytes: &[u8],
    current: &SemVer,
    is_macos: bool,
) -> Result<Option<ReleaseInfo>, String> {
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

    let target_name = expected_asset_name_for_platform(&latest, is_macos);
    let Some(asset) = release.assets.iter().find(|a| a.name == target_name) else {
        return Ok(None);
    };

    validate_https_url(&asset.browser_download_url)?;

    let checksum_url = match release.assets.iter().find(|a| a.name == SHA256SUMS_FILENAME) {
        Some(cs) => {
            validate_https_url(&cs.browser_download_url)?;
            Some(cs.browser_download_url.clone())
        }
        None => None,
    };

    let release_url = if !release.html_url.is_empty() && validate_https_url(&release.html_url).is_ok() {
        release.html_url
    } else {
        GITHUB_RELEASES_URL.to_string()
    };

    Ok(Some(ReleaseInfo {
        version: latest.to_string(),
        summary: summarize_release_body(release.body.as_deref()),
        release_url,
        asset_name: target_name,
        asset_url: asset.browser_download_url.clone(),
        asset_size: (asset.size > 0).then_some(asset.size),
        checksum_url,
    }))
}

// -------------------------------------------------- URL & redirect security

/// Validates an updater URL against strict HTTPS + allowlist + anti-SSRF rules.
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

// ----------------------------------------------------- SHA256SUMS.txt parser

fn is_valid_manifest_filename(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && !name.contains('/')
        && !name.contains('\\')
        && !name.contains('\0')
        && !name.chars().any(|c| c.is_control() || c.is_whitespace())
}

/// Parses standard `sha256sum` output (`<64-hex>  <exact-filename>\n`) and returns the lowercase
/// 64-hex digest for `expected_filename`.
///
/// Validates EVERY non-empty line in the entire manifest and rejects any malformed row or any
/// duplicate filename (identical or conflicting, for any asset in the manifest).
pub fn parse_sha256sums(content: &str, expected_filename: &str) -> Result<String, String> {
    if !is_valid_manifest_filename(expected_filename) {
        return Err("invalid target filename".to_string());
    }

    let mut seen_filenames: HashSet<String> = HashSet::new();
    let mut matched: Option<String> = None;

    for line in content.lines() {
        if line.is_empty() {
            continue;
        }
        if line.contains('\r') {
            return Err("malformed line in SHA256SUMS.txt".to_string());
        }
        let Some((hash_part, file_part)) = line.split_once("  ") else {
            return Err("malformed line in SHA256SUMS.txt".to_string());
        };
        if hash_part.len() != 64 || !hash_part.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err("malformed SHA-256 digest in manifest".to_string());
        }
        if !is_valid_manifest_filename(file_part) {
            return Err("malformed filename in SHA256SUMS.txt".to_string());
        }
        if !seen_filenames.insert(file_part.to_string()) {
            return Err(format!("duplicate SHA-256 entry for {file_part}"));
        }
        if file_part == expected_filename {
            matched = Some(hash_part.to_ascii_lowercase());
        }
    }

    matched.ok_or_else(|| format!("missing SHA-256 entry for {expected_filename}"))
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

pub fn sha256_bytes_hex(bytes: &[u8], cancel: &AtomicBool) -> Result<String, InternalError> {
    let mut hasher = Sha256::new();
    for chunk in bytes.chunks(64 * 1024) {
        if cancel.load(Ordering::Relaxed) {
            return Err(InternalError::Cancelled);
        }
        hasher.update(chunk);
    }
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(64);
    for byte in digest {
        use std::fmt::Write as _;
        let _ = write!(&mut hex, "{byte:02x}");
    }
    Ok(hex)
}

// -------------------------------------------------- Zip-slip safe extraction

/// Validates a ZIP entry path against absolute paths, drive prefixes, NUL bytes, and `..` traversal
/// (across both `/` and `\` separators).
pub fn validate_zip_entry_path(raw_name: &str) -> Result<PathBuf, String> {
    if raw_name.is_empty() {
        return Err("empty ZIP entry name".to_string());
    }
    if raw_name.contains('\0') {
        return Err("ZIP entry contains NUL byte".to_string());
    }
    if raw_name.starts_with('/') || raw_name.starts_with('\\') {
        return Err(format!("absolute ZIP entry rejected: {raw_name}"));
    }

    let mut clean = PathBuf::new();
    for segment in raw_name.split(['/', '\\']) {
        if segment.is_empty() || segment == "." {
            continue;
        }
        if segment == ".." {
            return Err(format!("path traversal rejected: {raw_name}"));
        }
        if segment.contains(':') {
            return Err(format!("drive prefix or stream rejected: {raw_name}"));
        }
        clean.push(segment);
    }

    if clean.as_os_str().is_empty() {
        return Err(format!("empty normalized ZIP path: {raw_name}"));
    }
    for comp in clean.components() {
        if !matches!(comp, Component::Normal(_)) {
            return Err(format!("non-normal path component rejected: {raw_name}"));
        }
    }
    Ok(clean)
}

pub fn extract_zip_from_reader<R: Read + Seek>(
    reader: R,
    dest_dir: &Path,
    max_total_bytes: u64,
    cancel: &AtomicBool,
) -> Result<(), InternalError> {
    let mut archive =
        zip::ZipArchive::new(reader).map_err(|e| InternalError::Download(e.to_string()))?;

    if archive.len() > MAX_ZIP_ENTRIES {
        return Err(InternalError::Download(format!(
            "archive exceeds maximum entry count ({} > {MAX_ZIP_ENTRIES})",
            archive.len()
        )));
    }

    fs::create_dir_all(dest_dir).map_err(|e| InternalError::Download(e.to_string()))?;

    let mut total_written: u64 = 0;
    let mut buf = [0u8; 16 * 1024];

    for i in 0..archive.len() {
        if cancel.load(Ordering::Relaxed) {
            return Err(InternalError::Cancelled);
        }
        let mut entry = archive
            .by_index(i)
            .map_err(|e| InternalError::Download(e.to_string()))?;

        let raw_name = entry
            .name()
            .map_err(|e| InternalError::Download(e.to_string()))?
            .into_owned();

        // Reject Unix symlinks and special non-file/non-dir modes.
        if entry.is_symlink() {
            return Err(InternalError::Download(format!(
                "symlink rejected in archive: {raw_name}"
            )));
        }
        if let Some(mode) = entry.unix_mode() {
            let file_type = mode & 0o170000;
            if file_type == 0o120000 {
                return Err(InternalError::Download(format!(
                    "Unix symlink rejected in archive: {raw_name}"
                )));
            }
            if file_type != 0 && file_type != 0o100000 && file_type != 0o040000 {
                return Err(InternalError::Download(format!(
                    "special file mode rejected in archive: {raw_name}"
                )));
            }
        }

        let rel = validate_zip_entry_path(&raw_name).map_err(InternalError::Download)?;
        let out_path = dest_dir.join(&rel);

        if entry.is_dir() || raw_name.ends_with('/') || raw_name.ends_with('\\') {
            fs::create_dir_all(&out_path).map_err(|e| InternalError::Download(e.to_string()))?;
            continue;
        }

        if total_written.saturating_add(entry.size()) > max_total_bytes {
            return Err(InternalError::Download(
                "extracted archive exceeds size limit".to_string(),
            ));
        }

        if let Some(parent) = out_path.parent() {
            fs::create_dir_all(parent).map_err(|e| InternalError::Download(e.to_string()))?;
        }

        let mut out_file =
            File::create(&out_path).map_err(|e| InternalError::Download(e.to_string()))?;
        loop {
            if cancel.load(Ordering::Relaxed) {
                return Err(InternalError::Cancelled);
            }
            let n = entry
                .read(&mut buf)
                .map_err(|e| InternalError::Download(e.to_string()))?;
            if n == 0 {
                break;
            }
            total_written = total_written.saturating_add(n as u64);
            if total_written > max_total_bytes {
                return Err(InternalError::Download(
                    "extracted archive exceeds size limit".to_string(),
                ));
            }
            out_file
                .write_all(&buf[..n])
                .map_err(|e| InternalError::Download(e.to_string()))?;
        }
        out_file
            .flush()
            .map_err(|e| InternalError::Download(e.to_string()))?;

        #[cfg(unix)]
        if let Some(mode) = entry.unix_mode() {
            use std::os::unix::fs::PermissionsExt;
            let perm = if (mode & 0o111) != 0 { 0o755 } else { 0o644 };
            fs::set_permissions(&out_path, fs::Permissions::from_mode(perm))
                .map_err(|e| InternalError::Download(e.to_string()))?;
        }
    }

    Ok(())
}

#[allow(dead_code)]
pub fn extract_zip_safely(
    zip_path: &Path,
    dest_dir: &Path,
    max_total_bytes: u64,
    cancel: &AtomicBool,
) -> Result<(), InternalError> {
    let file = File::open(zip_path).map_err(|e| InternalError::Download(e.to_string()))?;
    extract_zip_from_reader(file, dest_dir, max_total_bytes, cancel)
}

// ------------------------------------------------------------ HTTP transport

#[derive(Debug)]
pub enum InternalError {
    Download(#[allow(dead_code)] String),
    Apply(String),
    ChecksumMismatch,
    Cancelled,
}

fn format_worker_error(err: InternalError) -> String {
    match err {
        InternalError::Cancelled => MSG_CANCELLED.to_string(),
        InternalError::ChecksumMismatch => MSG_SHA256_MISMATCH.to_string(),
        InternalError::Download(_) => MSG_DOWNLOAD_FAILED.to_string(),
        InternalError::Apply(detail) => format!("Update failed to apply: {detail}"),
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
        .timeout_recv_body(Some(ARCHIVE_DOWNLOAD_TIMEOUT))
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
    accept_github_json: bool,
    cancel: &AtomicBool,
    deadline: Instant,
) -> Result<ureq::http::Response<ureq::Body>, InternalError> {
    let mut current = validate_https_url(initial_url).map_err(InternalError::Download)?;
    let user_agent = format!("Nem-Blitz-Caller/{CURRENT_VERSION}");

    for hop in 0..=MAX_REDIRECT_HOPS {
        if cancel.load(Ordering::Relaxed) {
            return Err(InternalError::Cancelled);
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err(InternalError::Download("request timed out".to_string()));
        }
        let mut req = agent.get(current.as_str()).header("User-Agent", &user_agent);
        if accept_github_json && current.host_str() == Some("api.github.com") {
            req = req.header("Accept", "application/vnd.github+json");
        }
        let resp = req
            .config()
            .timeout_global(Some(remaining))
            .build()
            .call()
            .map_err(|e| {
                if cancel.load(Ordering::Relaxed) {
                    InternalError::Cancelled
                } else {
                    InternalError::Download(e.to_string())
                }
            })?;
        let status = resp.status().as_u16();
        if matches!(status, 301 | 302 | 303 | 307 | 308) {
            if hop == MAX_REDIRECT_HOPS {
                return Err(InternalError::Download("too many redirects".to_string()));
            }
            let loc = resp
                .headers()
                .get("location")
                .and_then(|v| v.to_str().ok())
                .ok_or_else(|| InternalError::Download("redirect missing Location header".to_string()))?;
            current = resolve_redirect_url(&current, loc).map_err(InternalError::Download)?;
            continue;
        }
        if status == 200 {
            return Ok(resp);
        }
        return Err(InternalError::Download(format!("unexpected HTTP status {status}")));
    }

    Err(InternalError::Download("too many redirects".to_string()))
}

fn read_bounded_from_reader<R: Read>(
    reader: &mut R,
    max_bytes: u64,
    total_hint: Option<u64>,
    cancel: &AtomicBool,
    deadline: Instant,
    mut on_progress: impl FnMut(u64, Option<u64>),
) -> Result<Vec<u8>, InternalError> {
    let mut out = Vec::new();
    let mut buf = [0u8; 16 * 1024];
    let mut downloaded: u64 = 0;
    let mut last_reported: u64 = 0;

    on_progress(0, total_hint);

    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(InternalError::Cancelled);
        }
        if Instant::now() >= deadline {
            return Err(InternalError::Download("request timed out".to_string()));
        }
        let n = match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => n,
            Err(err) if is_retryable_read_timeout(&err) => {
                if cancel.load(Ordering::Relaxed) {
                    return Err(InternalError::Cancelled);
                }
                if Instant::now() >= deadline {
                    return Err(InternalError::Download("request timed out".to_string()));
                }
                continue;
            }
            Err(err) => {
                if cancel.load(Ordering::Relaxed) {
                    return Err(InternalError::Cancelled);
                }
                return Err(InternalError::Download(err.to_string()));
            }
        };
        downloaded = downloaded.saturating_add(n as u64);
        if downloaded > max_bytes {
            return Err(InternalError::Download("response exceeds size cap".to_string()));
        }
        out.extend_from_slice(&buf[..n]);
        if downloaded.saturating_sub(last_reported) >= 64 * 1024 {
            last_reported = downloaded;
            on_progress(downloaded, total_hint);
        }
    }

    on_progress(downloaded, total_hint);
    Ok(out)
}

fn read_bounded_bytes(
    mut resp: ureq::http::Response<ureq::Body>,
    max_bytes: u64,
    cancel: &AtomicBool,
    deadline: Instant,
) -> Result<Vec<u8>, InternalError> {
    if let Some(len) = resp
        .headers()
        .get("content-length")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.parse::<u64>().ok())
        && len > max_bytes
    {
        return Err(InternalError::Download("response exceeds size cap".to_string()));
    }

    let mut reader = resp.body_mut().as_reader();
    read_bounded_from_reader(&mut reader, max_bytes, None, cancel, deadline, |_, _| {})
}

fn download_bounded_to_vec(
    mut resp: ureq::http::Response<ureq::Body>,
    max_bytes: u64,
    fallback_total: Option<u64>,
    cancel: &AtomicBool,
    deadline: Instant,
    on_progress: impl FnMut(u64, Option<u64>),
) -> Result<Vec<u8>, InternalError> {
    let header_len = resp
        .headers()
        .get("content-length")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.parse::<u64>().ok());
    if let Some(len) = header_len
        && len > max_bytes
    {
        return Err(InternalError::Download("archive exceeds 100 MiB cap".to_string()));
    }
    let total = header_len.or(fallback_total);

    let mut reader = resp.body_mut().as_reader();
    read_bounded_from_reader(&mut reader, max_bytes, total, cancel, deadline, on_progress)
}

// --------------------------------------------------------- OS apply & paths

fn updates_root_dir_in(base: &Path) -> Result<PathBuf, String> {
    let dir = base.join("updates");
    fs::create_dir_all(&dir).map_err(|e| format!("failed to create updates dir: {e}"))?;
    Ok(dir)
}

#[cfg(target_os = "macos")]
fn updates_root_dir() -> Result<PathBuf, String> {
    let base = platform::app_data_dir()
        .ok_or_else(|| "unable to resolve canonical app data directory".to_string())?;
    updates_root_dir_in(&base)
}

fn fresh_staging_dir_in(base: &Path, version: &str) -> Result<PathBuf, String> {
    let root = updates_root_dir_in(base)?;
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let stage = root.join(format!("stage-v{version}-{}-{nanos}", std::process::id()));
    fs::create_dir_all(&stage).map_err(|e| format!("failed to create staging dir: {e}"))?;
    Ok(stage)
}

fn fresh_staging_dir(version: &str) -> Result<PathBuf, String> {
    let base = platform::app_data_dir()
        .ok_or_else(|| "unable to resolve canonical app data directory".to_string())?;
    fresh_staging_dir_in(&base, version)
}

/// Validates `SHA256SUMS.txt`, obtains the release ZIP in memory, verifies its SHA-256 digest in
/// memory, and ONLY AFTER SHA-256 passes creates the staging directory and extracts the verified
/// archive onto disk. Guarantees zero filesystem side effects on manifest or checksum failure.
fn stage_verified_archive<D, V, F>(
    sums_text: &str,
    asset_name: &str,
    download_zip: D,
    on_verifying: V,
    stage_dir_factory: F,
    cancel: &AtomicBool,
) -> Result<(PathBuf, PathBuf), InternalError>
where
    D: FnOnce() -> Result<Vec<u8>, InternalError>,
    V: FnOnce(),
    F: FnOnce() -> Result<PathBuf, String>,
{
    let expected_hash =
        parse_sha256sums(sums_text, asset_name).map_err(|_| InternalError::ChecksumMismatch)?;

    let zip_bytes = download_zip()?;

    on_verifying();
    let actual_hash = sha256_bytes_hex(&zip_bytes, cancel)?;
    if !constant_time_eq(actual_hash.as_bytes(), expected_hash.as_bytes()) {
        return Err(InternalError::ChecksumMismatch);
    }

    if cancel.load(Ordering::Relaxed) {
        return Err(InternalError::Cancelled);
    }

    let stage_dir = stage_dir_factory().map_err(InternalError::Download)?;
    let extract_dir = stage_dir.join("extracted");
    if let Err(err) =
        extract_zip_from_reader(Cursor::new(zip_bytes), &extract_dir, MAX_EXTRACTED_BYTES, cancel)
    {
        let _ = fs::remove_dir_all(&stage_dir);
        return Err(err);
    }

    Ok((stage_dir, extract_dir))
}

/// Computes `<exe>.old` without stripping `.exe`.
pub fn old_binary_path(exe_path: &Path) -> PathBuf {
    let mut os = exe_path.as_os_str().to_os_string();
    os.push(".old");
    PathBuf::from(os)
}

fn new_binary_temp_path(exe_path: &Path) -> PathBuf {
    let mut os = exe_path.as_os_str().to_os_string();
    os.push(".new");
    PathBuf::from(os)
}

/// Silently removes a leftover `<exe>.old` binary left by a previous Windows in-place update.
pub fn cleanup_stale_old_binary_at(exe_path: &Path) {
    let old = old_binary_path(exe_path);
    if old.exists() {
        let _ = fs::remove_file(&old);
    }
}

/// Startup hook called in `main()` to clean up leftover `<current_exe>.old` on Windows.
pub fn cleanup_stale_old_binary() {
    #[cfg(windows)]
    if let Ok(exe) = std::env::current_exe() {
        cleanup_stale_old_binary_at(&exe);
    }
}

#[cfg(windows)]
mod win_fs {
    use std::ffi::OsStr;
    use std::io;
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;

    const MOVEFILE_REPLACE_EXISTING: u32 = 0x1;
    const MOVEFILE_WRITE_THROUGH: u32 = 0x8;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn MoveFileExW(existing: *const u16, new: *const u16, flags: u32) -> i32;
    }

    fn to_wide(p: &Path) -> Vec<u16> {
        OsStr::new(p)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    }

    pub fn move_file_replace(src: &Path, dst: &Path) -> io::Result<()> {
        let s = to_wide(src);
        let d = to_wide(dst);
        let ok = unsafe {
            MoveFileExW(
                s.as_ptr(),
                d.as_ptr(),
                MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
            )
        };
        if ok != 0 {
            Ok(())
        } else {
            Err(io::Error::last_os_error())
        }
    }
}

#[cfg(not(windows))]
mod win_fs {
    use std::fs;
    use std::io;
    use std::path::Path;

    pub fn move_file_replace(src: &Path, dst: &Path) -> io::Result<()> {
        fs::rename(src, dst)
    }
}

/// Atomically swaps `current_exe` with `staged_exe`:
/// 1. Copies `staged_exe` to `<current_exe>.new` (same volume, non-destructive if target dir is read-only).
/// 2. Renames `current_exe` -> `<current_exe>.old` via `move_fn` (`MoveFileExW` on Windows).
/// 3. Moves `<current_exe>.new` -> `current_exe`; rolls back `<current_exe>.old` -> `current_exe`
///    and explicitly checks/surfaces any rollback failure.
fn swap_binary_in_place_with<M>(
    current_exe: &Path,
    staged_exe: &Path,
    mut move_fn: M,
) -> Result<PathBuf, String>
where
    M: FnMut(&Path, &Path) -> io::Result<()>,
{
    let meta = fs::symlink_metadata(staged_exe)
        .map_err(|e| format!("staged binary missing: {e}"))?;
    if !meta.file_type().is_file() {
        return Err("staged binary is not a regular file".to_string());
    }

    let old_exe = old_binary_path(current_exe);
    let new_exe = new_binary_temp_path(current_exe);

    let live_exists = fs::symlink_metadata(current_exe).is_ok();
    let backup_exists = fs::symlink_metadata(&old_exe).is_ok();
    if backup_exists {
        if !live_exists {
            return Err(format!(
                "refusing to overwrite backup {}: live executable {} is missing after a prior failed update; restore the backup before retrying",
                old_exe.display(),
                current_exe.display()
            ));
        }
        return Err(format!(
            "refusing to overwrite existing backup {} while retrying update; restore or remove it before retrying",
            old_exe.display()
        ));
    }

    let _ = fs::remove_file(&new_exe);
    fs::copy(staged_exe, &new_exe)
        .map_err(|e| format!("failed to stage new binary beside executable: {e}"))?;

    if let Err(e) = move_fn(current_exe, &old_exe) {
        let _ = fs::remove_file(&new_exe);
        return Err(format!("failed to rename current executable: {e}"));
    }

    if let Err(e) = move_fn(&new_exe, current_exe) {
        let rollback = move_fn(&old_exe, current_exe);
        let _ = fs::remove_file(&new_exe);
        return match rollback {
            Ok(()) => Err(format!(
                "failed to install replacement binary: {e} (rolled back to previous executable)"
            )),
            Err(rb_err) => Err(format!(
                "failed to install replacement binary: {e}; rollback {} -> {} failed: {rb_err}",
                old_exe.display(),
                current_exe.display()
            )),
        };
    }

    Ok(old_exe)
}

#[allow(dead_code)]
pub fn swap_binary_in_place(current_exe: &Path, staged_exe: &Path) -> Result<PathBuf, String> {
    swap_binary_in_place_with(current_exe, staged_exe, win_fs::move_file_replace)
}

#[cfg_attr(not(windows), allow(dead_code))]
fn apply_windows_swap_and_launch<M, S>(
    current_exe: &Path,
    staged_exe: &Path,
    version: &str,
    mut move_fn: M,
    spawn_fn: S,
) -> Result<ApplyOutcome, String>
where
    M: FnMut(&Path, &Path) -> io::Result<()>,
    S: FnOnce(&Path) -> io::Result<()>,
{
    let old_exe = swap_binary_in_place_with(current_exe, staged_exe, &mut move_fn)?;
    if let Err(spawn_err) = spawn_fn(current_exe) {
        return match move_fn(&old_exe, current_exe) {
            Ok(()) => Err(format!(
                "failed to relaunch updated binary: {spawn_err} (rolled back to previous executable)"
            )),
            Err(rb_err) => Err(format!(
                "failed to relaunch updated binary: {spawn_err}; rollback {} -> {} failed: {rb_err}",
                old_exe.display(),
                current_exe.display()
            )),
        };
    }
    Ok(ApplyOutcome::Restarting {
        version: version.to_string(),
    })
}

#[allow(dead_code)]
fn find_staged_windows_exe(stage_dir: &Path) -> Option<PathBuf> {
    let direct = stage_dir.join("NemBlitzCaller.exe");
    if direct.is_file() {
        return Some(direct);
    }
    let nested = stage_dir.join("NemBlitzCaller").join("NemBlitzCaller.exe");
    if nested.is_file() {
        return Some(nested);
    }
    None
}

#[allow(dead_code)]
fn find_staged_macos_app(stage_dir: &Path) -> Option<PathBuf> {
    let direct = stage_dir.join("Nem Blitz Caller.app");
    if direct.is_dir() {
        return Some(direct);
    }
    None
}

#[allow(dead_code)]
fn running_macos_app_bundle(exe_path: &Path) -> Option<PathBuf> {
    let macos_dir = exe_path.parent()?;
    if macos_dir.file_name().and_then(|s| s.to_str()) != Some("MacOS") {
        return None;
    }
    let contents_dir = macos_dir.parent()?;
    if contents_dir.file_name().and_then(|s| s.to_str()) != Some("Contents") {
        return None;
    }
    let app_dir = contents_dir.parent()?;
    let name = app_dir.file_name().and_then(|s| s.to_str())?;
    if name.ends_with(".app") {
        Some(app_dir.to_path_buf())
    } else {
        None
    }
}

#[allow(dead_code)]
fn is_app_translocated(path: &Path) -> bool {
    path.to_string_lossy().contains("/AppTranslocation/")
}

#[allow(dead_code)]
fn dir_is_writable(dir: &Path) -> bool {
    let probe = dir.join(format!(".nbc_write_probe_{}", std::process::id()));
    match File::create(&probe) {
        Ok(_) => {
            let _ = fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

#[allow(dead_code)]
fn copy_dir_recursive(src: &Path, dst: &Path) -> io::Result<()> {
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let file_type = entry.file_type()?;
        if file_type.is_symlink() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "symlink rejected during app bundle copy",
            ));
        }
        let target = dst.join(entry.file_name());
        if file_type.is_dir() {
            copy_dir_recursive(&entry.path(), &target)?;
        } else if file_type.is_file() {
            fs::copy(entry.path(), &target)?;
            #[cfg(unix)]
            {
                let perms = entry.metadata()?.permissions();
                fs::set_permissions(&target, perms)?;
            }
        }
    }
    Ok(())
}

/// Reveals a staged `.app` bundle or file in Finder on macOS.
pub fn reveal_in_finder(path: &Path) {
    #[cfg(target_os = "macos")]
    {
        let _ = Command::new("open").arg("-R").arg(path).spawn();
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = path;
    }
}

/// Opens a validated HTTPS GitHub URL in the user's default browser.
pub fn open_url_in_browser(raw_url: &str) {
    let Ok(url) = validate_https_url(raw_url) else {
        return;
    };
    let s = url.as_str();
    #[cfg(windows)]
    {
        let _ = Command::new("rundll32")
            .args(["url.dll,FileProtocolHandler", s])
            .spawn();
    }
    #[cfg(target_os = "macos")]
    {
        let _ = Command::new("open").arg(s).spawn();
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let _ = Command::new("xdg-open").arg(s).spawn();
    }
}

// ------------------------------------------------------ Apply orchestration

enum ApplyOutcome {
    Restarting {
        version: String,
    },
    #[allow(dead_code)]
    MacOsFinderFallback {
        version: String,
        app_path: PathBuf,
        permission_denied: bool,
    },
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn validate_macos_app_bundle(staged_app: &Path) -> Result<(), String> {
    let root_meta = fs::symlink_metadata(staged_app)
        .map_err(|e| format!("app bundle root missing: {e}"))?;
    if root_meta.file_type().is_symlink() || !root_meta.file_type().is_dir() {
        return Err("app bundle root must be a regular directory (symlinks rejected)".to_string());
    }

    let contents_dir = staged_app.join("Contents");
    let contents_meta = fs::symlink_metadata(&contents_dir)
        .map_err(|e| format!("app bundle missing Contents directory: {e}"))?;
    if contents_meta.file_type().is_symlink() || !contents_meta.file_type().is_dir() {
        return Err(
            "app bundle Contents must be a regular directory (symlinks rejected)".to_string(),
        );
    }

    let macos_dir = contents_dir.join("MacOS");
    let macos_meta = fs::symlink_metadata(&macos_dir)
        .map_err(|e| format!("app bundle missing Contents/MacOS directory: {e}"))?;
    if macos_meta.file_type().is_symlink() || !macos_meta.file_type().is_dir() {
        return Err(
            "app bundle Contents/MacOS must be a regular directory (symlinks rejected)".to_string(),
        );
    }

    let plist_path = contents_dir.join("Info.plist");
    let plist_meta = fs::symlink_metadata(&plist_path)
        .map_err(|e| format!("app bundle missing Contents/Info.plist: {e}"))?;
    if plist_meta.file_type().is_symlink() || !plist_meta.file_type().is_file() {
        return Err(
            "app bundle Contents/Info.plist must be a regular file (symlinks rejected)".to_string(),
        );
    }

    let bin_path = macos_dir.join("NemBlitzCaller");
    let bin_meta = fs::symlink_metadata(&bin_path)
        .map_err(|e| format!("app bundle missing NemBlitzCaller binary: {e}"))?;
    if bin_meta.file_type().is_symlink() || !bin_meta.file_type().is_file() {
        return Err("app bundle binary must be a regular file (symlinks rejected)".to_string());
    }

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&bin_path, fs::Permissions::from_mode(0o755))
            .map_err(|e| format!("failed to set executable bit on macOS binary: {e}"))?;
    }

    Ok(())
}

#[cfg(target_os = "macos")]
fn launch_macos_app(app_dst: &Path) -> Result<(), String> {
    let status = Command::new("open")
        .args(["-n"])
        .arg(app_dst)
        .status()
        .map_err(|e| format!("failed to spawn open: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(match status.code() {
            Some(code) => format!("open exited with status code {code}"),
            None => "open terminated by signal".to_string(),
        })
    }
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
#[derive(Debug, PartialEq, Eq)]
enum MacOsSwapOutcome {
    Restarted,
    FallbackToFinder { permission_denied: bool },
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn swap_macos_app_bundle_and_launch<F>(
    staged_app: &Path,
    app_dst: &Path,
    parent: &Path,
    launch_fn: F,
) -> Result<MacOsSwapOutcome, String>
where
    F: FnOnce(&Path) -> Result<(), String>,
{
    let pid = std::process::id();
    let backup = parent.join(format!(".NemBlitzCaller.old.{pid}.app"));
    let temp_dst = parent.join(format!(".NemBlitzCaller.new.{pid}.app"));
    let failed_dst = parent.join(format!(".NemBlitzCaller.failed.{pid}.app"));

    let live_exists = fs::symlink_metadata(app_dst).is_ok();
    let backup_exists = fs::symlink_metadata(&backup).is_ok();
    if backup_exists {
        if !live_exists {
            return Err(format!(
                "refusing to remove backup bundle {}: live app bundle {} is missing after a prior failed update; restore the backup before retrying",
                backup.display(),
                app_dst.display()
            ));
        }
        return Err(format!(
            "refusing to remove existing backup bundle {} while retrying update; restore or remove it before retrying",
            backup.display()
        ));
    }

    let _ = fs::remove_dir_all(&temp_dst);
    let _ = fs::remove_dir_all(&failed_dst);

    if copy_dir_recursive(staged_app, &temp_dst).is_err() {
        let _ = fs::remove_dir_all(&temp_dst);
        return Ok(MacOsSwapOutcome::FallbackToFinder {
            permission_denied: true,
        });
    }

    if fs::rename(app_dst, &backup).is_err() {
        let _ = fs::remove_dir_all(&temp_dst);
        return Ok(MacOsSwapOutcome::FallbackToFinder {
            permission_denied: true,
        });
    }

    if let Err(install_err) = fs::rename(&temp_dst, app_dst) {
        let rollback = fs::rename(&backup, app_dst);
        let _ = fs::remove_dir_all(&temp_dst);
        return match rollback {
            Ok(()) => Err(format!(
                "failed to install updated app bundle: {install_err} (rolled back to previous app bundle)"
            )),
            Err(rb_err) => Err(format!(
                "failed to install updated app bundle: {install_err}; rollback {} -> {} failed: {rb_err}",
                backup.display(),
                app_dst.display()
            )),
        };
    }

    // Keep `backup` intact until `open -n <app>` exits with status code 0.
    if let Err(launch_err) = launch_fn(app_dst) {
        if let Err(aside_err) = fs::rename(app_dst, &failed_dst) {
            return Err(format!(
                "failed to launch updated app bundle: {launch_err}; rollback failed moving new bundle aside: {aside_err}"
            ));
        }
        return match fs::rename(&backup, app_dst) {
            Ok(()) => {
                let _ = fs::remove_dir_all(&failed_dst);
                Err(format!(
                    "failed to launch updated app bundle: {launch_err} (rolled back to previous app bundle)"
                ))
            }
            Err(rb_err) => Err(format!(
                "failed to launch updated app bundle: {launch_err}; rollback {} -> {} failed: {rb_err}",
                backup.display(),
                app_dst.display()
            )),
        };
    }

    let _ = fs::remove_dir_all(&backup);
    Ok(MacOsSwapOutcome::Restarted)
}

#[cfg(windows)]
fn apply_extracted_update(stage_dir: &Path, version: &str) -> Result<ApplyOutcome, String> {
    let staged_exe = find_staged_windows_exe(stage_dir)
        .ok_or_else(|| "NemBlitzCaller.exe not found in release archive".to_string())?;
    let current_exe = std::env::current_exe()
        .map_err(|e| format!("failed to locate current executable: {e}"))?;
    let outcome = apply_windows_swap_and_launch(
        &current_exe,
        &staged_exe,
        version,
        win_fs::move_file_replace,
        |exe| Command::new(exe).spawn().map(|_| ()),
    )?;
    let _ = fs::remove_dir_all(stage_dir);
    Ok(outcome)
}

#[cfg(target_os = "macos")]
fn apply_extracted_update(stage_dir: &Path, version: &str) -> Result<ApplyOutcome, String> {
    let staged_app = find_staged_macos_app(stage_dir)
        .ok_or_else(|| "Nem Blitz Caller.app not found in release archive".to_string())?;
    validate_macos_app_bundle(&staged_app)?;

    let current_exe = std::env::current_exe().ok();
    let current_app = current_exe.as_deref().and_then(running_macos_app_bundle);

    let mut permission_denied = false;
    if let Some(app_dst) = current_app.as_deref()
        && !is_app_translocated(app_dst)
        && let Some(parent) = app_dst.parent()
    {
        if dir_is_writable(parent) {
            match swap_macos_app_bundle_and_launch(&staged_app, app_dst, parent, launch_macos_app)? {
                MacOsSwapOutcome::Restarted => {
                    let _ = fs::remove_dir_all(stage_dir);
                    return Ok(ApplyOutcome::Restarting {
                        version: version.to_string(),
                    });
                }
                MacOsSwapOutcome::FallbackToFinder {
                    permission_denied: denied,
                } => {
                    permission_denied = denied;
                }
            }
        } else {
            permission_denied = app_dst.starts_with("/Applications");
        }
    }

    // Fallback: stage verified app in ~/Library/Application Support/NemBlitzCaller/updates/vX.Y.Z/
    // and reveal it in Finder.
    let final_dir = updates_root_dir()?.join(format!("v{version}"));
    let final_app = final_dir.join("Nem Blitz Caller.app");
    let _ = fs::remove_dir_all(&final_dir);
    fs::create_dir_all(&final_dir)
        .map_err(|e| format!("failed to prepare Finder staging dir: {e}"))?;
    if fs::rename(&staged_app, &final_app).is_err() {
        copy_dir_recursive(&staged_app, &final_app)
            .map_err(|e| format!("failed to stage app bundle for Finder: {e}"))?;
    }
    let _ = fs::remove_dir_all(stage_dir);
    reveal_in_finder(&final_app);

    Ok(ApplyOutcome::MacOsFinderFallback {
        version: version.to_string(),
        app_path: final_app,
        permission_denied,
    })
}

#[cfg(not(any(windows, target_os = "macos")))]
fn apply_extracted_update(stage_dir: &Path, _version: &str) -> Result<ApplyOutcome, String> {
    let _ = fs::remove_dir_all(stage_dir);
    Err("automatic in-place apply is only supported on Windows and macOS".to_string())
}

// ------------------------------------------------ Background worker & state

enum WorkerEvent {
    CheckDone {
        manual: bool,
        result: Result<Option<ReleaseInfo>, ()>,
    },
    DownloadProgress {
        downloaded: u64,
        total: Option<u64>,
    },
    Verifying,
    Applied(ApplyOutcome),
    DownloadFailed {
        info: ReleaseInfo,
        message: String,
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
    Downloading {
        info: ReleaseInfo,
        downloaded: u64,
        total: Option<u64>,
    },
    Verifying {
        info: ReleaseInfo,
    },
    Restarting {
        version: String,
    },
    MacOsFinderFallback {
        version: String,
        app_path: PathBuf,
        permission_denied: bool,
    },
    Error {
        message: String,
        retry_release: Option<ReleaseInfo>,
        release_url: String,
    },
}

pub struct UpdaterController {
    state: UpdaterState,
    drawer_open: bool,
    snoozed_version: Option<String>,
    rx: Option<Receiver<WorkerEvent>>,
    cancel: Arc<AtomicBool>,
    should_close: bool,
}

impl UpdaterController {
    pub fn new() -> Self {
        Self {
            state: UpdaterState::Idle,
            drawer_open: false,
            snoozed_version: None,
            rx: None,
            cancel: Arc::new(AtomicBool::new(false)),
            should_close: false,
        }
    }

    pub fn state(&self) -> &UpdaterState {
        &self.state
    }

    pub fn drawer_open(&self) -> bool {
        self.drawer_open
    }

    pub fn is_busy(&self) -> bool {
        matches!(
            self.state,
            UpdaterState::Checking { .. }
                | UpdaterState::Downloading { .. }
                | UpdaterState::Verifying { .. }
                | UpdaterState::Restarting { .. }
        )
    }

    /// Returns `true` once after a verified in-place swap has launched the new process and the app should exit cleanly.
    pub fn take_should_close(&mut self) -> bool {
        std::mem::take(&mut self.should_close)
    }

    /// Label and active state for the Setup-view top-bar pill.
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
            UpdaterState::Downloading {
                info,
                downloaded,
                total,
            } => {
                if !self.drawer_open {
                    if let Some(tot) = total.filter(|&t| t > 0) {
                        let pct = ((*downloaded as f64 / tot as f64) * 100.0).clamp(0.0, 100.0) as u32;
                        return Some(format!("Updating… {pct}%"));
                    }
                    return Some("Updating…".to_string());
                }
                Some(format!("Update v{}", info.version))
            }
            UpdaterState::Verifying { info } => Some(format!("Update v{}", info.version)),
            UpdaterState::Restarting { version }
            | UpdaterState::MacOsFinderFallback { version, .. } => Some(format!("Update v{version}")),
            UpdaterState::Error {
                retry_release: Some(info),
                ..
            } => {
                if self.snoozed_version.as_deref() == Some(info.version.as_str()) && !self.drawer_open {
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

    pub fn dismiss_drawer(&mut self) {
        if let UpdaterState::Available(info) = &self.state {
            self.snoozed_version = Some(info.version.clone());
        } else if let UpdaterState::Error {
            retry_release: Some(info),
            ..
        } = &self.state
        {
            self.snoozed_version = Some(info.version.clone());
            self.state = UpdaterState::Available(info.clone());
        } else if matches!(self.state, UpdaterState::Error { retry_release: None, .. }) {
            self.state = UpdaterState::Idle;
        }
        self.drawer_open = false;
    }

    pub fn cancel_download(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }

    pub fn start_check(&mut self, manual: bool, ctx: egui::Context) {
        if matches!(
            self.state,
            UpdaterState::Checking { .. }
                | UpdaterState::Downloading { .. }
                | UpdaterState::Verifying { .. }
                | UpdaterState::Restarting { .. }
        ) {
            return;
        }

        if manual {
            self.snoozed_version = None;
        }
        self.state = UpdaterState::Checking { manual };
        let cancel = Arc::new(AtomicBool::new(false));
        self.cancel = cancel.clone();
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);

        std::thread::spawn(move || {
            let result = run_release_check(&cancel);
            let _ = tx.send(WorkerEvent::CheckDone { manual, result });
            ctx.request_repaint();
        });
    }

    pub fn start_download(&mut self, info: ReleaseInfo, ctx: egui::Context) {
        if matches!(
            self.state,
            UpdaterState::Downloading { .. }
                | UpdaterState::Verifying { .. }
                | UpdaterState::Restarting { .. }
        ) {
            return;
        }

        self.drawer_open = true;
        self.snoozed_version = None;
        self.state = UpdaterState::Downloading {
            info: info.clone(),
            downloaded: 0,
            total: info.asset_size,
        };
        let cancel = Arc::new(AtomicBool::new(false));
        self.cancel = cancel.clone();
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);

        std::thread::spawn(move || {
            run_download_verify_apply(info, &cancel, &tx, &ctx);
            ctx.request_repaint();
        });
    }

    pub fn poll(&mut self) {
        let mut clear_rx = false;
        if let Some(rx) = &self.rx {
            while let Ok(ev) = rx.try_recv() {
                match ev {
                    WorkerEvent::CheckDone { manual, result } => {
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
                                        retry_release: None,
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
                    WorkerEvent::DownloadProgress { downloaded, total } => {
                        if let UpdaterState::Downloading {
                            downloaded: d,
                            total: t,
                            ..
                        } = &mut self.state
                        {
                            *d = downloaded;
                            if total.is_some() {
                                *t = total;
                            }
                        }
                    }
                    WorkerEvent::Verifying => {
                        if let UpdaterState::Downloading { info, .. } = &self.state {
                            self.state = UpdaterState::Verifying { info: info.clone() };
                        }
                    }
                    WorkerEvent::Applied(outcome) => {
                        clear_rx = true;
                        match outcome {
                            ApplyOutcome::Restarting { version } => {
                                self.state = UpdaterState::Restarting { version };
                                self.drawer_open = true;
                                self.should_close = true;
                            }
                            ApplyOutcome::MacOsFinderFallback {
                                version,
                                app_path,
                                permission_denied,
                            } => {
                                self.state = UpdaterState::MacOsFinderFallback {
                                    version,
                                    app_path,
                                    permission_denied,
                                };
                                self.drawer_open = true;
                            }
                        }
                    }
                    WorkerEvent::DownloadFailed { info, message } => {
                        clear_rx = true;
                        self.state = UpdaterState::Error {
                            message,
                            release_url: info.release_url.clone(),
                            retry_release: Some(info),
                        };
                        self.drawer_open = true;
                    }
                }
            }
        }
        if clear_rx {
            self.rx = None;
        }
    }
}

fn run_release_check(cancel: &AtomicBool) -> Result<Option<ReleaseInfo>, ()> {
    let Some(current) = SemVer::parse_strict(CURRENT_VERSION) else {
        return Ok(None);
    };
    let agent = build_http_agent();
    let deadline = Instant::now() + METADATA_TIMEOUT;
    let resp =
        fetch_with_manual_redirects(&agent, GITHUB_LATEST_RELEASE_API, true, cancel, deadline)
            .map_err(|_| ())?;
    let body = read_bounded_bytes(resp, MAX_METADATA_BYTES, cancel, deadline).map_err(|_| ())?;
    evaluate_release_json(&body, &current, cfg!(target_os = "macos")).map_err(|_| ())
}

fn run_download_verify_apply(
    info: ReleaseInfo,
    cancel: &AtomicBool,
    tx: &Sender<WorkerEvent>,
    ctx: &egui::Context,
) {
    // Fail closed immediately if SHA256SUMS.txt is absent from the release.
    let Some(checksum_url) = info.checksum_url.as_deref() else {
        let _ = tx.send(WorkerEvent::DownloadFailed {
            info,
            message: MSG_SHA256_MISMATCH.to_string(),
        });
        return;
    };

    let mut created_stage_dir: Option<PathBuf> = None;

    let step_result: Result<ApplyOutcome, InternalError> = (|| {
        let agent = build_http_agent();

        // 1. Download SHA256SUMS.txt from the SAME release in memory (zero FS writes).
        let sums_deadline = Instant::now() + METADATA_TIMEOUT;
        let sums_resp =
            fetch_with_manual_redirects(&agent, checksum_url, false, cancel, sums_deadline)?;
        let sums_bytes =
            read_bounded_bytes(sums_resp, MAX_METADATA_BYTES, cancel, sums_deadline)?;
        let sums_text =
            String::from_utf8(sums_bytes).map_err(|_| InternalError::ChecksumMismatch)?;

        // 2-4. Validate manifest, stream ZIP in memory, verify SHA-256 in memory, and ONLY AFTER
        // SHA-256 passes create the staging dir and extract the verified ZIP onto disk.
        let (stage_dir, extract_dir) = stage_verified_archive(
            &sums_text,
            &info.asset_name,
            || {
                let dl_deadline = Instant::now() + ARCHIVE_DOWNLOAD_TIMEOUT;
                let zip_resp = fetch_with_manual_redirects(
                    &agent,
                    &info.asset_url,
                    false,
                    cancel,
                    dl_deadline,
                )?;
                download_bounded_to_vec(
                    zip_resp,
                    MAX_ARCHIVE_BYTES,
                    info.asset_size,
                    cancel,
                    dl_deadline,
                    |downloaded, total| {
                        let _ = tx.send(WorkerEvent::DownloadProgress { downloaded, total });
                        ctx.request_repaint();
                    },
                )
            },
            || {
                let _ = tx.send(WorkerEvent::Verifying);
                ctx.request_repaint();
            },
            || fresh_staging_dir(&info.version),
            cancel,
        )?;
        created_stage_dir = Some(stage_dir);

        if cancel.load(Ordering::Relaxed) {
            return Err(InternalError::Cancelled);
        }

        // 5. Apply update for active OS.
        apply_extracted_update(&extract_dir, &info.version).map_err(InternalError::Apply)
    })();

    if let Some(stage_dir) = created_stage_dir {
        let _ = fs::remove_dir_all(&stage_dir);
    }

    match step_result {
        Ok(outcome) => {
            let _ = tx.send(WorkerEvent::Applied(outcome));
        }
        Err(err) => {
            let message = format_worker_error(err);
            let _ = tx.send(WorkerEvent::DownloadFailed { info, message });
        }
    }
}

// ---------------------------------------------------------------- unit tests

#[cfg(test)]
mod tests {
    use super::*;
    use zip::write::SimpleFileOptions;

    fn unique_temp_dir(prefix: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("{prefix}_{}_{nanos}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    // 1. SemVer X.Y.Z comparison & prerelease/draft/malformed rejection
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

        // Reject malformed, missing v, prerelease, build metadata, non-3-component, non-ASCII,
        // and leading zeros in numeric components (N1).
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

        // Strict parse also rejects leading zeros while allowing single "0" components.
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
            "assets": [
                {"name": "NemBlitzCaller-win64.zip", "browser_download_url": "https://github.com/Nemreaper/Nem-Blitz-Caller/releases/download/v0.4.0/NemBlitzCaller-win64.zip", "size": 1000},
                {"name": "SHA256SUMS.txt", "browser_download_url": "https://github.com/Nemreaper/Nem-Blitz-Caller/releases/download/v0.4.0/SHA256SUMS.txt", "size": 200}
            ]
        }"#;
        assert_eq!(evaluate_release_json(draft, &current, false).unwrap(), None);

        let pre = br#"{
            "tag_name": "v0.4.0",
            "draft": false,
            "prerelease": true,
            "html_url": "https://github.com/Nemreaper/Nem-Blitz-Caller/releases/tag/v0.4.0",
            "assets": [
                {"name": "NemBlitzCaller-win64.zip", "browser_download_url": "https://github.com/Nemreaper/Nem-Blitz-Caller/releases/download/v0.4.0/NemBlitzCaller-win64.zip", "size": 1000}
            ]
        }"#;
        assert_eq!(evaluate_release_json(pre, &current, false).unwrap(), None);

        let malformed_tag = br#"{
            "tag_name": "v0.4.0-beta.1",
            "draft": false,
            "prerelease": false,
            "assets": []
        }"#;
        assert_eq!(evaluate_release_json(malformed_tag, &current, false).unwrap(), None);

        let valid = br###"{
            "tag_name": "v0.4.0",
            "draft": false,
            "prerelease": false,
            "html_url": "https://github.com/Nemreaper/Nem-Blitz-Caller/releases/tag/v0.4.0",
            "body": "## Highlights\n- Added **in-app auto-updater** with SHA-256 verification.",
            "assets": [
                {"name": "NemBlitzCaller-win64.zip", "browser_download_url": "https://github.com/Nemreaper/Nem-Blitz-Caller/releases/download/v0.4.0/NemBlitzCaller-win64.zip", "size": 2048},
                {"name": "NemBlitzCaller-v0.4.0-macOS-Universal.zip", "browser_download_url": "https://github.com/Nemreaper/Nem-Blitz-Caller/releases/download/v0.4.0/NemBlitzCaller-v0.4.0-macOS-Universal.zip", "size": 4096},
                {"name": "SHA256SUMS.txt", "browser_download_url": "https://github.com/Nemreaper/Nem-Blitz-Caller/releases/download/v0.4.0/SHA256SUMS.txt", "size": 256}
            ]
        }"###;
        let win = evaluate_release_json(valid, &current, false).unwrap().unwrap();
        assert_eq!(win.version, "0.4.0");
        assert_eq!(win.asset_name, "NemBlitzCaller-win64.zip");
        assert_eq!(
            win.summary.as_deref(),
            Some("Added in-app auto-updater with SHA-256 verification.")
        );
        assert!(win.checksum_url.is_some());

        let mac = evaluate_release_json(valid, &current, true).unwrap().unwrap();
        assert_eq!(mac.asset_name, "NemBlitzCaller-v0.4.0-macOS-Universal.zip");
    }

    // 2. Redirect hop allowlist & SSRF rejection
    #[test]
    fn url_validation_and_redirect_allowlist() {
        // Valid GitHub hosts
        for ok in [
            "https://api.github.com/repos/Nemreaper/Nem-Blitz-Caller/releases/latest",
            "https://github.com/Nemreaper/Nem-Blitz-Caller/releases/download/v0.4.0/NemBlitzCaller-win64.zip",
            "https://objects.githubusercontent.com/github-production-release-asset/12345",
            "https://release-assets.githubusercontent.com/github-production-release-asset/67890",
        ] {
            assert!(validate_https_url(ok).is_ok(), "expected allow for {ok}");
        }

        // Rejected: HTTP, bad hosts, lookalike suffixes, userinfo, IP literals, non-default ports.
        for bad in [
            "http://github.com/Nemreaper/Nem-Blitz-Caller",
            "https://evil.example.com/payload.zip",
            "https://notgithub.com/payload.zip",
            "https://sub.github.com/payload.zip",
            "https://github.com.evil.com/payload.zip",
            "https://user:pass@github.com/Nemreaper/Nem-Blitz-Caller",
            "https://user@api.github.com/repos",
            "https://127.0.0.1/latest",
            "https://169.254.169.254/latest/meta-data/",
            "https://[::1]/latest",
            "https://github.com:8443/Nemreaper/Nem-Blitz-Caller",
            "https://api.github.com:80/repos",
            "file:///etc/passwd",
        ] {
            assert!(validate_https_url(bad).is_err(), "expected reject for {bad}");
        }

        // Valid GitHub -> CDN redirect hop
        let final_url = validate_redirect_chain(
            "https://github.com/Nemreaper/Nem-Blitz-Caller/releases/download/v0.4.0/NemBlitzCaller-win64.zip",
            &[
                "https://release-assets.githubusercontent.com/asset/1",
                "https://objects.githubusercontent.com/asset/1?token=abc",
            ],
        )
        .unwrap();
        assert_eq!(final_url.host_str(), Some("objects.githubusercontent.com"));

        // Redirect escaping allowlist is rejected
        assert!(validate_redirect_chain(
            "https://github.com/Nemreaper/Nem-Blitz-Caller/releases/download/v0.4.0/NemBlitzCaller-win64.zip",
            &["https://evil.example.com/spoof.zip"],
        )
        .is_err());

        // Redirect downgrade to HTTP is rejected
        assert!(validate_redirect_chain(
            "https://github.com/Nemreaper/Nem-Blitz-Caller/releases/download/v0.4.0/NemBlitzCaller-win64.zip",
            &["http://objects.githubusercontent.com/asset/1"],
        )
        .is_err());

        // Exceeding MAX_REDIRECT_HOPS (5) is rejected
        let six_hops = [
            "https://github.com/a",
            "https://github.com/b",
            "https://github.com/c",
            "https://github.com/d",
            "https://github.com/e",
            "https://objects.githubusercontent.com/f",
        ];
        assert!(validate_redirect_chain("https://github.com/start", &six_hops).is_err());
        assert!(validate_redirect_chain("https://github.com/start", &six_hops[..5]).is_ok());
    }

    // 3. SHA256SUMS.txt parsing & fail-closed mismatch detection
    #[test]
    fn sha256sums_parsing_and_verification() {
        let win_hash = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
        let mac_hash = "fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210";
        let manifest = format!(
            "{win_hash}  NemBlitzCaller-win64.zip\n{mac_hash}  NemBlitzCaller-v0.4.0-macOS-Universal.zip\n"
        );

        assert_eq!(
            parse_sha256sums(&manifest, "NemBlitzCaller-win64.zip").unwrap(),
            win_hash
        );
        assert_eq!(
            parse_sha256sums(&manifest, "NemBlitzCaller-v0.4.0-macOS-Universal.zip").unwrap(),
            mac_hash
        );

        // Missing asset fails closed
        assert!(parse_sha256sums(&manifest, "NemBlitzBridge-120107.zip").is_err());

        // Malformed hash (too short or non-hex) fails closed
        let short_hash = "012345  NemBlitzCaller-win64.zip\n";
        assert!(parse_sha256sums(short_hash, "NemBlitzCaller-win64.zip").is_err());
        let non_hex = "zzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzz  NemBlitzCaller-win64.zip\n";
        assert!(parse_sha256sums(non_hex, "NemBlitzCaller-win64.zip").is_err());

        // Single-space separator does not match exact two-space format
        let single_space = format!("{win_hash} NemBlitzCaller-win64.zip\n");
        assert!(parse_sha256sums(&single_space, "NemBlitzCaller-win64.zip").is_err());

        // In-memory digest check + mismatch detection
        let cancel = AtomicBool::new(false);
        let computed = sha256_bytes_hex(b"nem-blitz-caller-test-payload", &cancel).unwrap();
        assert_eq!(computed.len(), 64);
        assert!(constant_time_eq(computed.as_bytes(), computed.as_bytes()));
        assert!(!constant_time_eq(computed.as_bytes(), win_hash.as_bytes()));
    }

    // 4. Zip-slip, backslash-traversal, absolute-path, and symlink rejection
    #[test]
    fn zip_extraction_rejects_traversal_absolute_and_symlinks() {
        // Direct path validator checks
        for bad in [
            "../evil.exe",
            "foo/../../evil.exe",
            "..\\evil.exe",
            "foo\\..\\..\\evil.exe",
            "/etc/passwd",
            "\\Windows\\System32\\evil.dll",
            "C:\\evil.exe",
            "C:/evil.exe",
            "dir/file:ads",
            "bad\0name.exe",
        ] {
            assert!(validate_zip_entry_path(bad).is_err(), "expected reject for {bad:?}");
        }
        assert_eq!(
            validate_zip_entry_path("NemBlitzCaller.exe").unwrap(),
            PathBuf::from("NemBlitzCaller.exe")
        );
        assert_eq!(
            validate_zip_entry_path("NemBlitzBridge\\NemBlitzBridge.lua").unwrap(),
            PathBuf::from("NemBlitzBridge").join("NemBlitzBridge.lua")
        );

        let dir = unique_temp_dir("nbc_zip_test");
        let cancel = AtomicBool::new(false);

        let make_zip = |name: &str, mode: Option<u32>, data: &[u8]| -> PathBuf {
            let mut cursor = Cursor::new(Vec::new());
            {
                let mut writer = zip::ZipWriter::new(&mut cursor);
                let mut opts = SimpleFileOptions::default();
                if let Some(m) = mode {
                    opts = opts.unix_permissions(m);
                }
                writer.start_file(name, opts).unwrap();
                writer.write_all(data).unwrap();
                writer.finish().unwrap();
            }
            let zpath = dir.join(format!("case_{}.zip", fs::read_dir(&dir).unwrap().count()));
            fs::write(&zpath, cursor.into_inner()).unwrap();
            zpath
        };

        // Zip-slip via forward slash
        let z_slip = make_zip("../escape.txt", None, b"pwn");
        assert!(extract_zip_safely(&z_slip, &dir.join("out1"), MAX_EXTRACTED_BYTES, &cancel).is_err());

        // Backslash traversal
        let z_bs = make_zip("sub\\..\\..\\escape.txt", None, b"pwn");
        assert!(extract_zip_safely(&z_bs, &dir.join("out2"), MAX_EXTRACTED_BYTES, &cancel).is_err());

        // Absolute path
        let z_abs = make_zip("/tmp/escape.txt", None, b"pwn");
        assert!(extract_zip_safely(&z_abs, &dir.join("out3"), MAX_EXTRACTED_BYTES, &cancel).is_err());

        // Unix symlink (mode 0o120777 via add_symlink)
        let z_sym = {
            let mut cursor = Cursor::new(Vec::new());
            {
                let mut writer = zip::ZipWriter::new(&mut cursor);
                writer
                    .add_symlink("link.txt", "/etc/passwd", SimpleFileOptions::default())
                    .unwrap();
                writer.finish().unwrap();
            }
            let zpath = dir.join("case_symlink.zip");
            fs::write(&zpath, cursor.into_inner()).unwrap();
            zpath
        };
        assert!(extract_zip_safely(&z_sym, &dir.join("out4"), MAX_EXTRACTED_BYTES, &cancel).is_err());

        // Size cap enforcement
        let z_big = make_zip("big.bin", None, &[0xAB; 2048]);
        assert!(extract_zip_safely(&z_big, &dir.join("out5"), 1024, &cancel).is_err());

        // Safe archive extracts cleanly
        let z_ok = make_zip("NemBlitzCaller.exe", Some(0o100755), b"MZ-valid-binary");
        let out_ok = dir.join("out_ok");
        extract_zip_safely(&z_ok, &out_ok, MAX_EXTRACTED_BYTES, &cancel).unwrap();
        assert_eq!(fs::read(out_ok.join("NemBlitzCaller.exe")).unwrap(), b"MZ-valid-binary");

        let _ = fs::remove_dir_all(&dir);
    }

    // 5. Windows .old cleanup and swap logic
    #[test]
    fn windows_old_cleanup_and_swap_logic() {
        let dir = unique_temp_dir("nbc_swap_test");
        let current_exe = dir.join("NemBlitzCaller.exe");
        let staged_exe = dir.join("staged_NemBlitzCaller.exe");

        fs::write(&current_exe, b"old-version-0.3.0").unwrap();
        fs::write(&staged_exe, b"new-version-0.4.0").unwrap();

        let old_path = swap_binary_in_place(&current_exe, &staged_exe).unwrap();
        assert_eq!(old_path, old_binary_path(&current_exe));
        assert_eq!(fs::read(&current_exe).unwrap(), b"new-version-0.4.0");
        assert_eq!(fs::read(&old_path).unwrap(), b"old-version-0.3.0");
        assert!(!new_binary_temp_path(&current_exe).exists());

        // Startup cleanup removes the leftover .old binary silently.
        cleanup_stale_old_binary_at(&current_exe);
        assert!(!old_path.exists());
        assert!(current_exe.exists());

        // Calling cleanup again when .old does not exist is a safe no-op.
        cleanup_stale_old_binary_at(&current_exe);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn macos_bundle_and_translocation_helpers() {
        let app_exe = Path::new("/Applications/Nem Blitz Caller.app/Contents/MacOS/NemBlitzCaller");
        assert_eq!(
            running_macos_app_bundle(app_exe),
            Some(PathBuf::from("/Applications/Nem Blitz Caller.app"))
        );
        assert!(!is_app_translocated(Path::new("/Applications/Nem Blitz Caller.app")));

        let translocated = Path::new(
            "/private/var/folders/xx/AppTranslocation/ABCD/d/Nem Blitz Caller.app",
        );
        assert!(is_app_translocated(translocated));

        let non_bundle = Path::new("/Users/dev/target/release/NemBlitzCaller");
        assert_eq!(running_macos_app_bundle(non_bundle), None);
    }

    #[test]
    fn controller_snooze_and_pill_visibility_rules() {
        let mut ctrl = UpdaterController::new();
        assert_eq!(ctrl.top_pill_label(), None);

        let info = ReleaseInfo {
            version: "0.4.0".to_string(),
            summary: Some("Auto-updater".to_string()),
            release_url: GITHUB_RELEASES_URL.to_string(),
            asset_name: "NemBlitzCaller-win64.zip".to_string(),
            asset_url: "https://github.com/Nemreaper/Nem-Blitz-Caller/releases/download/v0.4.0/NemBlitzCaller-win64.zip".to_string(),
            asset_size: Some(1024),
            checksum_url: Some("https://github.com/Nemreaper/Nem-Blitz-Caller/releases/download/v0.4.0/SHA256SUMS.txt".to_string()),
        };

        ctrl.state = UpdaterState::Available(info);
        assert_eq!(ctrl.top_pill_label().as_deref(), Some("Update v0.4.0"));

        ctrl.toggle_drawer();
        assert!(ctrl.drawer_open());

        // Dismissing snoozes this version for the current session and hides the pill.
        ctrl.dismiss_drawer();
        assert!(!ctrl.drawer_open());
        assert_eq!(ctrl.top_pill_label(), None);
    }

    // B1: Prompt cancellation & deadline enforcement on stalled reads returning TimedOut/WouldBlock.
    #[test]
    fn stalled_read_timeout_loop_cancels_promptly_and_enforces_deadline() {
        struct StallingReader {
            stalls_before_data: usize,
            calls: usize,
            payload: &'static [u8],
            pos: usize,
            cancel_on_call: Option<(usize, Arc<AtomicBool>)>,
            err_kind: io::ErrorKind,
        }

        impl Read for StallingReader {
            fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
                self.calls += 1;
                if let Some((trigger, ref flag)) = self.cancel_on_call
                    && self.calls == trigger
                {
                    flag.store(true, Ordering::Relaxed);
                }
                if self.calls <= self.stalls_before_data {
                    return Err(io::Error::new(self.err_kind, "simulated socket read timeout"));
                }
                if self.pos >= self.payload.len() {
                    return Ok(0);
                }
                let n = buf.len().min(self.payload.len() - self.pos);
                buf[..n].copy_from_slice(&self.payload[self.pos..self.pos + n]);
                self.pos += n;
                Ok(n)
            }
        }

        // 1. Stalled TimedOut reader aborts immediately once cancel flips true.
        let cancel = Arc::new(AtomicBool::new(false));
        let mut reader = StallingReader {
            stalls_before_data: 100,
            calls: 0,
            payload: b"never-reached",
            pos: 0,
            cancel_on_call: Some((3, cancel.clone())),
            err_kind: io::ErrorKind::TimedOut,
        };
        let res = read_bounded_from_reader(
            &mut reader,
            1024,
            None,
            &cancel,
            Instant::now() + Duration::from_secs(30),
            |_, _| {},
        );
        assert!(matches!(res, Err(InternalError::Cancelled)));
        assert_eq!(reader.calls, 3, "loop should abort immediately on cancel");

        // 2. Transient TimedOut / WouldBlock stalls recover cleanly before deadline.
        let no_cancel = AtomicBool::new(false);
        let mut recovering = StallingReader {
            stalls_before_data: 3,
            calls: 0,
            payload: b"recovered-payload",
            pos: 0,
            cancel_on_call: None,
            err_kind: io::ErrorKind::WouldBlock,
        };
        let bytes = read_bounded_from_reader(
            &mut recovering,
            1024,
            None,
            &no_cancel,
            Instant::now() + Duration::from_secs(10),
            |_, _| {},
        )
        .unwrap();
        assert_eq!(bytes, b"recovered-payload");

        // 3. Stalled reader past deadline terminates with Download timeout error.
        let mut expired = StallingReader {
            stalls_before_data: 100,
            calls: 0,
            payload: b"never",
            pos: 0,
            cancel_on_call: None,
            err_kind: io::ErrorKind::TimedOut,
        };
        let timed_out = read_bounded_from_reader(
            &mut expired,
            1024,
            None,
            &no_cancel,
            Instant::now() - Duration::from_millis(1),
            |_, _| {},
        );
        assert!(matches!(timed_out, Err(InternalError::Download(_))));

        // 4. ureq PerRead timeout wrapped via Error::into_io() is also recognized as retryable.
        let ureq_per_read = ureq::Error::Timeout(ureq::Timeout::PerRead).into_io();
        assert!(is_retryable_read_timeout(&ureq_per_read));
        let ureq_global = ureq::Error::Timeout(ureq::Timeout::Global).into_io();
        assert!(!is_retryable_read_timeout(&ureq_global));
    }

    // B2: Strict whole-manifest malformed-line rejection & whole-manifest duplicate rejection.
    #[test]
    fn sha256sums_rejects_any_malformed_line_or_duplicate_anywhere_in_manifest() {
        let h1 = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
        let h2 = "fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210";
        let h3 = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

        // Malformed unrelated line AFTER a valid target line must reject entire manifest.
        for bad_row in [
            "not-a-valid-line",
            "# comment line",
            &format!("{h2} SingleSpaceOther.zip"),
            "deadbeef  ShortHashOther.zip",
            &format!("{h2}  ../escape.zip"),
            &format!("{h2}  subdir/other.zip"),
            &format!("{h2}  other.zip extra_token"),
            &format!("{h2}   leading_space.zip"),
            "   ",
        ] {
            let manifest = format!("{h1}  NemBlitzCaller-win64.zip\n{bad_row}\n");
            assert!(
                parse_sha256sums(&manifest, "NemBlitzCaller-win64.zip").is_err(),
                "expected reject for malformed row {bad_row:?}"
            );
        }

        // Duplicate target filename (identical hash) must be rejected.
        let dup_target_same = format!(
            "{h1}  NemBlitzCaller-win64.zip\n{h1}  NemBlitzCaller-win64.zip\n"
        );
        assert!(parse_sha256sums(&dup_target_same, "NemBlitzCaller-win64.zip").is_err());

        // Duplicate target filename (conflicting hash) must be rejected.
        let dup_target_diff = format!(
            "{h1}  NemBlitzCaller-win64.zip\n{h2}  NemBlitzCaller-win64.zip\n"
        );
        assert!(parse_sha256sums(&dup_target_diff, "NemBlitzCaller-win64.zip").is_err());

        // Duplicate NON-target filename (identical hash) must reject entire manifest.
        let dup_other_same = format!(
            "{h1}  NemBlitzCaller-win64.zip\n{h2}  NemBlitzBridge-120107.zip\n{h2}  NemBlitzBridge-120107.zip\n"
        );
        assert!(parse_sha256sums(&dup_other_same, "NemBlitzCaller-win64.zip").is_err());

        // Duplicate NON-target filename (conflicting hash) must reject entire manifest.
        let dup_other_diff = format!(
            "{h1}  NemBlitzCaller-win64.zip\n{h2}  NemBlitzBridge-120107.zip\n{h3}  NemBlitzBridge-120107.zip\n"
        );
        assert!(parse_sha256sums(&dup_other_diff, "NemBlitzCaller-win64.zip").is_err());

        // Uppercase valid manifest is accepted and normalized to lowercase.
        let upper = format!(
            "{}  NemBlitzCaller-win64.zip\n{}  NemBlitzBridge-120107.zip\n",
            h1.to_ascii_uppercase(),
            h2.to_ascii_uppercase()
        );
        assert_eq!(
            parse_sha256sums(&upper, "NemBlitzCaller-win64.zip").unwrap(),
            h1
        );
    }

    // B3: Literal zero filesystem side effects before SHA-256 passes.
    #[test]
    fn zero_filesystem_side_effects_on_manifest_error_or_checksum_mismatch() {
        let base = unique_temp_dir("nbc_b3_zero_fs");
        let updates_root = base.join("updates");
        let cancel = AtomicBool::new(false);

        let mut zip_buf = Cursor::new(Vec::new());
        {
            let mut writer = zip::ZipWriter::new(&mut zip_buf);
            writer
                .start_file("NemBlitzCaller.exe", SimpleFileOptions::default())
                .unwrap();
            writer.write_all(b"MZ-valid-update-payload").unwrap();
            writer.finish().unwrap();
        }
        let valid_zip = zip_buf.into_inner();
        let valid_hash = sha256_bytes_hex(&valid_zip, &cancel).unwrap();
        let wrong_hash = "0000000000000000000000000000000000000000000000000000000000000000";

        // 1. Manifest error: updates dir is NEVER created and download is never invoked.
        let mut download_called = false;
        let err = stage_verified_archive(
            "garbage-manifest-row\n",
            "NemBlitzCaller-win64.zip",
            || {
                download_called = true;
                Ok(valid_zip.clone())
            },
            || {},
            || fresh_staging_dir_in(&base, "0.4.0"),
            &cancel,
        );
        assert!(matches!(err, Err(InternalError::ChecksumMismatch)));
        assert!(!download_called);
        assert!(
            !updates_root.exists(),
            "updates root must not be created on manifest error"
        );

        // 2. Checksum mismatch: updates dir is NEVER created.
        let bad_manifest = format!("{wrong_hash}  NemBlitzCaller-win64.zip\n");
        let err = stage_verified_archive(
            &bad_manifest,
            "NemBlitzCaller-win64.zip",
            || Ok(valid_zip.clone()),
            || {},
            || fresh_staging_dir_in(&base, "0.4.0"),
            &cancel,
        );
        assert!(matches!(err, Err(InternalError::ChecksumMismatch)));
        assert!(
            !updates_root.exists(),
            "updates root must not be created on SHA-256 mismatch"
        );

        // 3. Valid manifest + matching SHA-256 creates staging dir and extracts in-memory ZIP.
        let good_manifest = format!("{valid_hash}  NemBlitzCaller-win64.zip\n");
        let (stage_dir, extract_dir) = stage_verified_archive(
            &good_manifest,
            "NemBlitzCaller-win64.zip",
            || Ok(valid_zip.clone()),
            || {},
            || fresh_staging_dir_in(&base, "0.4.0"),
            &cancel,
        )
        .unwrap();
        assert!(updates_root.exists());
        assert_eq!(
            fs::read(extract_dir.join("NemBlitzCaller.exe")).unwrap(),
            b"MZ-valid-update-payload"
        );
        let _ = fs::remove_dir_all(&stage_dir);
        let _ = fs::remove_dir_all(&base);
    }

    // B4: Windows spawn-failure rollback and explicit rollback error propagation.
    #[test]
    fn windows_spawn_failure_rolls_back_and_propagates_rollback_errors() {
        let dir = unique_temp_dir("nbc_b4_rollback");
        let current_exe = dir.join("NemBlitzCaller.exe");
        let staged_exe = dir.join("staged_NemBlitzCaller.exe");
        let old_exe = old_binary_path(&current_exe);

        // 1. Spawn fails -> old binary is restored to current_exe.
        fs::write(&current_exe, b"old-0.3.0").unwrap();
        fs::write(&staged_exe, b"new-0.4.0").unwrap();
        let err = apply_windows_swap_and_launch(
            &current_exe,
            &staged_exe,
            "0.4.0",
            win_fs::move_file_replace,
            |_| Err(io::Error::new(io::ErrorKind::PermissionDenied, "spawn boom")),
        )
        .err()
        .expect("spawn failure must return Err");
        assert!(err.contains("spawn boom"), "unexpected error: {err}");
        assert!(err.contains("rolled back"), "unexpected error: {err}");
        assert_eq!(fs::read(&current_exe).unwrap(), b"old-0.3.0");
        assert!(!old_exe.exists(), "backup should have been moved back into place");

        // 2. Spawn fails AND rollback fails -> BOTH errors are surfaced.
        fs::write(&current_exe, b"old-0.3.0").unwrap();
        fs::write(&staged_exe, b"new-0.4.0").unwrap();
        let mut move_calls = 0usize;
        let err = apply_windows_swap_and_launch(
            &current_exe,
            &staged_exe,
            "0.4.0",
            |src, dst| {
                move_calls += 1;
                if move_calls == 3 {
                    return Err(io::Error::new(io::ErrorKind::PermissionDenied, "rollback locked"));
                }
                win_fs::move_file_replace(src, dst)
            },
            |_| Err(io::Error::new(io::ErrorKind::NotFound, "spawn failed")),
        )
        .err()
        .expect("spawn + rollback failure must return Err");
        assert!(err.contains("spawn failed"), "missing spawn error: {err}");
        assert!(err.contains("rollback locked"), "missing rollback error: {err}");

        // 3. Step-3 install move fails AND rollback move fails -> BOTH errors are surfaced.
        let _ = fs::remove_file(&old_exe);
        fs::write(&current_exe, b"old-0.3.0").unwrap();
        fs::write(&staged_exe, b"new-0.4.0").unwrap();
        let mut step_calls = 0usize;
        let err = swap_binary_in_place_with(&current_exe, &staged_exe, |src, dst| {
            step_calls += 1;
            match step_calls {
                1 => win_fs::move_file_replace(src, dst),
                2 => Err(io::Error::other("install move failed")),
                3 => Err(io::Error::other("restore move failed")),
                _ => unreachable!(),
            }
        })
        .unwrap_err();
        assert!(err.contains("install move failed"), "missing install error: {err}");
        assert!(err.contains("restore move failed"), "missing rollback error: {err}");

        let _ = fs::remove_dir_all(&dir);
    }

    // B5: macOS Info.plist validation & checked `open` relaunch with rollback.
    #[test]
    fn macos_bundle_validation_requires_info_plist_and_relaunch_failure_rolls_back() {
        let dir = unique_temp_dir("nbc_b5_macos");

        // Helper to create a minimal .app bundle
        let create_bundle = |root: &Path, marker: &[u8], with_plist: bool| {
            let macos = root.join("Contents").join("MacOS");
            fs::create_dir_all(&macos).unwrap();
            fs::write(macos.join("NemBlitzCaller"), marker).unwrap();
            if with_plist {
                fs::write(
                    root.join("Contents").join("Info.plist"),
                    b"<plist><dict></dict></plist>",
                )
                .unwrap();
            }
        };

        // 1. Missing Contents/Info.plist is rejected.
        let no_plist = dir.join("NoPlist.app");
        create_bundle(&no_plist, b"macho", false);
        let err = validate_macos_app_bundle(&no_plist).unwrap_err();
        assert!(err.contains("Info.plist"), "unexpected error: {err}");

        // 2. Info.plist as a directory (not a regular file) is rejected.
        let dir_plist = dir.join("DirPlist.app");
        create_bundle(&dir_plist, b"macho", false);
        fs::create_dir_all(dir_plist.join("Contents").join("Info.plist")).unwrap();
        assert!(validate_macos_app_bundle(&dir_plist).is_err());

        // 3. Valid bundle with both binary and Info.plist passes validation.
        let staged_app = dir.join("Staged.app");
        create_bundle(&staged_app, b"new-macho-0.4.0", true);
        validate_macos_app_bundle(&staged_app).unwrap();

        // 4. Relaunch failure (non-zero open exit status) rolls back backup -> app_dst.
        let apps_dir = dir.join("Applications");
        fs::create_dir_all(&apps_dir).unwrap();
        let app_dst = apps_dir.join("Nem Blitz Caller.app");
        create_bundle(&app_dst, b"old-macho-0.3.0", true);
        let backup_path = apps_dir.join(format!(".NemBlitzCaller.old.{}.app", std::process::id()));

        let err = swap_macos_app_bundle_and_launch(&staged_app, &app_dst, &apps_dir, |dst| {
            // Backup MUST still exist while `open` runs!
            assert!(backup_path.exists(), "backup must stay intact until open exits 0");
            assert_eq!(
                fs::read(dst.join("Contents").join("MacOS").join("NemBlitzCaller")).unwrap(),
                b"new-macho-0.4.0"
            );
            Err("open exited with status code 1".to_string())
        })
        .unwrap_err();
        assert!(err.contains("status code 1"), "unexpected error: {err}");
        assert!(err.contains("rolled back"), "unexpected error: {err}");
        assert_eq!(
            fs::read(app_dst.join("Contents").join("MacOS").join("NemBlitzCaller")).unwrap(),
            b"old-macho-0.3.0"
        );
        assert!(!backup_path.exists());

        // 5. Relaunch failure + rollback failure surfaces rollback error details.
        let err = swap_macos_app_bundle_and_launch(&staged_app, &app_dst, &apps_dir, |_| {
            // Remove backup so rollback fails deterministically.
            fs::remove_dir_all(&backup_path).unwrap();
            Err("failed to spawn open".to_string())
        })
        .unwrap_err();
        assert!(err.contains("failed to spawn open"), "missing launch error: {err}");
        assert!(err.contains("rollback"), "missing rollback error: {err}");

        // Restore app_dst for success test.
        let _ = fs::remove_dir_all(&app_dst);
        create_bundle(&app_dst, b"old-macho-0.3.0", true);

        // 6. Successful `open` (exit 0) keeps backup during launch and removes it only after.
        let outcome = swap_macos_app_bundle_and_launch(&staged_app, &app_dst, &apps_dir, |_| {
            assert!(backup_path.exists(), "backup must exist before open returns 0");
            Ok(())
        })
        .unwrap();
        assert_eq!(outcome, MacOsSwapOutcome::Restarted);
        assert_eq!(
            fs::read(app_dst.join("Contents").join("MacOS").join("NemBlitzCaller")).unwrap(),
            b"new-macho-0.4.0"
        );
        assert!(!backup_path.exists(), "backup must be removed after open exits 0");

        let _ = fs::remove_dir_all(&dir);
    }

    // N2: ZIP entry-count ceiling (MAX_ZIP_ENTRIES = 2048).
    #[test]
    fn zip_extraction_rejects_archives_exceeding_max_entries() {
        let dir = unique_temp_dir("nbc_n2_entries");
        let cancel = AtomicBool::new(false);

        let mut cursor = Cursor::new(Vec::new());
        {
            let mut writer = zip::ZipWriter::new(&mut cursor);
            let opts = SimpleFileOptions::default();
            for i in 0..=MAX_ZIP_ENTRIES {
                writer.start_file(format!("e_{i}.txt"), opts).unwrap();
            }
            writer.finish().unwrap();
        }
        let dest = dir.join("too_many_out");
        let err = extract_zip_from_reader(
            Cursor::new(cursor.into_inner()),
            &dest,
            MAX_EXTRACTED_BYTES,
            &cancel,
        );
        assert!(matches!(err, Err(InternalError::Download(_))));
        assert!(
            !dest.exists(),
            "dest dir should not be created when entry count exceeds MAX_ZIP_ENTRIES"
        );

        let _ = fs::remove_dir_all(&dir);
    }

    // Round 2 B2: strict SHA256SUMS.txt line syntax (no double-CR stripping, no whitespace-only lines, empty lines allowed).
    #[test]
    fn sha256sums_strict_crlf_whitespace_and_empty_line_rules() {
        let h1 = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
        let h2 = "fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210";

        // Literally empty lines (both LF and CRLF) are allowed.
        let with_empty = format!(
            "\n{h1}  NemBlitzCaller-win64.zip\r\n\r\n{h2}  NemBlitzBridge-120107.zip\n\n"
        );
        assert_eq!(
            parse_sha256sums(&with_empty, "NemBlitzCaller-win64.zip").unwrap(),
            h1
        );

        // Whitespace-only lines must be rejected.
        for ws_line in [" ", "   ", "\t", " \t "] {
            let manifest = format!("{h1}  NemBlitzCaller-win64.zip\n{ws_line}\n");
            assert!(
                parse_sha256sums(&manifest, "NemBlitzCaller-win64.zip").is_err(),
                "expected reject for whitespace-only line {ws_line:?}"
            );
        }

        // Extra \r (e.g. ...\r\r\n, \r\r\n, bare \r) must be rejected.
        for cr_manifest in [
            format!("{h1}  NemBlitzCaller-win64.zip\r\r\n"),
            format!("{h1}  NemBlitzCaller-win64.zip\n\r\r\n"),
            format!("{h1}  NemBlitzCaller-win64.zip\n{h2}  other.zip\r"),
            format!("{h1}  NemBlitzCaller-win64.zip\r\n{h2}\r  other.zip\r\n"),
        ] {
            assert!(
                parse_sha256sums(&cr_manifest, "NemBlitzCaller-win64.zip").is_err(),
                "expected reject for CR-corrupted manifest {cr_manifest:?}"
            );
        }
    }

    // Round 2 B4: Windows retry backup preservation guard + preserved rollback error detail.
    #[test]
    fn windows_retry_preserves_backup_when_live_missing_and_preserves_rollback_error_detail() {
        let dir = unique_temp_dir("nbc_b4_r2_guard");
        let current_exe = dir.join("NemBlitzCaller.exe");
        let staged_exe = dir.join("staged_NemBlitzCaller.exe");
        let old_exe = old_binary_path(&current_exe);

        // Simulate state left after a failed rollback: live exe missing, .old backup still present.
        fs::write(&old_exe, b"last-known-good-0.3.0").unwrap();
        fs::write(&staged_exe, b"new-0.4.0").unwrap();
        assert!(!current_exe.exists());

        let mut move_called = false;
        let err = swap_binary_in_place_with(&current_exe, &staged_exe, |_, _| {
            move_called = true;
            Ok(())
        })
        .unwrap_err();
        assert!(!move_called, "swap must abort before invoking move_fn");
        assert!(
            err.contains("refusing to overwrite backup") && err.contains("live executable"),
            "expected backup preservation message, got: {err}"
        );
        assert_eq!(
            fs::read(&old_exe).unwrap(),
            b"last-known-good-0.3.0",
            "existing .old backup must remain intact when live exe is missing"
        );
        assert!(!new_binary_temp_path(&current_exe).exists());

        // Also verify apply_windows_swap_and_launch + format_worker_error preserve full rollback detail
        // (never collapsing to generic MSG_DOWNLOAD_FAILED).
        let _ = fs::remove_file(&old_exe);
        fs::write(&current_exe, b"old-0.3.0").unwrap();
        let mut calls = 0usize;
        let apply_err = apply_windows_swap_and_launch(
            &current_exe,
            &staged_exe,
            "0.4.0",
            |src, dst| {
                calls += 1;
                if calls == 3 {
                    return Err(io::Error::new(
                        io::ErrorKind::PermissionDenied,
                        "rollback-handle-locked",
                    ));
                }
                win_fs::move_file_replace(src, dst)
            },
            |_| Err(io::Error::new(io::ErrorKind::NotFound, "relaunch-missing")),
        )
        .err()
        .expect("expected apply failure");

        let ui_message = format_worker_error(InternalError::Apply(apply_err));
        assert_ne!(ui_message, MSG_DOWNLOAD_FAILED);
        assert!(
            ui_message.contains("relaunch-missing"),
            "UI message dropped relaunch error: {ui_message}"
        );
        assert!(
            ui_message.contains("rollback-handle-locked"),
            "UI message dropped rollback error detail: {ui_message}"
        );

        let _ = fs::remove_dir_all(&dir);
    }

    // Round 2 B5: macOS parent-dir symlink rejection & retry backup preservation guard.
    #[test]
    fn macos_rejects_parent_dir_symlinks_and_preserves_backup_when_live_missing() {
        let dir = unique_temp_dir("nbc_b5_r2_guard");

        let create_dir_link = |link: &Path, target: &Path| {
            #[cfg(unix)]
            {
                std::os::unix::fs::symlink(target, link).unwrap();
            }
            #[cfg(windows)]
            {
                if std::os::windows::fs::symlink_dir(target, link).is_err() {
                    // Fallback to NTFS directory junction (requires no elevation or Developer Mode)
                    // which Rust's symlink_metadata also classifies as a symlink/reparse point.
                    let status = Command::new("cmd")
                        .args(["/C", "mklink", "/J"])
                        .arg(link)
                        .arg(target)
                        .status()
                        .expect("failed to invoke cmd mklink /J");
                    assert!(status.success(), "mklink /J failed");
                }
            }
        };

        // External target containing a valid MacOS/NemBlitzCaller + Info.plist.
        let outside = dir.join("outside");
        fs::create_dir_all(outside.join("MacOS")).unwrap();
        fs::write(outside.join("MacOS").join("NemBlitzCaller"), b"outside-bin").unwrap();
        fs::write(outside.join("Info.plist"), b"<plist/>").unwrap();

        // 1. Contents is a symlink -> rejected.
        let sym_contents_app = dir.join("SymContents.app");
        fs::create_dir_all(&sym_contents_app).unwrap();
        create_dir_link(&sym_contents_app.join("Contents"), &outside);
        let err = validate_macos_app_bundle(&sym_contents_app).unwrap_err();
        assert!(
            err.contains("Contents"),
            "expected Contents symlink error, got: {err}"
        );

        // 2. Contents/MacOS is a symlink -> rejected.
        let sym_macos_app = dir.join("SymMacOS.app");
        fs::create_dir_all(sym_macos_app.join("Contents")).unwrap();
        fs::write(
            sym_macos_app.join("Contents").join("Info.plist"),
            b"<plist/>",
        )
        .unwrap();
        create_dir_link(
            &sym_macos_app.join("Contents").join("MacOS"),
            &outside.join("MacOS"),
        );
        let err = validate_macos_app_bundle(&sym_macos_app).unwrap_err();
        assert!(
            err.contains("Contents/MacOS"),
            "expected Contents/MacOS symlink error, got: {err}"
        );

        // 3. Bundle root itself is a symlink -> rejected.
        let real_app = dir.join("RealTarget.app");
        fs::create_dir_all(real_app.join("Contents").join("MacOS")).unwrap();
        fs::write(
            real_app.join("Contents").join("MacOS").join("NemBlitzCaller"),
            b"real-bin",
        )
        .unwrap();
        fs::write(real_app.join("Contents").join("Info.plist"), b"<plist/>").unwrap();
        let sym_root_app = dir.join("SymRoot.app");
        create_dir_link(&sym_root_app, &real_app);
        let err = validate_macos_app_bundle(&sym_root_app).unwrap_err();
        assert!(
            err.contains("root"),
            "expected root symlink error, got: {err}"
        );

        // 4. Backup preservation guard when !live_bundle.exists() && backup_bundle.exists().
        let apps_dir = dir.join("Applications");
        fs::create_dir_all(&apps_dir).unwrap();
        let app_dst = apps_dir.join("Nem Blitz Caller.app");
        let backup_path = apps_dir.join(format!(".NemBlitzCaller.old.{}.app", std::process::id()));
        fs::create_dir_all(backup_path.join("Contents").join("MacOS")).unwrap();
        fs::write(
            backup_path.join("Contents").join("MacOS").join("NemBlitzCaller"),
            b"last-good-macos-0.3.0",
        )
        .unwrap();
        assert!(!app_dst.exists());

        let err = swap_macos_app_bundle_and_launch(&real_app, &app_dst, &apps_dir, |_| {
            panic!("launch_fn must not be called when live bundle is missing and backup exists");
        })
        .unwrap_err();
        assert!(
            err.contains("refusing to remove backup bundle") && err.contains("live app bundle"),
            "expected backup preservation message, got: {err}"
        );
        assert_eq!(
            fs::read(backup_path.join("Contents").join("MacOS").join("NemBlitzCaller")).unwrap(),
            b"last-good-macos-0.3.0",
            "backup bundle must remain intact"
        );

        // Clean up junctions/symlinks safely before removing temp dir.
        let _ = fs::remove_dir(sym_contents_app.join("Contents"));
        let _ = fs::remove_dir(sym_macos_app.join("Contents").join("MacOS"));
        let _ = fs::remove_dir(&sym_root_app);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn windows_swap_refuses_retry_when_live_and_backup_both_exist() {
        let dir = unique_temp_dir("nbc_win_live_and_backup_retry");
        let current_exe = dir.join("NemBlitzCaller.exe");
        let staged_exe = dir.join("staged_NemBlitzCaller.exe");
        let old_exe = old_binary_path(&current_exe);
        let new_exe = new_binary_temp_path(&current_exe);

        fs::write(&current_exe, b"live-broken-0.4.0").unwrap();
        fs::write(&old_exe, b"last-known-good-0.3.0").unwrap();
        fs::write(&staged_exe, b"retry-new-0.4.1").unwrap();
        assert!(current_exe.exists() && old_exe.exists());

        let mut move_called = false;
        let err = swap_binary_in_place_with(&current_exe, &staged_exe, |_, _| {
            move_called = true;
            Ok(())
        })
        .unwrap_err();
        assert!(!move_called, "move_fn must not be invoked when backup exists");
        assert!(
            err.contains("refusing to overwrite existing backup"),
            "unexpected error: {err}"
        );
        assert_eq!(
            fs::read(&old_exe).unwrap(),
            b"last-known-good-0.3.0",
            "existing .old backup must remain completely untouched"
        );
        assert_eq!(
            fs::read(&current_exe).unwrap(),
            b"live-broken-0.4.0",
            "live executable must remain completely untouched"
        );
        assert!(!new_exe.exists(), "temp .new file must not be created");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn macos_swap_refuses_retry_when_live_and_backup_both_exist() {
        let dir = unique_temp_dir("nbc_macos_live_and_backup_retry");
        let create_bundle = |root: &Path, marker: &[u8]| {
            let macos = root.join("Contents").join("MacOS");
            fs::create_dir_all(&macos).unwrap();
            fs::write(macos.join("NemBlitzCaller"), marker).unwrap();
            fs::write(
                root.join("Contents").join("Info.plist"),
                b"<plist><dict></dict></plist>",
            )
            .unwrap();
        };

        let staged_app = dir.join("Staged.app");
        create_bundle(&staged_app, b"retry-new-0.4.1");

        let apps_dir = dir.join("Applications");
        fs::create_dir_all(&apps_dir).unwrap();
        let app_dst = apps_dir.join("Nem Blitz Caller.app");
        let backup_path = apps_dir.join(format!(".NemBlitzCaller.old.{}.app", std::process::id()));
        let temp_dst = apps_dir.join(format!(".NemBlitzCaller.new.{}.app", std::process::id()));

        create_bundle(&app_dst, b"live-broken-0.4.0");
        create_bundle(&backup_path, b"last-known-good-0.3.0");
        assert!(app_dst.exists() && backup_path.exists());

        let err = swap_macos_app_bundle_and_launch(&staged_app, &app_dst, &apps_dir, |_| {
            panic!("launch_fn must not be called when backup bundle already exists");
        })
        .unwrap_err();
        assert!(
            err.contains("refusing to remove existing backup bundle"),
            "unexpected error: {err}"
        );
        assert_eq!(
            fs::read(backup_path.join("Contents").join("MacOS").join("NemBlitzCaller")).unwrap(),
            b"last-known-good-0.3.0",
            "existing backup bundle must remain completely untouched"
        );
        assert_eq!(
            fs::read(app_dst.join("Contents").join("MacOS").join("NemBlitzCaller")).unwrap(),
            b"live-broken-0.4.0",
            "live app bundle must remain completely untouched"
        );
        assert!(!temp_dst.exists(), "temp staging bundle must not be created");

        let _ = fs::remove_dir_all(&dir);
    }
}
