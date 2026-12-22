# Changelog

All notable changes to **Nem: Blitz Caller** are documented in this file.

## [0.6.0] - 2026-12-22

### NemBlitzBridge (v1.0.1)
- Eliminated recurring keyboard focus theft in the pre-gate copy box.
- Removed the unknown-BG Arathi Basin fallback so unrecognized instances never emit the wrong map.
- Added an `isSecret` guard for Midnight combat/secret API safety and macOS `Cmd+C` copy support.

### Clipboard & Import Reliability
- Verified clipboard writes via an app-owned `arboard::Clipboard` instance (no false "Copied" confirmation on write failure).
- Added OS clipboard sequence-number polling (`GetClipboardSequenceNumber` on Windows, `NSPasteboard.changeCount` on macOS) so unchanged clipboards skip reads while repeated identical exports still re-import.
- Rejected empty comp imports and surfaced skipped-spec counts clearly.

### Addon Installer & Preferences Safety
- Validated WoW flavor target directories with fast saved-path startup probing.
- Added anti-downgrade `BridgeStatus::Newer` detection and LF/CRLF payload comparison normalization.
- Made preferences persistence atomic, debounced, `on_exit`-flushed, and NaN-safe.

### UI & Interaction Polish
- Added wide 2-column Custom quick-call editor parity and single-line Quick Calls.
- Quieted the dismissed Bridge status pill, added a 960px top-bar overflow guard, and added bottom scroll fades.
- Switched quick-call bindings to physical-key `Shift+1`–`4` with split-safe slots.
- Added a side-aware partial watch import guard with an inline Replace banner, fixed failed-copy retries, and pruned obsolete copied bodies.
