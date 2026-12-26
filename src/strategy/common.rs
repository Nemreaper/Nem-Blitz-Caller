//! Shared pick keys, wording helpers, and the flag-map (WSG, TP) assignments.
//!
//! Rules follow `research/blitz_strategy_brief.md` (2026-11-29). Grip wording
//! only ever says what the ability can do: ally grips (Leap of Faith, Rescue)
//! pull our players, enemy grips (Death Grip, Sigil of Chains) pull theirs.

use super::{Callout, Map, c};
use crate::chat::CHAT_LIMIT;
use crate::comp::{Lean, MAX_TEAM, Picker, Team, group, one};
use crate::specs::{Class, Role, Spec};

/// Maximum body length for a single chat line with a 4-byte prefix (`/bg ` or `/ra `).
pub const LINE_BUDGET: usize = CHAT_LIMIT - 4;

/// Target maximum byte length for any single enemy counter clause in `Notes`.
#[cfg(test)]
pub const ENEMY_CLAUSE_BUDGET: usize = 75;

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
    NoteClause {
        priority,
        text: text.into(),
    }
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
    let tie = if s.is_mistweaver() {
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
    let mobile = p
        .peek(non_healer, runner_carrier_key)
        .is_some_and(|i| team.spec(i).mobility >= 2);
    if mobile {
        p.take(non_healer, runner_carrier_key)
    } else {
        p.take(any, runner_carrier_key)
    }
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
    slots
        .iter()
        .copied()
        .filter(|&i| is_knocker(team.spec(i)))
        .collect()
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
    team.enemy_summary().has_mobile_fc()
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

/// T4 rot/cleave deathball counter clause for TOK, SSM, and DHR (requires 7th NBC1 field).
pub fn enemy_rot_clause(map: Map, team: &Team) -> Option<String> {
    if team.is_empty() || !team.enemy_summary().is_rot_cleave() {
        return None;
    }
    match map {
        Map::Tok => {
            Some("Heavy enemy cleave, hold 2 orbs, carriers spread and focus one orb.".to_string())
        }
        Map::Ssm => {
            Some("Heavy enemy rot, spread on cart, burst one, leave Lava if we lose 2.".to_string())
        }
        Map::Dhr => {
            Some("Heavy enemy cleave, don't stack mid all game, go take both carts.".to_string())
        }
        _ => None,
    }
}

/// T5 melee rush / T6 caster cleave counter clause for AB, BFG, and DWG (requires 7th NBC1 field).
pub fn enemy_lean_clause(map: Map, team: &Team) -> Option<String> {
    if team.is_empty() || !matches!(map, Map::Ab | Map::Bfg | Map::Dwg) {
        return None;
    }
    let es = team.enemy_summary();
    if es.is_melee_rush() {
        Some(format!(
            "They've got {} melee, peel healers first and burn whoever dives deep.",
            es.melee
        ))
    } else if es.is_caster_cleave() {
        Some(format!(
            "They've got {} casters, use walls, go in together and kick casts.",
            es.ranged
        ))
    } else {
        None
    }
}

/// T7 sustain healer-pair counter clause for WSG, TP, SSM, and TOK (requires 7th NBC1 field).
pub fn enemy_sustain_clause(map: Map, team: &Team) -> Option<String> {
    if team.is_empty()
        || !matches!(map, Map::Wsg | Map::Tp | Map::Ssm | Map::Tok)
        || !team.enemy_summary().is_sustain()
    {
        return None;
    }
    Some("Strong enemy heals, CC one healer and burst the other's target.".to_string())
}

/// T8 tank lobby counter clause for EOTS (requires 7th NBC1 field).
pub fn enemy_tank_clause(map: Map, team: &Team) -> Option<String> {
    if team.is_empty() || map != Map::Eots || !team.enemy_summary().is_tank_lobby() {
        return None;
    }
    Some("They've got a tank mid, ignore the tank and focus their healers.".to_string())
}

/// Emits at most ONE enemy counter clause per map in brief 4.3 priority order:
/// - WSG/TP: T3 (enemy FC, highest priority) > T1 (stealth) > T2 (knocks, TP only) > T7 (sustain)
/// - AB/BFG/DWG: T1 (stealth) > T5/T6 (melee rush / caster cleave) > T2 (knocks, AB only)
/// - EOTS: T2 (knocks) > T1 (stealth) > T8 (tank lobby)
/// - SSM/TOK: T4 (rot/cleave) > T7 (sustain) > T2 (knocks, SSM only) > T1 (stealth)
/// - DHR: T1 (stealth) > T4 (rot/cleave) > T2 (knocks)
pub fn enemy_note_clause(map: Map, team: &Team) -> Option<NoteClause> {
    match map {
        Map::Wsg | Map::Tp => enemy_fc_clause(map, team)
            .map(|t| note(NotePriority::EnemyMatchup, t))
            .or_else(|| {
                enemy_stealth_clause(map, team).map(|t| note(NotePriority::EnemyCounter, t))
            })
            .or_else(|| enemy_knocks_clause(map, team).map(|t| note(NotePriority::EnemyCounter, t)))
            .or_else(|| {
                enemy_sustain_clause(map, team).map(|t| note(NotePriority::EnemyCounter, t))
            }),
        Map::Ab | Map::Bfg | Map::Dwg => enemy_stealth_clause(map, team)
            .map(|t| note(NotePriority::EnemyCounter, t))
            .or_else(|| enemy_lean_clause(map, team).map(|t| note(NotePriority::EnemyCounter, t)))
            .or_else(|| {
                enemy_knocks_clause(map, team).map(|t| note(NotePriority::EnemyCounter, t))
            }),
        Map::Eots => enemy_knocks_clause(map, team)
            .map(|t| note(NotePriority::EnemyCounter, t))
            .or_else(|| {
                enemy_stealth_clause(map, team).map(|t| note(NotePriority::EnemyCounter, t))
            })
            .or_else(|| enemy_tank_clause(map, team).map(|t| note(NotePriority::EnemyCounter, t))),
        Map::Ssm | Map::Tok => enemy_rot_clause(map, team)
            .map(|t| note(NotePriority::EnemyCounter, t))
            .or_else(|| {
                enemy_sustain_clause(map, team).map(|t| note(NotePriority::EnemyCounter, t))
            })
            .or_else(|| enemy_knocks_clause(map, team).map(|t| note(NotePriority::EnemyCounter, t)))
            .or_else(|| {
                enemy_stealth_clause(map, team).map(|t| note(NotePriority::EnemyCounter, t))
            }),
        Map::Dhr => enemy_stealth_clause(map, team)
            .map(|t| note(NotePriority::EnemyCounter, t))
            .or_else(|| enemy_rot_clause(map, team).map(|t| note(NotePriority::EnemyCounter, t)))
            .or_else(|| {
                enemy_knocks_clause(map, team).map(|t| note(NotePriority::EnemyCounter, t))
            }),
    }
}

/// Tailors the WSG/TP carrier rule line once tank presence is known (any tank listed, or full 8-man no-tank comp).
pub fn flag_carrier_rule(team: &Team) -> &'static str {
    if !team.tanks().is_empty() {
        "Tank match, so tank carries with no Empowered Carrier buff. Pop defensives early and escort."
    } else if team.len() == MAX_TEAM {
        "No tank match, so our FC gets Empowered Carrier (extra HP, speed, and DR when stunned)."
    } else {
        "Tank match means tank carries with no buff. No tank means non-tank FC gets the Empowered Carrier buff (extra HP, speed, DR when stunned)."
    }
}

/// Short grip clause for Msg 3 (`Notes`). Ally grips only pull `ally_target`
/// (always one of ours). Enemy grips get `enemy_action`, the words after "grip".
pub fn grip_clause(
    team: &Team,
    slots: &[usize],
    ally_target: Option<&str>,
    enemy_action: Option<&str>,
) -> Option<String> {
    let ally: Vec<usize> = slots
        .iter()
        .copied()
        .filter(|&i| team.spec(i).grip_ally)
        .collect();
    let enemy: Vec<usize> = slots
        .iter()
        .copied()
        .filter(|&i| team.spec(i).grip_enemy)
        .collect();
    let has_ally = ally_target.is_some() && !ally.is_empty();
    let has_enemy = enemy_action.is_some() && !enemy.is_empty();
    match (has_ally, has_enemy) {
        (true, true) => {
            let a_who = cap_first(&group(team, &ally));
            let a_verb = if ally.len() == 1 { "pulls" } else { "pull" };
            let e_who = group(team, &enemy);
            let e_verb = if enemy.len() == 1 { "grips" } else { "grip" };
            Some(format!(
                "{a_who} {a_verb} {} out, {e_who} {e_verb} {}.",
                ally_target.unwrap(),
                enemy_action.unwrap()
            ))
        }
        (true, false) => {
            let a_who = cap_first(&group(team, &ally));
            let a_verb = if ally.len() == 1 { "pulls" } else { "pull" };
            Some(format!(
                "{a_who} {a_verb} {} out if they're low.",
                ally_target.unwrap()
            ))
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
pub fn flag_plan_messages(
    map: Map,
    team: &Team,
    empty_open: &str,
    knock_where: Option<&str>,
) -> (Callout, Vec<Callout>) {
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
                format!(
                    "{who} is FC (carrier buff is up), no mobile DPS so everyone escorts together."
                )
            } else if !full {
                format!(
                    "{who} is FC (if a tank joins they take it, otherwise FC gets carrier buff)."
                )
            } else {
                format!("{who} is FC (carrier buff is up), call your route for escort.")
            }
        }
        None => "Tank is FC, or most mobile DPS if no tank (call it before gates).".to_string(),
    };

    let escort = p.take_sure(is_healer, escort_key);
    let peeler = p
        .take_sure(dps, knock_key)
        .or_else(|| p.take(is_tank, knock_key));
    let kite = if sm.lean() == Lean::Ranged {
        ", kite open ground"
    } else {
        ""
    };
    let escort_clause = match (escort, peeler) {
        (Some(h), Some(d)) => format!(
            "{} heals FC and {} peels the whole run{kite}.",
            one(team, h),
            one(team, d)
        ),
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
    let off_healers: Vec<usize> = offense
        .iter()
        .copied()
        .filter(|&i| is_healer(team.spec(i)))
        .collect();
    let style = match sm.lean() {
        Lean::Melee => " (melee train together)",
        _ => " (stack slows on EFC)",
    };
    let main_text = match def {
        Some(d) => {
            let who = one(team, d);
            format!(
                "Rest of us win mid then hunt EFC{style}. {who} fights mid first, then drops back to catch EFC on the way out."
            )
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
                format!(
                    "{} heal offense, focus EFC together and outlast them.",
                    cap_first(&group(team, &off_healers))
                ),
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
                format!(
                    "{} {kv} off {place} before fears.",
                    cap_first(&group(team, &k))
                ),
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::specs::SPECS;

    fn id(short: &str) -> u8 {
        SPECS.iter().position(|s| s.short == short).unwrap() as u8
    }

    fn spec_by(short: &str) -> &'static Spec {
        &SPECS[id(short) as usize]
    }

    fn team_of(names: &[&str]) -> Team {
        Team::from_ids(&names.iter().map(|s| id(s)).collect::<Vec<_>>())
    }

    #[test]
    fn role_stealth_and_knocker_predicates_match_table_semantics() {
        assert!(is_healer(spec_by("Resto Druid")));
        assert!(!is_healer(spec_by("Prot Warrior")));
        assert!(non_healer(spec_by("Prot Warrior")));
        assert!(!non_healer(spec_by("Disc Priest")));
        assert!(is_tank(spec_by("Blood DK")));
        assert!(!is_tank(spec_by("Arms Warrior")));
        assert!(dps(spec_by("Arms Warrior")));
        assert!(dps(spec_by("Frost Mage")));
        assert!(!dps(spec_by("Resto Shaman")));
        assert!(!dps(spec_by("Veng DH")));
        assert!(any(spec_by("Sub Rogue")));

        let stealth_shorts: Vec<&str> = SPECS
            .iter()
            .filter(|s| is_stealth(s))
            .map(|s| s.short)
            .collect();
        assert_eq!(
            stealth_shorts,
            vec!["Feral Druid", "Sin Rogue", "Outlaw Rogue", "Sub Rogue"]
        );

        // True knockers require knock >= 2 AND !grip_enemy (excludes Blood DK & Veng DH).
        assert!(is_knocker(spec_by("Ele Shaman")));
        assert!(is_knocker(spec_by("Balance Druid")));
        assert!(is_knocker(spec_by("Pres Evoker")));
        assert!(!is_knocker(spec_by("Blood DK")));
        assert!(!is_knocker(spec_by("Veng DH")));
        assert!(!is_knocker(spec_by("Frost DK")));
        assert!(!is_knocker(spec_by("Frost Mage")));
    }

    #[test]
    fn ranking_keys_preserve_documented_priorities() {
        // Real stealth dominates ninja_key.
        assert!(ninja_key(spec_by("Sub Rogue")) > ninja_key(spec_by("BM Hunter")));
        assert!(ninja_key(spec_by("Feral Druid")) > ninja_key(spec_by("Balance Druid")));

        // Dedicated non-stealth sitters outrank stealth specs on sitter_key.
        assert!(sitter_key(spec_by("BM Hunter")) > sitter_key(spec_by("Sub Rogue")));
        assert!(sitter_key(spec_by("Blood DK")) > sitter_key(spec_by("Feral Druid")));

        // Tanks outrank non-tanks on fc_key; Rogues are penalized.
        assert!(fc_key(spec_by("Guardian Druid")) > fc_key(spec_by("WW Monk")));
        assert!(fc_key(spec_by("Havoc DH")) > fc_key(spec_by("Sub Rogue")));

        // No-tank FC 18-point tie-break: Mistweaver > DPS (Balance/WW) > Resto Druid.
        assert!(no_tank_fc_key(spec_by("MW Monk")) > no_tank_fc_key(spec_by("WW Monk")));
        assert!(no_tank_fc_key(spec_by("MW Monk")) > no_tank_fc_key(spec_by("Balance Druid")));
        assert!(no_tank_fc_key(spec_by("WW Monk")) > no_tank_fc_key(spec_by("Resto Druid")));
        assert!(no_tank_fc_key(spec_by("Balance Druid")) > no_tank_fc_key(spec_by("Resto Druid")));

        // Runner carrier: mobility leads durability, Rogue loses 1 mobility step.
        assert!(
            runner_carrier_key(spec_by("Havoc DH")) > runner_carrier_key(spec_by("Prot Warrior"))
        );
        assert!(runner_carrier_key(spec_by("Havoc DH")) > runner_carrier_key(spec_by("Sub Rogue")));

        // Knock key rewards enemy grip (+2); escort key rewards ally grip (+2).
        assert!(knock_key(spec_by("Blood DK")) > knock_key(spec_by("Prot Pally")));
        assert!(escort_key(spec_by("Pres Evoker")) > escort_key(spec_by("Holy Pally")));
    }

    #[test]
    fn take_runner_handles_partial_full_mobile_and_slow_healer_fallback() {
        // Partial team rejects a poor-fit lone Rogue and a 1/8 Havoc DH (4 specs beat it),
        // but takes the top runner (Brew Monk) at 1/8 and takes Havoc DH on a 6/8 partial team.
        let lone_rogue = team_of(&["Sub Rogue"]);
        assert_eq!(
            take_runner(&mut Picker::new(&lone_rogue), &lone_rogue),
            None
        );

        let lone_brew = team_of(&["Brew Monk"]);
        assert_eq!(
            take_runner(&mut Picker::new(&lone_brew), &lone_brew),
            Some(0)
        );

        let partial_six = team_of(&[
            "Havoc DH",
            "Blood DK",
            "Aff Lock",
            "Ele Shaman",
            "Ret Pally",
            "Destro Lock",
        ]);
        assert_eq!(
            take_runner(&mut Picker::new(&partial_six), &partial_six),
            Some(0)
        );

        // Full team with a mobile non-healer keeps the healer off carrier duty.
        let full_mobile = team_of(&[
            "MW Monk",
            "Pres Evoker",
            "Havoc DH",
            "Blood DK",
            "Aff Lock",
            "Ele Shaman",
            "Ret Pally",
            "Destro Lock",
        ]);
        let pick = take_runner(&mut Picker::new(&full_mobile), &full_mobile);
        assert_eq!(pick, Some(2));

        // Full team where all non-healers have mobility < 2 lets the mobile healer run.
        let slow_non_healers = team_of(&[
            "MW Monk",
            "Holy Pally",
            "Blood DK",
            "Frost DK",
            "Unholy DK",
            "Aff Lock",
            "Demo Lock",
            "Ele Shaman",
        ]);
        let pick = take_runner(&mut Picker::new(&slow_non_healers), &slow_non_healers);
        assert_eq!(pick, Some(0));
    }

    #[test]
    fn cap_first_known_healers_known_no_stealth_and_knockers_work() {
        assert_eq!(cap_first(""), "");
        assert_eq!(cap_first("both Frost Mages"), "Both Frost Mages");
        assert_eq!(cap_first("Resto Druid"), "Resto Druid");

        // Partial team with 0-1 healers: unknown.
        assert_eq!(known_healers(&team_of(&["Arms Warrior"])), None);
        assert_eq!(
            known_healers(&team_of(&["Resto Druid", "Arms Warrior"])),
            None
        );
        // Partial team with 2 healers: known.
        assert_eq!(
            known_healers(&team_of(&["Resto Druid", "Disc Priest"])),
            Some(2)
        );
        // Full team with 0 or 1 healers: known.
        let full_zero_h = Team::from_ids(&[id("Arms Warrior"); MAX_TEAM]);
        assert_eq!(known_healers(&full_zero_h), Some(0));
        assert!(known_no_stealth(&full_zero_h));

        // Partial team with 0 stealth is not yet known_no_stealth.
        assert!(!known_no_stealth(&team_of(&["Arms Warrior", "Frost Mage"])));
        let full_with_stealth = team_of(&[
            "Sub Rogue",
            "Arms Warrior",
            "Arms Warrior",
            "Arms Warrior",
            "Arms Warrior",
            "Arms Warrior",
            "Arms Warrior",
            "Arms Warrior",
        ]);
        assert!(!known_no_stealth(&full_with_stealth));

        let k_team = team_of(&["Blood DK", "Ele Shaman", "Frost Mage", "Pres Evoker"]);
        assert_eq!(knockers(&k_team, &[0, 1, 2, 3]), vec![1, 3]);
        assert_eq!(knockers(&k_team, &[0, 2]), Vec::<usize>::new());
    }

    #[test]
    fn notes_callout_orders_by_priority_and_skips_oversized_without_dropping_tail() {
        assert!(notes_callout(&[]).is_none());
        assert!(notes_callout(&[note(NotePriority::Support, "   ")]).is_none());

        let clauses = vec![
            note(NotePriority::Support, "Support note."),
            note(NotePriority::Healers, "Healer note."),
            note(NotePriority::EnemyMatchup, "Matchup warning."),
            note(NotePriority::MapUtility, "Utility one."),
            note(NotePriority::MapUtility, "Utility two."),
            note(NotePriority::EnemyCounter, "Counter note."),
        ];
        let packed = notes_callout(&clauses).expect("should produce Notes callout");
        assert_eq!(packed.label, "Notes");
        assert_eq!(
            packed.text,
            "Matchup warning. Healer note. Counter note. Utility one. Utility two. Support note."
        );

        // Oversized clause (> LINE_BUDGET or exceeding remaining space) is skipped so
        // shorter lower-priority clauses still fit.
        let huge = "x".repeat(LINE_BUDGET + 10);
        let medium = "y".repeat(220);
        let tail = "Short tail fits.";
        let packed_skip = notes_callout(&[
            note(NotePriority::EnemyMatchup, huge),
            note(NotePriority::Healers, medium.clone()),
            note(NotePriority::EnemyCounter, "z".repeat(40)),
            note(NotePriority::Support, tail),
        ])
        .expect("should pack fitting clauses");
        assert_eq!(packed_skip.text, format!("{medium} {tail}"));
        assert!(packed_skip.text.len() <= LINE_BUDGET);
    }

    #[test]
    fn enemy_clauses_respect_map_filters_budgets_and_priority_matrix() {
        // Empty team never emits any enemy clause.
        let mut empty = Team::new();
        empty.enemy_stealth = 3;
        empty.enemy_knocks = 3;
        empty.enemy_specs = vec![id("Guardian Druid"), id("Pres Evoker"), id("Disc Priest")];
        assert!(enemy_fc_clause(Map::Wsg, &empty).is_none());
        assert!(enemy_stealth_clause(Map::Ab, &empty).is_none());
        assert!(enemy_knocks_clause(Map::Eots, &empty).is_none());
        assert!(enemy_rot_clause(Map::Tok, &empty).is_none());
        assert!(enemy_lean_clause(Map::Ab, &empty).is_none());
        assert!(enemy_sustain_clause(Map::Wsg, &empty).is_none());
        assert!(enemy_tank_clause(Map::Eots, &empty).is_none());

        // WSG/TP: T3 (EnemyMatchup) > T1 (stealth) > T2 (knocks, TP only) > T7 (sustain).
        let mut t = team_of(&["Arms Warrior"]);
        t.enemy_stealth = 2;
        t.enemy_knocks = 2;
        t.enemy_specs = vec![id("Pres Evoker"), id("Disc Priest")];
        let wsg = enemy_note_clause(Map::Wsg, &t).unwrap();
        assert_eq!(wsg.priority, NotePriority::EnemyMatchup);
        assert!(wsg.text.contains("slippery"));
        assert!(wsg.text.len() <= ENEMY_CLAUSE_BUDGET);

        // Removing mobile FC on TP lets T1 stealth win over T2 knocks and T7 sustain.
        t.enemy_specs = vec![id("Blood DK"), id("Pres Evoker"), id("Disc Priest")];
        let tp_stealth = enemy_note_clause(Map::Tp, &t).unwrap();
        assert_eq!(tp_stealth.priority, NotePriority::EnemyCounter);
        assert!(tp_stealth.text.contains("2 stealth"));

        // Dropping stealth < 2 on TP lets T2 knocks win over T7 sustain; WSG skips knocks and hits T7 sustain.
        t.enemy_stealth = 1;
        let tp_knocks = enemy_note_clause(Map::Tp, &t).unwrap();
        assert!(tp_knocks.text.contains("2 knocks"));
        let wsg_sustain = enemy_note_clause(Map::Wsg, &t).unwrap();
        assert!(wsg_sustain.text.contains("Strong enemy heals"));

        // AB/BFG/DWG: T1 stealth > T5/T6 lean > T2 knocks (AB only).
        t.enemy_stealth = 2;
        t.enemy_knocks = 2;
        t.enemy_specs = vec![
            id("Arms Warrior"),
            id("Fury Warrior"),
            id("Ret Pally"),
            id("Sub Rogue"),
        ];
        assert!(
            enemy_note_clause(Map::Ab, &t)
                .unwrap()
                .text
                .contains("2 stealth")
        );
        t.enemy_stealth = 0;
        assert!(
            enemy_note_clause(Map::Bfg, &t)
                .unwrap()
                .text
                .contains("4 melee")
        );
        t.enemy_specs = vec![
            id("Frost Mage"),
            id("Fire Mage"),
            id("MM Hunter"),
            id("Balance Druid"),
        ];
        assert!(
            enemy_note_clause(Map::Dwg, &t)
                .unwrap()
                .text
                .contains("4 casters")
        );
        t.enemy_specs.clear();
        assert!(
            enemy_note_clause(Map::Ab, &t)
                .unwrap()
                .text
                .contains("2 knocks")
        );
        assert!(enemy_note_clause(Map::Bfg, &t).is_none());

        // EOTS: T2 knocks > T1 stealth > T8 tank lobby.
        t.enemy_stealth = 2;
        t.enemy_knocks = 2;
        t.enemy_specs = vec![id("Blood DK")];
        assert!(
            enemy_note_clause(Map::Eots, &t)
                .unwrap()
                .text
                .contains("2 knocks")
        );
        t.enemy_knocks = 0;
        assert!(
            enemy_note_clause(Map::Eots, &t)
                .unwrap()
                .text
                .contains("2 stealth")
        );
        t.enemy_stealth = 0;
        assert!(
            enemy_note_clause(Map::Eots, &t)
                .unwrap()
                .text
                .contains("tank mid")
        );

        // SSM/TOK: T4 rot > T7 sustain > T2 knocks (SSM only) > T1 stealth.
        t.enemy_stealth = 2;
        t.enemy_knocks = 2;
        t.enemy_specs = vec![
            id("Unholy DK"),
            id("Aff Lock"),
            id("Shadow Priest"),
            id("Pres Evoker"),
            id("Disc Priest"),
        ];
        assert!(
            enemy_note_clause(Map::Ssm, &t)
                .unwrap()
                .text
                .contains("Heavy enemy rot")
        );
        assert!(
            enemy_note_clause(Map::Tok, &t)
                .unwrap()
                .text
                .contains("Heavy enemy cleave")
        );
        t.enemy_specs = vec![id("Pres Evoker"), id("Disc Priest")];
        assert!(
            enemy_note_clause(Map::Ssm, &t)
                .unwrap()
                .text
                .contains("Strong enemy heals")
        );
        t.enemy_specs.clear();
        assert!(
            enemy_note_clause(Map::Ssm, &t)
                .unwrap()
                .text
                .contains("2 knocks")
        );
        assert!(
            enemy_note_clause(Map::Tok, &t)
                .unwrap()
                .text
                .contains("2 stealth")
        );

        // DHR: T1 stealth > T4 rot > T2 knocks.
        t.enemy_stealth = 2;
        t.enemy_knocks = 2;
        t.enemy_specs = vec![id("Unholy DK"), id("Aff Lock"), id("Shadow Priest")];
        assert!(
            enemy_note_clause(Map::Dhr, &t)
                .unwrap()
                .text
                .contains("2 stealth")
        );
        t.enemy_stealth = 0;
        assert!(
            enemy_note_clause(Map::Dhr, &t)
                .unwrap()
                .text
                .contains("Heavy enemy cleave")
        );
        t.enemy_specs.clear();
        assert!(
            enemy_note_clause(Map::Dhr, &t)
                .unwrap()
                .text
                .contains("2 knocks")
        );
    }

    #[test]
    fn flag_carrier_rule_grip_clause_and_flag_plan_edge_cases() {
        // flag_carrier_rule covers tank, full no-tank, and partial no-tank.
        assert!(flag_carrier_rule(&team_of(&["Blood DK"])).contains("no Empowered Carrier buff"));
        assert!(
            flag_carrier_rule(&Team::from_ids(&[id("Arms Warrior"); MAX_TEAM]))
                .contains("No tank match")
        );
        assert!(flag_carrier_rule(&team_of(&["Arms Warrior"])).contains("Tank match means"));

        // grip_clause: none, ally-only (singular & plural), enemy-only (singular & plural), both.
        let t_none = team_of(&["Arms Warrior", "Frost Mage"]);
        assert!(grip_clause(&t_none, &[0, 1], Some("our FC"), Some("EFC")).is_none());

        let t_ally = team_of(&["Disc Priest", "Pres Evoker"]);
        assert_eq!(
            grip_clause(&t_ally, &[0], Some("our FC"), Some("EFC")).as_deref(),
            Some("Disc Priest pulls our FC out if they're low.")
        );
        assert_eq!(
            grip_clause(&t_ally, &[0, 1], Some("our FC"), None).as_deref(),
            Some("Disc Priest and Pres Evoker pull our FC out if they're low.")
        );

        let t_enemy = team_of(&["Frost DK", "Unholy DK"]);
        assert_eq!(
            grip_clause(&t_enemy, &[0], Some("our FC"), Some("EFC into us")).as_deref(),
            Some("Frost DK grips EFC into us.")
        );
        assert_eq!(
            grip_clause(&t_enemy, &[0, 1], None, Some("EFC into us")).as_deref(),
            Some("Frost DK and Unholy DK grip EFC into us.")
        );

        let t_both = team_of(&["Disc Priest", "Frost DK"]);
        assert_eq!(
            grip_clause(&t_both, &[0, 1], Some("our FC"), Some("EFC into us")).as_deref(),
            Some("Disc Priest pulls our FC out, Frost DK grips EFC into us.")
        );

        // flag_plan_messages: empty team returns empty_open + no assignments.
        let (open_empty, asgn_empty) =
            flag_plan_messages(Map::Wsg, &Team::new(), "Empty opener.", None);
        assert_eq!(open_empty.label, "Open");
        assert_eq!(open_empty.text, "Empty opener.");
        assert!(asgn_empty.is_empty());

        // Weak-healer fallback: full no-tank team with 1 healer and all slow low-fc DPS.
        let slow_team = team_of(&[
            "Resto Shaman",
            "Aff Lock",
            "Demo Lock",
            "Destro Lock",
            "Ele Shaman",
            "Ret Pally",
            "Frost DK",
            "Unholy DK",
        ]);
        let (open_slow, _) = flag_plan_messages(Map::Wsg, &slow_team, "Empty.", None);
        assert!(
            open_slow
                .text
                .contains("no mobile DPS so everyone escorts together"),
            "{}",
            open_slow.text
        );

        // 3+ healers with 2+ offense healers + knock_where emits both clauses in Notes.
        let three_healers = team_of(&[
            "Prot Warrior",
            "Resto Druid",
            "Disc Priest",
            "Holy Pally",
            "Ele Shaman",
            "Frost Mage",
            "Arms Warrior",
            "Sub Rogue",
        ]);
        let (_, asgn_3h) =
            flag_plan_messages(Map::Tp, &three_healers, "Empty.", Some("mid bridge"));
        let notes = asgn_3h
            .iter()
            .find(|co| co.label == "Notes")
            .expect("Notes clause");
        assert!(
            notes.text.contains("heal offense, focus EFC together"),
            "{}",
            notes.text
        );
        assert!(
            notes.text.contains("knock") && notes.text.contains("off mid bridge before fears"),
            "{}",
            notes.text
        );
    }
}
