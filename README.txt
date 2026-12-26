Nem: Blitz Caller (Midnight 12.1.7)
===================================
Battleground Blitz (8v8) comp-aware shotcaller for World of Warcraft.

QUICK START (DESKTOP APP)
-------------------------
1. Install or run on Windows (x64):
   - Recommended installer: run NemBlitzCaller-vX.Y.Z-windows-x64-setup.exe (per-user install to
     %LOCALAPPDATA%\Programs\Nem Blitz Caller\, zero admin UAC, Start Menu + optional Desktop
     shortcut, works with in-app updates; uninstall via Settings -> Apps -> Installed apps).
   - Portable ZIP: extract NemBlitzCaller-vX.Y.Z-windows-x64.zip anywhere and double-click
     NemBlitzCaller.exe (no installer or Visual C++ Redistributable required).
   - If Windows SmartScreen warns about an unsigned app, click "More info" -> "Run anyway".
2. Pick the map and faction side on the left, then click your 8 teammate specs.
   - Right-click your own roster chip to pin it as "My spec" (auto-fills on New match).
   - Use the Enemy strip below your team summary to track enemy Stealth/Knocks
     (left-click +1, right-click -1), view imported threat badges, or click "Reset enemy"
     without clearing your ally roster.
3. Press Space/Enter (or click any card) to copy the next /bg line, then paste in WoW chat.
4. Click "Match view" (or press M) for a compact overlay (including a slim read-only Enemy
   Intel bar when active); toggle "On top" to keep it over WoW.
5. Reset controls stay scoped (all undoable with Ctrl + Z):
   - Reset copied : clears copied markers only
   - Reset enemy  : clears enemy Stealth, Knocks, and imported enemy specs (keeps allies)
   - Clear        : clears the ally roster and enemy intel
   - New match    : clears team, enemy intel, and copied state, then re-fills pinned My spec

HOTKEYS
-------
- Space / Enter : Copy next Pre-gate / Assignment line
- 1 - 9         : Copy Quick Call #1 - #9 (repeatable)
- Shift + 1 - 4 : Copy custom Quick Call #1 - #4 (repeatable)
- M             : Toggle compact Match view
- Ctrl + N      : New match (keeps pinned My spec)
- Ctrl + V      : Paste NBC1 comp string from NemBlitzBridge
- Ctrl + Z      : Undo last roster / enemy intel / map / side / prefix / match action
- Ctrl + + / - / 0: Adjust text zoom (saved automatically)

OPTIONAL AUTO-FILL ADDON (NemBlitzBridge)
-----------------------------------------
To auto-fill map, faction, all 8 teammate specs/names, and enemy stealth/knock warnings:
1. In Nem: Blitz Caller's Setup view, click "Install addon" (or "Browse WoW folder..."
   if auto-detect misses your install), then type /reload if WoW is already open.
   - Manual fallback: extract the standalone NemBlitzBridge-*.zip from GitHub Releases
     (or copy the NemBlitzBridge folder from the portable ZIP) into:
     World of Warcraft\_retail_\Interface\AddOns\NemBlitzBridge
2. In a Blitz starting room (before gates open), NemBlitzBridge pops a copy box automatically
   (or type /nbc or /blitz anytime; /nbc test previews it outside a BG).
3. Press Ctrl+C in WoW. With "Watch: ON" in Nem: Blitz Caller, the app auto-imports
   map + faction + all 8 specs immediately (or click "Paste comp" / Ctrl+V).

Settings are saved to %LOCALAPPDATA%\NemBlitzCaller\prefs.txt.
