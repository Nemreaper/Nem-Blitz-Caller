//! Content file: Battle for Gilneas (3 nodes, ownership is permanent until retaken).

use super::common::*;
use super::{Callout, Map, MapPlan, Side, c};
use crate::comp::{Lean, Picker, Team, one};
use crate::specs::Spec;

pub fn plan(side: Side, team: &Team) -> MapPlan {
    let home = side.pick("Lighthouse", "Mines");
    let home_short = side.pick("LH", "Mines");
    let enemy = side.pick("Mines", "LH");
    let (open, assignments) = build_messages(team, home, home_short, enemy);
    MapPlan {
        pregate: vec![
            open,
            c(
                "Rule",
                "2 bases wins. 4s cast starts the assault, hold 30s to cap and it stays ours till they take it back.",
            ),
        ],
        assignments,
        mid: vec![
            c(
                "Hold",
                "Once WW is ours, 2 sit each base and the rest float. If WW drops, regroup and retake fast or we lose.",
            ),
            c(
                "Count",
                format!(
                    "If fewer than 7 are at WW, someone's heading to {home_short}. Watch for stealth rune ninjas on home."
                ),
            ),
            c(
                "Ninja",
                "They're immune after 2 of the same CC, so start the cap on the first one.",
            ),
            c(
                "Routes",
                "Mount straight to WW and stay together. If they get there first, spin the flag until all 7 arrive.",
            ),
        ],
        quick: vec![
            c(
                side.pick("Inc LH - 1 stlth", "Inc Mines - 1 stlth"),
                format!("Inc {home_short} - 1 stealth"),
            ),
            c(
                side.pick("Inc LH - need 2", "Inc Mines - need 2"),
                format!("Inc {home_short} - need 2 now"),
            ),
            c("Inc WW - hold", "Inc WW - hold, help coming"),
            c("Retake WW", "WW lost - regroup and retake"),
            c("2 home, float", format!("2 on {home_short}, rest float")),
            c("No 3-cap - hold 2", "No 3-cap push - hold 2"),
        ],
    }
}

/// Home sitter: stealth or a pet class. The job is to survive and call.
fn home_key(s: &Spec) -> i32 {
    n(s.stealth) * 2 + n(s.sitter) * 2 + n(s.duel)
}

fn build_messages(
    team: &Team,
    home: &str,
    home_short: &str,
    enemy: &str,
) -> (Callout, Vec<Callout>) {
    if team.is_empty() {
        return (
            c(
                "Open",
                format!(
                    "1 hold {home} and call inc early. Rest go WW (spawns 4s after home). Don't ninja their home till WW is ours."
                ),
            ),
            Vec::new(),
        );
    }

    let mut p = Picker::new(team);
    let sitter = p
        .take_sure(dps, home_key)
        .or_else(|| p.take_sure(non_healer, home_key));
    let tank = p.take(is_tank, fc_key);
    let tank_note = match tank {
        Some(t) => format!(" ({} anchor)", one(team, t)),
        None => String::new(),
    };
    let sitter_lead = match sitter {
        Some(si) => format!("{} holds {home_short}", one(team, si)),
        None => format!("1 hold {home_short}"),
    };
    let open = c(
        "Open",
        format!(
            "{sitter_lead}, just survive and call inc with numbers. Everyone else straight to WW and win it{tank_note}."
        ),
    );

    let mut ww: Vec<usize> = tank.into_iter().collect();
    ww.extend(p.rest());
    let lean_tail = match team.summary().lean() {
        Lean::Ranged => " Ranged hold the high ground.",
        Lean::Melee => " Dive right in.",
        Lean::Mixed => "",
    };
    // A second real stealth player may hit their home, but only after WW is won.
    let ninja = ww
        .iter()
        .copied()
        .filter(|&i| non_healer(team.spec(i)) && is_stealth(team.spec(i)))
        .max_by_key(|&i| (ninja_key(team.spec(i)), std::cmp::Reverse(i)));
    let main_text = match ninja {
        Some(nj) => format!(
            "{} fights WW first, then stealths {enemy} once WW is ours if it's light.{lean_tail}",
            one(team, nj)
        ),
        None => format!(
            "Win WW first, then 2 sit each base and the rest float. Don't push a 3-cap.{lean_tail}"
        ),
    };
    let mut assignments = vec![c("Main", main_text)];

    // Msg 3 (Notes): Healers -> Enemy counter (1 cap) -> Grips.
    let mut notes = Vec::new();
    let h = team.healers();
    match known_healers(team) {
        Some(0) => notes.push(note(
            NotePriority::Healers,
            "No healer, fight WW as one pack and pop defensives early.",
        )),
        Some(1) => {
            let x = one(team, h[0]);
            notes.push(note(
                NotePriority::Healers,
                format!("{x} stays back at WW, peel them first and don't chase kills away."),
            ));
        }
        Some(2) | None => {}
        Some(k) => notes.push(note(
            NotePriority::Healers,
            format!("All {k} healers start WW, then 1 floats to whichever base gets hit."),
        )),
    }
    if let Some(ec) = enemy_note_clause(Map::Bfg, team) {
        notes.push(ec);
    }
    let others: Vec<usize> = (0..team.len()).filter(|&i| Some(i) != sitter).collect();
    if let Some(g) = grip_clause(team, &others, None, Some("cappers off our bases")) {
        notes.push(note(NotePriority::Support, g));
    }
    if let Some(n_co) = notes_callout(&notes) {
        assignments.push(n_co);
    }
    (open, assignments)
}
