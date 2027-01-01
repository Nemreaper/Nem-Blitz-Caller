# Changelog

All notable changes to **Nem: Blitz Caller** are documented in this file.

## [1.1.4] - 2027-01-01

### App Icons
- **U2 Bold Bolt Icon Bundle:** Updated the desktop app icon assets (`AppIcon.png`, `icon.ico`, `icon_256.png`, and embedded `64x64` runtime RGBA icon) to the U2 Bold Bolt icon bundle across Windows and macOS.

## [1.1.3] - 2026-12-30

### In-App Self-Updater & Windows Shell
- **Stationary 1-Click In-Place Updater:** Replaced the update dropdown and GitHub download links with a single stationary top-bar Update/Install button that paints a visible `Installing...` state and updates cleanly in place without popups.
- **Automatic Windows Icon-Cache Refresh:** Fires Win32 `SHChangeNotify` immediately after an in-place Windows `.exe` swap so Desktop, Start Menu, and Taskbar shortcut icons refresh automatically.

## [1.1.2] - 2026-12-30

### UI Polish & Contrast
- **Scrollbars & Notes Fold:** Locked Nem-Obsidian `#424242` / `#9E9E9E` scrollbar thumbs and eliminated EOTS Notes scroll-fold clipping at `1180x760`.
- **Setup Slot Labels & 8/8 Tooltips:** Prevented truncation on pinned and hovered Setup slot labels at `960x620` and added helpful tooltips on unused spec grid buttons at `8/8`.
- **Roster Chip Contrast:** Updated Devourer Demon Hunter (`#C763EB`) and Enhancement Shaman (`#4BA3FF`) roster chip colors for higher contrast on dark surfaces.

## [1.1.1] - 2026-12-29

### Nem-Obsidian Desktop Suite Alignment (Round 3)
- **Surface Ladder & Top Chrome:** Adopted the canonical achromatic dark surface ladder (`#090909`–`#262626`), standardized `52px` top-left `28x28` Gold icon + title chrome with recessed `#090909` tab well and quiet ghost utilities, and 3-column framed panels with `12px` gutters.
- **Typography & Licensing:** Aligned typography to the `Nem-PvP-Coach` font chain (`Segoe UI`/`Bahnschrift`/`Cascadia Mono` + bundled SIL OFL `Barlow`/`IBM Plex Mono`) with a hard `12px` floor and bundled SIL OFL `licenses/` across portable ZIP, Windows `Setup.exe`, and macOS app packages.
- **Role, Faction & Layout Parity:** Added the 3px Horde-red faction indicator, Druid 4-spec Resto parity with inset role stripes, zero-truncation Setup team/spec slots, and a zero-overlap compact Match top bar.

## [1.1.0] - 2026-12-27

### Blitz Review Plan Producer
- **Map Instance IDs & Bridge Parity:** Added `Map::instance_ids()` across all 9 active Battleground Blitz maps with automated Lua-to-Rust parity checks against `NemBlitzBridge.lua`.
- **Atomic JSON Plan Store (`PlanStore`):** Added binary-only `schema_version = 1` JSON plan-and-call persistence (`<plans_dir>/<utc_ms>-<map>.json`) capturing active pre-gate plans, Blizzard numeric `wow_spec_id` ally/enemy rosters, and timestamped copied calls via atomic writes, match rotation, and strict 100-file pruning.
- **Configurable Plans Directory:** Added `--plans-dir <path>` CLI override with `--plans-dir` > `NEM_BLITZ_PLANS_DIR` > `app_data_dir()/plans` precedence for downstream Blitz review consumers.

### Documentation & Reliability
- **macOS Gatekeeper First-Launch Guide:** Promoted the `xattr -cr "/Applications/Nem Blitz Caller.app"` quarantine clearance instructions in `README.md` alongside the System Settings fallback.
- **macOS UI Test Stability:** Eliminated a 500ms debounce timing race in the Match-view self-update UI test on macOS.

## [1.0.0] - 2026-12-26

### In-App Self-Updater
- **SHA-256 Verified In-App Updates:** Added an in-app self-updater that downloads release packages and verifies their SHA-256 checksums against `SHA256SUMS.txt` before staging.
- **Setup-Only Install, Rollback & Startup Cleanup:** Scoped install prompts to Setup view with a clean prompt-to-close replacement flow, automatic rollback if verification or binary replacement fails, and automatic startup cleanup of temporary staging and backup files.

### Per-User Windows Installer (`Setup.exe`)
- **Zero-UAC Inno Setup 6 Installer:** Added a per-user Windows `Setup.exe` installer (`%LOCALAPPDATA%\Programs\Nem Blitz Caller\`) with Start Menu and optional Desktop shortcuts, clean uninstall that preserves user settings in `%LOCALAPPDATA%\NemBlitzCaller` by default, and full compatibility with in-app self-updates.
- **Packaging & Documentation:** Updated `package_release.ps1`, `.github/workflows/release.yml`, `README.md`, and shipped `README.txt` to build and document the Windows `Setup.exe` installer, portable ZIP, and standalone `NemBlitzBridge` addon archive.

## [0.9.2] - 2026-12-25

### NemBlitzBridge & Packaging
- **Addon Emblem (`IconTexture`):** Added a `64x64` flagship `.tga` emblem (`## IconTexture:`) to the bundled `NemBlitzBridge` companion addon and embedded installer.

### Reliability, Safety & Tests
- **Release Subsystem Scoping & Safety Docs:** Scoped `#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]` cleanly to release builds, documented all unsafe FFI boundaries, and expanded strategy, spec, and UI test coverage.

## [0.9.1] - 2026-12-24

### Architecture & Reliability
- **Headless Match Session (`MatchSession`):** Extracted match state, plan reconciliation, copied markers, enemy intel adjustments, bridge import handling, and undo snapshots out of the UI layer into a standalone `src/session.rs` module with atomic mutators, synchronous reconciliation, and view-mode restoration when undoing `New match` from Match view.
- **Standalone Clipboard Monitor & macOS Background Watcher:** Extracted `ClipboardMonitor` into `src/clipboard.rs` with centralized clipboard sequence synchronization and enabled background `NSPasteboard.changeCount` watching inside an Objective-C autorelease pool on macOS so idle auto-watch no longer polls on the main thread.
- **Preferences Store & Modular UI:** Extracted `PrefsStore` (one-time corrupt backup recovery, atomic replacement writes, and 500ms resize debouncing) into `src/prefs.rs`, partitioned the desktop UI into five focused submodules (`src/ui/{mod,setup,strategy,drawers,widgets}.rs`), and expanded the forbidden UI glyph guard across all 11 user-facing modules.
- **Off-Thread WoW Addon Discovery (`BridgeController`):** Consolidated WoW AddOns folder discovery, validation, and installation into `src/bridge_installer.rs` and moved startup saved-path validation and fallback multi-drive probing off the UI thread so sleeping, unplugged, or unreachable drives never stall launch.
- **Updater Transport & Library Entry Point:** Added an internal `HttpTransport` seam in `src/updater.rs` decoupled from `egui` to exercise the real manual redirect loop and bounded reader in tests, introduced a thin `src/lib.rs` entry point, centralized named spec threat traits in `src/specs.rs` while preserving distinct enemy rot-cleave and SSM Lava memberships, and migrated `tests/bridge_contract.rs` cleanly onto the library crate.

### Packaging, Docs & CI Gates
- **Dynamic Addon Interface Packaging & Hardened CI:** Updated `package_release.ps1` to derive `NemBlitzBridge-<interface>.zip` directly from `NemBlitzBridge.toc`, enforce `NBC_REQUIRE_LUA51=1` and zero `VCRUNTIME140.dll` references, pinned `lupa==2.9` with mandatory Lua 5.1 tests on both Windows and macOS release jobs, added a macOS Universal binary path-leak check, included `tests/` in public exports, and synchronized `README.md` and `README.txt`.

## [0.9.0] - 2026-12-24

### Enemy Intel Strip
- **Manual Enemy Stealth & Knock Controls:** Added an interactive **Enemy** strip in Setup view with **Stealth** (0–8) and **Knocks** (0–8) counter chips (left-click +1, right-click -1, highlighted at 2+) that immediately update map-aware `Notes` callouts while staying strictly within the 255-byte WoW chat limit.
- **Imported Enemy Comp Readout & Reset:** Surfaced imported `NemBlitzBridge` enemy threat badges (`Mobile FC`, `Rot/Cleave`, `Melee Rush`, `Caster Cleave`, `High Sustain`, `Tank Lobby`, or known enemy count) on a wrapped second row with a full enemy spec tooltip and a one-click **Reset enemy** button that clears only enemy intel without touching your 8-player ally roster.
- **Match View Enemy Intel Banner:** Added a slim, single-line read-only Enemy Intel bar below the Match view header when enemy intel is active (occupying zero height when inactive), with width-aware `+N` overflow and full details in the hover tooltip.
- **Undo & Reset Integration:** Added `Ctrl+Z` undo support for manual enemy intel edits and enemy-only resets (scoped to Setup view), unified **New match** / `Ctrl+N` reset availability for intel-only empty-team state while keeping Team **Clear** scoped to non-empty rosters.

### Build & Release Hygiene
- **Release Binary Path Scrubbing:** Added dynamic `--remap-path-prefix` path scrubbing, MSVC `/PDBALTPATH:%_PDB%`, and an automated ASCII/UTF-16LE user-path leak check to `package_release.ps1` and `.github/workflows/release.yml` so release binaries contain zero local user-profile paths while preserving static CRT linking.
- **Test & Glyph Guard Hardening:** Extracted Team Clear controller methods with direct test coverage and repaired the forbidden UI glyph guard to scan all production code across `ui.rs`, `updater.rs`, and `comp.rs`.

## [0.8.2] - 2026-12-24

### Strategy & Enemy Comp
- **Tank-Aware Enemy FC Detection:** In matches with an enemy tank, WSG and Twin Peaks no longer misclassify Preservation Evoker or Mistweaver Monk healers as mobile enemy flag carriers when a slow tank is carrying.

### NemBlitzBridge Addon
- **Scoreboard & Inspect Merge:** Merged scoreboard and inspect spec data with a Retail Midnight secret-GUID guard and throttled roster updates to keep pre-gate exports accurate without redundant refreshes.
- **Back-to-Back Match & Faction Fixes:** Switched roster change detection to multiset diffing so consecutive matches on the same map always refresh cleanly, and fixed cross-faction scoreboard faction detection.
- **Modern API & Localization:** Preferred `C_SpecializationInfo` over deprecated specialization APIs and registered localized spec names for non-English WoW clients.

### Desktop App Reliability & Performance
- **Event-Driven Windows Clipboard Watcher:** Replaced idle clipboard polling on Windows with an event-driven clipboard listener.
- **Preferences & Path Safety:** Backed up corrupt or unreadable `prefs.txt` files safely before recovery and preserved saved WoW AddOns paths when a target drive is temporarily unplugged.
- **Updater & Runtime Hardening:** Enforced strict SemVer prerelease comparisons for update checks, enforced a 251-byte limit on custom quick-call messages, and switched release panic handling to unwind with a graceful cleanup guard.

## [0.8.1] - 2026-12-23

### Reliability & Security Hardening
- **Preferences Safety:** Added a 64 KiB read cap on `prefs.txt`, stripped UTF-8 BOMs on load, and preserved oversized preferences files to unique `.oversized.bak` backups before atomic overwrites.
- **Bridge Import & Addon Guards:** Capped `NBC1` clipboard imports at 4 KiB, counted ally overflow past 8 slots as skipped, made identical repeated imports idempotent without redundant undo entries, guarded `GetBattlefieldArenaFaction()` against Midnight Secret Values, and ignored nil-faction scoreboard rows in `NemBlitzBridge`.
- **Addon Installer & SemVer:** Capped addon `.toc`/`.lua` inspection reads at 256 KiB and fixed prerelease version comparisons so prerelease installs upgrade to matching stable builds without downgrading newer prereleases.
- **Update Checker:** Capped release-note summary text at 200 characters and recovered cleanly if a background update worker exits unexpectedly.

### Packaging, Icons & Tests
- Updated desktop app icons and README cover art.
- Standardized Windows release archives to `NemBlitzCaller-v<version>-windows-x64.zip`.
- Added automated Lua 5.1 bridge addon tests, Lua-to-Rust `NBC1` parity contract tests, and break-it regression coverage across installer, preferences, bridge parsing, and updater paths.

## [0.8.0] - 2026-12-22

### Enemy Comp Detection & Counter Callouts
- Added enemy archetype detection across 6 threat profiles (mobile/tank FC, rot/cleave deathball, melee rush, caster cleave, high-sustain healer pair, and tank lobby) with map-aware single-line counter Notes that stay within the 255-byte chat budget.

### Midnight Season 2 Map & Role Upgrades
- **Node Sitter Priority:** Updated Retribution Paladin sitter priority across node maps and deduplicated overlapping Bubble/BoP defensive callouts.
- **Node Cap Reminders:** Added the 2-CC diminishing-returns node cap reminder across Arathi Basin, Battle for Gilneas, and Deepwind Gorge.
- **Eye of the Storm:** Added solo-tank mid flag-denial assignment and refined opener and mid-game callouts.
- **Temple of Kotmogu:** Updated the 2-near-orb opening and low-carrier callouts to align cleanly with cleave Notes.
- **WSG, Twin Peaks & Deephaul Ravine:** Refined map callouts for clearer mid-game execution and synced the underlying Midnight Season 2 strategy briefs.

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
