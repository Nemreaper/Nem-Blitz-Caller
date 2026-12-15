//! Content file: Silvershard Mines (carts on 3 tracks: lava, mid, top).

use super::common::*;
use super::{c, Callout, Map, MapPlan, Side};
use crate::comp::{group, one, Lean, Picker, Team, MAX_TEAM};
use crate::specs::Spec;

pub fn plan(_side: Side, team: &Team) -> MapPlan {
    let (open, assignments) = build_messages(team);
    MapPlan {
        pregate: vec![
            open,
            c("Rule", "Carts move for whoever has more bodies in the circle and only score while we hold them. Fight in the circle, not tunnels."),
        ],
        assignments,
        mid: vec![
            c("Carts", "Push the cart closest to its depot first. After a wipe, move to the next cart instead of chasing a lost one. Flip switches our way."),
            c("Circle", "Stay in the circle and don't die in it, deaths there give them bonus control. One cart from winning, all 8 go."),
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

fn build_messages(team: &Team) -> (Callout, Vec<Callout>) {
    if team.is_empty() {
        return (
            c(
                "Open",
                "Main group to Lava (tank, 1 heal, 3 DPS), 2 DPS and 1 heal to mid, nobody top. Win Lava every time, mid when we can.",
            ),
            Vec::new(),
        );
    }

    let mut p = Picker::new(team);
    let sm = team.summary();
    let h = team.healers();
    let full = team.len() == MAX_TEAM;

    // Mid: the most mobile healer plus 2 DPS who can peel. With one healer,
    // the healer stays with the main Lava fight instead.
    let mut mid = Vec::new();
    if h.len() >= 2 {
        mid.extend(p.take(is_healer, |s| n(s.mobility) * 3 + n(s.knock)));
    }
    let mid_dps = p.take_n_sure(2, dps, |s| knock_key(s) + n(s.mobility) * 2);
    mid.extend(mid_dps.iter().copied());

    let tank = p.take(is_tank, fc_key);
    let anchor_key = |s: &Spec| n(s.duel) * 3 + n(s.sitter) * 2 - n(s.stealth);
    let anchor = tank.or_else(|| if full { p.peek(dps, anchor_key) } else { None });
    let anchor_note = match (tank, anchor) {
        (Some(t), _) => format!(" ({} anchor circle)", one(team, t)),
        (None, Some(a)) => format!(" (no tank, {} anchor circle)", one(team, a)),
        _ => String::new(),
    };
    let ranged_note = if sm.lean() == Lean::Ranged { ", ranged stay inside the edge" } else { "" };
    let open = c("Open", format!("Main group takes Lava{anchor_note}{ranged_note}. Nobody top."));

    let more = 2usize.saturating_sub(mid_dps.len()).min(MAX_TEAM - team.len());
    let main_text = if !mid.is_empty() || more > 0 {
        let switch = mid
            .iter()
            .copied()
            .filter(|&i| !is_healer(team.spec(i)))
            .max_by_key(|&i| (n(team.spec(i).stealth) + n(team.spec(i).mobility), std::cmp::Reverse(i)));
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
        let heal_tail = if !full && h.len() < 2 { " Second healer joins mid if we get one." } else { "" };
        format!("{who} {take} mid cart and {peel}.{switch_tail}{heal_tail}")
    } else {
        "Win Lava first, then push the cart closest to its depot and flip switches our way.".to_string()
    };
    let mut assignments = vec![c("Main", main_text)];

    // Msg 3 (Notes): Healers -> Enemy knocks -> Knocks -> Grips.
    let mut notes = Vec::new();
    match known_healers(team) {
        Some(0) => notes.push("No healer, stay in the circle, pop defensives early, never fight in tunnels.".to_string()),
        Some(1) => {
            let x = one(team, h[0]);
            notes.push(format!("{x} stays Lava, peel them first. Mid pair play safe and call for help."));
        }
        Some(2) | None => {}
        Some(k) => notes.push(format!("Split our {k} healers between Lava and mid, don't stack on one cart.")),
    }
    if let Some(ek) = enemy_knocks_clause(Map::Ssm, team) {
        notes.push(ek);
    }
    let all: Vec<usize> = (0..team.len()).collect();
    let k = knockers(team, &all);
    if !k.is_empty() {
        let kv = if k.len() == 1 { "knocks" } else { "knock" };
        notes.push(format!("{} {kv} them out of the circle before fears.", cap_first(&group(team, &k))));
    }
    if let Some(g) = grip_clause(team, &all, None, Some("them out of our circle")) {
        notes.push(g);
    }
    if let Some(n_co) = notes_callout(&notes) {
        assignments.push(n_co);
    }
    (open, assignments)
}
