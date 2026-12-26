//! Content file: Arathi Basin (5 nodes: 30s assault, 45s shield, neutral, 5s wait).

use super::common::*;
use super::{Callout, Map, MapPlan, Side, c};
use crate::comp::{Lean, MAX_TEAM, Picker, Team, group, one};

pub fn plan(side: Side, team: &Team) -> MapPlan {
    let home = side.pick("ST", "Farm");
    let home_long = side.pick("Stables", "Farm");
    let enemy = side.pick("Farm", "ST");
    let thin_heals = known_healers(team).is_some_and(|h| h <= 1);
    let fourth = if thin_heals {
        "Count their bodies before rotating. Our heals are thin, so hold 3 while even or ahead and skip the 4th."
    } else {
        "Count their bodies before rotating. When 2 of ours are shielded, push the 4th. It pays over 3x what 3 nodes do."
    };
    let (open, assignments) = build_messages(team, home, home_long, enemy);
    MapPlan {
        pregate: vec![
            open,
            c(
                "Rule",
                "4s cast only starts the assault, we have to hold it 30s to cap. Then it shields for 45s, goes neutral, and reopens 5s later.",
            ),
        ],
        assignments,
        mid: vec![
            c(
                "Timers",
                "Watch the node timers and get back 10-15s before ours goes neutral. First team standing there keeps it.",
            ),
            c(
                "Rotate",
                "Don't sit on a shielded node, it can't be touched for 45s. Never leave during the 30s assault, mount up and rotate fast.",
            ),
            c(
                "Ninja",
                "They're immune after 2 of the same CC, so start the cap on the first one.",
            ),
            c("Count", fourth),
        ],
        quick: vec![
            c(
                side.pick("Inc ST - need 2", "Inc Farm - need 2"),
                format!("Inc {home} - need 2 now"),
            ),
            c("Inc BS - need 2", "Inc BS - need 2 now"),
            c("Inc LM - need 2", "Inc LM - need 2 now"),
            c("BS expiring 10s", "BS expiring in 10s - all to BS"),
            c("LM shielded", "LM shielded - rotate to BS"),
            c("GM free - 1 cap", "GM is free - 1 go cap"),
            c("Stay to shield", "Stay on node till it shields"),
        ],
    }
}

fn build_messages(
    team: &Team,
    home: &str,
    home_long: &str,
    enemy: &str,
) -> (Callout, Vec<Callout>) {
    if team.is_empty() {
        return (
            c(
                "Open",
                format!(
                    "1 cap {home_long} and stay the full 30s till it shields. Rest go BS with 2-3 splitting to LM. Mid nodes open 4s after home."
                ),
            ),
            Vec::new(),
        );
    }

    let mut p = Picker::new(team);
    let sm = team.summary();

    // Optional ninja only with real stealth. No stealth means no ninja.
    let ninja = p.take_sure(|s| non_healer(s) && is_stealth(s), ninja_key);
    let capper = p
        .take_sure(dps, sitter_key)
        .or_else(|| p.take_sure(non_healer, sitter_key));
    let cap_lead = match capper {
        Some(ci) => format!("{} caps {home} and stays", one(team, ci)),
        None => format!("1 cap {home} and stay"),
    };
    let open_text = match ninja {
        Some(nj) => format!(
            "{cap_lead} the full 30s till it shields. {} stealths GM after spawn or grabs {enemy} if it's open.",
            one(team, nj)
        ),
        None if known_no_stealth(team) => format!(
            "{cap_lead} the full 30s till it shields, then call inc or rotate. No stealth, so skip GM and play BS and LM."
        ),
        None => format!(
            "{cap_lead} the full 30s till it shields, then call inc or join the closest fight."
        ),
    };
    let open = c("Open", open_text);

    let tank = p.take(is_tank, fc_key);
    let main_text = match sm.lean() {
        Lean::Melee => {
            "Rest of us hit BS together, then rotate LM. Melee stay off the LM cliff edge."
                .to_string()
        }
        Lean::Ranged => {
            "Rest of us take LM high ground first, then pressure BS from range.".to_string()
        }
        Lean::Mixed => {
            // LM: up to 3, knockbacks first, plus a healer when we have two.
            let mut lm = Vec::new();
            if team.healers().len() >= 2 {
                lm.extend(p.take(is_healer, escort_key));
            }
            lm.extend(p.take_n(2, |s| dps(s) && is_knocker(s), knock_key));
            while lm.len() < 3 {
                match p
                    .take(|s| s.role == crate::specs::Role::Ranged, knock_key)
                    .or_else(|| p.take(dps, knock_key))
                {
                    Some(i) => lm.push(i),
                    None => break,
                }
            }
            let tank_note = match tank {
                Some(t) => format!(" ({} anchor)", one(team, t)),
                None => String::new(),
            };
            if lm.is_empty() {
                format!("Rest of us go BS{tank_note}.")
            } else {
                let k = knockers(team, &lm);
                let more = 3usize.saturating_sub(lm.len()).min(MAX_TEAM - team.len());
                let who = match more {
                    0 => cap_first(&group(team, &lm)),
                    m => format!("{} and {m} more", cap_first(&group(team, &lm))),
                };
                let take = if lm.len() == 1 && more == 0 {
                    "takes"
                } else {
                    "take"
                };
                let lm_tail = if k.is_empty() && more > 0 {
                    ", anyone with a knock use the cliff before fears".to_string()
                } else if k.is_empty() {
                    ", stay off the cliff edge".to_string()
                } else if k.len() == lm.len() && more == 0 {
                    let kv = if lm.len() == 1 { "knocks" } else { "knock" };
                    format!(" and {kv} them off the cliff before anyone fears")
                } else {
                    let kv = if k.len() == 1 { "knocks" } else { "knock" };
                    format!(
                        ", {} {kv} them off the cliff before anyone fears",
                        group(team, &k)
                    )
                };
                format!("Rest of us go BS{tank_note}. {who} {take} LM{lm_tail}.")
            }
        }
    };
    let mut assignments = vec![c("Main", main_text)];

    // Msg 3 (Notes): Healers -> Enemy counter (1 cap: stealth > knocks) -> Grips.
    let mut notes = Vec::new();
    let h = team.healers();
    match known_healers(team) {
        Some(0) => notes.push(note(
            NotePriority::Healers,
            "No healer, don't take 1v1s and pop defensives early, hold nodes in pairs.",
        )),
        Some(1) => {
            let x = one(team, h[0]);
            notes.push(note(
                NotePriority::Healers,
                format!("{x} stays with the main fight, peel them first and play 3 nodes."),
            ));
        }
        Some(2) | None => {}
        Some(k) => notes.push(note(
            NotePriority::Healers,
            format!("We've got {k} healers, spread out so every fight has heals."),
        )),
    }
    if let Some(ec) = enemy_note_clause(Map::Ab, team) {
        notes.push(ec);
    }
    let others: Vec<usize> = (0..team.len()).filter(|&i| Some(i) != capper).collect();
    if let Some(g) = grip_clause(team, &others, None, Some("cappers off our nodes")) {
        notes.push(note(NotePriority::Support, g));
    }
    if let Some(n_co) = notes_callout(&notes) {
        assignments.push(n_co);
    }
    (open, assignments)
}
