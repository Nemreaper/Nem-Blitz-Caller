//! Content file: Deephaul Ravine (2 carts + mid crystal, first to 1500).
//!
//! Track and side names are UNVERIFIED in the brief, so calls say "our cart",
//! "their cart", "crystal" and "cap point".

use super::common::*;
use super::{c, Callout, Map, MapPlan, Side};
use crate::comp::{group, one, Lean, Picker, Team, MAX_TEAM};

pub fn plan(_side: Side, team: &Team) -> MapPlan {
    let (open, assignments) = build_messages(team);
    MapPlan {
        pregate: vec![
            open,
            c("Rule", "First to 1500. Carts only score while we control them. Crystal spawns mid and can cap at either high ground, take the safe one."),
        ],
        assignments,
        mid: vec![
            c("Carts", "Holding both carts beats crystal-only play. Keep at least 1 cart ours, a neutral cart gives nothing, and don't send all 8 mid."),
            c("Rails", "Keep an eye on crystal spawn for stealth grabs. Overhead carts are fast, just watch out for campers at the exits."),
        ],
        quick: vec![
            c("Crystal - go mid", "Crystal up - collapse mid"),
            c("Cap near point", "Carrier take the near cap"),
            c("Their cart free", "Their cart is free - 2 go"),
            c("Our cart neutral", "Our cart is neutral - 2 go"),
            c("Camp cart exit", "Camp their cart exit"),
            c("Peel carrier", "Peel our crystal carrier now"),
        ],
    }
}

fn build_messages(team: &Team) -> (Callout, Vec<Callout>) {
    if team.is_empty() {
        return (
            c(
                "Open",
                "Grab our cart on the way so it's not neutral, then fight mid for crystal. Once mid is won, 2 go flip their cart.",
            ),
            Vec::new(),
        );
    }

    let mut p = Picker::new(team);
    let sm = team.summary();
    let full = team.len() == MAX_TEAM;
    let unknown = MAX_TEAM - team.len();
    let more = |have: usize, want: usize, free: usize| want.saturating_sub(have).min(free);

    // The crystal carrier is picked first: fast carriers are scarce and sitters
    // are not, so a DH or Monk is never parked on our cart.
    let carrier = take_runner(&mut p, team);

    // Our cart: 2 durable sitters, not the tank (the tank fights mid).
    let cart = p.take_n_sure(2, dps, sitter_key);
    let cart_more = more(cart.len(), 2, unknown);
    let open_text = match (cart.len(), cart_more) {
        (0, 0) => "Keep our cart capped and call inc early. Rest of us fight mid for crystal.".to_string(),
        (0, m) => format!("{m} tanky DPS secure our cart and stay on it, call inc early. Rest of us fight mid for crystal."),
        (1, 0) => format!(
            "{} secures our cart and stays on it, call inc early. Rest of us fight mid for crystal.",
            cap_first(&group(team, &cart))
        ),
        (_, 0) => format!(
            "{} secure our cart and stay on it, call inc early. Rest of us fight mid for crystal.",
            cap_first(&group(team, &cart))
        ),
        (_, m) => format!(
            "{} and {m} more secure our cart and stay on it, call inc early. Rest of us fight mid for crystal.",
            cap_first(&group(team, &cart))
        ),
    };
    let open = c("Open", open_text);

    let mut mid: Vec<usize> = carrier.into_iter().collect();
    mid.extend(p.rest());
    let heavy_melee = sm.lean() == Lean::Melee;

    let crystal_lead = match carrier {
        Some(cr) if team.spec(cr).mobility >= 2 => format!(
            "{} carries crystal to the safer cap (hand it over if someone slower grabs it).",
            one(team, cr)
        ),
        Some(_) if full => "No fast carrier, so whoever grabs crystal walks to the nearer cap with the group.".to_string(),
        _ => "Fastest player carries crystal to the safer cap.".to_string(),
    };
    let flip_tail = if heavy_melee {
        " After mid is won, everyone push carts.".to_string()
    } else {
        let flip = p.take_n_sure(2, |s| !is_healer(s), |s| n(s.duel) + n(s.stealth) * 2 + n(s.mobility));
        let flip_more = more(flip.len(), 2, unknown - cart_more);
        match (flip.len(), flip_more) {
            (0, 0) => String::new(),
            (0, m) => format!(" Once mid is won, {m} of us go flip their cart."),
            (1, 0) => format!(" Once mid is won, {} goes flip their cart.", group(team, &flip)),
            (_, 0) => format!(" Once mid is won, {} go flip their cart.", group(team, &flip)),
            (_, m) => format!(" Once mid is won, {} and {m} more go flip their cart.", group(team, &flip)),
        }
    };
    let mut assignments = vec![c("Main", format!("{crystal_lead}{flip_tail}"))];

    // Msg 3 (Notes): Healers -> Enemy stealth -> Grips.
    let mut notes = Vec::new();
    let h = team.healers();
    match known_healers(team) {
        Some(0) => notes.push("No healer, pop defensives early and escort crystal as one group.".to_string()),
        Some(1) => {
            let x = one(team, h[0]);
            notes.push(format!("{x} stays mid on crystal, peel them first. Cart pair play safe."));
        }
        Some(2) | None => {}
        Some(k) => notes.push(format!("All {k} healers start mid, then 1 joins the pair on their cart.")),
    }
    if let Some(es) = enemy_stealth_clause(Map::Dhr, team) {
        notes.push(es);
    }
    // Grips come from the mid fight, not the pair holding our cart.
    let gripping: Vec<usize> = mid.iter().copied().filter(|&i| Some(i) != carrier).collect();
    if let Some(g) = grip_clause(team, &gripping, Some("our carrier"), Some("their carrier into us")) {
        notes.push(g);
    }
    if let Some(n_co) = notes_callout(&notes) {
        assignments.push(n_co);
    }
    (open, assignments)
}
