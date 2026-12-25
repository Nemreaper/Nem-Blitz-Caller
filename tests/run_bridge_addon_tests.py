#!/usr/bin/env python3
"""Automated Lua 5.1 test runner and NBC1 payload emitter for addon/NemBlitzBridge/NemBlitzBridge.lua.

Runs under explicit ``lupa.lua51`` (never bare ``lupa.LuaRuntime``, which loads Lua 5.5)
and asserts ``_VERSION == "Lua 5.1"`` to match World of Warcraft's embedded Lua runtime.

Usage:
    uv run --no-project --with lupa python tests/run_bridge_addon_tests.py
    uv run --no-project --with lupa python tests/run_bridge_addon_tests.py --emit-json
"""

from __future__ import annotations

import argparse
import json
import os
import sys
from pathlib import Path
from typing import Any

from lupa import lua51


REPO_ROOT = Path(__file__).resolve().parent.parent
ADDON_REL_PATH = "addon/NemBlitzBridge/NemBlitzBridge.lua"
BEHAVIORAL_TEST_PATH = REPO_ROOT / "tests" / "bridge_addon_test.lua"

# Complete 13-class / 40-spec Midnight 12.1.7 table matching src/specs.rs.
CLASSES_AND_SPECS: list[tuple[str, str, list[tuple[int, str]]]] = [
    ("Death Knight", "DEATHKNIGHT", [(250, "Blood"), (251, "Frost"), (252, "Unholy")]),
    ("Demon Hunter", "DEMONHUNTER", [(577, "Havoc"), (581, "Vengeance"), (1480, "Devourer")]),
    ("Druid", "DRUID", [(102, "Balance"), (103, "Feral"), (104, "Guardian"), (105, "Restoration")]),
    ("Evoker", "EVOKER", [(1467, "Devastation"), (1468, "Preservation"), (1473, "Augmentation")]),
    ("Hunter", "HUNTER", [(253, "Beast Mastery"), (254, "Marksmanship"), (255, "Survival")]),
    ("Mage", "MAGE", [(62, "Arcane"), (63, "Fire"), (64, "Frost")]),
    ("Monk", "MONK", [(268, "Brewmaster"), (269, "Windwalker"), (270, "Mistweaver")]),
    ("Paladin", "PALADIN", [(65, "Holy"), (66, "Protection"), (70, "Retribution")]),
    ("Priest", "PRIEST", [(256, "Discipline"), (257, "Holy"), (258, "Shadow")]),
    ("Rogue", "ROGUE", [(259, "Assassination"), (260, "Outlaw"), (261, "Subtlety")]),
    ("Shaman", "SHAMAN", [(262, "Elemental"), (263, "Enhancement"), (264, "Restoration")]),
    ("Warlock", "WARLOCK", [(265, "Affliction"), (266, "Demonology"), (267, "Destruction")]),
    ("Warrior", "WARRIOR", [(71, "Arms"), (72, "Fury"), (73, "Protection")]),
]

SPEC_META_BY_ID: dict[int, tuple[str, str]] = {
    spec_id: (class_token, spec_name)
    for _, class_token, specs in CLASSES_AND_SPECS
    for spec_id, spec_name in specs
}

# Mirrors NemBlitzBridge.lua STEALTH_SPECS / KNOCK_SPECS for payload expectation cross-checks.
EXPECTED_STEALTH_IDS = {259, 260, 261, 103}
EXPECTED_KNOCK_IDS = {102, 104, 105, 1467, 1468, 1473, 268, 269, 270, 262}


def new_lua51_runtime() -> Any:
    """Create a Lua 5.1 runtime and assert its exact _VERSION string."""
    lua = lua51.LuaRuntime(unpack_returned_tuples=True)
    version = lua.eval("_VERSION")
    if version != "Lua 5.1":
        raise RuntimeError(f"Expected Lua 5.1 runtime, got {version!r}")
    return lua


def run_behavioral_tests() -> str:
    """Execute tests/bridge_addon_test.lua inside Lua 5.1 and verify its pass marker."""
    lua = new_lua51_runtime()
    printed: list[str] = []

    def capture_print(*args: Any) -> None:
        printed.append("\t".join(str(a) for a in args))

    lua.globals()["print"] = capture_print

    prev_cwd = Path.cwd()
    try:
        os.chdir(REPO_ROOT)
        source = BEHAVIORAL_TEST_PATH.read_text(encoding="utf-8")
        lua.execute(source)
    finally:
        os.chdir(prev_cwd)

    output = "\n".join(printed)
    if "ALL_BRIDGE_ADDON_TESTS_PASSED (13/13)" not in output:
        raise RuntimeError(f"Behavioral test suite did not report 13/13 pass. Output:\n{output}")
    return output


EMITTER_LUA = r"""
local function makeEmitterHarness(addonPath, classTable, cfg)
    local h = {
        instance = cfg.instance,
        matchState = cfg.matchState or 2,
        arenaFaction = cfg.arenaFaction,
        playerFaction = cfg.playerFaction or "Alliance",
        selfSpecID = cfg.selfSpecID or 64,
        playerName = cfg.playerName or "PlayerOne-Area52",
        scores = cfg.scores or {},
        raidMembers = cfg.raidMembers or {},
        secretSentinel = setmetatable({}, {
            __eq = function() error("attempted to compare secret value") end,
        }),
        timers = {},
        mainFrame = nil,
        editBox = nil,
        eventFrame = nil,
    }

    -- Replace any "__SECRET__" marker in scores with the secret sentinel.
    for _, row in ipairs(h.scores) do
        if row.talentSpec == "__SECRET__" then
            row.talentSpec = h.secretSentinel
        end
    end

    local function newFontString()
        local fs = { text = "" }
        function fs:SetPoint() end
        function fs:SetText(t) self.text = t or "" end
        function fs:GetText() return self.text end
        function fs:SetTextColor() end
        return fs
    end

    local function newFrame(frameType, name)
        local f = {
            shown = true,
            focused = false,
            text = "",
            scripts = {},
            events = {},
            fontStrings = {},
        }
        function f:SetSize() end
        function f:SetPoint() end
        function f:SetFrameStrata() end
        function f:SetMovable() end
        function f:EnableMouse() end
        function f:RegisterForDrag() end
        function f:StartMoving() end
        function f:StopMovingOrSizing() end
        function f:SetBackdrop() end
        function f:SetBackdropColor() end
        function f:SetBackdropBorderColor() end
        function f:SetAutoFocus() end
        function f:SetFontObject() end
        function f:SetText(t) self.text = t or "" end
        function f:GetText() return self.text end
        function f:Show() self.shown = true end
        function f:Hide()
            local was = self.shown
            self.shown = false
            if was and self.scripts.OnHide then self.scripts.OnHide(self) end
        end
        function f:IsShown() return self.shown end
        function f:SetFocus() self.focused = true end
        function f:ClearFocus() self.focused = false end
        function f:HasFocus() return self.focused end
        function f:SetCursorPosition() end
        function f:HighlightText() end
        function f:SetScript(evName, fn) self.scripts[evName] = fn end
        function f:RegisterEvent(evName) self.events[evName] = true end
        function f:CreateFontString()
            local fs = newFontString()
            self.fontStrings[#self.fontStrings + 1] = fs
            return fs
        end
        return f
    end

    local env = {
        pairs = pairs,
        ipairs = ipairs,
        next = next,
        select = select,
        tostring = tostring,
        tonumber = tonumber,
        math = math,
        string = string,
        table = table,
        wipe = function(t)
            for k in pairs(t) do t[k] = nil end
            return t
        end,
        UIParent = {},
        ChatFontNormal = {},
        SlashCmdList = {},
        Enum = {
            PvPMatchState = {
                Inactive = 0, Waiting = 1, StartUp = 2,
                Engaged = 3, PostRound = 4, Complete = 5,
            },
        },
        CreateFrame = function(frameType, name)
            local f = newFrame(frameType, name)
            if name == "NemBlitzBridgeFrame" then
                h.mainFrame = f
            elseif frameType == "EditBox" then
                h.editBox = f
            elseif frameType == "Frame" and not name then
                h.eventFrame = f
            end
            return f
        end,
        issecretvalue = function(v) return v == h.secretSentinel end,
        GetNumClasses = function() return #classTable end,
        GetClassInfo = function(id)
            local c = classTable[id]
            if not c then return nil, nil end
            return c.name, c.token
        end,
        C_SpecializationInfo = {
            GetNumSpecializationsForClassID = function(classID)
                local c = classTable[classID]
                return c and #c.specs or 0
            end,
            GetInspectSpecialization = function(unit)
                local m = h.raidMembers[unit]
                return m and m.specID or 0
            end,
            GetSpecialization = function() return 1 end,
            GetSpecializationInfo = function() return h.selfSpecID end,
        },
        GetSpecializationInfoForClassID = function(classID, idx)
            local c = classTable[classID]
            local sp = c and c.specs[idx]
            if not sp then return nil, nil end
            return sp.id, sp.name
        end,
        GetInstanceInfo = function()
            local ins = h.instance
            return ins.name, ins.instanceType, 0, "", 8, 0, false, ins.instanceID
        end,
        GetBattlefieldArenaFaction = function() return h.arenaFaction end,
        UnitFactionGroup = function() return h.playerFaction end,
        GetSpecialization = function() return 1 end,
        GetSpecializationInfo = function() return h.selfSpecID end,
        UnitName = function(unit)
            if unit == "player" then return h.playerName end
            local m = h.raidMembers[unit]
            return m and m.name or nil
        end,
        GetNumGroupMembers = function()
            local c = 0
            for _ in pairs(h.raidMembers) do c = c + 1 end
            return c
        end,
        IsInRaid = function() return true end,
        UnitExists = function(unit) return h.raidMembers[unit] ~= nil end,
        UnitIsUnit = function(a, b) return a == b end,
        UnitGUID = function(unit)
            if unit == "player" then return "Player-1-SELF" end
            local m = h.raidMembers[unit]
            return m and m.guid or nil
        end,
        CanInspect = function(unit) return h.raidMembers[unit] ~= nil end,
        NotifyInspect = function() end,
        RequestBattlefieldScoreData = function() end,
        GetTime = function() return 100.0 end,
        IsControlKeyDown = function() return false end,
        IsMetaKeyDown = function() return false end,
        C_Timer = {
            After = function(delay, fn)
                h.timers[#h.timers + 1] = { delay = delay, fn = fn }
            end,
        },
        C_PvP = {
            GetScoreInfo = function(i) return h.scores[i] end,
            GetScoreInfoByPlayerGuid = function(guid)
                if guid == "Player-1-SELF" and cfg.playerScoreFaction ~= nil then
                    return { faction = cfg.playerScoreFaction }
                end
                return nil
            end,
            GetActiveMatchState = function() return h.matchState end,
        },
    }

    local chunk, err = loadfile(addonPath)
    if not chunk then
        error("Failed to load addon: " .. tostring(err))
    end
    setfenv(chunk, env)
    chunk("NemBlitzBridge")

    local function flushTimers()
        local pending = h.timers
        h.timers = {}
        for _, t in ipairs(pending) do t.fn() end
    end

    if cfg.mode == "slash_test" then
        env.SlashCmdList["NEMBLITZBRIDGE"]("test")
    elseif cfg.mode == "inspect_fallback" then
        h.eventFrame.scripts.OnEvent(h.eventFrame, "PLAYER_ENTERING_WORLD")
        flushTimers()
        for _, m in pairs(h.raidMembers) do
            h.eventFrame.scripts.OnEvent(h.eventFrame, "INSPECT_READY", m.guid)
        end
    else
        h.eventFrame.scripts.OnEvent(h.eventFrame, "PLAYER_ENTERING_WORLD")
        flushTimers()
    end

    return h.editBox:GetText()
end

return makeEmitterHarness
"""


def _row(faction: int, spec_id: int, name: str) -> dict[str, Any]:
    class_token, spec_name = SPEC_META_BY_ID[spec_id]
    return {
        "faction": faction,
        "classToken": class_token,
        "talentSpec": spec_name,
        "name": name,
    }


def _build_scenarios() -> list[dict[str, Any]]:
    # Reusable ally rosters
    std_allies = [
        (105, "Malfurion-Stormrage"),
        (256, "Anduin-Stormrage"),
        (73, "Varian-Stormrage"),
        (261, "Valeera-Stormrage"),
        (64, "Jaina-Stormrage"),
        (64, "Khadgar-Stormrage"),
        (262, "Thrall-Stormrage"),
        (71, "Saurfang-Stormrage"),
    ]
    dup_long_names = [
        (1468, "LongerThanSixteenCharsA-Area52"),
        (1468, "LongerThanSixteenCharsB-Area52"),
        (102, "O'Brien-Tichondrius"),
        (102, "Star-Weaver-Illidan"),
        (258, "ShadowOne-Sargeras"),
        (258, "ShadowTwo-Sargeras"),
        (267, "ChaosBoltOne-MalGanis"),
        (267, "ChaosBoltTwo-MalGanis"),
    ]
    no_tank_allies = [
        (65, "Uther-Lightbringer"),
        (270, "TaranZhu-Stormrage"),
        (253, "Rexxar-Tichondrius"),
        (63, "Kaelthas-Illidan"),
        (577, "Illidan-Illidan"),
        (70, "Tirion-Area52"),
        (265, "Guldan-Sargeras"),
        (269, "Chen-Stormrage"),
    ]

    scenarios: list[dict[str, Any]] = []

    # 1. All 9 Blitz maps via real instanceIDs (alternating Alliance / Horde) + diverse enemy comps.
    map_cases = [
        ("ab_alliance_melee_rush", 529, "Arathi Basin", "AB", 1, "A", std_allies, [71, 72, 70, 577, 263, 65, 261, 103]),
        ("bfg_horde_caster_cleave", 761, "Battle for Gilneas", "BFG", 0, "H", no_tank_allies, [64, 63, 254, 1480, 262, 264, 102, 258]),
        ("dhr_alliance_rot_cleave", 2656, "Deephaul Ravine", "DHR", 1, "A", std_allies, [252, 265, 258, 102, 256, 1468, 261, 103]),
        ("dwg_horde_zero_enemies", 2245, "Deepwind Gorge", "DWG", 0, "H", dup_long_names, []),
        ("eots_alliance_tank_lobby", 566, "Eye of the Storm", "EOTS", 1, "A", std_allies, [250, 1468, 105, 102, 262, 269, 261, 64]),
        ("ssm_horde_rot_sustain", 727, "Silvershard Mines", "SSM", 0, "H", std_allies, [252, 265, 267, 1468, 256, 268, 270, 262]),
        ("tok_alliance_stealth_heavy", 998, "Temple of Kotmogu", "TOK", 1, "A", no_tank_allies, [259, 260, 261, 103, 1468, 257, 252, 265]),
        ("tp_horde_slippery_fc", 726, "Twin Peaks", "TP", 0, "H", std_allies, [1468, 270, 104, 73, 268, 581, 261, 103]),
        ("wsg_alliance_sustain_fc", 2106, "Warsong Gulch", "WSG", 1, "A", dup_long_names, [1468, 256, 71, 64, 261, 103, 1467, 1473]),
    ]
    for name, inst_id, inst_name, map_code, arena_f, side, allies, enemies in map_cases:
        enemy_f = 0 if arena_f == 1 else 1
        scores = [_row(arena_f, sid, nm) for sid, nm in allies]
        scores.extend(_row(enemy_f, sid, f"Enemy{i}-Realm") for i, sid in enumerate(enemies, start=1))
        scenarios.append({
            "name": name,
            "mode": "scoreboard",
            "instance": {"name": inst_name, "instanceType": "pvp", "instanceID": inst_id},
            "arenaFaction": arena_f,
            "playerFaction": "Alliance" if arena_f == 1 else "Horde",
            "scores": scores,
            "expected_map": map_code,
            "expected_side": side,
            "expected_allies": len(allies),
            "expected_enemy_stealth": sum(1 for sid in enemies if sid in EXPECTED_STEALTH_IDS),
            "expected_enemy_knocks": sum(1 for sid in enemies if sid in EXPECTED_KNOCK_IDS),
            "expected_enemy_specs": enemies[:8],
            "forbidden_substrings": [f"Enemy{i}" for i in range(1, len(enemies) + 1)],
        })

    # 2. Pattern fallback (unknown instanceID with English map name) + 9 enemies (capped at 8).
    nine_enemies = [1468, 103, 105, 64, 63, 1467, 261, 262, 270]
    scores_nine = [_row(1, sid, nm) for sid, nm in std_allies]
    scores_nine.extend(_row(0, sid, f"NineEnemy{i}-Realm") for i, sid in enumerate(nine_enemies, start=1))
    scenarios.append({
        "name": "eots_pattern_fallback_nine_enemies_capped",
        "mode": "scoreboard",
        "instance": {"name": "Eye of the Storm (Rated)", "instanceType": "pvp", "instanceID": 99998},
        "arenaFaction": 1,
        "playerFaction": "Alliance",
        "scores": scores_nine,
        "expected_map": "EOTS",
        "expected_side": "A",
        "expected_allies": 8,
        "expected_enemy_stealth": sum(1 for sid in nine_enemies if sid in EXPECTED_STEALTH_IDS),
        "expected_enemy_knocks": sum(1 for sid in nine_enemies if sid in EXPECTED_KNOCK_IDS),
        "expected_enemy_specs": nine_enemies[:8],
        "forbidden_substrings": [f"NineEnemy{i}" for i in range(1, 10)],
    })

    # 3. Secret enemy talentSpec skipped cleanly.
    scores_secret = [_row(1, sid, nm) for sid, nm in std_allies]
    scores_secret.append({
        "faction": 0,
        "classToken": "EVOKER",
        "talentSpec": "__SECRET__",
        "name": "SecretEnemy-Realm",
    })
    scores_secret.append(_row(0, 103, "VisibleFeral-Realm"))
    scores_secret.append(_row(0, 262, "VisibleEle-Realm"))
    scenarios.append({
        "name": "ab_secret_enemy_spec_skipped",
        "mode": "scoreboard",
        "instance": {"name": "Arathi Basin", "instanceType": "pvp", "instanceID": 2107},
        "arenaFaction": 1,
        "playerFaction": "Alliance",
        "scores": scores_secret,
        "expected_map": "AB",
        "expected_side": "A",
        "expected_allies": 8,
        "expected_enemy_stealth": 1,
        "expected_enemy_knocks": 1,
        "expected_enemy_specs": [103, 262],
        "forbidden_substrings": ["SecretEnemy", "VisibleFeral", "VisibleEle"],
    })

    # 4. Inspect fallback (empty scoreboard -> self + raid inspect cache).
    scenarios.append({
        "name": "wsg_inspect_fallback",
        "mode": "inspect_fallback",
        "instance": {"name": "Warsong Gulch", "instanceType": "pvp", "instanceID": 489},
        "arenaFaction": 0,
        "playerFaction": "Horde",
        "selfSpecID": 105,
        "playerName": "SelfDruid-Area52",
        "scores": [],
        "raidMembers": {
            "raid1": {"guid": "Player-1-0001", "name": "TankMate-Area52", "specID": 73},
            "raid2": {"guid": "Player-1-0002", "name": "RogueMate-Area52", "specID": 261},
            "raid3": {"guid": "Player-1-0003", "name": "HealerMate-Area52", "specID": 256},
        },
        "expected_map": "WSG",
        "expected_side": "H",
        "expected_allies": 4,
        "expected_enemy_stealth": 0,
        "expected_enemy_knocks": 0,
        "expected_enemy_specs": [],
        "forbidden_substrings": [],
    })

    # 5. /nbc test command outside PvP (arenaFaction nil, falls back to UnitFactionGroup).
    scenarios.append({
        "name": "slash_nbc_test_outside_pvp",
        "mode": "slash_test",
        "instance": {"name": "Dornogal", "instanceType": "none", "instanceID": 2552},
        "arenaFaction": None,
        "playerFaction": "Alliance",
        "selfSpecID": 1480,
        "playerName": "DevourerTest-Stormrage",
        "scores": [],
        "expected_map": "EOTS",
        "expected_side": "A",
        "expected_allies": 1,
        "expected_enemy_stealth": 0,
        "expected_enemy_knocks": 0,
        "expected_enemy_specs": [],
        "forbidden_substrings": [],
    })

    # 6. F2 partial scoreboard + inspect cache merge.
    scenarios.append({
        "name": "ab_partial_scoreboard_merged_with_inspects",
        "mode": "inspect_fallback",
        "instance": {"name": "Arathi Basin", "instanceType": "pvp", "instanceID": 529},
        "arenaFaction": 1,
        "playerFaction": "Alliance",
        "selfSpecID": 105,
        "playerName": "SelfDruid-Area52",
        "scores": [
            {**_row(1, 73, "TankMate-Area52"), "guid": "Player-1-0001"},
            {**_row(1, 256, "BoardOnly-Area52"), "guid": "Player-1-9999"},
            _row(0, 261, "EnemySub-Area52"),
        ],
        "raidMembers": {
            "raid1": {"guid": "Player-1-0001", "name": "TankMate-Area52", "specID": 71},
            "raid2": {"guid": "Player-1-0002", "name": "RogueMate-Area52", "specID": 261},
            "raid3": {"guid": "Player-1-0003", "name": "MageMate-Area52", "specID": 64},
        },
        "expected_map": "AB",
        "expected_side": "A",
        "expected_allies": 5,
        "expected_enemy_stealth": 1,
        "expected_enemy_knocks": 0,
        "expected_enemy_specs": [261],
        "forbidden_substrings": ["EnemySub"],
    })

    # 7. F4 cross-faction match with nil arenaFaction resolved via GetScoreInfoByPlayerGuid.
    scenarios.append({
        "name": "wsg_cross_faction_player_guid_side",
        "mode": "scoreboard",
        "instance": {"name": "Warsong Gulch", "instanceType": "pvp", "instanceID": 489},
        "arenaFaction": None,
        "playerScoreFaction": 0,
        "playerFaction": "Alliance",
        "scores": [_row(0, sid, nm) for sid, nm in std_allies] + [_row(1, 103, "EnemyFeral-Realm")],
        "expected_map": "WSG",
        "expected_side": "H",
        "expected_allies": 8,
        "expected_enemy_stealth": 1,
        "expected_enemy_knocks": 0,
        "expected_enemy_specs": [103],
        "forbidden_substrings": ["EnemyFeral"],
    })

    return scenarios


def _to_lua_table(lua: Any, obj: Any) -> Any:
    if isinstance(obj, list):
        return lua.table_from([_to_lua_table(lua, x) for x in obj])
    if isinstance(obj, dict):
        return lua.table_from({k: _to_lua_table(lua, v) for k, v in obj.items()})
    return obj


def emit_nbc1_payloads() -> list[dict[str, Any]]:
    """Run NemBlitzBridge.lua under Lua 5.1 across scenarios and capture emitted NBC1 payloads."""
    lua = new_lua51_runtime()
    emitter_fn = lua.execute(EMITTER_LUA)

    lua_classes = lua.table_from([
        lua.table_from({
            "name": name,
            "token": token,
            "specs": lua.table_from([
                lua.table_from({"id": sid, "name": sname}) for sid, sname in specs
            ]),
        })
        for name, token, specs in CLASSES_AND_SPECS
    ])

    results: list[dict[str, Any]] = []
    prev_cwd = Path.cwd()
    try:
        os.chdir(REPO_ROOT)
        for sc in _build_scenarios():
            lua_cfg = _to_lua_table(lua, {
                "mode": sc["mode"],
                "instance": sc["instance"],
                "arenaFaction": sc["arenaFaction"],
                "playerScoreFaction": sc.get("playerScoreFaction"),
                "playerFaction": sc["playerFaction"],
                "selfSpecID": sc.get("selfSpecID", 64),
                "playerName": sc.get("playerName", "PlayerOne-Area52"),
                "scores": sc.get("scores", []),
                "raidMembers": sc.get("raidMembers", {}),
            })
            payload = emitter_fn(ADDON_REL_PATH, lua_classes, lua_cfg)
            if not isinstance(payload, str) or not payload.startswith("NBC1|"):
                raise RuntimeError(f"Scenario {sc['name']} emitted invalid payload: {payload!r}")
            fields = payload.split("|")
            if len(fields) != 7:
                raise RuntimeError(f"Scenario {sc['name']} expected 7 pipe fields, got {len(fields)}: {payload!r}")
            for forbidden in sc["forbidden_substrings"]:
                if forbidden in payload:
                    raise RuntimeError(f"Scenario {sc['name']} leaked enemy name {forbidden!r} in {payload!r}")
            results.append({
                "name": sc["name"],
                "payload": payload,
                "expected_map": sc["expected_map"],
                "expected_side": sc["expected_side"],
                "expected_allies": sc["expected_allies"],
                "expected_enemy_stealth": sc["expected_enemy_stealth"],
                "expected_enemy_knocks": sc["expected_enemy_knocks"],
                "expected_enemy_specs": sc["expected_enemy_specs"],
            })
    finally:
        os.chdir(prev_cwd)

    return results


def main() -> int:
    parser = argparse.ArgumentParser(description="Run NemBlitzBridge Lua 5.1 tests and emit NBC1 payloads.")
    parser.add_argument(
        "--emit-json",
        action="store_true",
        help="Emit JSON with Lua version, behavioral test status, and captured NBC1 payloads.",
    )
    args = parser.parse_args()

    behavioral_output = run_behavioral_tests()
    payloads = emit_nbc1_payloads()

    if args.emit_json:
        print(json.dumps({
            "lua_version": "Lua 5.1",
            "addon_tests_passed": True,
            "behavioral_output": behavioral_output,
            "payloads": payloads,
        }))
    else:
        print(f"Lua runtime: Lua 5.1 (lupa.lua51)")
        print(behavioral_output)
        print(f"EMITTED_NBC1_PAYLOADS_VERIFIED ({len(payloads)}/{len(payloads)})")
    return 0


if __name__ == "__main__":
    sys.exit(main())
