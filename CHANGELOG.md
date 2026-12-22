# Changelog

All notable changes to **Nem: Blitz Caller** are documented in this file.

## [0.7.0] - 2026-12-22

### NemBlitzBridge (v1.0.2)
- Added a backward-compatible 7th field to `NBC1` exports carrying numeric enemy spec IDs (`empty` = unknown, zero enemy names, Retail 12.x Secret Values safe) while preserving full 6-field compatibility and clearing stale enemy intel on roster changes.

### Strategy Output & Notes Priority Framework
- Added explicit Notes priority ordering, ~75-byte clause budgets, and a 1-enemy-clause-per-map cap keeping all 9 active Blitz maps across both factions strictly `<= 255` bytes with zero splits and `<= 3` pre-gate opener lines.

### Midnight Season 2 Map & Comp Upgrades
- **Eye of the Storm:** Updated interim tower capture text for safe opener execution.
- **Flag Carrier & Comp Scoring:** Updated no-tank Preservation Evoker and Mistweaver FC scoring alongside mobile-DPS and no-offense-heals logic.
- **Warsong Gulch & Twin Peaks:** Added enemy FC counter callouts.
- **Tie-Break & Endgame:** Added last-cap and 0-0 endgame reminders.
- **Arathi Basin & Deepwind Gorge:** Added 4th-node push window guidance.
- **Deephaul Ravine:** Added crystal vs 2-cart set priority and non-contradictory watcher logic.
- **Knock & Stealth Clauses:** Added map-specific knock and stealth callouts across Deephaul Ravine, Silvershard Mines, and Temple of Kotmogu.
- **Battle for Gilneas:** Updated Waterworks arrival timing and priority.
- **Silvershard Mines:** Updated tank, Lava, and Balance Druid role priority.

## [0.6.1] - 2026-12-22

### Build & CI
- Made `platform::tests::windows_clipboard_sequence_number_is_available` headless-CI-safe when `GetClipboardSequenceNumber()` returns `0` (`None`) on non-interactive Windows runners while continuing to verify the Win32 call and sequence mapping helper.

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
