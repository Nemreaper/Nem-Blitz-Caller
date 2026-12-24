-- Nem: Blitz Bridge (Midnight 12.1.7)
-- Exports map, faction, teammate specs/names, enemy stealth/knock counts, and enemy spec IDs
-- as an NBC1 string for one-keypress Ctrl+C auto-import into Nem: Blitz Caller.

-- luacheck: read globals C_PvP C_SpecializationInfo C_Timer CanInspect ChatFontNormal CreateFrame
-- luacheck: read globals Enum GetBattlefieldArenaFaction GetClassInfo GetInspectSpecialization
-- luacheck: read globals GetInstanceInfo GetNumClasses GetNumGroupMembers
-- luacheck: read globals GetNumSpecializationsForClassID GetSpecialization GetSpecializationInfo
-- luacheck: read globals GetSpecializationInfoForClassID GetTime IsControlKeyDown IsInRaid
-- luacheck: read globals IsMetaKeyDown NotifyInspect RequestBattlefieldScoreData UIParent
-- luacheck: read globals UnitExists UnitFactionGroup UnitGUID UnitIsUnit UnitName
-- luacheck: read globals issecretvalue wipe
-- luacheck: globals SLASH_NEMBLITZBRIDGE1 SLASH_NEMBLITZBRIDGE2 SlashCmdList

local PREFIX = "NBC1"

-- Known retail instanceIDs for the 9 Battleground Blitz maps.
local MAP_BY_ID = {
    [529]  = "AB",   [2107] = "AB",
    [761]  = "BFG",
    [2656] = "DHR",
    [1105] = "DWG",  [2245] = "DWG",
    [566]  = "EOTS", [968]  = "EOTS",
    [727]  = "SSM",
    [998]  = "TOK",
    [726]  = "TP",
    [489]  = "WSG",  [2106] = "WSG",
}

local MAP_PATTERNS = {
    { "arathi",      "AB"   },
    { "gilneas",     "BFG"  },
    { "deephaul",    "DHR"  },
    { "deepwind",    "DWG"  },
    { "eye of the",  "EOTS" },
    { "silvershard", "SSM"  },
    { "kotmogu",     "TOK"  },
    { "twin peaks",  "TP"   },
    { "warsong",     "WSG"  },
}

-- True stealth (Rogues + Feral) and true cliff-knockers in Midnight 12.1.7.
local STEALTH_SPECS = { [259] = true, [260] = true, [261] = true, [103] = true }
local KNOCK_SPECS = {
    [102] = true, [104] = true, [105] = true,   -- Balance, Guardian, Resto Druid (Typhoon)
    [1467] = true, [1468] = true, [1473] = true,-- Dev, Pres, Aug Evoker (Wing Buffet)
    [268] = true, [269] = true, [270] = true,   -- Brew, WW, MW Monk (Ring of Peace)
    [262] = true,                               -- Ele Shaman (Thunderstorm)
}

local MODIFIER_KEYS = {
    LCTRL = true, RCTRL = true,
    LSHIFT = true, RSHIFT = true,
    LALT = true, RALT = true,
    LMETA = true, RMETA = true,
}

local function isSecret(v)
    return issecretvalue and issecretvalue(v)
end

local function cleanName(raw)
    if not raw or isSecret(raw) then return "" end
    local short = raw:match("^([^%-]+)") or raw
    short = short:gsub("[^%w]", "")
    if #short > 16 then short = short:sub(1, 16) end
    return short
end

-- Locale-safe lookup: specIDByClass[classToken][localizedSpecName] = specID
local specIDByClass = {}
local function buildSpecLookup()
    if next(specIDByClass) then return end
    local numClasses = GetNumClasses and GetNumClasses() or 13
    for classID = 1, numClasses do
        local _, classToken = GetClassInfo(classID)
        if classToken then
            specIDByClass[classToken] = {}
            local numSpecs = (C_SpecializationInfo and C_SpecializationInfo.GetNumSpecializationsForClassID)
                and C_SpecializationInfo.GetNumSpecializationsForClassID(classID)
                or (GetNumSpecializationsForClassID and GetNumSpecializationsForClassID(classID))
                or 3
            for idx = 1, numSpecs do
                local specID, specName = GetSpecializationInfoForClassID(classID, idx)
                if specID and specName and specName ~= "" then
                    specIDByClass[classToken][specName] = specID
                end
                for gender = 2, 3 do
                    local gSpecID, gSpecName = GetSpecializationInfoForClassID(classID, idx, gender)
                    if gSpecID and gSpecName and gSpecName ~= "" then
                        specIDByClass[classToken][gSpecName] = gSpecID
                    end
                end
            end
        end
    end
end

local function detectMap()
    local name, _, _, _, _, _, _, instanceID = GetInstanceInfo()
    if instanceID and MAP_BY_ID[instanceID] then
        return MAP_BY_ID[instanceID]
    end
    if name and not isSecret(name) then
        local lower = name:lower()
        for _, entry in ipairs(MAP_PATTERNS) do
            if lower:find(entry[1], 1, true) then
                return entry[2]
            end
        end
    end
    return nil
end

local function isMatchEngaged()
    if C_PvP and C_PvP.GetActiveMatchState then
        local state = C_PvP.GetActiveMatchState()
        local engaged = (Enum and Enum.PvPMatchState and Enum.PvPMatchState.Engaged) or 3
        if state and not isSecret(state) and state >= engaged then
            return true
        end
    end
    return false
end

local function detectSide(allowHomeFactionFallback)
    if GetBattlefieldArenaFaction then
        local f = GetBattlefieldArenaFaction()
        if not isSecret(f) then
            if f == 1 then return "A" end
            if f == 0 then return "H" end
        end
    end
    if C_PvP and C_PvP.GetScoreInfoByPlayerGuid and UnitGUID then
        local pguid = UnitGUID("player")
        if pguid and not isSecret(pguid) then
            local info = C_PvP.GetScoreInfoByPlayerGuid(pguid)
            if info and not isSecret(info) and not isSecret(info.faction) then
                if info.faction == 1 then return "A" end
                if info.faction == 0 then return "H" end
            end
        end
    end
    if allowHomeFactionFallback and UnitFactionGroup then
        local fg = UnitFactionGroup("player")
        if fg and not isSecret(fg) and fg == "Horde" then return "H" end
        return "A"
    end
    return nil
end

-- Inspect cache for raid1..raid8 fallback when scoreboard is secret or partial.
local inspectSpecByGUID = {}
local inspectQueue = {}
local lastInspectAt = 0
local lastRosterScoreReqAt = -2

local function getSelfSpecID()
    local getSpec = (C_SpecializationInfo and C_SpecializationInfo.GetSpecialization)
        or GetSpecialization
    local getSpecInfo = (C_SpecializationInfo and C_SpecializationInfo.GetSpecializationInfo)
        or GetSpecializationInfo
    if not getSpec or not getSpecInfo then return nil end
    local idx = getSpec()
    if not idx or isSecret(idx) then return nil end
    local id = getSpecInfo(idx)
    if not id or isSecret(id) then return nil end
    return (id > 0) and id or nil
end

local function queueRaidInspects()
    wipe(inspectQueue)
    local n = GetNumGroupMembers and GetNumGroupMembers() or 0
    if n <= 1 then return end
    local prefix = IsInRaid() and "raid" or "party"
    local count = IsInRaid() and n or (n - 1)
    for i = 1, math.min(count, 8) do
        local unit = prefix .. i
        if UnitExists(unit) and not UnitIsUnit(unit, "player") then
            local guid = UnitGUID(unit)
            if guid and not isSecret(guid) and not inspectSpecByGUID[guid] then
                if CanInspect(unit) then
                    inspectQueue[#inspectQueue + 1] = unit
                end
            end
        end
    end
end

local function formatAllyEntry(specID, nm)
    return (nm and nm ~= "") and (specID .. ":" .. nm) or tostring(specID)
end

local function buildExportString(forceMap)
    buildSpecLookup()
    local mapCode = forceMap or detectMap()
    if not mapCode then
        return nil, 0, nil, "not_blitz"
    end
    local sideCode = detectSide(forceMap ~= nil)
    if not sideCode then
        return nil, 0, nil, "faction_not_ready"
    end
    local myFactionNum = (sideCode == "A") and 1 or 0

    local allies = {}
    local enemyIDs = {}
    local enemyStealth = 0
    local enemyKnocks = 0
    local boardAllyRows = {}
    local boardAllyByGUID = {}

    -- 1. Read PvP scoreboard (works pre-gate before state 3 lockdown).
    if C_PvP and C_PvP.GetScoreInfo then
        for i = 1, 24 do
            local info = C_PvP.GetScoreInfo(i)
            if not info then break end
            if not isSecret(info.faction) and not isSecret(info.classToken) and not isSecret(info.talentSpec) then
                local map = specIDByClass[info.classToken]
                local specID = map and map[info.talentSpec]
                if specID then
                    if info.faction == myFactionNum then
                        local safeGuid = (info.guid and not isSecret(info.guid)) and info.guid or nil
                        local row = {
                            guid = safeGuid,
                            specID = specID,
                            name = cleanName(info.name),
                            used = false,
                        }
                        boardAllyRows[#boardAllyRows + 1] = row
                        if safeGuid then
                            boardAllyByGUID[safeGuid] = row
                        end
                    elseif info.faction == 0 or info.faction == 1 then
                        if STEALTH_SPECS[specID] then enemyStealth = enemyStealth + 1 end
                        if KNOCK_SPECS[specID] then enemyKnocks = enemyKnocks + 1 end
                        if #enemyIDs < 8 then
                            enemyIDs[#enemyIDs + 1] = specID
                        end
                    end
                end
            end
        end
    end

    -- 2. Assemble allies: full 8-ally scoreboard wins directly; otherwise merge player + group units
    --    (preferring scoreboard spec over self/inspect cache) and append unmatched scoreboard rows.
    local usedBoardAllies = false
    local usedInspectAllies = false
    if #boardAllyRows >= 8 then
        for i = 1, 8 do
            local row = boardAllyRows[i]
            allies[#allies + 1] = formatAllyEntry(row.specID, row.name)
        end
        usedBoardAllies = true
    else
        local seenGUID = {}
        local function claimBoardRow(safeGuid, nm)
            if safeGuid then
                local byGuid = boardAllyByGUID[safeGuid]
                if byGuid and not byGuid.used then
                    byGuid.used = true
                    return byGuid
                end
            end
            if nm and nm ~= "" then
                for _, row in ipairs(boardAllyRows) do
                    if not row.used and not row.guid and row.name == nm then
                        row.used = true
                        return row
                    end
                end
            end
            return nil
        end

        local rawPGuid = UnitGUID and UnitGUID("player")
        local safePGuid = (rawPGuid and not isSecret(rawPGuid)) and rawPGuid or nil
        local pName = cleanName(UnitName and UnitName("player"))
        local pRow = claimBoardRow(safePGuid, pName)
        if pRow then
            allies[#allies + 1] = formatAllyEntry(pRow.specID, pRow.name ~= "" and pRow.name or pName)
            usedBoardAllies = true
            if safePGuid then seenGUID[safePGuid] = true end
        else
            local selfSpec = getSelfSpecID()
            if selfSpec then
                allies[#allies + 1] = formatAllyEntry(selfSpec, pName)
                usedInspectAllies = true
                if safePGuid then seenGUID[safePGuid] = true end
            end
        end

        local n = GetNumGroupMembers and GetNumGroupMembers() or 0
        if n > 1 then
            local unitPrefix = IsInRaid() and "raid" or "party"
            local count = IsInRaid() and n or (n - 1)
            for i = 1, math.min(count, 8) do
                if #allies >= 8 then break end
                local unit = unitPrefix .. i
                if UnitExists(unit) and not UnitIsUnit(unit, "player") then
                    local rawGuid = UnitGUID(unit)
                    local safeGuid = (rawGuid and not isSecret(rawGuid)) and rawGuid or nil
                    if not (safeGuid and seenGUID[safeGuid]) then
                        local uName = cleanName(UnitName(unit))
                        local row = claimBoardRow(safeGuid, uName)
                        if row then
                            allies[#allies + 1] = formatAllyEntry(row.specID, row.name ~= "" and row.name or uName)
                            usedBoardAllies = true
                            if safeGuid then seenGUID[safeGuid] = true end
                        elseif safeGuid and inspectSpecByGUID[safeGuid] then
                            allies[#allies + 1] = formatAllyEntry(inspectSpecByGUID[safeGuid], uName)
                            usedInspectAllies = true
                            seenGUID[safeGuid] = true
                        end
                    end
                end
            end
        end

        for _, row in ipairs(boardAllyRows) do
            if #allies >= 8 then break end
            if not row.used then
                allies[#allies + 1] = formatAllyEntry(row.specID, row.name)
                usedBoardAllies = true
            end
        end
    end

    local slotsStr = table.concat(allies, ",")
    local enemyStr = table.concat(enemyIDs, ",")
    local payload = string.format(
        "%s|%s|%s|%s|%d|%d|%s",
        PREFIX, mapCode, sideCode, slotsStr, enemyStealth, enemyKnocks, enemyStr
    )
    local srcLabel
    if usedBoardAllies and usedInspectAllies then
        srcLabel = "scoreboard+inspect"
    elseif usedBoardAllies then
        srcLabel = "scoreboard"
    else
        srcLabel = "inspect"
    end
    return payload, #allies, srcLabel, nil
end

-- Compact draggable copy frame
local frame = CreateFrame("Frame", "NemBlitzBridgeFrame", UIParent, "BackdropTemplate")
frame:SetSize(370, 108)
frame:SetPoint("TOP", UIParent, "TOP", 0, -140)
frame:SetFrameStrata("DIALOG")
frame:SetMovable(true)
frame:EnableMouse(true)
frame:RegisterForDrag("LeftButton")
frame:SetScript("OnDragStart", frame.StartMoving)
frame:SetScript("OnDragStop", frame.StopMovingOrSizing)
frame:SetBackdrop({
    bgFile = "Interface/Tooltips/UI-Tooltip-Background",
    edgeFile = "Interface/Tooltips/UI-Tooltip-Border",
    tile = true, tileSize = 16, edgeSize = 12,
    insets = { left = 3, right = 3, top = 3, bottom = 3 },
})
frame:SetBackdropColor(0.08, 0.09, 0.12, 0.95)
frame:SetBackdropBorderColor(0.88, 0.56, 0.18, 0.9)
frame:Hide()

local title = frame:CreateFontString(nil, "OVERLAY", "GameFontNormal")
title:SetPoint("TOPLEFT", 12, -10)
title:SetText("|cFFE0902ENem: Blitz Bridge|r  |cFF9AA0A6(Press Ctrl+C)|r")

local statusText = frame:CreateFontString(nil, "OVERLAY", "GameFontHighlightSmall")
statusText:SetPoint("TOPLEFT", 12, -28)
statusText:SetTextColor(0.72, 0.76, 0.82)

local editBox = CreateFrame("EditBox", nil, frame, "InputBoxTemplate")
editBox:SetSize(344, 24)
editBox:SetPoint("TOPLEFT", 14, -46)
editBox:SetAutoFocus(false)
editBox:SetFontObject(ChatFontNormal)

frame:SetScript("OnHide", function()
    editBox:ClearFocus()
end)

local refreshBtn = CreateFrame("Button", nil, frame, "UIPanelButtonTemplate")
refreshBtn:SetSize(84, 22)
refreshBtn:SetPoint("BOTTOMLEFT", 12, 10)
refreshBtn:SetText("Refresh")

local closeBtn = CreateFrame("Button", nil, frame, "UIPanelButtonTemplate")
closeBtn:SetSize(74, 22)
closeBtn:SetPoint("BOTTOMRIGHT", -12, 10)
closeBtn:SetText("Close")
closeBtn:SetScript("OnClick", function() frame:Hide() end)

local lastPayload = ""

local function refreshUI(forceMap, focusBox)
    local payload, count, src, errReason = buildExportString(forceMap)
    local hadFocus = editBox:HasFocus()
    if not payload then
        lastPayload = ""
        editBox:SetText("")
        editBox:ClearFocus()
        if errReason == "faction_not_ready" then
            statusText:SetText("Faction not ready, press Refresh")
        else
            statusText:SetText("Not a Blitz map")
        end
        return
    end
    lastPayload = payload
    editBox:SetText(payload)
    statusText:SetText(string.format("%d/8 specs (%s) - press Ctrl+C to send to Blitz Caller", count, src))
    if focusBox then
        editBox:SetFocus()
        editBox:SetCursorPosition(0)
        editBox:HighlightText()
    elseif hadFocus then
        editBox:SetCursorPosition(0)
        editBox:HighlightText()
    end
end

refreshBtn:SetScript("OnClick", function()
    if RequestBattlefieldScoreData then RequestBattlefieldScoreData() end
    queueRaidInspects()
    refreshUI(nil, true)
end)

editBox:SetScript("OnEditFocusGained", function(self)
    self:SetCursorPosition(0)
    self:HighlightText()
end)
editBox:SetScript("OnMouseUp", function(self)
    self:SetCursorPosition(0)
    self:HighlightText()
end)
editBox:SetScript("OnTextChanged", function(self, userInput)
    if userInput and self:GetText() ~= lastPayload then
        self:SetText(lastPayload)
        if self:HasFocus() then
            self:SetCursorPosition(0)
            self:HighlightText()
        end
    end
end)
editBox:SetScript("OnEscapePressed", function() frame:Hide() end)
editBox:SetScript("OnKeyDown", function(self, key)
    local copyMod = (IsControlKeyDown and IsControlKeyDown())
        or (IsMetaKeyDown and IsMetaKeyDown())
    if key == "C" and copyMod then
        if lastPayload ~= "" then
            self:HighlightText()
            statusText:SetText("|cFF4CD964Copied! Auto-importing into Nem: Blitz Caller...|r")
            C_Timer.After(0.45, function()
                if frame:IsShown() then frame:Hide() end
            end)
        end
        return
    end
    if not MODIFIER_KEYS[key] then
        self:ClearFocus()
    end
end)

-- Event driver
local ev = CreateFrame("Frame")
ev:RegisterEvent("PLAYER_ENTERING_WORLD")
ev:RegisterEvent("UPDATE_BATTLEFIELD_SCORE")
ev:RegisterEvent("INSPECT_READY")
ev:RegisterEvent("GROUP_ROSTER_UPDATE")
ev:RegisterEvent("PVP_MATCH_STATE_CHANGED")
ev:RegisterEvent("PVP_MATCH_ACTIVE")

local function stepInspectQueue()
    if #inspectQueue == 0 then return end
    local now = GetTime()
    if now - lastInspectAt < 0.7 then return end
    while #inspectQueue > 0 do
        local unit = table.remove(inspectQueue, 1)
        if UnitExists(unit) and CanInspect(unit) then
            local guid = UnitGUID(unit)
            if guid and not isSecret(guid) and not inspectSpecByGUID[guid] then
                lastInspectAt = now
                NotifyInspect(unit)
                return
            end
        end
    end
end

ev:SetScript("OnUpdate", function()
    if #inspectQueue > 0 then
        stepInspectQueue()
    end
end)

ev:SetScript("OnEvent", function(_, event, arg1)
    if event == "PLAYER_ENTERING_WORLD" then
        wipe(inspectSpecByGUID)
        lastRosterScoreReqAt = -2
        local mapCode = detectMap()
        local isPvP = select(2, GetInstanceInfo()) == "pvp"
        if isPvP and mapCode and not isMatchEngaged() then
            if RequestBattlefieldScoreData then RequestBattlefieldScoreData() end
            queueRaidInspects()
            C_Timer.After(1.5, function()
                if select(2, GetInstanceInfo()) == "pvp" and detectMap() and not isMatchEngaged() then
                    if RequestBattlefieldScoreData then RequestBattlefieldScoreData() end
                    queueRaidInspects()
                    frame:Show()
                    refreshUI(nil, true)
                end
            end)
        else
            frame:Hide()
        end
    elseif event == "PVP_MATCH_STATE_CHANGED" or event == "PVP_MATCH_ACTIVE" then
        if isMatchEngaged() and frame:IsShown() then
            editBox:ClearFocus()
            frame:Hide()
        end
    elseif event == "UPDATE_BATTLEFIELD_SCORE" then
        if frame:IsShown() then
            refreshUI(nil, false)
        end
    elseif event == "GROUP_ROSTER_UPDATE" then
        if select(2, GetInstanceInfo()) == "pvp" and detectMap() then
            queueRaidInspects()
            if frame:IsShown() and not isMatchEngaged() and RequestBattlefieldScoreData then
                local now = GetTime and GetTime() or 0
                if now - lastRosterScoreReqAt >= 2.0 then
                    lastRosterScoreReqAt = now
                    RequestBattlefieldScoreData()
                end
            end
        end
    elseif event == "INSPECT_READY" then
        if arg1 and not isSecret(arg1) then
            local n = GetNumGroupMembers and GetNumGroupMembers() or 0
            local unitPrefix = IsInRaid() and "raid" or "party"
            local count = IsInRaid() and n or math.max(0, n - 1)
            for i = 1, math.min(count, 8) do
                local unit = unitPrefix .. i
                if UnitExists(unit) then
                    local guid = UnitGUID(unit)
                    if guid and not isSecret(guid) and guid == arg1 then
                        local specID = C_SpecializationInfo and C_SpecializationInfo.GetInspectSpecialization
                            and C_SpecializationInfo.GetInspectSpecialization(unit)
                            or (GetInspectSpecialization and GetInspectSpecialization(unit))
                        if specID and not isSecret(specID) and specID > 0 then
                            inspectSpecByGUID[arg1] = specID
                            if frame:IsShown() then refreshUI(nil, false) end
                        end
                        break
                    end
                end
            end
        end
    end
end)

SLASH_NEMBLITZBRIDGE1 = "/nbc"
SLASH_NEMBLITZBRIDGE2 = "/blitz"
SlashCmdList["NEMBLITZBRIDGE"] = function(msg)
    msg = (msg or ""):lower():gsub("^%s+", ""):gsub("%s+$", "")
    if msg == "test" then
        frame:Show()
        refreshUI("EOTS", true)
        return
    end
    if frame:IsShown() then
        frame:Hide()
    else
        if detectMap() then
            if RequestBattlefieldScoreData then RequestBattlefieldScoreData() end
            queueRaidInspects()
        end
        frame:Show()
        refreshUI(nil, true)
    end
end
