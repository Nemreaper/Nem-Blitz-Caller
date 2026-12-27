# Nem: Blitz Caller

Battleground Blitz (8v8) comp-aware shotcaller for World of Warcraft (Midnight 12.1.7), paired with the optional **NemBlitzBridge** in-game addon.

![Windows x64](https://img.shields.io/badge/Windows-x64-2B7FFF?style=flat-square&labelColor=14181F&logo=windows&logoColor=white)
![macOS Universal](https://img.shields.io/badge/macOS-Universal_(Apple_Silicon_%26_Intel)-3A4252?style=flat-square&labelColor=14181F&logo=apple&logoColor=white)
[![Latest Release](https://img.shields.io/github/v/release/Nemreaper/Nem-Blitz-Caller?style=flat-square&label=Release&labelColor=14181F&color=FF6A00)](https://github.com/Nemreaper/Nem-Blitz-Caller/releases/latest)

[Download (Windows & macOS)](https://github.com/Nemreaper/Nem-Blitz-Caller/releases/latest) · [Install guide](#download-and-install) · [Nem's Nexus Discord](https://discord.gg/jCp23AmQ6P)

![Nem Blitz Caller cover showing an 8-spec roster and the calls it pastes into battleground chat](images/cover.png)

## Download and install

Grab the latest release for your OS from [GitHub Releases](https://github.com/Nemreaper/Nem-Blitz-Caller/releases/latest):

| Platform | Download File | Install & Run |
|---|---|---|
| **Windows** (`x64`, recommended) | `NemBlitzCaller-vX.Y.Z-windows-x64-setup.exe` | Run the per-user installer (zero admin UAC, installs to `%LOCALAPPDATA%\Programs\Nem Blitz Caller\`, Start Menu + optional Desktop shortcut, works with in-app updates) |
| **Windows** (`x64`, portable) | `NemBlitzCaller-vX.Y.Z-windows-x64.zip` | Extract anywhere and run `NemBlitzCaller.exe` (portable, no installer or Visual C++ Redistributable required) |
| **macOS** (`Universal` — Apple Silicon & Intel) | `NemBlitzCaller-vX.Y.Z-macOS-Universal.zip` | Unzip and drag `Nem Blitz Caller.app` into **Applications** |

The optional **NemBlitzBridge** addon is bundled inside the desktop app and installs in one click from Setup view (`Install addon`, with `Browse WoW folder…` as fallback). `NemBlitzBridge-120107.zip` also stays on GitHub Releases as an optional manual fallback.

- **Uninstall (Windows installer):** Close Nem: Blitz Caller first, then uninstall via **Settings → Apps → Installed apps** (Add/Remove Programs). Saved settings in `%LOCALAPPDATA%\NemBlitzCaller` are preserved by default (an interactive uninstall offers an opt-in prompt defaulting to **No**). In-app self-updates replace `NemBlitzCaller.exe` in place without re-running `Setup.exe`, so Add/Remove Programs `DisplayVersion` stays at the installed `Setup.exe` version until you run a newer `Setup.exe` (the app itself always shows the live running version).

> [!IMPORTANT]
> **macOS First-Launch (Unsigned App)**
> These community builds are ad-hoc signed and not Apple-notarized, so macOS Gatekeeper will quarantine the app on first launch.
> 1. Copy `Nem Blitz Caller.app` to `/Applications`.
> 2. Run once in Terminal to clear the macOS Gatekeeper quarantine flag:
>    ```bash
>    xattr -cr "/Applications/Nem Blitz Caller.app"
>    ```
> 3. **Alternative GUI option:** Attempt to open the app once, then go to **System Settings -> Privacy & Security -> Open Anyway**.

> [!NOTE]
> **Windows SmartScreen:** If Windows warns on first run, click **More info** → **Run anyway**.

### Build from source

Requires the Rust toolchain (`cargo` / `rustc`):

```sh
cargo test
cargo build --release
```

The binary is built under `target/release/`. On Windows, `.\package_release.ps1` builds and packages the portable desktop zip, standalone addon zip, and (when Inno Setup 6 is installed, or with `-RequireInstaller`) the Windows `Setup.exe` installer.

## Quick Start

1. Pick the map and faction side on the left, then click your 8 teammate specs.
   - Right-click your own roster chip to pin it as **My spec** (auto-fills on New match).
   - Use the **Enemy** strip below your team summary to track enemy Stealth/Knocks (left-click +1, right-click -1), view imported threat badges, or click **Reset enemy** without clearing your team.
2. Press `Space` / `Enter` (or click any card) to copy the next `/bg` line, then paste in WoW chat.
3. Click **Match view** (or press `M`) for a compact overlay (including a slim read-only Enemy Intel bar when active); toggle **On top** to keep it over WoW.
4. Reset controls stay scoped so you never wipe more than intended (all undoable with `Ctrl + Z` / `Cmd + Z`):
   - **Reset copied**: clears copied markers only.
   - **Reset enemy**: clears enemy Stealth, Knocks, and imported enemy specs while keeping your ally roster.
   - **Clear**: clears the ally roster and enemy intel.
   - **New match** (`Ctrl + N` / `Cmd + N`): clears team, enemy intel, and copied state for the next queue, auto-filling your pinned **My spec**.

## Hotkeys

On macOS, use `Cmd` in place of `Ctrl`.

| Key | Action |
|---|---|
| `Space` / `Enter` | Copy next Pre-gate / Assignment line |
| `1` – `9` | Copy Quick Call #1 – #9 (repeatable) |
| `Shift + 1` – `4` | Copy custom Quick Call #1 – #4 (repeatable) |
| `M` | Toggle compact Match view |
| `Ctrl + N` | New match (keeps pinned My spec) |
| `Ctrl + V` | Paste `NBC1` comp string from NemBlitzBridge |
| `Ctrl + Z` | Undo last roster / enemy intel / map / side / prefix / match action |
| `Ctrl + +` / `-` / `0` | Adjust text zoom (saved automatically) |

## Optional Auto-Fill Addon (`NemBlitzBridge`)

To auto-fill map, faction, all 8 teammate specs/names, and enemy stealth/knock warnings:

1. In Nem: Blitz Caller's Setup view, click **Install addon** (or **Browse WoW folder…** if auto-detect misses your install), then type `/reload` if WoW is already open.
   - Manual fallback: extract `NemBlitzBridge-120107.zip` (or copy `addon/NemBlitzBridge`) into `World of Warcraft/_retail_/Interface/AddOns/NemBlitzBridge`.
2. In a Blitz starting room (before gates open), NemBlitzBridge pops a copy box automatically (or type `/nbc` or `/blitz` anytime; `/nbc test` previews it outside a BG).
3. Copy the string in WoW (`Ctrl + C` / `Cmd + C`). With **Watch: ON** in Nem: Blitz Caller, the app auto-imports map, faction, and all 8 specs immediately (or click **Paste comp** / `Ctrl + V` / `Cmd + V`).

Settings are saved to `%LOCALAPPDATA%\NemBlitzCaller\prefs.txt` on Windows and `~/Library/Application Support/NemBlitzCaller/prefs.txt` on macOS.

## More Nem projects

**WoW Addons** ([Nem's Nexus Discord](https://discord.gg/jCp23AmQ6P)):
- [Nem: DPS Alerts](https://github.com/Nemreaper/NemDpsAlerts) · [Nem: Tank Alerts](https://github.com/Nemreaper/NemTankAlerts) · [Nem: Healer Alerts](https://github.com/Nemreaper/NemHealerAlerts) · [Nem: Pet Alerts](https://github.com/Nemreaper/NemPetAlerts) · [Nem: UI Swap](https://github.com/Nemreaper/NemUISwap)

**WoW Tools & Guides:**
- [Nem WoW Keybinds](https://github.com/Nemreaper/Nem-WoW-Keybinds) · [Nem WoW Forever Keybinds](https://github.com/Nemreaper/Nem-WoW-Forever-Keybinds) · [Nem Sim Coach](https://github.com/Nemreaper/Nem-Sim-Coach) · [Nem PvP Coach](https://github.com/Nemreaper/Nem-PvP-Coach) · [Nem: Blitz Caller](https://github.com/Nemreaper/Nem-Blitz-Caller)

**Editor Themes & Orca Plugins:**
- [Nem Obsidian for Orca](https://github.com/Nemreaper/Nem-Obsidian-Orca) · [Nem Obsidian for VS Code](https://github.com/Nemreaper/Nem-Obsidian-VSCode) · [Nem Voice for Orca](https://github.com/Nemreaper/Nem-Orca-Voice-Plugin)
