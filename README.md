# Nem: Blitz Caller

Turn your Battleground Blitz roster into map-specific assignments you can copy into team chat.

[Build and start the desktop app](#building-from-source) · [Optional bridge addon](addon/NemBlitzBridge)

![Blitz Caller showing an eight-spec Eye of the Storm roster and copyable pre-gate assignments](Docs/Images/Blitz-Workflow.png)

*Real app capture using the built-in `setup-eots` demo. Choose the map and eight specs, then copy the highlighted `/bg` assignment. The roster is demo data and contains no player names.*

## Availability and requirements

**Source build available.** There is no downloadable desktop release on this repository as of 2026-12-16. Build with Rust and Cargo on Windows. The optional NemBlitzBridge addon is included in the source tree and targets WoW Retail Midnight 12.1.7.

## Quick Start (Desktop App)

1. Follow the build steps below, then run `target/release/NemBlitzCaller.exe`.
2. Pick the map and faction side on the left, then click your 8 teammate specs.
   - Right-click your own roster chip to pin it as **My spec** (auto-fills on New match).
3. Press `Space` / `Enter` (or click any card) to copy the next `/bg` line, then paste in WoW chat.
4. Click **Match view** (or press `M`) for a compact overlay; toggle **On top** to keep it over WoW.

## Hotkeys

| Key | Action |
|---|---|
| `Space` / `Enter` | Copy next Pre-gate / Assignment line |
| `1` – `9` | Copy Quick Call #1 – #9 (repeatable) |
| `M` | Toggle compact Match view |
| `Ctrl + N` | New match (keeps pinned My spec) |
| `Ctrl + V` | Paste `NBC1` comp string from NemBlitzBridge |
| `Ctrl + Z` | Undo last roster / map / side / prefix / match action |
| `Ctrl + +` / `-` / `0` | Adjust text zoom (saved automatically) |

## Optional Auto-Fill Addon (`NemBlitzBridge`)

To auto-fill map, faction, all 8 teammate specs/names, and enemy stealth/knock warnings:

1. Copy `addon/NemBlitzBridge` into:
   `World of Warcraft\_retail_\Interface\AddOns\NemBlitzBridge`
2. In a Blitz starting room (before gates open), NemBlitzBridge pops a copy box automatically (or type `/nbc` anytime; `/nbc test` previews it outside a BG).
3. Press `Ctrl + C` in WoW. With **Watch: ON** in Nem: Blitz Caller, the app auto-imports map, faction, and all 8 specs immediately (or click **Paste comp** / `Ctrl + V`).

## Building from Source

```powershell
cargo test
cargo build --release
# Or build and package both the portable desktop zip and standalone addon zip:
.\package_release.ps1
```

Settings are saved to `%LOCALAPPDATA%\NemBlitzCaller\prefs.txt`.
