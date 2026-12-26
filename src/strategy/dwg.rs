//! Content file: Deepwind Gorge (5 nodes, same cycle as AB, no carts).
//!
//! Alliance starts nearest Farm + Shrine; Horde starts nearest Quarry + Ruins.
//! Market is equidistant in the center.

use super::common::*;
use super::{Callout, Map, MapPlan, Side, c};
use crate::comp::{Lean, MAX_TEAM, Picker, Team, group, one};
use crate::specs::Class;

pub fn plan(side: Side, team: &Team) -> MapPlan {
    let (n1, n2) = side.pick(("Farm", "Shrine"), ("Quarry", "Ruins"));
    let near_pair = side.pick("Farm and Shrine", "Quarry and Ruins");
    let enemy_far = side.pick("Quarry or Ruins", "Farm or Shrine");
    let thin_heals = known_healers(team).is_some_and(|h| h <= 1);
    let fourth = if thin_heals {
        "Count their bodies before rotating. Our heals are thin, so hold 3 while even or ahead and skip the 4th."
    } else {
        "Count their bodies before rotating. When 2 of ours are shielded, push the 4th. It pays over 3x what 3 nodes do."
    };
    let (open, assignments) = build_messages(team, n1, n2, near_pair, enemy_far);
    MapPlan {
        pregate: vec![
            open,
            c(
                "Rule",
                "Same cycle as AB: 4s cast starts assault, hold 30s to cap, shields 45s, goes neutral, reopens 5s later.",
            ),
        ],
        assignments,
        mid: vec![
            c(
                "Timers",
                "Be back at expiring nodes 10-15s early. Never sit on a shielded node and never leave during the 30s assault.",
            ),
            c(
                "Pairs",
                "Rotate in pairs, never solo. Don't defend a side node before Market is ours, and hold contested nodes with 2.",
            ),
            c(
                "Ninja",
                "They're immune after 2 of the same CC, so start the cap on the first one.",
            ),
            c("Count", fourth),
        ],
        quick: vec![
            c("Inc Market - 2", "Inc Market - need 2 now"),
            c(
                side.pick("Inc Farm - 2", "Inc Quarry - 2"),
                format!("Inc {n1} - need 2 now"),
            ),
            c(
                side.pick("Inc Shrine - 2", "Inc Ruins - 2"),
                format!("Inc {n2} - need 2 now"),
            ),
            c("Market shielded", "Market shielded - pair to next node"),
            c("Node expiring", "Node expiring in 10s - go now"),
            c(
                side.pick("Ninja Quarry", "Ninja Farm"),
                format!("{enemy_far} is open - ninja it"),
            ),
            c("Rotate in pairs", "Rotate in pairs, not solo"),
        ],
    }
}

fn build_messages(
    team: &Team,
    n1: &str,
    n2: &str,
    near_pair: &str,
    enemy_far: &str,
) -> (Callout, Vec<Callout>) {
    if team.is_empty() {
        return (
            c(
                "Open",
                format!(
                    "1 each to {near_pair} for the full 30s, rest to Market. Stealth can hit {enemy_far} after Market. Never split 4 ways."
                ),
            ),
            Vec::new(),
        );
    }

    let mut p = Picker::new(team);
    let sm = team.summary();
    let full = team.len() == MAX_TEAM;

    let mut near = p.take_n_sure(2, |s| dps(s) && !is_stealth(s), sitter_key);
    if near.len() < 2 && full {
        near.extend(p.take_n(2 - near.len(), non_healer, sitter_key));
    }
    let near_more = 2usize.saturating_sub(near.len()).min(MAX_TEAM - team.len());

    let tank = p.take(is_tank, fc_key);
    let tank_note = match tank {
        Some(t) => format!(" ({} anchor)", one(team, t)),
        None => String::new(),
    };
    let open_text = match (near.len(), near_more) {
        (0, 0) => format!("Rest of us go Market{tank_note}."),
        (0, _) => format!(
            "2 solo defenders grab {near_pair} for the full 30s till it shields. Rest go Market{tank_note}."
        ),
        (2, _) => format!(
            "{} takes {n1}, {} takes {n2}, stay the full 30s till it shields then call inc. Rest of us go Market{tank_note}.",
            one(team, near[0]),
            one(team, near[1])
        ),
        (_, 0) => format!(
            "{} takes {n1} for the full 30s till it shields. Rest of us go Market{tank_note}.",
            cap_first(&group(team, &near))
        ),
        (_, _) => format!(
            "{} takes {n1} and 1 more takes {n2} for the full 30s till it shields. Rest go Market{tank_note}.",
            cap_first(&group(team, &near))
        ),
    };
    let open = c("Open", open_text);

    let mut market: Vec<usize> = tank.into_iter().collect();
    market.extend(p.rest());
    let ninja = market
        .iter()
        .copied()
        .filter(|&i| non_healer(team.spec(i)) && is_stealth(team.spec(i)))
        .max_by_key(|&i| (ninja_key(team.spec(i)), std::cmp::Reverse(i)));
    let melee_tail = if sm.lean() == Lean::Melee {
        " Stay grouped and rotate in pairs."
    } else {
        ""
    };
    let main_text = match ninja {
        Some(nj) => format!(
            "{} fights Market first, then stealths {enemy_far}.{melee_tail}",
            one(team, nj)
        ),
        None if known_no_stealth(team) => format!(
            "No stealth, so skip ninja and play 3 nodes: Market and {near_pair}.{melee_tail}"
        ),
        None => {
            if sm.lean() == Lean::Melee {
                "Win Market first, then stay grouped and rotate in pairs to hold 3 nodes."
                    .to_string()
            } else {
                "Win Market first, then rotate in pairs to hold 3 nodes.".to_string()
            }
        }
    };
    let mut assignments = vec![c("Main", main_text)];

    // Msg 3 (Notes): Healers -> Enemy counter (1 cap) -> Utility (DH sight) -> Support (Grips, Slow escort).
    let mut notes = Vec::new();
    let h = team.healers();
    match known_healers(team) {
        Some(0) => notes.push(note(
            NotePriority::Healers,
            "No healer, don't take 1v1s, move between nodes as a group.",
        )),
        Some(1) => {
            let x = one(team, h[0]);
            notes.push(note(
                NotePriority::Healers,
                format!("{x} stays with Market, peel them first. Side pairs play safe."),
            ));
        }
        Some(2) | None => {}
        Some(k) => notes.push(note(
            NotePriority::Healers,
            format!("All {k} healers start Market, then 1 rotates with the pair that leaves."),
        )),
    }
    if let Some(ec) = enemy_note_clause(Map::Dwg, team) {
        notes.push(ec);
    }
    let dh: Vec<usize> = team.slots_where(|s| s.class == Class::DemonHunter);
    if !dh.is_empty() {
        let uv = if dh.len() == 1 { "uses" } else { "use" };
        notes.push(note(
            NotePriority::MapUtility,
            format!(
                "{} {uv} Spectral Sight on our nodes.",
                cap_first(&group(team, &dh))
            ),
        ));
    }
    let others: Vec<usize> = (0..team.len()).filter(|&i| !near.contains(&i)).collect();
    if let Some(g) = grip_clause(team, &others, None, Some("cappers off our nodes")) {
        notes.push(note(NotePriority::Support, g));
    }
    if sm.healers > 0 {
        let slow: Vec<usize> = (0..team.len())
            .filter(|&i| {
                team.spec(i).mobility <= 1 && !near.contains(&i) && !is_healer(team.spec(i))
            })
            .collect();
        if !slow.is_empty() {
            let tv = if slow.len() == 1 { "travels" } else { "travel" };
            notes.push(note(
                NotePriority::Support,
                format!(
                    "{} {tv} with a healer between nodes.",
                    cap_first(&group(team, &slow))
                ),
            ));
        }
    }
    if let Some(n_co) = notes_callout(&notes) {
        assignments.push(n_co);
    }
    (open, assignments)
}
