# Nem: Blitz Caller

Desktop companion app and optional bridge addon for World of Warcraft Battleground Blitz roster calls and copyable `/bg` assignments.

[Download latest release](https://github.com/Nemreaper/Nem-Blitz-Caller/releases/latest) · [Optional bridge addon](addon/NemBlitzBridge) · [Nem's Nexus Discord](https://discord.gg/jCp23AmQ6P)

![Nem Blitz Caller cover showing a roster and the copyable battleground call](images/cover.png)

*Branded overview of the Blitz Caller workflow. The real app capture is under Screenshots.*

<details>
<summary>Screenshots</summary>

![Blitz Caller showing an eight-spec Eye of the Storm roster and copyable pre-gate assignments](Docs/Images/Blitz-Workflow.png)

*Real app capture using the built-in `setup-eots` demo. Choose the map and eight specs, then copy the highlighted `/bg` assignment. The roster is demo data and contains no player names.*

</details>

## Download and install

Download the latest packaged release from [GitHub Releases](https://github.com/Nemreaper/Nem-Blitz-Caller/releases/latest):

1. Download **`NemBlitzCaller-win64.zip`**, extract it anywhere, and run `NemBlitzCaller.exe`.
   - Portable Windows x64 binary — no installer or Visual C++ Redistributable required.
   - If Windows SmartScreen warns about an unsigned app, click **More info** -> **Run anyway**.
   - Preferences are stored in `%LOCALAPPDATA%\NemBlitzCaller\prefs.txt`.
2. *(Optional)* Install the **`NemBlitzBridge`** WoW addon (included inside `NemBlitzCaller-win64.zip`, or available standalone as **`NemBlitzBridge-120107.zip`** on the release page).

### Optional auto-fill addon (`NemBlitzBridge`)

Targets WoW Retail **12.1.7**. Copy the `NemBlitzBridge` folder into `World of Warcraft\_retail_\Interface\AddOns\NemBlitzBridge`.

### Build from source

Requires Rust and Cargo on Windows.

```powershell
cargo test
cargo build --release
# Optional: package both the portable desktop zip and standalone addon zip
.\package_release.ps1
```

The desktop executable is built at `target/release/NemBlitzCaller.exe`.

## Usage

1. Run `NemBlitzCaller.exe`, pick the map and faction on the left, and click your 8 teammate specs (right-click your own chip to pin **My spec** across new matches).
2. Press `Space` or `Enter` (or click a card) to copy the next `/bg` assignment line, then paste in WoW chat.
3. Press `M` for compact **Match view** and toggle **On top** to keep it over WoW.
4. With `NemBlitzBridge` installed, a copy box opens automatically in the Blitz starting room (or run `/nbc`; `/nbc test` previews outside a BG). Press `Ctrl+C` in WoW with **Watch: ON** in the app to auto-fill map, faction, all 8 specs, and enemy stealth/knock warnings.

### Hotkeys

| Key | Action |
|---|---|
| `Space` / `Enter` | Copy next Pre-gate or Assignment line |
| `1` - `9` | Copy Quick Call #1 - #9 (repeatable) |
| `M` | Toggle compact Match view |
| `Ctrl+N` | New match (keeps pinned My spec) |
| `Ctrl+V` | Paste `NBC1` comp string from NemBlitzBridge |
| `Ctrl+Z` | Undo last roster, map, side, prefix, or match action |
| `Ctrl++` / `-` / `0` | Adjust text zoom (saved automatically) |

## More Nem projects

**WoW Addons** ([Nem's Nexus Discord](https://discord.gg/jCp23AmQ6P)):
- [Nem: DPS Alerts](https://github.com/Nemreaper/NemDpsAlerts) · [Nem: Tank Alerts](https://github.com/Nemreaper/NemTankAlerts) · [Nem: Healer Alerts](https://github.com/Nemreaper/NemHealerAlerts) · [Nem: Pet Alerts](https://github.com/Nemreaper/NemPetAlerts) · [Nem: UI Swap](https://github.com/Nemreaper/NemUISwap)

**WoW Tools & Guides:**
- [Nem WoW Keybinds](https://github.com/Nemreaper/Nem-WoW-Keybinds) · [Nem Sim Coach](https://github.com/Nemreaper/Nem-Sim-Coach) · [Nem PvP Coach](https://github.com/Nemreaper/Nem-PvP-Coach) · [Nem: Blitz Caller](https://github.com/Nemreaper/Nem-Blitz-Caller)

**Editor Themes & Orca Plugins:**
- [Nem Obsidian for Orca](https://github.com/Nemreaper/Nem-Obsidian-Orca) · [Nem Obsidian for VS Code](https://github.com/Nemreaper/Nem-Obsidian-VSCode) · [Nem Voice for Orca](https://github.com/Nemreaper/Nem-Orca-Voice-Plugin)
