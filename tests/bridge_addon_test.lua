-- Stubbed-API behavioral regression tests for addon/NemBlitzBridge/NemBlitzBridge.lua (B1, B2, B3, B14).
-- Run with: lua tests/bridge_addon_test.lua (or lua-language-server.exe -E tests/bridge_addon_test.lua)

local ADDON_PATH = "addon/NemBlitzBridge/NemBlitzBridge.lua"

local function fail(msg)
    error("FAIL: " .. tostring(msg), 2)
end

local function assert_eq(actual, expected, label)
    if actual ~= expected then
        fail(string.format("%s: expected %q, got %q", label or "assert_eq", tostring(expected), tostring(actual)))
    end
end

local function assert_true(cond, label)
    if not cond then
        fail(label or "expected true")
    end
end

local function makeHarness(opts)
    opts = opts or {}
    local h = {
        instance = { name = "Eye of the Storm", instanceType = "pvp", instanceID = 566 },
        matchState = 2, -- Enum.PvPMatchState.StartUp (pre-gate)
        arenaFaction = 1, -- Alliance
        playerFaction = "Alliance",
        playerGuid = opts.playerGuid or "Player-1-SELF",
        playerScoreInfo = nil,
        scores = {},
        raidMembers = {},
        secretValues = {},
        ctrlDown = false,
        metaDown = false,
        timers = {},
        now = 100.0,
        scoreDataRequests = 0,
        frames = {},
        eventFrame = nil,
        mainFrame = nil,
        editBox = nil,
        statusText = nil,
        setFocusCalls = 0,
        clearFocusCalls = 0,
        selfSpecIdx = opts.selfSpecIdx or 1,
        selfSpecID = opts.selfSpecID or 64,
        cSpecSelfIdx = opts.cSpecSelfIdx,
        cSpecSelfID = opts.cSpecSelfID,
        useCSpecInfo = opts.useCSpecInfo or false,
        disableLegacySpecGlobals = opts.disableLegacySpecGlobals or false,
        genderedSpecs = opts.genderedSpecs or false,
    }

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
            frameType = frameType,
            name = name,
            shown = true,
            focused = false,
            text = "",
            highlighted = false,
            cursorPos = 0,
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
        function f:SetText(t)
            self.text = t or ""
            if self.scripts.OnTextChanged then
                self.scripts.OnTextChanged(self, false)
            end
        end
        function f:GetText() return self.text end
        function f:Show()
            self.shown = true
        end
        function f:Hide()
            local wasShown = self.shown
            self.shown = false
            if wasShown and self.scripts.OnHide then
                self.scripts.OnHide(self)
            end
        end
        function f:IsShown() return self.shown end
        function f:SetFocus()
            self.focused = true
            if self == h.editBox then
                h.setFocusCalls = h.setFocusCalls + 1
            end
            if self.scripts.OnEditFocusGained then
                self.scripts.OnEditFocusGained(self)
            end
        end
        function f:ClearFocus()
            self.focused = false
            if self == h.editBox then
                h.clearFocusCalls = h.clearFocusCalls + 1
            end
        end
        function f:HasFocus() return self.focused end
        function f:SetCursorPosition(p) self.cursorPos = p end
        function f:HighlightText() self.highlighted = true end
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
        -- Lua stdlib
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
                Inactive = 0,
                Waiting = 1,
                StartUp = 2,
                Engaged = 3,
                PostRound = 4,
                Complete = 5,
            },
        },
        CreateFrame = function(frameType, name)
            local f = newFrame(frameType, name)
            h.frames[#h.frames + 1] = f
            if name == "NemBlitzBridgeFrame" then
                h.mainFrame = f
            elseif frameType == "EditBox" then
                h.editBox = f
            elseif frameType == "Frame" and not name then
                h.eventFrame = f
            end
            return f
        end,
        issecretvalue = function(v)
            return h.secretValues[v] == true
        end,
        GetNumClasses = function() return 3 end,
        GetClassInfo = function(id)
            if id == 1 then return "Mage", "MAGE" end
            if id == 2 then return "Druid", "DRUID" end
            if id == 3 then return "Evoker", "EVOKER" end
            return nil, nil
        end,
        C_SpecializationInfo = {
            GetNumSpecializationsForClassID = function() return 2 end,
            GetInspectSpecialization = function(unit)
                local m = h.raidMembers[unit]
                return m and m.specID or 0
            end,
            GetSpecialization = opts.useCSpecInfo and function()
                return h.cSpecSelfIdx or h.selfSpecIdx
            end or nil,
            GetSpecializationInfo = opts.useCSpecInfo and function()
                return h.cSpecSelfID or h.selfSpecID
            end or nil,
        },
        GetSpecializationInfoForClassID = function(classID, idx, gender)
            if h.genderedSpecs then
                if classID == 1 and idx == 1 then
                    if gender == 2 then return 64, "GivreM" end
                    if gender == 3 then return 64, "GivreF" end
                    return 64, "Givre"
                end
                if classID == 2 and idx == 1 then
                    if gender == 2 then return 105, "RestaurationM" end
                    if gender == 3 then return 105, "RestaurationF" end
                    return 105, "Restauration"
                end
                if classID == 2 and idx == 2 then
                    if gender == 2 then return 103, "FaroucheM" end
                    if gender == 3 then return 103, "FaroucheF" end
                    return 103, "Farouche"
                end
            end
            if classID == 1 and idx == 1 then return 64, "Frost" end
            if classID == 1 and idx == 2 then return 63, "Fire" end
            if classID == 2 and idx == 1 then return 105, "Restoration" end
            if classID == 2 and idx == 2 then return 103, "Feral" end
            if classID == 3 and idx == 1 then return 1468, "Preservation" end
            if classID == 3 and idx == 2 then return 1467, "Devastation" end
            return nil, nil
        end,
        GetInstanceInfo = function()
            local ins = h.instance
            return ins.name, ins.instanceType, 0, "", 8, 0, false, ins.instanceID
        end,
        GetBattlefieldArenaFaction = function() return h.arenaFaction end,
        UnitFactionGroup = function() return h.playerFaction end,
        GetSpecialization = (not opts.disableLegacySpecGlobals) and function() return h.selfSpecIdx end or nil,
        GetSpecializationInfo = (not opts.disableLegacySpecGlobals) and function() return h.selfSpecID end or nil,
        UnitName = function(unit)
            if unit == "player" then return "PlayerOne-Realm" end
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
            if unit == "player" then return h.playerGuid end
            local m = h.raidMembers[unit]
            return m and m.guid or nil
        end,
        CanInspect = function(unit) return h.raidMembers[unit] ~= nil end,
        NotifyInspect = function() end,
        RequestBattlefieldScoreData = function()
            h.scoreDataRequests = h.scoreDataRequests + 1
        end,
        GetTime = function() return h.now end,
        IsControlKeyDown = function() return h.ctrlDown end,
        IsMetaKeyDown = function() return h.metaDown end,
        C_Timer = {
            After = function(delay, fn)
                h.timers[#h.timers + 1] = { delay = delay, fn = fn }
            end,
        },
        C_PvP = {
            GetScoreInfo = function(i) return h.scores[i] end,
            GetScoreInfoByPlayerGuid = function(guid)
                if guid == h.playerGuid then return h.playerScoreInfo end
                return nil
            end,
            GetActiveMatchState = function() return h.matchState end,
        },
    }

    local chunk, err
    if setfenv then
        chunk, err = loadfile(ADDON_PATH)
        if chunk then
            setfenv(chunk, env)
        end
    else
        chunk, err = loadfile(ADDON_PATH, "t", env)
    end
    if not chunk then
        fail("Failed to load addon: " .. tostring(err))
    end
    chunk("NemBlitzBridge")

    h.env = env
    h.statusText = h.mainFrame.fontStrings[2]
    assert_true(h.mainFrame ~= nil, "mainFrame created")
    assert_true(h.editBox ~= nil, "editBox created")
    assert_true(h.eventFrame ~= nil, "eventFrame created")
    assert_true(h.statusText ~= nil, "statusText created")

    function h:fireEvent(evName, arg1)
        assert_true(self.eventFrame.events[evName], "event registered: " .. evName)
        self.eventFrame.scripts.OnEvent(self.eventFrame, evName, arg1)
    end

    function h:flushTimers()
        local pending = self.timers
        self.timers = {}
        for _, t in ipairs(pending) do
            t.fn()
        end
    end

    function h:slash(msg)
        self.env.SlashCmdList["NEMBLITZBRIDGE"](msg or "")
    end

    return h
end

local function populateEightAllies(h)
    h.scores = {}
    for i = 1, 8 do
        h.scores[i] = {
            faction = 1,
            classToken = (i <= 2) and "DRUID" or "MAGE",
            talentSpec = (i <= 2) and "Restoration" or "Frost",
            name = "Ally" .. i .. "-Realm",
        }
    end
end

-- Test 1 (B1): Single zone-in focus; recurring events with 8 allies never steal focus back.
do
    local h = makeHarness()
    populateEightAllies(h)
    h:fireEvent("PLAYER_ENTERING_WORLD")
    assert_eq(#h.timers, 1, "zone-in schedules 1.5s timer")
    assert_eq(h.mainFrame:IsShown(), false, "frame hidden before 1.5s timer")
    h:flushTimers()
    assert_eq(h.mainFrame:IsShown(), true, "frame shown after zone-in timer")
    assert_eq(h.editBox:HasFocus(), true, "editBox focused once on initial open")
    assert_eq(h.setFocusCalls, 1, "SetFocus called exactly once")

    -- Simulate player pressing W to move -> releases focus
    h.editBox.scripts.OnKeyDown(h.editBox, "W")
    assert_eq(h.editBox:HasFocus(), false, "non-copy key W clears focus")

    -- Recurring UPDATE_BATTLEFIELD_SCORE with 8 allies must NOT steal focus
    h.setFocusCalls = 0
    h:fireEvent("UPDATE_BATTLEFIELD_SCORE")
    assert_eq(h.editBox:HasFocus(), false, "UPDATE_BATTLEFIELD_SCORE must not steal focus")
    assert_eq(h.setFocusCalls, 0, "SetFocus must not be called from UPDATE_BATTLEFIELD_SCORE")

    -- Recurring INSPECT_READY must NOT steal focus
    h.raidMembers["raid1"] = { guid = "Player-1-0001", name = "Buddy", specID = 105 }
    h:fireEvent("INSPECT_READY", "Player-1-0001")
    assert_eq(h.editBox:HasFocus(), false, "INSPECT_READY must not steal focus")
    assert_eq(h.setFocusCalls, 0, "SetFocus must not be called from INSPECT_READY")
end

-- Test 2 (B1): User input in editBox restores last payload unchanged.
do
    local h = makeHarness()
    populateEightAllies(h)
    h:fireEvent("PLAYER_ENTERING_WORLD")
    h:flushTimers()
    local original = h.editBox:GetText()
    assert_true(original:sub(1, 10) == "NBC1|EOTS|", "valid EOTS payload")

    -- Simulate user typing 'w' which mutates editBox text
    h.editBox.text = "w"
    h.editBox.scripts.OnTextChanged(h.editBox, true)
    assert_eq(h.editBox:GetText(), original, "OnTextChanged(userInput=true) restores exact payload")
end

-- Test 3 (B1 + B14): Modifier keys keep focus; Ctrl+C and Cmd+C (IsMetaKeyDown) copy & hide.
do
    local h = makeHarness()
    populateEightAllies(h)
    h:fireEvent("PLAYER_ENTERING_WORLD")
    h:flushTimers()

    -- Pressing LCTRL alone keeps focus
    h.ctrlDown = true
    h.editBox.scripts.OnKeyDown(h.editBox, "LCTRL")
    assert_eq(h.editBox:HasFocus(), true, "LCTRL keeps focus")

    -- Pressing C with Ctrl held schedules auto-hide
    h.editBox.scripts.OnKeyDown(h.editBox, "C")
    assert_true(h.statusText:GetText():find("Copied!", 1, true) ~= nil, "Ctrl+C confirms copy")
    assert_eq(#h.timers, 1, "Ctrl+C schedules auto-hide timer")
    h:flushTimers()
    assert_eq(h.mainFrame:IsShown(), false, "frame hides after Ctrl+C timer")
    assert_eq(h.editBox:HasFocus(), false, "hiding frame clears focus")

    -- Re-open and test macOS Cmd+C (LMETA + IsMetaKeyDown)
    h.ctrlDown = false
    h:slash("")
    assert_eq(h.mainFrame:IsShown(), true, "/nbc opens frame")
    assert_eq(h.editBox:HasFocus(), true, "/nbc focuses editBox")
    h.metaDown = true
    h.editBox.scripts.OnKeyDown(h.editBox, "LMETA")
    assert_eq(h.editBox:HasFocus(), true, "LMETA keeps focus")
    h.editBox.scripts.OnKeyDown(h.editBox, "C")
    assert_true(h.statusText:GetText():find("Copied!", 1, true) ~= nil, "Cmd+C confirms copy")
    h:flushTimers()
    assert_eq(h.mainFrame:IsShown(), false, "frame hides after Cmd+C timer")
end

-- Test 4 (B1): Match start (gates open -> Engaged=3) hides frame; mid-match /reload does not auto-open.
do
    local h = makeHarness()
    populateEightAllies(h)
    h:fireEvent("PLAYER_ENTERING_WORLD")
    h:flushTimers()
    assert_eq(h.mainFrame:IsShown(), true, "frame shown during pre-gate StartUp")

    h.matchState = 3 -- Engaged
    h:fireEvent("PVP_MATCH_STATE_CHANGED")
    assert_eq(h.mainFrame:IsShown(), false, "frame hides when match becomes Engaged")
    assert_eq(h.editBox:HasFocus(), false, "focus cleared when match becomes Engaged")

    -- Mid-match /reload (PLAYER_ENTERING_WORLD while Engaged) must not auto-open
    h:fireEvent("PLAYER_ENTERING_WORLD")
    assert_eq(#h.timers, 0, "mid-match reload schedules no auto-open timer")
    assert_eq(h.mainFrame:IsShown(), false, "frame stays hidden on mid-match reload")
end

-- Test 5 (B2): Unrecognized BG (Alterac Valley ID 30) and non-English unknown ID do not open or guess AB.
do
    -- Alterac Valley (instanceID 30)
    local h = makeHarness()
    h.instance = { name = "Alterac Valley", instanceType = "pvp", instanceID = 30 }
    populateEightAllies(h)
    h:fireEvent("PLAYER_ENTERING_WORLD")
    assert_eq(#h.timers, 0, "Alterac Valley schedules no auto-open timer")
    assert_eq(h.mainFrame:IsShown(), false, "Alterac Valley must not auto-open frame")

    -- Manual /nbc in Alterac Valley shows "Not a Blitz map" with empty payload and no focus
    h:slash("")
    assert_eq(h.mainFrame:IsShown(), true, "/nbc shows status frame")
    assert_eq(h.editBox:GetText(), "", "Alterac Valley /nbc leaves payload empty")
    assert_eq(h.statusText:GetText(), "Not a Blitz map", "Alterac Valley /nbc shows Not a Blitz map")
    assert_eq(h.editBox:HasFocus(), false, "Not a Blitz map must not hold focus")

    -- Non-English name with unknown instanceID (e.g. French Warsong Gulch on a hypothetical new ID)
    local h2 = makeHarness()
    h2.instance = { name = "Gorge Chanteguerre", instanceType = "pvp", instanceID = 99999 }
    populateEightAllies(h2)
    h2:fireEvent("PLAYER_ENTERING_WORLD")
    assert_eq(#h2.timers, 0, "unknown non-English BG schedules no auto-open timer")
    assert_eq(h2.mainFrame:IsShown(), false, "unknown non-English BG must not auto-open frame")
    h2:slash("")
    assert_eq(h2.editBox:GetText(), "", "unknown non-English BG gives empty payload")
    assert_eq(h2.statusText:GetText(), "Not a Blitz map", "unknown non-English BG shows Not a Blitz map")

    -- Outside PvP entirely: /nbc shows "Not a Blitz map", while /nbc test still works
    local h3 = makeHarness()
    h3.instance = { name = "Dornogal", instanceType = "none", instanceID = 2552 }
    h3:slash("")
    assert_eq(h3.editBox:GetText(), "", "outside PvP /nbc gives empty payload")
    assert_eq(h3.statusText:GetText(), "Not a Blitz map", "outside PvP /nbc shows Not a Blitz map")
    h3:slash("test")
    assert_true(h3.editBox:GetText():sub(1, 10) == "NBC1|EOTS|", "/nbc test still exports EOTS payload")
end

-- Test 6 (B14): Secret UnitGUID in INSPECT_READY is safely skipped without erroring.
do
    local h = makeHarness()
    local secretGuid = setmetatable({}, {
        __eq = function() error("attempted to compare secret GUID!") end,
    })
    h.secretValues[secretGuid] = true
    h.raidMembers["raid1"] = { guid = secretGuid, name = "SecretAlly", specID = 105 }
    h.raidMembers["raid2"] = { guid = "Player-1-0002", name = "NormalAlly", specID = 103 }
    h:fireEvent("INSPECT_READY", "Player-1-0002")
    assert_true(true, "INSPECT_READY with secret UnitGUID completed without comparison error")
end

-- Test 7 (B3): 7th field exports numeric enemy spec IDs only (zero enemy names, capped at 8).
do
    local h = makeHarness()
    populateEightAllies(h)
    local enemies = {
        { faction = 0, classToken = "EVOKER", talentSpec = "Preservation", name = "EnemyAlpha-Realm" },
        { faction = 0, classToken = "DRUID", talentSpec = "Feral", name = "EnemyBravo-Realm" },
        { faction = 0, classToken = "DRUID", talentSpec = "Restoration", name = "EnemyCharlie-Realm" },
        { faction = 0, classToken = "MAGE", talentSpec = "Frost", name = "EnemyDelta-Realm" },
        { faction = 0, classToken = "MAGE", talentSpec = "Fire", name = "EnemyEcho-Realm" },
        { faction = 0, classToken = "EVOKER", talentSpec = "Devastation", name = "EnemyFoxtrot-Realm" },
        { faction = 0, classToken = "DRUID", talentSpec = "Feral", name = "EnemyGolf-Realm" },
        { faction = 0, classToken = "MAGE", talentSpec = "Frost", name = "EnemyHotel-Realm" },
        { faction = 0, classToken = "MAGE", talentSpec = "Fire", name = "EnemyNinth-Realm" },
    }
    for _, row in ipairs(enemies) do
        h.scores[#h.scores + 1] = row
    end
    h:fireEvent("PLAYER_ENTERING_WORLD")
    h:flushTimers()
    local payload = h.editBox:GetText()
    local parts = {}
    for field in (payload .. "|"):gmatch("([^|]*)|") do
        parts[#parts + 1] = field
    end
    assert_eq(#parts, 7, "NBC1 payload has 7 pipe-separated fields")
    assert_eq(parts[1], "NBC1", "prefix")
    assert_eq(parts[2], "EOTS", "map")
    assert_eq(parts[3], "A", "side")
    assert_eq(parts[5], "2", "enemy stealth count (2 Feral)")
    assert_eq(parts[6], "3", "enemy knock count (Pres + Resto + Dev)")
    assert_eq(parts[7], "1468,103,105,64,63,1467,103,64", "7th field exports 8 numeric enemy spec IDs")
    for _, forbidden in ipairs({ "EnemyAlpha", "EnemyBravo", "EnemyCharlie", "EnemyNinth" }) do
        assert_true(payload:find(forbidden, 1, true) == nil, "no enemy name leaked: " .. forbidden)
    end
end

-- Test 8 (B3): Secret enemy talentSpec skipped safely; missing enemy rows produce empty 7th field.
do
    local h = makeHarness()
    populateEightAllies(h)
    local secretSpec = setmetatable({}, {
        __eq = function() error("attempted to compare secret talentSpec!") end,
    })
    h.secretValues[secretSpec] = true
    h.scores[#h.scores + 1] = {
        faction = 0,
        classToken = "EVOKER",
        talentSpec = secretSpec,
        name = "SecretEnemy-Realm",
    }
    h.scores[#h.scores + 1] = {
        faction = 0,
        classToken = "DRUID",
        talentSpec = "Feral",
        name = "VisibleEnemy-Realm",
    }
    h:fireEvent("PLAYER_ENTERING_WORLD")
    h:flushTimers()
    local payload = h.editBox:GetText()
    local parts = {}
    for field in (payload .. "|"):gmatch("([^|]*)|") do
        parts[#parts + 1] = field
    end
    assert_eq(#parts, 7, "7 fields with secret enemy skipped")
    assert_eq(parts[5], "1", "non-secret enemy stealth counted")
    assert_eq(parts[6], "0", "non-secret enemy knocks counted")
    assert_eq(parts[7], "103", "non-secret enemy spec ID exported")
    assert_true(payload:find("SecretEnemy", 1, true) == nil, "secret enemy name not leaked")
    assert_true(payload:find("VisibleEnemy", 1, true) == nil, "visible enemy name not leaked")

    -- Allies-only scoreboard (zero enemy rows) yields empty 7th field ("unknown").
    local h2 = makeHarness()
    populateEightAllies(h2)
    h2:fireEvent("PLAYER_ENTERING_WORLD")
    h2:flushTimers()
    local p2 = h2.editBox:GetText()
    assert_true(p2:sub(-5) == "|0|0|", "empty 7th field when no enemy rows are listed: " .. p2)
end

-- Test 9 (Stage 1 F7): Scoreboard row with nil faction must be ignored, not counted as an enemy.
do
    local h = makeHarness()
    populateEightAllies(h)
    h.scores[#h.scores + 1] = {
        faction = nil,
        classToken = "DRUID",
        talentSpec = "Feral",
        name = "UnknownFaction-Realm",
    }
    h:fireEvent("PLAYER_ENTERING_WORLD")
    h:flushTimers()
    local payload = h.editBox:GetText()
    local parts = {}
    for field in (payload .. "|"):gmatch("([^|]*)|") do
        parts[#parts + 1] = field
    end
    assert_eq(parts[5], "0", "nil-faction Feral must not be counted as enemy stealth")
    assert_eq(parts[6], "0", "nil-faction row must not be counted as enemy knock")
    assert_eq(parts[7], "", "nil-faction row must not be exported in enemy_specs")
end

-- Test 10 (F2): Partial scoreboard merges with self + cached inspects up to 8,
-- guards secret info.guid, prefers scoreboard over stale inspect, and throttles GROUP_ROSTER_UPDATE.
do
    local h = makeHarness()
    local secretGuid = setmetatable({}, {
        __eq = function() error("attempted to compare secret score GUID!") end,
    })
    h.secretValues[secretGuid] = true

    -- Raid has 6 members (player + 5 inspected mates); scoreboard only has 3 allies:
    -- 1 matching raid1 with fresher spec (Fire 63 vs stale inspect Frost 64),
    -- 1 with secret info.guid (unmatched by guid, appended safely),
    -- 1 latecomer not yet in raid table (appended safely).
    h.raidMembers["raid1"] = { guid = "Player-1-0001", name = "MateOne-Realm", specID = 64 }
    h.raidMembers["raid2"] = { guid = "Player-1-0002", name = "MateTwo-Realm", specID = 105 }
    h.raidMembers["raid3"] = { guid = "Player-1-0003", name = "MateThree-Realm", specID = 103 }
    h.raidMembers["raid4"] = { guid = "Player-1-0004", name = "MateFour-Realm", specID = 1468 }
    h.raidMembers["raid5"] = { guid = "Player-1-0005", name = "MateFive-Realm", specID = 1467 }
    h.scores = {
        { guid = "Player-1-0001", faction = 1, classToken = "MAGE", talentSpec = "Fire", name = "MateOne-Realm" },
        { guid = secretGuid, faction = 1, classToken = "DRUID", talentSpec = "Restoration", name = "SecretGuidAlly-Realm" },
        { guid = "Player-1-LATE", faction = 1, classToken = "EVOKER", talentSpec = "Preservation", name = "BoardOnly-Realm" },
    }

    h:fireEvent("PLAYER_ENTERING_WORLD")
    h:flushTimers()
    for _, key in ipairs({ "raid1", "raid2", "raid3", "raid4", "raid5" }) do
        h:fireEvent("INSPECT_READY", h.raidMembers[key].guid)
    end

    local payload = h.editBox:GetText()
    local parts = {}
    for field in (payload .. "|"):gmatch("([^|]*)|") do
        parts[#parts + 1] = field
    end
    assert_eq(parts[1], "NBC1", "F2 prefix")
    -- Expected 8 allies: PlayerOne(64), MateOne(63 from board, not 64), MateTwo..Five(inspect),
    -- plus SecretGuidAlly(105) and BoardOnly(1468) appended up to 8.
    assert_eq(
        parts[4],
        "64:PlayerOne,63:MateOne,105:MateTwo,103:MateThree,1468:MateFour,1467:MateFive,105:SecretGuidAlly,1468:BoardOnly",
        "F2 merges scoreboard (preferred) + self + inspects + unmatched rows up to 8"
    )

    -- GROUP_ROSTER_UPDATE throttles RequestBattlefieldScoreData to >= 2s while frame shown & not engaged.
    local before = h.scoreDataRequests
    h.now = 100.0
    h:fireEvent("GROUP_ROSTER_UPDATE")
    assert_eq(h.scoreDataRequests, before + 1, "first GROUP_ROSTER_UPDATE requests score data")
    h.now = 101.0
    h:fireEvent("GROUP_ROSTER_UPDATE")
    assert_eq(h.scoreDataRequests, before + 1, "GROUP_ROSTER_UPDATE within 2s is throttled")
    h.now = 102.0
    h:fireEvent("GROUP_ROSTER_UPDATE")
    assert_eq(h.scoreDataRequests, before + 2, "GROUP_ROSTER_UPDATE after 2s requests score data again")

    -- Engaged or hidden frame suppresses GROUP_ROSTER_UPDATE score requests.
    h.now = 105.0
    h.matchState = 3
    h:fireEvent("GROUP_ROSTER_UPDATE")
    assert_eq(h.scoreDataRequests, before + 2, "engaged match suppresses GROUP_ROSTER_UPDATE score request")
    h.matchState = 2
    h.mainFrame:Hide()
    h.now = 108.0
    h:fireEvent("GROUP_ROSTER_UPDATE")
    assert_eq(h.scoreDataRequests, before + 2, "hidden frame suppresses GROUP_ROSTER_UPDATE score request")
end

-- Test 11 (F4): Cross-faction faction detection uses GetScoreInfoByPlayerGuid before giving up;
-- never falls back to UnitFactionGroup inside a BG, only for /nbc test.
do
    -- 11a: Alliance character placed on Horde BG team (faction=0), arenaFaction is nil -> resolves "H" via player GUID score.
    local h = makeHarness()
    h.arenaFaction = nil
    h.playerFaction = "Alliance"
    h.playerScoreInfo = { faction = 0 }
    h.scores = {
        { faction = 0, classToken = "MAGE", talentSpec = "Frost", name = "HordeTeamAlly-Realm" },
        { faction = 1, classToken = "DRUID", talentSpec = "Feral", name = "AllianceTeamEnemy-Realm" },
    }
    h:fireEvent("PLAYER_ENTERING_WORLD")
    h:flushTimers()
    local payload = h.editBox:GetText()
    local parts = {}
    for field in (payload .. "|"):gmatch("([^|]*)|") do
        parts[#parts + 1] = field
    end
    assert_eq(parts[3], "H", "F4 resolves cross-faction Horde side via GetScoreInfoByPlayerGuid")
    assert_true(parts[4]:find("HordeTeamAlly", 1, true) ~= nil, "F4 faction 0 treated as ally")
    assert_true(parts[4]:find("AllianceTeamEnemy", 1, true) == nil, "F4 faction 1 not leaked as ally")
    assert_eq(parts[5], "1", "F4 faction 1 Feral counted as enemy stealth")
    assert_eq(parts[7], "103", "F4 faction 1 Feral exported as enemy spec")

    -- 11b: Both GetBattlefieldArenaFaction and GetScoreInfoByPlayerGuid unavailable inside BG -> export nothing.
    local h2 = makeHarness()
    h2.arenaFaction = nil
    h2.playerFaction = "Alliance"
    h2.playerScoreInfo = nil
    populateEightAllies(h2)
    h2:fireEvent("PLAYER_ENTERING_WORLD")
    h2:flushTimers()
    assert_eq(h2.editBox:GetText(), "", "F4 exports nothing when BG faction is not ready")
    assert_eq(h2.statusText:GetText(), "Faction not ready, press Refresh", "F4 shows faction-not-ready status")
    assert_eq(h2.editBox:HasFocus(), false, "F4 does not focus empty editBox when faction not ready")

    -- 11c: /nbc test STILL allows UnitFactionGroup fallback when BG faction APIs are nil.
    local h3 = makeHarness()
    h3.instance = { name = "Dornogal", instanceType = "none", instanceID = 2552 }
    h3.arenaFaction = nil
    h3.playerScoreInfo = nil
    h3.playerFaction = "Horde"
    h3:slash("test")
    assert_true(h3.editBox:GetText():sub(1, 12) == "NBC1|EOTS|H|", "F4 /nbc test keeps UnitFactionGroup fallback")
end

-- Test 12 (F5): Localized gendered spec names (gender 2 male & gender 3 female) map to the same specID.
do
    local h = makeHarness({ genderedSpecs = true })
    h.scores = {
        { faction = 1, classToken = "MAGE", talentSpec = "GivreM", name = "MaleMage-Realm" },
        { faction = 1, classToken = "MAGE", talentSpec = "GivreF", name = "FemaleMage-Realm" },
        { faction = 1, classToken = "DRUID", talentSpec = "RestaurationF", name = "FemaleDruid-Realm" },
        { faction = 0, classToken = "DRUID", talentSpec = "FaroucheF", name = "EnemyFeralF-Realm" },
        { faction = 0, classToken = "DRUID", talentSpec = "FaroucheM", name = "EnemyFeralM-Realm" },
    }
    h:fireEvent("PLAYER_ENTERING_WORLD")
    h:flushTimers()
    local payload = h.editBox:GetText()
    local parts = {}
    for field in (payload .. "|"):gmatch("([^|]*)|") do
        parts[#parts + 1] = field
    end
    assert_true(parts[4]:find("64:MaleMage", 1, true) ~= nil, "F5 gender 2 ally spec resolved")
    assert_true(parts[4]:find("64:FemaleMage", 1, true) ~= nil, "F5 gender 3 ally spec resolved")
    assert_true(parts[4]:find("105:FemaleDruid", 1, true) ~= nil, "F5 gender 3 healer spec resolved")
    assert_eq(parts[5], "2", "F5 gendered enemy Ferals both counted as stealth")
    assert_eq(parts[7], "103,103", "F5 gendered enemy Ferals both exported in 7th field")
end

-- Test 13 (F11): getSelfSpecID prefers C_SpecializationInfo over deprecated globals, with fallback.
do
    -- 13a: C_SpecializationInfo present & deprecated globals removed -> uses C_SpecializationInfo.
    local h = makeHarness({
        useCSpecInfo = true,
        disableLegacySpecGlobals = true,
        cSpecSelfIdx = 1,
        cSpecSelfID = 1468,
    })
    h:fireEvent("PLAYER_ENTERING_WORLD")
    h:flushTimers()
    local payload = h.editBox:GetText()
    assert_true(payload:find("|1468:PlayerOne|", 1, true) ~= nil, "F11 uses C_SpecializationInfo when globals absent: " .. payload)

    -- 13b: Both present -> prefers C_SpecializationInfo (1468) over legacy global (64).
    local h2 = makeHarness({
        useCSpecInfo = true,
        disableLegacySpecGlobals = false,
        selfSpecID = 64,
        cSpecSelfID = 1468,
    })
    h2:fireEvent("PLAYER_ENTERING_WORLD")
    h2:flushTimers()
    local payload2 = h2.editBox:GetText()
    assert_true(payload2:find("|1468:PlayerOne|", 1, true) ~= nil, "F11 prefers C_SpecializationInfo over legacy global: " .. payload2)

    -- 13c: C_SpecializationInfo methods absent -> falls back to legacy globals (64).
    local h3 = makeHarness({
        useCSpecInfo = false,
        disableLegacySpecGlobals = false,
        selfSpecID = 64,
    })
    h3:fireEvent("PLAYER_ENTERING_WORLD")
    h3:flushTimers()
    local payload3 = h3.editBox:GetText()
    assert_true(payload3:find("|64:PlayerOne|", 1, true) ~= nil, "F11 falls back to legacy globals: " .. payload3)
end

print("ALL_BRIDGE_ADDON_TESTS_PASSED (13/13)")
