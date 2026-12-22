//! Shared pick keys, wording helpers, and the flag-map (WSG, TP) assignments.
//!
//! Rules follow `research/blitz_strategy_brief.md` (2026-11-29). Grip wording
//! only ever says what the ability can do: ally grips (Leap of Faith, Rescue)
//! pull our players, enemy grips (Death Grip, Sigil of Chains) pull theirs.

use super::{c, Callout, Map};
use crate::chat::CHAT_LIMIT;
use crate::comp::{group, one, Lean, Picker, Team, MAX_TEAM};
use crate::specs::{Class, Role, Spec};

/// Maximum body length for a single chat line with a 4-byte prefix (`/bg ` or `/ra `).
pub const LINE_BUDGET: usize = CHAT_LIMIT - 4;

/// Target maximum byte length for any single enemy counter clause in `Notes`.
#[cfg(test)]
pub const ENEMY_CLAUSE_BUDGET: usize = 75;

/// T3 enemy mobile or tank flag carriers (Pres Evoker, MW Monk, Guardian, Prot Warrior, Brew, Veng DH).
pub const ENEMY_MOBILE_FC_WOW_IDS: [u16; 6] = [1468, 270, 104, 73, 268, 581];

/// Explicit priority order for Msg 3 (`Notes`) clauses so high-value tactical warnings
/// never get displaced by lower-priority utility notes under the 251-byte budget.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum NotePriority {
    /// Highest-priority enemy matchup warning (e.g. T3 slippery enemy FC on WSG/TP).
    EnemyMatchup = 0,
    /// Healer count / offense-has-no-heals survival guidance.
    Healers = 1,
    /// Single highest-priority enemy counter clause per map (1-enemy-clause cap).
    EnemyCounter = 2,
    /// Map-specific class utility (Warlock gate, Paladin BoP, DH Spectral Sight, friendly knocks).
    MapUtility = 3,
    /// Grips and slow-player travel notes.
    Support = 4,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoteClause {
    pub priority: NotePriority,
    pub text: String,
}

pub fn note(priority: NotePriority, text: impl Into<String>) -> NoteClause {
    NoteClause { priority, text: text.into() }
}

pub fn is_healer(s: &Spec) -> bool {
    s.role == Role::Healer
}
pub fn non_healer(s: &Spec) -> bool {
    s.role != Role::Healer
}
pub fn is_tank(s: &Spec) -> bool {
    s.role == Role::Tank
}
pub fn dps(s: &Spec) -> bool {
    s.role.is_dps()
}
pub fn any(_: &Spec) -> bool {
    true
}
/// Real stealth: Rogues and Feral.
pub fn is_stealth(s: &Spec) -> bool {
    s.stealth >= 3
}
/// A true knockback or group pull. Knock 1 is only a single grip or fear.
pub fn is_knocker(s: &Spec) -> bool {
    s.knock >= 2 && !s.grip_enemy
}

pub fn n(v: u8) -> i32 {
    v as i32
}

/// Best player to steal a defended node alone. Real stealth dominates.
pub fn ninja_key(s: &Spec) -> i32 {
    n(s.stealth) * 4 + n(s.ninja) * 2 + n(s.mobility)
}
/// Solo node defender. Stealth players are worth more on offense, so they rank lower.
pub fn sitter_key(s: &Spec) -> i32 {
    n(s.sitter) * 3 + n(s.duel) * 2 - n(s.stealth) * 2
}
/// Flag carrier. Stealth and Vanish drop the flag, so Rogues rank last.
pub fn fc_key(s: &Spec) -> i32 {
    let rogue = if s.class == Class::Rogue { 3 } else { 0 };
    n(s.fc) * 6 + n(s.mobility) + n(s.orb) + n(s.sitter) - rogue
}
/// No-tank flag carrier key: preserves `fc_key` ordering and breaks the 18-point tie as
/// Mistweaver > DPS (Balance, Windwalker) > Resto Druid.
pub fn no_tank_fc_key(s: &Spec) -> i32 {
    let tie = if s.wow_spec_id == 270 {
        2
    } else if s.role != Role::Healer {
        1
    } else {
        0
    };
    fc_key(s) * 4 + tie
}
/// Fast, durable runner for the EOTS flag or the DHR crystal. Mobility leads and
/// durability only breaks ties (it tops out at 12, under one mobility step), so
/// a Havoc DH outranks a Prot Warrior. Stealth drops the carry, so a Rogue
/// counts one mobility step lower.
pub fn runner_carrier_key(s: &Spec) -> i32 {
    let rogue = if s.class == Class::Rogue { 1 } else { 0 };
    (n(s.mobility) - rogue) * 100 + n(s.fc) * 2 + n(s.orb) + n(s.sitter)
}

/// EOTS flag or DHR crystal carrier, picked before any stationary job. A
/// partial team names only a non-healer whose pick would hold. A full team
/// lets a healer carry only when no non-healer has mobility 2 or more.
pub fn take_runner(p: &mut Picker, team: &Team) -> Option<usize> {
    if team.len() < MAX_TEAM {
        return p.take_sure(non_healer, runner_carrier_key);
    }
    let mobile = p.peek(non_healer, runner_carrier_key).is_some_and(|i| team.spec(i).mobility >= 2);
    if mobile { p.take(non_healer, runner_carrier_key) } else { p.take(any, runner_carrier_key) }
}

/// Upper-cases the first letter, for group names that start a sentence ("both Frost Mages").
pub fn cap_first(s: &str) -> String {
    let mut ch = s.chars();
    match ch.next() {
        Some(f) => f.to_ascii_uppercase().to_string() + ch.as_str(),
        None => String::new(),
    }
}
/// Peeler, circle clearer, node clearer.
pub fn knock_key(s: &Spec) -> i32 {
    n(s.knock) * 3 + if s.grip_enemy { 2 } else { 0 } + n(s.duel)
}
/// Healer that can keep up with a carrier.
pub fn escort_key(s: &Spec) -> i32 {
    n(s.mobility) * 3 + n(s.sitter) + if s.grip_ally { 2 } else { 0 }
}

/// Names a group of slots for chat. When the team is still partial, unknown
/// players are covered with "and the rest".
#[allow(dead_code)]
pub fn crowd(team: &Team, slots: &[usize]) -> String {
    if slots.is_empty() {
        return "Everyone else".to_string();
    }
    let g = group(team, slots);
    if team.len() < MAX_TEAM { format!("{g} and the rest") } else { g }
}

/// Verb form for a named group: `single` for exactly one known player, `plural`
/// otherwise. `crowd_partial` is true when the name came from [`crowd`] on a
/// partial team, which always adds "and the rest".
#[allow(dead_code)]
pub fn verb<'a>(team: &Team, slots: &[usize], crowd_partial: bool, single: &'a str, plural: &'a str) -> &'a str {
    let partial = crowd_partial && team.len() < MAX_TEAM;
    if slots.len() == 1 && !partial { single } else { plural }
}

#[allow(dead_code)]
pub fn name_or(team: &Team, slot: Option<usize>, fallback: &str) -> String {
    match slot {
        Some(i) => one(team, i),
        None => fallback.to_string(),
    }
}

/// Healer count once it is known: the team is full, or 2+ are already listed.
/// A partial team with 0-1 healers listed may still be missing one.
pub fn known_healers(team: &Team) -> Option<usize> {
    let h = team.healers().len();
    (team.len() == MAX_TEAM || h >= 2).then_some(h)
}

/// True only for a full team with no real stealth player.
pub fn known_no_stealth(team: &Team) -> bool {
    team.len() == MAX_TEAM && team.summary().stealth == 0
}

/// Slots in `slots` that have a true knockback.
pub fn knockers(team: &Team, slots: &[usize]) -> Vec<usize> {
    slots.iter().copied().filter(|&i| is_knocker(team.spec(i))).collect()
}

/// Packs priority-ordered note clauses into a single `Notes` callout (Msg 3)
/// capped at `LINE_BUDGET` (251 bytes) so it never splits into a 4th chat line.
/// Stably sorts by `NotePriority` first and skips any oversized clause instead of
/// breaking so shorter subsequent clauses are not silently lost.
pub fn notes_callout(clauses: &[NoteClause]) -> Option<Callout> {
    let mut ordered: Vec<&NoteClause> = clauses.iter().collect();
    ordered.sort_by_key(|cl| cl.priority);
    let mut out = String::new();
    for item in ordered {
        let clause = item.text.trim();
        if clause.is_empty() {
            continue;
        }
        if out.is_empty() {
            if clause.len() <= LINE_BUDGET {
                out.push_str(clause);
            }
        } else if out.len() + 1 + clause.len() <= LINE_BUDGET {
            out.push(' ');
            out.push_str(clause);
        }
    }
    (!out.is_empty()).then(|| c("Notes", out))
}

/// True when the 7th NBC1 field (`enemy_specs`) contains a T3 mobile or tank flag carrier.
pub fn has_enemy_mobile_fc(team: &Team) -> bool {
    team.enemy_specs
        .iter()
        .any(|&id| ENEMY_MOBILE_FC_WOW_IDS.contains(&crate::specs::spec(id).wow_spec_id))
}

/// T3 enemy mobile/tank FC counter clause for WSG and TP when `enemy_specs` is present.
pub fn enemy_fc_clause(map: Map, team: &Team) -> Option<String> {
    if team.is_empty() || !matches!(map, Map::Wsg | Map::Tp) || !has_enemy_mobile_fc(team) {
        return None;
    }
    Some("Their FC is slippery, stick together, stack slows and burst at 5 stacks.".to_string())
}

/// Enemy stealth warning clause for Msg 3 (`Notes`) when `enemy_stealth >= 2`.
pub fn enemy_stealth_clause(map: Map, team: &Team) -> Option<String> {
    if team.is_empty() || team.enemy_stealth < 2 {
        return None;
    }
    match map {
        Map::Dhr => Some(format!(
            "They've got {} stealth, keep eyes on crystal and our cart.",
            team.enemy_stealth
        )),
        Map::Ssm => Some(format!(
            "They've got {} stealth, watch the third cart and our healer at mid.",
            team.enemy_stealth
        )),
        Map::Tok => Some(format!(
            "They've got {} stealth, keep a peel on our weakest carrier.",
            team.enemy_stealth
        )),
        Map::Ab | Map::Bfg | Map::Dwg | Map::Eots | Map::Tp | Map::Wsg => Some(format!(
            "They've got {} stealth, sitters stay off the flag and call inc early.",
            team.enemy_stealth
        )),
    }
}

/// Enemy knockback warning clause for Msg 3 (`Notes`) when `enemy_knocks >= 2`.
pub fn enemy_knocks_clause(map: Map, team: &Team) -> Option<String> {
    if team.is_empty() || team.enemy_knocks < 2 {
        return None;
    }
    match map {
        Map::Ssm => Some(format!(
            "They've got {} knocks, stay centered in the cart circle.",
            team.enemy_knocks
        )),
        Map::Dhr => Some(format!(
            "They've got {} knocks, stay on the inside of the cart and get back on fast.",
            team.enemy_knocks
        )),
        Map::Ab | Map::Eots | Map::Tp => Some(format!(
            "They've got {} knocks, watch edges and save a mobility CD.",
            team.enemy_knocks
        )),
        _ => None,
    }
}

/// Emits at most ONE enemy counter clause per map in brief 4.3 priority order:
/// - WSG/TP: T3 (enemy FC, highest priority) > T1 (stealth) > T2 (knocks)
/// - AB/BFG/DWG/DHR: T1 (stealth) > T2 (knocks)
/// - EOTS/SSM/TOK: T2 (knocks) > T1 (stealth)
pub fn enemy_note_clause(map: Map, team: &Team) -> Option<NoteClause> {
    match map {
        Map::Wsg | Map::Tp => enemy_fc_clause(map, team)
            .map(|t| note(NotePriority::EnemyMatchup, t))
            .or_else(|| enemy_stealth_clause(map, team).map(|t| note(NotePriority::EnemyCounter, t)))
            .or_else(|| enemy_knocks_clause(map, team).map(|t| note(NotePriority::EnemyCounter, t))),
        Map::Ab | Map::Bfg | Map::Dwg | Map::Dhr => enemy_stealth_clause(map, team)
            .map(|t| note(NotePriority::EnemyCounter, t))
            .or_else(|| enemy_knocks_clause(map, team).map(|t| note(NotePriority::EnemyCounter, t))),
        Map::Eots | Map::Ssm | Map::Tok => enemy_knocks_clause(map, team)
            .map(|t| note(NotePriority::EnemyCounter, t))
            .or_else(|| enemy_stealth_clause(map, team).map(|t| note(NotePriority::EnemyCounter, t))),
    }
}

/// Short grip clause for Msg 3 (`Notes`). Ally grips only pull `ally_target`
/// (always one of ours). Enemy grips get `enemy_action`, the words after "grip".
pub fn grip_clause(team: &Team, slots: &[usize], ally_target: Option<&str>, enemy_action: Option<&str>) -> Option<String> {
    let ally: Vec<usize> = slots.iter().copied().filter(|&i| team.spec(i).grip_ally).collect();
    let enemy: Vec<usize> = slots.iter().copied().filter(|&i| team.spec(i).grip_enemy).collect();
    let has_ally = ally_target.is_some() && !ally.is_empty();
    let has_enemy = enemy_action.is_some() && !enemy.is_empty();
    match (has_ally, has_enemy) {
        (true, true) => {
            let a_who = cap_first(&group(team, &ally));
            let a_verb = if ally.len() == 1 { "pulls" } else { "pull" };
            let e_who = group(team, &enemy);
            let e_verb = if enemy.len() == 1 { "grips" } else { "grip" };
            Some(format!("{a_who} {a_verb} {} out, {e_who} {e_verb} {}.", ally_target.unwrap(), enemy_action.unwrap()))
        }
        (true, false) => {
            let a_who = cap_first(&group(team, &ally));
            let a_verb = if ally.len() == 1 { "pulls" } else { "pull" };
            Some(format!("{a_who} {a_verb} {} out if they're low.", ally_target.unwrap()))
        }
        (false, true) => {
            let e_who = cap_first(&group(team, &enemy));
            let e_verb = if enemy.len() == 1 { "grips" } else { "grip" };
            Some(format!("{e_who} {e_verb} {}.", enemy_action.unwrap()))
        }
        (false, false) => None,
    }
}

/// Flag-map pre-gate opener (Msg 1) + assignments (Msg 2 Main + optional Msg 3 Notes)
/// shared by WSG and TP.
pub fn flag_plan_messages(map: Map, team: &Team, empty_open: &str, knock_where: Option<&str>) -> (Callout, Vec<Callout>) {
    if team.is_empty() {
        return (c("Open", empty_open), Vec::new());
    }

    let mut p = Picker::new(team);
    let sm = team.summary();
    let has_tank = !team.tanks().is_empty();
    let full = team.len() == MAX_TEAM;

    // FC: the tank in a tank match. In a full no-tank match with 2+ healers,
    // mobile durable healers (fc >= 2, mobility >= 2: Pres, MW, Resto Druid) compete
    // with DPS under `no_tank_fc_key`. With 1 healer, keep the non-healer unless no
    // non-healer on the team has fc >= 2 or mobility >= 2.
    let mobile_healer_fc = |s: &Spec| is_healer(s) && s.fc >= 2 && s.mobility >= 2;
    let has_mobile_or_fc_non_healer = (0..team.len()).any(|i| {
        let s = team.spec(i);
        non_healer(s) && (s.fc >= 2 || s.mobility >= 2)
    });
    let mut weak_healer_fallback = false;
    let fc = if has_tank {
        p.take(is_tank, fc_key)
    } else if !full {
        p.take_sure(non_healer, fc_key)
    } else if team.healers().len() >= 2 {
        let eligible = |s: &Spec| non_healer(s) || mobile_healer_fc(s);
        let pick = p.peek(eligible, no_tank_fc_key);
        if pick.is_some_and(|i| is_healer(team.spec(i))) {
            p.take(eligible, no_tank_fc_key)
        } else {
            let healer = p.peek(is_healer, no_tank_fc_key);
            if !has_mobile_or_fc_non_healer && healer.is_some() {
                weak_healer_fallback = true;
                p.take(is_healer, no_tank_fc_key)
            } else {
                p.take(non_healer, no_tank_fc_key)
            }
        }
    } else {
        let healer = p.peek(is_healer, fc_key);
        if !has_mobile_or_fc_non_healer && healer.is_some() {
            weak_healer_fallback = true;
            p.take(is_healer, fc_key)
        } else {
            p.take(non_healer, fc_key)
        }
    };
    let fc_is_healer = fc.is_some_and(|i| is_healer(team.spec(i)));
    let fc_clause = match fc {
        Some(fc_slot) => {
            let who = one(team, fc_slot);
            if has_tank {
                format!("{who} is FC (tank match so no carrier buff, pop defensives early).")
            } else if weak_healer_fallback {
                format!("{who} is FC (carrier buff is up), no mobile DPS so everyone escorts together.")
            } else if !full {
                format!("{who} is FC (if a tank joins they take it, otherwise FC gets carrier buff).")
            } else {
                format!("{who} is FC (carrier buff is up), call your route for escort.")
            }
        }
        None => "Tank is FC, or most mobile DPS if no tank (call it before gates).".to_string(),
    };

    let escort = p.take_sure(is_healer, escort_key);
    let peeler = p.take_sure(dps, knock_key).or_else(|| p.take(is_tank, knock_key));
    let kite = if sm.lean() == Lean::Ranged { ", kite open ground" } else { "" };
    let escort_clause = match (escort, peeler) {
        (Some(h), Some(d)) => format!("{} heals FC and {} peels the whole run{kite}.", one(team, h), one(team, d)),
        (Some(h), None) if !full => format!("{} heals FC and 1 peel joins them.", one(team, h)),
        (Some(h), None) => format!("{} heals FC the whole run{kite}.", one(team, h)),
        (None, Some(d)) if known_healers(team) == Some(0) => {
            format!("{} peels FC, keep runs short with no healer.", one(team, d))
        }
        (None, Some(d)) => format!("{} peels FC with our healer.", one(team, d)),
        (None, None) if !full => "1 heal and 1 peel stay on FC.".to_string(),
        (None, None) => "FC runs solo, keep runs short and call for help.".to_string(),
    };
    let open = c("Open", format!("{fc_clause} {escort_clause}"));

    // Defense: one stealth player or Hunter, only when offense still has 3+.
    let def = if p.rest().len() >= 4 || (!full && p.rest().len() >= 2) {
        p.take_sure(
            |s| dps(s) && (s.class == Class::Hunter || is_stealth(s)),
            |s| if s.class == Class::Hunter { 2 } else { 0 } + n(s.sitter),
        )
    } else {
        None
    };

    let offense = p.rest();
    let off_healers: Vec<usize> = offense.iter().copied().filter(|&i| is_healer(team.spec(i))).collect();
    let style = match sm.lean() {
        Lean::Melee => " (melee train together)",
        _ => " (stack slows on EFC)",
    };
    let main_text = match def {
        Some(d) => {
            let who = one(team, d);
            format!("Rest of us win mid then hunt EFC{style}. {who} fights mid first, then drops back to catch EFC on the way out.")
        }
        None => format!("Rest of us win the first mid fight, then hunt EFC{style}."),
    };
    let mut assignments = vec![c("Main", main_text)];

    // Msg 3 (Notes): EnemyMatchup (T3 FC) -> Healers -> EnemyCounter (1 cap) -> Knocks -> Grips.
    let mut notes = Vec::new();
    let healers = team.healers();
    match known_healers(team) {
        Some(0) => notes.push(note(
            NotePriority::Healers,
            "No healer, don't take 1v1s, burst EFC fast and keep our FC moving.",
        )),
        Some(1) if !fc_is_healer => {
            let h = one(team, healers[0]);
            notes.push(note(
                NotePriority::Healers,
                format!("{h} stays on FC, offense has no heals so burst EFC fast and don't trade."),
            ));
        }
        Some(1) | Some(2) if fc_is_healer && off_healers.is_empty() => {
            notes.push(note(
                NotePriority::Healers,
                "Offense has no heals, burst EFC fast and don't trade.",
            ));
        }
        Some(k) if k >= 3 && off_healers.len() >= 2 => {
            notes.push(note(
                NotePriority::Healers,
                format!("{} heal offense, focus EFC together and outlast them.", cap_first(&group(team, &off_healers))),
            ));
        }
        _ => {}
    }
    if let Some(ec) = enemy_note_clause(map, team) {
        notes.push(ec);
    }
    let not_fc: Vec<usize> = (0..team.len()).filter(|&i| Some(i) != fc).collect();
    if let Some(place) = knock_where {
        let k = knockers(team, &not_fc);
        if !k.is_empty() {
            let kv = if k.len() == 1 { "knocks" } else { "knock" };
            notes.push(note(
                NotePriority::MapUtility,
                format!("{} {kv} off {place} before fears.", cap_first(&group(team, &k))),
            ));
        }
    }
    if let Some(g) = grip_clause(team, &not_fc, Some("our FC"), Some("EFC into us")) {
        notes.push(note(NotePriority::Support, g));
    }
    if let Some(n_co) = notes_callout(&notes) {
        assignments.push(n_co);
    }
    (open, assignments)
}
