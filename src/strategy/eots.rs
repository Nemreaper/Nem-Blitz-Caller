//! Content file: Eye of the Storm (4 towers, all active since 12.0, plus the mid flag).
//!
//! "FR" means flag room on WSG/TP, so Fel Reaver Ruins is written "FRR" here.

use super::common::*;
use super::{Callout, Map, MapPlan, Side, c};
use crate::comp::{Lean, MAX_TEAM, Picker, Team, group, one};

pub fn plan(side: Side, team: &Team) -> MapPlan {
    let (t1, t2) = side.pick(("DR", "MT"), ("FRR", "BE"));
    let (e1, e2) = side.pick(("FRR", "BE"), ("DR", "MT"));
    let home = side.pick("DR and MT", "FRR and BE");
    let enemy = side.pick("FRR or BE", "DR or MT");
    let (open, assignments) = build_messages(team, t1, t2, home, enemy);
    MapPlan {
        pregate: vec![
            open,
            c(
                "Rule",
                "All 4 towers are live. Keep 1 on each home tower, stop anyone trying to cap, and call inc early.",
            ),
            c(
                "Flag",
                "Flag caps pay more for every tower we hold, way more at 4. Only cap at a tower we actually control.",
            ),
        ],
        assignments,
        mid: vec![
            c(
                "Tower rule",
                "3 towers wins if we also deny the flag. Hold the flag instead of capping at 1 tower, and never leave both home towers empty.",
            ),
            c(
                "Edges",
                "Save a leap or blink for knock-offs. Knock enemies before anyone fears or disorients them.",
            ),
            c(
                "Speed",
                "Bridges give a huge speed boost after the first 30s, use them to rotate between towers.",
            ),
        ],
        quick: vec![
            c(
                side.pick("Inc DR - need 2", "Inc FRR - need 2"),
                format!("Inc {t1} - need 2 now"),
            ),
            c(
                side.pick("Inc MT - need 2", "Inc BE - need 2"),
                format!("Inc {t2} - need 2 now"),
            ),
            c("3T - turtle flag", "3 towers - turtle and hold flag"),
            c("Hold flag", "Hold flag till we have 2 towers"),
            c("Cap flag now", "Cap flag now at our tower"),
            c(
                side.pick("FRR open - 2", "DR open - 2"),
                format!("{e1} is open - 2 go take it"),
            ),
            c("Knocks - hill", "Knocks at mid - fight on the hill"),
            c(
                side.pick("BE open - 2", "MT open - 2"),
                format!("{e2} is open - 2 go take it"),
            ),
        ],
    }
}

fn build_messages(
    team: &Team,
    t1: &str,
    t2: &str,
    home: &str,
    enemy: &str,
) -> (Callout, Vec<Callout>) {
    let thin_heals = known_healers(team).is_some_and(|h| h <= 1);
    if team.is_empty() {
        let open_text = if thin_heals {
            format!(
                "1 on each home tower ({home}), rest fight mid for flag then guard our 2 towers. Fight on tower hills, not open ground."
            )
        } else {
            format!(
                "1 on each home tower ({home}), rest fight mid for flag then push {enemy}. Fight on tower hills, not open ground."
            )
        };
        return (c("Open", open_text), Vec::new());
    }

    let mut p = Picker::new(team);
    let sm = team.summary();
    let full = team.len() == MAX_TEAM;

    // The FC is picked first: fast carriers are scarce and sitters are not.
    let fc = take_runner(&mut p, team);

    let mut holders = p.take_n_sure(2, |s| dps(s) && !is_stealth(s), sitter_key);
    if holders.len() < 2 && full {
        // Fill remaining tower slots with DPS (including stealth) before pulling a solo tank off mid.
        holders.extend(p.take_n(2 - holders.len(), dps, sitter_key));
    }
    if holders.len() < 2 && full {
        holders.extend(p.take_n(2 - holders.len(), non_healer, sitter_key));
    }
    let fc_who = match fc {
        Some(f) => one(team, f),
        None => "Fastest player".to_string(),
    };
    let open_text = match holders.as_slice() {
        [a, b] => format!(
            "{} holds {t1}, {} holds {t2} (guard it and call inc early). {fc_who} grabs flag at mid, cap only once we hold 2 towers.",
            one(team, *a),
            one(team, *b)
        ),
        [a] if full => format!(
            "{} holds {t1} (guard it and call inc early). {fc_who} grabs flag at mid, cap only once we hold 2 towers.",
            one(team, *a)
        ),
        [a] => format!(
            "{} holds {t1} and 1 more holds {t2} (call inc early). {fc_who} grabs flag at mid, cap only with 2 towers.",
            one(team, *a)
        ),
        _ => format!(
            "1 each on {t1} and {t2} (call inc early). {fc_who} grabs flag at mid, cap only once we hold 2 towers."
        ),
    };
    let open = c("Open", open_text);

    let rest = p.rest();
    let plan = if thin_heals {
        "Rest of us fight mid with our FC, then guard our 2 towers. Only push a 3rd if we wipe them.".to_string()
    } else {
        match sm.lean() {
            Lean::Ranged => {
                format!("Rest of us fight mid with our FC, then pressure {enemy} from range.")
            }
            Lean::Melee => {
                format!("Rest of us fight mid with our FC, then commit to {enemy} as one group.")
            }
            Lean::Mixed => format!("Rest of us fight mid with our FC, then push {enemy}."),
        }
    };
    let mut k = knockers(team, &rest);
    if thin_heals {
        // Keep a solo healer away from edges so Knocks and Healers never contradict each other.
        k.retain(|&i| team.spec(i).role != crate::specs::Role::Healer);
    }
    let knock_tail = if k.is_empty() {
        if full {
            " No knocks, so stay off mid edges and fight on tower hills.".to_string()
        } else {
            String::new()
        }
    } else {
        let ctrl = if k.len() == 1 { "controls" } else { "control" };
        format!(
            " {} {ctrl} mid and bridges, knock before fears.",
            cap_first(&group(team, &k))
        )
    };
    let main_text = if plan.len() + knock_tail.len() <= LINE_BUDGET {
        format!("{plan}{knock_tail}")
    } else {
        // Fallback for extreme 6+ unique long-named knocker comps so Msg 2 never splits.
        format!("{plan} Knockers control mid and bridges, knock before fears.")
    };
    let mut assignments = vec![c("Main", main_text)];

    // Msg 3 (Notes): Healers -> Enemy counter (1 cap: knocks > stealth > tank) -> Tank mid job -> Grips.
    let mut notes = Vec::new();
    let h = team.healers();
    match known_healers(team) {
        Some(0) => notes.push(note(
            NotePriority::Healers,
            "No healer, pop defensives early and fight only on tower hills.",
        )),
        Some(1) => {
            let x = one(team, h[0]);
            notes.push(note(
                NotePriority::Healers,
                format!("{x} stays mid away from edges, peel them first."),
            ));
        }
        Some(2) | None => {}
        Some(k) => notes.push(note(
            NotePriority::Healers,
            format!("All {k} healers play mid, spread out so one knock doesn't hit everyone."),
        )),
    }
    if let Some(ec) = enemy_note_clause(Map::Eots, team) {
        notes.push(ec);
    }
    if let Some(t) = rest.iter().copied().find(|&i| is_tank(team.spec(i))) {
        notes.push(note(
            NotePriority::MapUtility,
            format!("{} stays mid and stops their flag pickups.", one(team, t)),
        ));
    } else if let Some(t) = fc.filter(|&i| is_tank(team.spec(i))) {
        notes.push(note(
            NotePriority::MapUtility,
            format!(
                "{} stops their flag pickups at mid before capping.",
                one(team, t)
            ),
        ));
    }
    // Grips come from the mid group, not the tower holders.
    if let Some(g) = grip_clause(team, &rest, Some("our FC"), Some("EFC onto our side")) {
        notes.push(note(NotePriority::Support, g));
    }
    if let Some(n_co) = notes_callout(&notes) {
        assignments.push(n_co);
    }
    (open, assignments)
}
