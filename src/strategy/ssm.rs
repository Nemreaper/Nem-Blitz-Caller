//! Content file: Silvershard Mines (carts on 3 tracks: lava, mid, top).

use super::common::*;
use super::{Callout, Map, MapPlan, Side, c};
use crate::comp::{Lean, MAX_TEAM, Picker, Team, group, one};
use crate::specs::Spec;

pub fn plan(_side: Side, team: &Team) -> MapPlan {
    let (open, assignments) = build_messages(team);
    MapPlan {
        pregate: vec![
            open,
            c(
                "Rule",
                "Carts move for whoever has more bodies in the circle and only score while we hold them. Fight in the circle, not tunnels.",
            ),
        ],
        assignments,
        mid: vec![
            c(
                "Carts",
                "Push the cart closest to its depot first. After a wipe, move to the next cart instead of chasing a lost one. Flip switches our way.",
            ),
            c(
                "Circle",
                "Stay in the circle and don't die in it, deaths there give them bonus control. One cart from winning, all 8 go.",
            ),
        ],
        quick: vec![
            c("Lava won - 2 mid", "Lava won - 2 go to mid"),
            c("Flip switch", "Flip the switch toward us now"),
            c("Last cart - all 8", "Last cart - all 8 go"),
            c("Don't die circle", "Don't die in the circle"),
            c("Get in circle", "Get in the circle, not tunnels"),
            c("Cart lost - next", "Cart lost - move to the next one"),
        ],
    }
}

/// Off-cart mid DPS priority: mobile peelers/duelists go mid, Lava rot/cleave specs stay
/// on Lava unless needed, and Balance Druid stays on Lava whenever any alternate DPS exists.
fn mid_dps_key(s: &Spec) -> i32 {
    let lava_penalty = if s.is_balance_druid() {
        -100 // Balance Druid is premier Lava DPS; never pull off Lava if another DPS exists
    } else if s.is_ssm_lava_rot_cleave() {
        -25
    } else {
        0
    };
    knock_key(s) + n(s.mobility) * 2 + lava_penalty
}

fn build_messages(team: &Team) -> (Callout, Vec<Callout>) {
    if team.is_empty() {
        return (
            c(
                "Open",
                "Main group goes Lava (1 heal, 4 DPS), tank with 1 DPS and 1 heal go mid (2 DPS if no tank), nobody top.",
            ),
            Vec::new(),
        );
    }

    let mut p = Picker::new(team);
    let sm = team.summary();
    let h = team.healers();
    let full = team.len() == MAX_TEAM;

    // Pick tank first and send the tank to mid (tank + 1 DPS + 1 mobile healer);
    // without a tank, send 2 mobile DPS + 1 mobile healer to mid and anchor Lava.
    let tank = p.take(is_tank, fc_key);
    let mut mid = Vec::new();
    if h.len() >= 2 {
        mid.extend(p.take(is_healer, |s| n(s.mobility) * 3 + n(s.knock)));
    }
    if let Some(t) = tank {
        mid.push(t);
    }
    let want_mid_dps = if tank.is_some() { 1 } else { 2 };
    let mid_dps = p.take_n_sure(want_mid_dps, dps, mid_dps_key);
    mid.extend(mid_dps.iter().copied());

    let anchor_key = |s: &Spec| n(s.duel) * 3 + n(s.sitter) * 2 - n(s.stealth);
    let anchor = if tank.is_none() && full {
        p.peek(dps, anchor_key)
    } else {
        None
    };
    let anchor_note = match anchor {
        Some(a) => format!(" (no tank, {} anchor circle)", one(team, a)),
        None => String::new(),
    };
    let ranged_note = if sm.lean() == Lean::Ranged {
        ", ranged stay inside the edge"
    } else {
        ""
    };
    let open = c(
        "Open",
        format!("Main group takes Lava{anchor_note}{ranged_note}. Nobody top."),
    );

    let more = want_mid_dps
        .saturating_sub(mid_dps.len())
        .min(MAX_TEAM - team.len());
    let main_text = if !mid.is_empty() || more > 0 {
        let switch = mid
            .iter()
            .copied()
            .filter(|&i| dps(team.spec(i)))
            .max_by_key(|&i| {
                (
                    n(team.spec(i).stealth) + n(team.spec(i).mobility),
                    std::cmp::Reverse(i),
                )
            })
            .or_else(|| {
                mid.iter()
                    .copied()
                    .filter(|&i| !is_healer(team.spec(i)))
                    .max_by_key(|&i| {
                        (
                            n(team.spec(i).stealth) + n(team.spec(i).mobility),
                            std::cmp::Reverse(i),
                        )
                    })
            });
        let switch_tail = match switch {
            Some(s) => format!(" {} flips switches toward us.", one(team, s)),
            None => String::new(),
        };
        let who = match (mid.len(), more) {
            (_, 0) => cap_first(&group(team, &mid)),
            (0, m) => format!("{m} DPS"),
            (_, m) => format!("{} and {m} DPS", cap_first(&group(team, &mid))),
        };
        let single = mid.len() == 1 && more == 0;
        let take = if single { "takes" } else { "take" };
        let peel = if single { "peels" } else { "peel" };
        let heal_tail = if !full && h.len() < 2 {
            " Second healer joins mid if we get one."
        } else {
            ""
        };
        format!("{who} {take} mid cart and {peel}.{switch_tail}{heal_tail}")
    } else {
        "Win Lava first, then push the cart closest to its depot and flip switches our way."
            .to_string()
    };
    let mut assignments = vec![c("Main", main_text)];

    // Msg 3 (Notes): Healers -> Enemy counter (1 cap: knocks > stealth) -> Knocks -> Grips.
    let mut notes = Vec::new();
    match known_healers(team) {
        Some(0) => notes.push(note(
            NotePriority::Healers,
            "No healer, stay in the circle, pop defensives early, never fight in tunnels.",
        )),
        Some(1) => {
            let x = one(team, h[0]);
            notes.push(note(
                NotePriority::Healers,
                format!("{x} stays Lava, peel them first. Mid pair play safe and call for help."),
            ));
        }
        Some(2) | None => {}
        Some(k) => notes.push(note(
            NotePriority::Healers,
            format!("Split our {k} healers between Lava and mid, don't stack on one cart."),
        )),
    }
    if let Some(ec) = enemy_note_clause(Map::Ssm, team) {
        notes.push(ec);
    }
    let all: Vec<usize> = (0..team.len()).collect();
    let k = knockers(team, &all);
    if !k.is_empty() {
        let kv = if k.len() == 1 { "knocks" } else { "knock" };
        notes.push(note(
            NotePriority::MapUtility,
            format!(
                "{} {kv} them out of the circle before fears.",
                cap_first(&group(team, &k))
            ),
        ));
    }
    if let Some(g) = grip_clause(team, &all, None, Some("them out of our circle")) {
        notes.push(note(NotePriority::Support, g));
    }
    if let Some(n_co) = notes_callout(&notes) {
        assignments.push(n_co);
    }
    (open, assignments)
}
