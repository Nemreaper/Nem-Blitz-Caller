Nem: Blitz Caller (Midnight 12.1.7)
===================================
Battleground Blitz (8v8) comp-aware shotcaller for World of Warcraft.

QUICK START (DESKTOP APP)
-------------------------
1. Extract this zip anywhere and double-click NemBlitzCaller.exe.
   - No installer or Visual C++ Redistributable required.
   - If Windows SmartScreen warns about an unsigned app, click "More info" -> "Run anyway".
2. Pick the map and faction side on the left, then click your 8 teammate specs.
   - Right-click your own roster chip to pin it as "My spec" (auto-fills on New match).
3. Press Space/Enter (or click any card) to copy the next /bg line, then paste in WoW chat.
4. Click "Match view" (or press M) for a compact overlay; toggle "On top" to keep it over WoW.

HOTKEYS
-------
- Space / Enter : Copy next Pre-gate / Assignment line
- 1 - 9         : Copy Quick Call #1 - #9 (repeatable)
- M             : Toggle compact Match view
- Ctrl + N      : New match (keeps pinned My spec)
- Ctrl + V      : Paste NBC1 comp string from NemBlitzBridge
- Ctrl + Z      : Undo last roster / map / side / prefix / match action
- Ctrl + / - / 0: Adjust text zoom (saved automatically)

OPTIONAL AUTO-FILL ADDON (NemBlitzBridge)
-----------------------------------------
To auto-fill map, faction, all 8 teammate specs/names, and enemy stealth/knock warnings:
1. Copy the "NemBlitzBridge" folder into:
   World of Warcraft\_retail_\Interface\AddOns\NemBlitzBridge
2. In a Blitz starting room (before gates open), NemBlitzBridge pops a copy box automatically
   (or type /nbc anytime; /nbc test previews it outside a BG).
3. Press Ctrl+C in WoW. With "Watch: ON" in Nem: Blitz Caller, the app auto-imports
   map + faction + all 8 specs immediately (or click "Paste comp" / Ctrl+V).

Settings are saved to %LOCALAPPDATA%\NemBlitzCaller\prefs.txt.
