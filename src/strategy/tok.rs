//! Content file: Temple of Kotmogu (4 orbs; center pays most, killing blows score).

use super::common::*;
use super::{Callout, Map, MapPlan, Side, c};
use crate::comp::{MAX_TEAM, Picker, Team, group, one};
use crate::specs::{Class, Role, Spec};

pub fn plan(_side: Side, team: &Team) -> MapPlan {
    let (open, assignments) = build_messages(team);
    let has_paladin = !team.slots_where(|s| s.class == Class::Paladin).is_empty();
    let orbs_rule = if !has_paladin && team.len() < MAX_TEAM {
        "Carriers can't mount and take more damage and less healing over time. Bubble and BoP don't work on carriers."
    } else {
        "Carriers can't mount and take more damage and less healing over time."
    };
    MapPlan {
        pregate: vec![
            open,
            c(
                "Rule",
                "Carriers score more closer to center and killing blows score too. When a carrier dies, the orb resets to its spawn.",
            ),
            c("Orbs", orbs_rule),
        ],
        assignments,
        mid: vec![
            c(
                "Center",
                "Carriers stay center. When one of ours gets low, someone wait at their orb spawn to re-grab. Swap to high-stack enemy carriers, they melt.",
            ),
            c(
                "Saves",
                "Shield of Protection rune goes to a carrier. Don't pass orbs (10s exhaustion). Die on our side so we respawn together.",
            ),
        ],
        quick: vec![
            c("Kill high-stack", "Kill the high-stack carrier now"),
            c("Wait at spawn", "Our carrier low - wait at spawn"),
            c("2 orbs center", "2 orbs only - hold center"),
            c("2 near orbs", "Take 2 near orbs, then group"),
            c("Low - step out", "Low carrier - walk out of center"),
            c("Carriers center", "Carriers into the center"),
            c("Die our side", "Die on our side"),
        ],
    }
}

/// Orb order from the brief: ranged DPS, then healers, then melee, tanks last.
fn tier(s: &Spec) -> i32 {
    match s.role {
        Role::Ranged => 30,
        Role::Healer => 20,
        Role::Melee => 10,
        Role::Tank => 0,
    }
}

fn orb_key(s: &Spec) -> i32 {
    tier(s) + n(s.orb) * 2 + n(s.mobility) - n(s.stealth)
}

fn build_messages(team: &Team) -> (Callout, Vec<Callout>) {
    if team.is_empty() {
        return (
            c(
                "Open",
                "Take 2 near orbs, win the first fight, then hold 2-3 orbs in center (never 4). Ranged grab first, everyone be ready to pick up.",
            ),
            Vec::new(),
        );
    }

    let mut p = Picker::new(team);
    let h = team.healers();
    let thin_heals = known_healers(team).is_some_and(|k| k <= 1);
    let heavy_cleave = team.enemy_summary().is_rot_cleave();
    // Open with 2 near orbs (aligned with B14 and T4 rot/cleave); take a 3rd only after
    // winning the fight when heals aren't thin and enemy comp isn't heavy rot/cleave.
    let want = 2;
    let full = team.len() == MAX_TEAM;

    let mut carriers = Vec::new();
    let mut healers_left = h.len();
    while carriers.len() < want {
        let free_healer_ok = healers_left >= 2;
        let pick = p.take_if_sure(
            |s| !is_healer(s) || free_healer_ok,
            orb_key,
            want - carriers.len(),
        );
        match pick {
            Some(i) => {
                if is_healer(team.spec(i)) {
                    healers_left -= 1;
                }
                carriers.push(i);
            }
            None => break,
        }
    }
    if carriers.len() < want && full {
        carriers.extend(p.take_n(want - carriers.len(), any, orb_key));
    }
    let more = (want - carriers.len()).min(MAX_TEAM - team.len());
    let orb_cap = if thin_heals {
        "thin heals so only hold 2"
    } else if heavy_cleave {
        "heavy enemy cleave so only hold 2"
    } else {
        "2 near first, 3rd after we win fight, never 4"
    };
    let orb_lead = match (carriers.len(), more) {
        (0, _) => format!("2 ranged DPS grab near orbs and stand center ({orb_cap})."),
        (1, 0) => format!(
            "{} grabs a near orb and stands center ({orb_cap}).",
            cap_first(&group(team, &carriers))
        ),
        (_, 0) => format!(
            "{} grab near orbs and stand center ({orb_cap}).",
            cap_first(&group(team, &carriers))
        ),
        (_, m) => format!(
            "{} and {m} ranged grab near orbs and stand center ({orb_cap}).",
            cap_first(&group(team, &carriers))
        ),
    };

    // Re-grabber will hold an orb, so prefer DPS over the tank.
    let regrab_key = |s: &Spec| n(s.mobility) * 2 + n(s.orb) - n(s.stealth);
    let regrab = p.take_sure(dps, regrab_key).or_else(|| {
        if full {
            p.take(|s| !is_healer(s), regrab_key)
        } else {
            None
        }
    });
    let regrab_tail = match regrab {
        Some(r) => format!(
            " {} watches our lowest carrier's spawn for the re-grab.",
            one(team, r)
        ),
        None if !full => {
            " 1 fast DPS watches our lowest carrier's spawn for the re-grab.".to_string()
        }
        None => String::new(),
    };
    let open = c("Open", format!("{orb_lead}{regrab_tail}"));

    let free_healers: Vec<usize> = h
        .iter()
        .copied()
        .filter(|&i| !carriers.contains(&i))
        .collect();
    let main_text = if !free_healers.is_empty() {
        let keep = if free_healers.len() == 1 {
            "keeps"
        } else {
            "keep"
        };
        format!(
            "Rest of us burn their highest-stack carrier. {} {keep} carriers up, don't blow big CDs on a dead carrier.",
            cap_first(&group(team, &free_healers))
        )
    } else if known_healers(team) == Some(0) {
        "Rest of us burn their highest-stack carrier. No healer, so carriers kite the edge of center and pop defensives early.".to_string()
    } else {
        "Rest of us burn their highest-stack carrier. Healers keep carriers up, don't blow big CDs on a dead carrier.".to_string()
    };
    let mut assignments = vec![c("Main", main_text)];

    // Msg 3 (Notes): Enemy counter (1 cap: rot > sustain > stealth) -> Warlock gate -> Paladin BoP -> Grips.
    let mut notes = Vec::new();
    if let Some(ec) = enemy_note_clause(Map::Tok, team) {
        notes.push(ec);
    }
    let locks: Vec<usize> = team.slots_where(|s| s.class == Class::Warlock);
    if let Some(&l) = locks.first() {
        notes.push(note(
            NotePriority::MapUtility,
            format!(
                "{} drops a gate from center to upper for re-grabs.",
                one(team, l)
            ),
        ));
    }
    let pally: Vec<usize> = team.slots_where(|s| s.class == Class::Paladin);
    if !pally.is_empty() {
        notes.push(note(
            NotePriority::MapUtility,
            format!(
                "{} remember Bubble/BoP don't work on carriers, use BoP on non-carriers.",
                cap_first(&group(team, &pally))
            ),
        ));
    }
    let all: Vec<usize> = (0..team.len()).collect();
    if let Some(g) = grip_clause(
        team,
        &all,
        Some("low carriers"),
        Some("their top carrier into us"),
    ) {
        notes.push(note(NotePriority::Support, g));
    }
    if let Some(n_co) = notes_callout(&notes) {
        assignments.push(n_co);
    }
    (open, assignments)
}
