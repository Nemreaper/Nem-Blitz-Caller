//! Strategy output types and per-map dispatch.
//!
//! Each map lives in its own content file and returns a [`MapPlan`]. This module
//! turns that into the four ordered sections the UI shows.

pub mod common;

mod ab;
mod bfg;
mod dhr;
mod dwg;
mod eots;
mod ssm;
mod tok;
mod tp;
mod wsg;

use crate::comp::Team;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, Default)]
pub enum Map {
    #[default]
    Ab,
    Bfg,
    Dhr,
    Dwg,
    Eots,
    Ssm,
    Tok,
    Tp,
    Wsg,
}

impl Map {
    pub const ALL: [Map; 9] = [
        Map::Ab,
        Map::Bfg,
        Map::Dhr,
        Map::Dwg,
        Map::Eots,
        Map::Ssm,
        Map::Tok,
        Map::Tp,
        Map::Wsg,
    ];

    pub fn code(self) -> &'static str {
        match self {
            Map::Ab => "AB",
            Map::Bfg => "BFG",
            Map::Dhr => "DHR",
            Map::Dwg => "DWG",
            Map::Eots => "EOTS",
            Map::Ssm => "SSM",
            Map::Tok => "TOK",
            Map::Tp => "TP",
            Map::Wsg => "WSG",
        }
    }

    /// Official WoW retail `instanceID`s for this map (matches `NemBlitzBridge.lua` `MAP_BY_ID`).
    pub fn instance_ids(self) -> &'static [u32] {
        match self {
            Map::Ab => &[529, 2107],
            Map::Bfg => &[761],
            Map::Dhr => &[2656],
            Map::Dwg => &[1105, 2245],
            Map::Eots => &[566, 968],
            Map::Ssm => &[727],
            Map::Tok => &[998],
            Map::Tp => &[726],
            Map::Wsg => &[489, 2106],
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Map::Ab => "Arathi Basin",
            Map::Bfg => "Battle for Gilneas",
            Map::Dhr => "Deephaul Ravine",
            Map::Dwg => "Deepwind Gorge",
            Map::Eots => "Eye of the Storm",
            Map::Ssm => "Silvershard Mines",
            Map::Tok => "Temple of Kotmogu",
            Map::Tp => "Twin Peaks",
            Map::Wsg => "Warsong Gulch",
        }
    }

    pub fn kind(self) -> &'static str {
        match self {
            Map::Ab => "5 nodes, 45s lock",
            Map::Bfg => "3 nodes, permanent",
            Map::Dhr => "2 carts + crystal",
            Map::Dwg => "5 nodes, 45s lock",
            Map::Eots => "4 towers + flag",
            Map::Ssm => "3 cart tracks",
            Map::Tok => "4 orbs",
            Map::Tp => "Flag capture, 12m",
            Map::Wsg => "Flag capture, 12m",
        }
    }

    /// Home-base labels for maps where Alliance vs. Horde changes callouts.
    pub fn side_labels(self) -> Option<(&'static str, &'static str)> {
        match self {
            Map::Ab => Some(("Alliance · ST", "Horde · Farm")),
            Map::Bfg => Some(("Alliance · LH", "Horde · Mines")),
            Map::Dwg => Some(("Alliance · Farm+Shrine", "Horde · Quarry+Ruins")),
            Map::Eots => Some(("Alliance · DR+MT", "Horde · FRR+BE")),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, Default)]
pub enum Side {
    #[default]
    Alliance,
    Horde,
}

impl Side {
    /// Picks the Alliance or Horde variant of a name.
    pub fn pick<T>(self, alliance: T, horde: T) -> T {
        match self {
            Side::Alliance => alliance,
            Side::Horde => horde,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Side::Alliance => "Alliance",
            Side::Horde => "Horde",
        }
    }
}

/// One logical chat message. `text` has no prefix; the splitter adds it.
#[derive(Clone, Debug)]
pub struct Callout {
    pub label: &'static str,
    pub text: String,
}

pub fn c(label: &'static str, text: impl Into<String>) -> Callout {
    Callout {
        label,
        text: text.into(),
    }
}

#[derive(Clone, Debug)]
pub struct Section {
    pub title: &'static str,
    /// Shown instead of cards when there is nothing to copy (never sent to chat).
    pub note: Option<&'static str>,
    pub callouts: Vec<Callout>,
}

/// What a map content file returns.
pub struct MapPlan {
    pub pregate: Vec<Callout>,
    pub assignments: Vec<Callout>,
    pub mid: Vec<Callout>,
    pub quick: Vec<Callout>,
}

pub const EMPTY_TEAM_HINT: &str = "Add your team on the left to get named role calls.";

pub fn generate(map: Map, side: Side, team: &Team) -> Vec<Section> {
    let plan = match map {
        Map::Ab => ab::plan(side, team),
        Map::Bfg => bfg::plan(side, team),
        Map::Dhr => dhr::plan(side, team),
        Map::Dwg => dwg::plan(side, team),
        Map::Eots => eots::plan(side, team),
        Map::Ssm => ssm::plan(side, team),
        Map::Tok => tok::plan(side, team),
        Map::Tp => tp::plan(side, team),
        Map::Wsg => wsg::plan(side, team),
    };
    let (note, assignments) = if team.is_empty() {
        (Some(EMPTY_TEAM_HINT), Vec::new())
    } else {
        (None, plan.assignments)
    };
    let (mut openers, mut rules): (Vec<Callout>, Vec<Callout>) = plan
        .pregate
        .into_iter()
        .partition(|co| co.label.eq_ignore_ascii_case("Open"));
    if openers.is_empty() {
        openers = std::mem::take(&mut rules);
    }
    let mut mid_and_rules = rules;
    mid_and_rules.extend(plan.mid);
    vec![
        Section {
            title: "Pre-gate",
            note: None,
            callouts: openers,
        },
        Section {
            title: "Assignments",
            note,
            callouts: assignments,
        },
        Section {
            title: "Rules & mid-game",
            note: None,
            callouts: mid_and_rules,
        },
        Section {
            title: "Quick calls",
            note: None,
            callouts: plan.quick,
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chat::{CHAT_LIMIT, Prefix, split};
    use crate::comp::MAX_TEAM;
    use crate::specs::{Role, SPEC_COUNT, SPECS};

    /// Small deterministic PRNG (xorshift) so the sample is stable across runs.
    struct Rng(u64);
    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }
        fn below(&mut self, n: usize) -> usize {
            (self.next() % n as u64) as usize
        }
    }

    fn ids_where(f: impl Fn(Role) -> bool) -> Vec<u8> {
        (0..SPEC_COUNT as u8)
            .filter(|&i| f(SPECS[i as usize].role))
            .collect()
    }

    fn sample_teams() -> Vec<Team> {
        let mut teams = vec![Team::new()];
        // Every spec alone, and every spec as a full 8-stack.
        for id in 0..SPEC_COUNT as u8 {
            teams.push(Team::from_ids(&[id]));
            teams.push(Team::from_ids(&[id; MAX_TEAM]));
        }
        let healers = ids_where(|r| r == Role::Healer);
        let tanks = ids_where(|r| r == Role::Tank);
        let dps = ids_where(Role::is_dps);
        let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
        let pick = |rng: &mut Rng, v: &[u8]| v[rng.below(v.len())];
        // Random partial and full teams.
        for _ in 0..1200 {
            let n = 1 + rng.below(MAX_TEAM);
            let ids: Vec<u8> = (0..n).map(|_| rng.below(SPEC_COUNT) as u8).collect();
            teams.push(Team::from_ids(&ids));
        }
        // Shaped comps: healer count 0-3, tank count 0-2, rest DPS.
        for h in 0..=3 {
            for t in 0..=2 {
                for _ in 0..60 {
                    let mut ids = Vec::new();
                    (0..h).for_each(|_| ids.push(pick(&mut rng, &healers)));
                    (0..t).for_each(|_| ids.push(pick(&mut rng, &tanks)));
                    while ids.len() < MAX_TEAM {
                        ids.push(pick(&mut rng, &dps));
                    }
                    // Shuffle so slot order varies.
                    for i in (1..ids.len()).rev() {
                        let j = rng.below(i + 1);
                        ids.swap(i, j);
                    }
                    teams.push(Team::from_ids(&ids));
                }
            }
        }
        // Stealth-heavy and no-stealth comps.
        for _ in 0..200 {
            let stealthy: Vec<u8> = (0..SPEC_COUNT as u8)
                .filter(|&i| SPECS[i as usize].stealth >= 2)
                .collect();
            let none: Vec<u8> = (0..SPEC_COUNT as u8)
                .filter(|&i| SPECS[i as usize].stealth == 0)
                .collect();
            let src = if rng.below(2) == 0 { &stealthy } else { &none };
            let n = 1 + rng.below(MAX_TEAM);
            let ids: Vec<u8> = (0..n).map(|_| pick(&mut rng, src)).collect();
            teams.push(Team::from_ids(&ids));
        }
        teams
    }

    #[test]
    fn sample_is_large_enough() {
        assert!(sample_teams().len() >= 2000, "{}", sample_teams().len());
    }

    #[test]
    fn every_line_fits_chat_rules() {
        let teams = sample_teams();
        let mut checked = 0usize;
        for map in Map::ALL {
            for side in [Side::Alliance, Side::Horde] {
                for team in &teams {
                    let sections = generate(map, side, team);
                    assert_eq!(sections.len(), 4);
                    for sec in &sections {
                        if sec.title != "Assignments" || !team.is_empty() {
                            assert!(
                                !sec.callouts.is_empty(),
                                "{map:?} {side:?} {} empty",
                                sec.title
                            );
                        }
                        for co in &sec.callouts {
                            for prefix in Prefix::ALL {
                                let lines = split(&co.text, prefix);
                                assert!(!lines.is_empty(), "{map:?} {:?} gave no lines", co.text);
                                for line in lines {
                                    checked += 1;
                                    assert!(
                                        line.len() <= CHAT_LIMIT,
                                        "{} bytes: {line}",
                                        line.len()
                                    );
                                    assert!(line.is_ascii(), "non-ASCII: {line}");
                                    assert!(!line.contains('|'), "pipe: {line}");
                                    let body = &line[prefix.as_str().len()..];
                                    assert!(!body.trim().is_empty(), "empty line");
                                    assert!(line.starts_with(prefix.as_str()));
                                }
                            }
                            // Authored text must already be clean, not rely on sanitize.
                            assert!(co.text.is_ascii() && !co.text.contains('|'), "{}", co.text);
                        }
                    }
                }
            }
        }
        assert!(checked > 100_000);
    }

    #[test]
    fn side_changes_home_names() {
        let t = Team::new();
        let text = |m, s| -> String {
            generate(m, s, &t)
                .iter()
                .flat_map(|x| x.callouts.iter().map(|c| c.text.clone()))
                .collect::<Vec<_>>()
                .join(" ")
        };
        assert!(text(Map::Ab, Side::Alliance).contains("Stables"));
        assert!(text(Map::Ab, Side::Horde).contains("Farm"));
        assert!(text(Map::Bfg, Side::Alliance).contains("Lighthouse"));
        assert!(text(Map::Bfg, Side::Horde).contains("Mines"));
        assert!(text(Map::Dwg, Side::Alliance).contains("Farm and Shrine"));
        assert!(text(Map::Dwg, Side::Horde).contains("Quarry and Ruins"));
        assert!(text(Map::Eots, Side::Alliance).contains("DR and MT"));
        // Fel Reaver is "FRR" on EOTS, because "FR" means flag room on the flag maps.
        assert!(text(Map::Eots, Side::Horde).contains("FRR and BE"));
    }

    fn id(short: &str) -> u8 {
        SPECS.iter().position(|s| s.short == short).unwrap() as u8
    }

    fn team_of(names: &[&str]) -> Team {
        Team::from_ids(&names.iter().map(|s| id(s)).collect::<Vec<_>>())
    }

    fn opener_texts(map: Map, team: &Team) -> Vec<Callout> {
        let secs = generate(map, Side::Alliance, team);
        let mut out = secs[0].callouts.clone();
        out.extend(secs[1].callouts.clone());
        out
    }

    fn assignment_texts(map: Map, team: &Team) -> Vec<Callout> {
        generate(map, Side::Alliance, team)[1].callouts.clone()
    }

    const STANDARD: [&str; 8] = [
        "Resto Druid",
        "Disc Priest",
        "Prot Warrior",
        "Sub Rogue",
        "Frost Mage",
        "Frost Mage",
        "Ele Shaman",
        "Arms Warrior",
    ];
    const NO_TANK_NO_STEALTH: [&str; 8] = [
        "Holy Pally",
        "MW Monk",
        "BM Hunter",
        "Fire Mage",
        "Havoc DH",
        "Ret Pally",
        "Aff Lock",
        "WW Monk",
    ];
    const ONE_HEALER: [&str; 8] = [
        "Pres Evoker",
        "Guardian Druid",
        "Sin Rogue",
        "Arms Warrior",
        "Balance Druid",
        "Unholy DK",
        "MM Hunter",
        "Destro Lock",
    ];
    const NO_HEALER: [&str; 8] = [
        "Blood DK",
        "Sub Rogue",
        "Arms Warrior",
        "Ret Pally",
        "Frost Mage",
        "Ele Shaman",
        "BM Hunter",
        "Havoc DH",
    ];

    #[test]
    fn tank_carries_and_no_empowered_carrier() {
        let team = team_of(&STANDARD);
        for map in [Map::Wsg, Map::Tp] {
            let ops = opener_texts(map, &team);
            let open = ops.iter().find(|c| c.label == "Open").expect("Open line");
            assert!(
                open.text
                    .starts_with("Prot Warrior is FC (tank match so no carrier buff"),
                "{}",
                open.text
            );
            assert!(ops.iter().all(|c| !c.text.contains("carrier buff is up")));
        }
    }

    #[test]
    fn no_tank_gives_non_tank_carrier_and_buff() {
        // NO_TANK_NO_STEALTH has 2 healers including MW Monk: MW beats WW on the 18-point tie (B2).
        let team = team_of(&NO_TANK_NO_STEALTH);
        for map in [Map::Wsg, Map::Tp] {
            let ops = opener_texts(map, &team);
            let open = ops.iter().find(|c| c.label == "Open").expect("Open line");
            assert!(
                open.text
                    .starts_with("MW Monk is FC (carrier buff is up), call your route for escort."),
                "{}",
                open.text
            );
            assert!(
                !open.text.contains("no mobile DPS"),
                "chosen mobile healer FC must not say no mobile DPS: {}",
                open.text
            );
            let notes = ops.iter().find(|c| c.label == "Notes").expect("Notes line");
            assert!(
                notes.text.contains("Offense has no heals"),
                "{}",
                notes.text
            );
        }
        // Without a mobile FC healer (Holy Pally + Disc Priest), the best mobile DPS carries.
        let dps_fc_team = team_of(&[
            "Holy Pally",
            "Disc Priest",
            "BM Hunter",
            "Fire Mage",
            "Havoc DH",
            "Ret Pally",
            "Aff Lock",
            "WW Monk",
        ]);
        for map in [Map::Wsg, Map::Tp] {
            let ops = opener_texts(map, &dps_fc_team);
            let open = ops.iter().find(|c| c.label == "Open").expect("Open line");
            let fc_name = open.text.split(" is FC").next().unwrap();
            let s = SPECS
                .iter()
                .find(|s| s.short == fc_name)
                .expect("FC is one named spec");
            assert_eq!(s.short, "WW Monk");
            assert_ne!(s.role, Role::Tank);
            assert_ne!(s.role, Role::Healer);
            assert!(open.text.contains("carrier buff is up"), "{}", open.text);
        }
    }

    #[test]
    fn healer_count_changes_wording() {
        let two = team_of(&STANDARD);
        let one = team_of(&ONE_HEALER);
        let zero = team_of(&NO_HEALER);
        for map in Map::ALL {
            let join = |t: &Team| {
                opener_texts(map, t)
                    .iter()
                    .map(|c| c.text.clone())
                    .collect::<Vec<_>>()
                    .join(" ")
            };
            let z = join(&zero);
            assert!(z.contains("No healer,"), "{map:?} zero healers: {z}");
            let o = join(&one);
            assert!(
                o.contains("peel them first")
                    || o.contains("stays on FC")
                    || o.contains("thin heals so only hold 2"),
                "{map:?} one healer: {o}"
            );
            let t = join(&two);
            assert!(
                !t.contains("No healer,")
                    && !t.contains("peel them first")
                    && !t.contains("thin heals"),
                "{map:?} two healers: {t}"
            );
        }
    }

    /// A partial team may still be missing its second healer, tank or stealth player,
    /// so the missing-role fallbacks must not fire yet.
    #[test]
    fn partial_team_does_not_assume_missing_roles() {
        let team = team_of(&["Sub Rogue", "Sub Rogue", "Resto Druid"]);
        for map in Map::ALL {
            let all = opener_texts(map, &team)
                .iter()
                .map(|c| c.text.clone())
                .collect::<Vec<_>>()
                .join(" ");
            for bad in [
                "No healer,",
                "No stealth,",
                "No knocks,",
                "thin heals",
                "no mobile DPS",
                "FC runs solo",
                "No fast carrier",
            ] {
                assert!(
                    !all.contains(bad),
                    "{map:?} partial team says {bad:?}: {all}"
                );
            }
        }
    }

    #[test]
    fn quick_calls_are_short() {
        for map in Map::ALL {
            for side in [Side::Alliance, Side::Horde] {
                for co in &generate(map, side, &Team::new())[3].callouts {
                    assert!(
                        co.text.len() < 60,
                        "{map:?} quick call too long: {}",
                        co.text
                    );
                    let words = co.text.split_whitespace().filter(|w| *w != "-").count();
                    assert!(
                        (3..=8).contains(&words),
                        "{map:?} quick call has {words} words: {}",
                        co.text
                    );
                }
            }
        }
    }

    /// Leap of Faith and Rescue move allies only: a Priest must never be told to pull an enemy.
    #[test]
    fn ally_grip_never_pulls_enemies() {
        let team = team_of(&[
            "Disc Priest",
            "Resto Shaman",
            "Arms Warrior",
            "Sub Rogue",
            "Frost Mage",
            "Ret Pally",
            "BM Hunter",
            "Havoc DH",
        ]);
        let grippers: Vec<_> = team.slots_where(|s| s.grip_ally || s.grip_enemy);
        assert_eq!(grippers.len(), 1);
        for map in Map::ALL {
            for side in [Side::Alliance, Side::Horde] {
                for sec in generate(map, side, &team) {
                    for co in &sec.callouts {
                        for sentence in co.text.split(". ") {
                            if !sentence.contains("Disc Priest") {
                                continue;
                            }
                            let lower = sentence.to_ascii_lowercase();
                            if lower.contains("pull") || lower.contains("grip") {
                                for bad in ["efc", "enemy", "enemies", "their", "capper"] {
                                    assert!(!lower.contains(bad), "{map:?}: {sentence}");
                                }
                            }
                        }
                    }
                }
            }
        }
        // And the Death Knight side: enemy grips never "pull our FC".
        let dk = team_of(&["Frost DK", "Holy Priest", "Havoc DH"]);
        let a = assignment_texts(Map::Wsg, &dk);
        let notes = a.iter().find(|c| c.label == "Notes").unwrap();
        assert!(
            notes.text.contains("Holy Priest pulls our FC out")
                && notes.text.contains("Frost DK grips EFC into us"),
            "{}",
            notes.text
        );
    }

    /// Wording standard: zero leading ALL-CAPS TAG: prefixes, zero shouty caps words,
    /// zero uncontracted tells ("do not", "does not", "cannot", " + "), at most one "!",
    /// and every callout fits one chat line with any prefix.
    #[test]
    fn wording_standard() {
        const ABBR: [&str; 33] = [
            "FC", "EFC", "BS", "LM", "GM", "ST", "WW", "LH", "DR", "MT", "FR", "FRR", "BE", "GY",
            "BGs", "HP", "DPS", "DH", "DK", "MW", "BM", "MM", "AB", "BFG", "DWG", "EOTS", "SSM",
            "TOK", "TP", "WSG", "DHR", "BoP", "CDs",
        ];
        let teams = sample_teams();
        for map in Map::ALL {
            for side in [Side::Alliance, Side::Horde] {
                for team in &teams {
                    for sec in generate(map, side, team) {
                        for co in &sec.callouts {
                            let t = &co.text;
                            assert!(
                                t.len() + 4 <= CHAT_LIMIT,
                                "{map:?} needs a split ({} bytes): {t}",
                                t.len()
                            );
                            assert!(t.matches('!').count() <= 1, "{t}");
                            if let Some((tag, _)) = t.split_once(':') {
                                let all_caps_tag = tag.chars().any(|ch| ch.is_ascii_uppercase())
                                    && tag.chars().all(|ch| {
                                        ch.is_ascii_uppercase()
                                            || ch.is_ascii_digit()
                                            || " +-".contains(ch)
                                    });
                                assert!(!all_caps_tag, "{map:?} has ALL-CAPS TAG prefix: {t}");
                            }
                            let lower = t.to_ascii_lowercase();
                            for bad in ["do not", "does not", "cannot"] {
                                assert!(
                                    !lower.contains(bad),
                                    "{map:?} has uncontracted {bad:?}: {t}"
                                );
                            }
                            assert!(!t.contains(" + "), "{map:?} has ' + ' joiner: {t}");
                            let shouty = t
                                .split(|ch: char| !ch.is_ascii_alphanumeric())
                                .filter(|w| {
                                    w.len() >= 3
                                        && w.chars().all(|ch| ch.is_ascii_uppercase())
                                        && !ABBR.contains(w)
                                })
                                .count();
                            assert_eq!(shouty, 0, "{map:?} has shouty caps word: {t}");
                        }
                    }
                }
            }
        }
    }

    fn all_texts(map: Map, team: &Team) -> Vec<Callout> {
        generate(map, Side::Alliance, team)
            .into_iter()
            .flat_map(|s| s.callouts)
            .collect()
    }

    /// Knock lines speak to the team about fears, never tell a named knocker
    /// (an Ele Shaman or Evoker, say) to fear. Mages, Hunters, and Enh/Resto
    /// Shamans have no cliff knockback in Midnight 12.1.7 and must never be
    /// named as cliff knockers.
    #[test]
    fn knock_lines_never_tell_a_spec_to_fear() {
        for team in sample_teams() {
            for map in Map::ALL {
                for co in all_texts(map, &team) {
                    assert!(!co.text.contains("then fear"), "{map:?}: {}", co.text);
                }
            }
        }
        // True knocker goes to LM and gets the knock-first wording.
        let with_knocker = team_of(&[
            "Resto Druid",
            "Disc Priest",
            "Prot Warrior",
            "Sub Rogue",
            "BM Hunter",
            "Dev Evoker",
            "Ele Shaman",
            "Arms Warrior",
        ]);
        let lm_k = assignment_texts(Map::Ab, &with_knocker)
            .into_iter()
            .find(|c| c.label == "Main")
            .unwrap();
        assert!(
            lm_k.text
                .contains("knocks them off the cliff before anyone fears"),
            "{}",
            lm_k.text
        );

        // Mages, Hunters, and Enh/Resto Shamans are never called out as cliff knockers.
        let no_knocks = team_of(&[
            "Resto Shaman",
            "Disc Priest",
            "Arcane Mage",
            "Fire Mage",
            "Frost Mage",
            "BM Hunter",
            "MM Hunter",
            "Enh Shaman",
        ]);
        let eots = assignment_texts(Map::Eots, &no_knocks);
        assert!(
            eots.iter()
                .any(|c| c.text.contains("No knocks, so stay off mid edges")),
            "{eots:?}"
        );
        let lm_std = assignment_texts(Map::Ab, &team_of(&STANDARD))
            .into_iter()
            .find(|c| c.label == "Main")
            .unwrap();
        assert!(
            lm_std.text.contains("stay off the cliff edge"),
            "{}",
            lm_std.text
        );
    }

    /// The EOTS FC is never told to cap at one tower: that pays the least.
    #[test]
    fn eots_fc_waits_for_two_towers() {
        for names in [&STANDARD[..], &ONE_HEALER[..], &NO_HEALER[..]] {
            let ops = opener_texts(Map::Eots, &team_of(names));
            let open = ops.iter().find(|c| c.label == "Open").unwrap();
            assert!(
                open.text.contains("cap only once we hold 2 towers")
                    && !open.text.contains("nearest held tower"),
                "{}",
                open.text
            );
        }
        let pre = &generate(Map::Eots, Side::Alliance, &Team::new())[0].callouts;
        assert!(
            pre.iter().all(|c| !c.text.contains("75, 85")),
            "Blitz flag values are unverified"
        );
    }

    /// Grips come from players in the fight, not from a tower holder or the cart pair.
    #[test]
    fn grips_skip_players_on_other_jobs() {
        let team = team_of(&ONE_HEALER);
        let eots = opener_texts(Map::Eots, &team);
        assert!(
            eots.iter()
                .find(|c| c.label == "Open")
                .unwrap()
                .text
                .contains("Unholy DK holds")
        );
        assert!(
            eots.iter()
                .filter(|c| c.label == "Notes")
                .all(|c| !c.text.contains("Unholy DK"))
        );
        let dhr = opener_texts(Map::Dhr, &team);
        assert!(
            dhr.iter()
                .find(|c| c.label == "Open")
                .unwrap()
                .text
                .contains("Unholy DK")
        );
        assert!(
            dhr.iter()
                .filter(|c| c.label == "Notes")
                .all(|c| !c.text.contains("Unholy DK"))
        );
    }

    /// With few players entered, a Rogue is never named for a job most fillers would
    /// do better (carrier, holder, sitter), and missing-player claims never fire.
    #[test]
    fn partial_teams_do_not_hand_jobs_to_poor_fits() {
        for names in [
            &["Sub Rogue"][..],
            &["Sub Rogue", "Sub Rogue", "Resto Druid"][..],
        ] {
            let team = team_of(names);
            for map in Map::ALL {
                let open = &generate(map, Side::Alliance, &team)[0].callouts[0].text;
                if !matches!(map, Map::Ab | Map::Bfg) {
                    assert!(!open.contains("Sub Rogue"), "{map:?} {names:?}: {open}");
                }
            }
        }
        let healer = team_of(&["Resto Druid"]);
        for map in Map::ALL {
            for co in opener_texts(map, &healer) {
                for bad in ["no mobile DPS", "FC runs solo", "No fast carrier"] {
                    assert!(!co.text.contains(bad), "{map:?}: {}", co.text);
                }
            }
        }
    }

    /// One named player gets a singular verb: "Frost Mage takes", never "Frost Mage take".
    #[test]
    fn single_names_get_singular_verbs() {
        for id in 0..SPEC_COUNT as u8 {
            let team = Team::from_ids(&[id]);
            let short = SPECS[id as usize].short;
            for map in Map::ALL {
                for co in all_texts(map, &team) {
                    for v in ["take", "secure", "carry", "fight", "go", "focus", "kill"] {
                        let bad = format!("{short} {v} ");
                        assert!(!co.text.contains(&bad), "{map:?}: {}", co.text);
                    }
                }
            }
        }
    }

    /// The most mobile player runs the EOTS flag and the DHR crystal instead of
    /// being parked on a tower or our cart first.
    #[test]
    fn carriers_are_picked_before_sitters() {
        let team = team_of(&[
            "Resto Druid",
            "Disc Priest",
            "Sub Rogue",
            "Frost Mage",
            "Frost Mage",
            "Ele Shaman",
            "Havoc DH",
            "Arms Warrior",
        ]);
        let eots = opener_texts(Map::Eots, &team);
        assert!(
            eots.iter()
                .any(|c| c.text.contains("Havoc DH grabs flag at mid")),
            "{eots:?}"
        );
        let dhr = opener_texts(Map::Dhr, &team);
        assert!(
            dhr.iter()
                .any(|c| c.text.starts_with("Havoc DH carries crystal")),
            "{dhr:?}"
        );
    }

    /// With no tank on SSM, a Rogue does not anchor the cart circle over a durable melee.
    #[test]
    fn ssm_anchor_prefers_durable_over_stealth() {
        let team = team_of(&[
            "Resto Druid",
            "Holy Priest",
            "Sub Rogue",
            "Sin Rogue",
            "Frost Mage",
            "Arms Warrior",
            "Ret Pally",
            "BM Hunter",
        ]);
        let open = opener_texts(Map::Ssm, &team)
            .into_iter()
            .find(|c| c.label == "Open")
            .unwrap();
        assert!(
            open.text.contains("no tank, Ret Pally anchor circle"),
            "{}",
            open.text
        );
    }

    const ROGUE_HAVOC: [&str; 8] = [
        "Resto Druid",
        "Disc Priest",
        "Prot Warrior",
        "Sub Rogue",
        "Frost Mage",
        "Havoc DH",
        "Ele Shaman",
        "Arms Warrior",
    ];

    /// The flag-map defender fights mid first and is never parked in the flag room
    /// from the gate, and is not also named as FC or escort.
    #[test]
    fn flag_defender_fights_mid_first() {
        for names in [
            &ROGUE_HAVOC[..],
            &[
                "Resto Druid",
                "Holy Priest",
                "Sub Rogue",
                "Sin Rogue",
                "Frost Mage",
                "Arms Warrior",
                "Ret Pally",
                "BM Hunter",
            ][..],
        ] {
            let team = team_of(names);
            for map in [Map::Wsg, Map::Tp] {
                for co in all_texts(map, &team) {
                    let lower = co.text.to_ascii_lowercase();
                    for bad in [
                        "flag room",
                        "stop the pickup",
                        "stops the pickup",
                        "stays near",
                        "stays home",
                    ] {
                        assert!(!lower.contains(bad), "{map:?}: {}", co.text);
                    }
                }
                let ops = opener_texts(map, &team);
                let open = ops.iter().find(|c| c.label == "Open").expect("Open line");
                let main = ops.iter().find(|c| c.label == "Main").expect("Main line");
                let who = main
                    .text
                    .split(". ")
                    .nth(1)
                    .unwrap()
                    .split(" fights")
                    .next()
                    .unwrap();
                assert!(
                    main.text
                        .contains("fights mid first, then drops back to catch EFC on the way out"),
                    "{}",
                    main.text
                );
                assert!(
                    !open.text.contains(who),
                    "{map:?} defender {who} also in Open: {}",
                    open.text
                );
            }
        }
    }

    fn carrier_name(map: Map, team: &Team) -> String {
        let ops = opener_texts(map, team);
        match map {
            Map::Eots => {
                let open = ops.iter().find(|c| c.label == "Open").expect("Open line");
                open.text
                    .split(". ")
                    .nth(1)
                    .expect("FC sentence")
                    .split(" grabs flag at mid")
                    .next()
                    .unwrap()
                    .to_string()
            }
            Map::Dhr => {
                let main = ops.iter().find(|c| c.label == "Main").expect("Main line");
                main.text
                    .split(" carries crystal")
                    .next()
                    .unwrap()
                    .to_string()
            }
            _ => {
                let open = ops.iter().find(|c| c.label == "Open").expect("Open line");
                open.text.split(" is FC").next().unwrap().to_string()
            }
        }
    }

    /// EOTS and DHR carriers: mobility leads, durability breaks ties.
    #[test]
    fn runner_carrier_prefers_mobility() {
        let fast = team_of(&ROGUE_HAVOC);
        let guardian = team_of(&[
            "Resto Druid",
            "Disc Priest",
            "Guardian Druid",
            "Frost Mage",
            "Ele Shaman",
            "Arms Warrior",
            "Ret Pally",
            "Aff Lock",
        ]);
        let brew = team_of(&[
            "Holy Priest",
            "Resto Shaman",
            "Brew Monk",
            "Havoc DH",
            "Frost Mage",
            "Arms Warrior",
            "Ret Pally",
            "Aff Lock",
        ]);
        let blood_ww = team_of(&[
            "Holy Priest",
            "Resto Shaman",
            "Blood DK",
            "WW Monk",
            "Frost Mage",
            "Arms Warrior",
            "Ret Pally",
            "Aff Lock",
        ]);
        for map in [Map::Eots, Map::Dhr] {
            assert_eq!(carrier_name(map, &fast), "Havoc DH", "{map:?}");
            assert_eq!(carrier_name(map, &guardian), "Guardian Druid", "{map:?}");
            assert_eq!(carrier_name(map, &brew), "Brew Monk", "{map:?}");
            assert_eq!(carrier_name(map, &blood_ww), "WW Monk", "{map:?}");
        }
        // A healer carries only when no non-healer has mobility 2+.
        let slow = team_of(&[
            "Resto Druid",
            "Holy Pally",
            "Blood DK",
            "Ret Pally",
            "Ele Shaman",
            "Aff Lock",
            "Demo Lock",
            "Unholy DK",
        ]);
        assert_eq!(carrier_name(Map::Eots, &slow), "Resto Druid");
        assert_eq!(carrier_name(Map::Dhr, &slow), "Resto Druid");
        let mage = team_of(&[
            "Resto Druid",
            "Holy Pally",
            "Blood DK",
            "Ret Pally",
            "Frost Mage",
            "Aff Lock",
            "Demo Lock",
            "Unholy DK",
        ]);
        assert_eq!(carrier_name(Map::Eots, &mage), "Frost Mage");
    }

    /// WSG and TP still hand the flag to the tank when the team has one.
    #[test]
    fn flag_maps_keep_tank_carrier() {
        for names in [
            &ROGUE_HAVOC[..],
            &STANDARD[..],
            &[
                "Holy Priest",
                "Resto Shaman",
                "Blood DK",
                "WW Monk",
                "Havoc DH",
                "Arms Warrior",
                "Ret Pally",
                "Aff Lock",
            ][..],
        ] {
            let team = team_of(names);
            let tank = names
                .iter()
                .find(|n| SPECS[id(n) as usize].role == Role::Tank)
                .unwrap();
            for map in [Map::Wsg, Map::Tp] {
                assert_eq!(carrier_name(map, &team), *tank, "{map:?}");
            }
        }
    }

    #[test]
    fn enemy_intel_adds_counter_warnings() {
        let mut both = team_of(&STANDARD);
        both.enemy_stealth = 2;
        both.enemy_knocks = 3;
        // 1-enemy-clause-per-map cap: EOTS prioritizes knocks over stealth (brief 4.3: T2 > T1).
        let eots_both = assignment_texts(Map::Eots, &both);
        let notes = eots_both
            .iter()
            .find(|c| c.label == "Notes")
            .expect("EOTS Notes");
        assert!(
            notes.text.contains("3 knocks") && !notes.text.contains("2 stealth"),
            "{}",
            notes.text
        );

        // With only stealth >= 2, EOTS emits the stealth warning.
        let mut stealth_only = team_of(&STANDARD);
        stealth_only.enemy_stealth = 2;
        let eots_stealth = assignment_texts(Map::Eots, &stealth_only);
        let notes_s = eots_stealth
            .iter()
            .find(|c| c.label == "Notes")
            .expect("EOTS stealth Notes");
        assert!(notes_s.text.contains("2 stealth"), "{}", notes_s.text);

        // TOK (B8): emits stealth warning when enemy_stealth >= 2, and never knocks.
        let tok = assignment_texts(Map::Tok, &both);
        let tok_notes = tok.iter().find(|c| c.label == "Notes").expect("TOK Notes");
        assert!(
            tok_notes.text.contains("2 stealth") && !tok_notes.text.contains("3 knocks"),
            "{}",
            tok_notes.text
        );
    }

    /// Strict ceiling test: across ALL 9 maps x both sides x worst-case comps (empty, partial,
    /// longest spec names, 16-char bridge names, 0/1/2/3+ healers, all leans, tank/no-tank,
    /// Warlock+Paladin+DH+grips+knocks, enemy_stealth=3, enemy_knocks=3):
    /// - Total split lines across Section[0] + Section[1] with `/bg ` is ALWAYS <= 3 (== 1 when empty).
    /// - Every callout across all 4 sections fits 1 `/bg ` line (<= 255 bytes), has zero leading
    ///   ALL-CAPS `TAG:` prefixes, and zero uncontracted "do not"/"does not"/"cannot"/" + " tells.
    #[test]
    fn max_three_pregate_messages() {
        let mut worst_cases: Vec<Team> = vec![
            Team::new(),
            team_of(&["Sub Rogue"]),
            team_of(&["Sub Rogue", "Sub Rogue", "Resto Druid"]),
            team_of(&STANDARD),
            team_of(&NO_TANK_NO_STEALTH),
            team_of(&ONE_HEALER),
            team_of(&NO_HEALER),
            // Longest spec names + Warlock + Paladin + DH + grips + knocks + 1 healer
            team_of(&[
                "Pres Evoker",
                "Guardian Druid",
                "Balance Druid",
                "Shadow Priest",
                "Devourer DH",
                "Destro Lock",
                "Ret Pally",
                "Blood DK",
            ]),
            // 3 healers + grips + knocks + DH + Warlock + Paladin
            team_of(&[
                "Pres Evoker",
                "Resto Shaman",
                "Holy Priest",
                "Veng DH",
                "Balance Druid",
                "Demo Lock",
                "Ret Pally",
                "Sin Rogue",
            ]),
            // 6 unique knockers (stress-tests EOTS Msg 2 length)
            team_of(&[
                "Balance Druid",
                "Guardian Druid",
                "Resto Druid",
                "Dev Evoker",
                "Pres Evoker",
                "Aug Evoker",
                "Ele Shaman",
                "WW Monk",
            ]),
            // Heavy melee no tank
            team_of(&[
                "Resto Shaman",
                "Disc Priest",
                "Sin Rogue",
                "Outlaw Rogue",
                "Arms Warrior",
                "Fury Warrior",
                "Ret Pally",
                "Unholy DK",
            ]),
            // Heavy ranged no tank
            team_of(&[
                "Resto Shaman",
                "Pres Evoker",
                "Balance Druid",
                "Shadow Priest",
                "Destro Lock",
                "Demo Lock",
                "Arcane Mage",
                "Devourer DH",
            ]),
        ];
        // Duplicate-spec team with max-length 12-char WoW names and 16-char bridge names.
        for name_prefix in ["Twelvechar0", "Longplayername0"] {
            let mut dup_named = Team::new();
            for (idx, spec_short) in [
                "Pres Evoker",
                "Pres Evoker",
                "Balance Druid",
                "Balance Druid",
                "Shadow Priest",
                "Shadow Priest",
                "Destro Lock",
                "Destro Lock",
            ]
            .into_iter()
            .enumerate()
            {
                dup_named.add_named(id(spec_short), Some(format!("{name_prefix}{}", idx + 1)));
            }
            worst_cases.push(dup_named);
        }

        // Clone every non-empty team with max enemy intel (stealth=3, knocks=3) and enemy_specs
        // profiles exercising T3, T4 (rot/cleave), T5 (melee rush), T6 (caster cleave),
        // T7 (sustain), and T8 (tank lobby) across all 9 maps x 2 factions.
        let enemy_profiles: [(&str, u8, u8, Vec<u8>); 7] = [
            ("counts_only", 3, 3, vec![]),
            (
                "t3_and_counts",
                3,
                3,
                vec![
                    id("Pres Evoker"),
                    id("MW Monk"),
                    id("Guardian Druid"),
                    id("Sub Rogue"),
                    id("Feral Druid"),
                ],
            ),
            (
                "t4_rot",
                0,
                0,
                vec![
                    id("Unholy DK"),
                    id("Aff Lock"),
                    id("Shadow Priest"),
                    id("Balance Druid"),
                    id("Disc Priest"),
                ],
            ),
            (
                "t5_melee",
                0,
                0,
                vec![
                    id("Arms Warrior"),
                    id("Fury Warrior"),
                    id("Ret Pally"),
                    id("Havoc DH"),
                    id("Enh Shaman"),
                    id("Holy Pally"),
                ],
            ),
            (
                "t6_caster",
                0,
                0,
                vec![
                    id("Frost Mage"),
                    id("Fire Mage"),
                    id("MM Hunter"),
                    id("Devourer DH"),
                    id("Ele Shaman"),
                    id("Resto Shaman"),
                ],
            ),
            (
                "t7_sustain",
                0,
                0,
                vec![
                    id("Pres Evoker"),
                    id("Disc Priest"),
                    id("Arms Warrior"),
                    id("Frost Mage"),
                ],
            ),
            (
                "t8_tank",
                0,
                0,
                vec![
                    id("Blood DK"),
                    id("Arms Warrior"),
                    id("Frost Mage"),
                    id("Holy Pally"),
                ],
            ),
        ];
        let with_intel: Vec<Team> = worst_cases
            .iter()
            .filter(|t| !t.is_empty())
            .cloned()
            .flat_map(|t| {
                enemy_profiles.iter().map(move |(_, stl, knk, specs)| {
                    let mut c = t.clone();
                    c.enemy_stealth = *stl;
                    c.enemy_knocks = *knk;
                    c.enemy_specs = specs.clone();
                    c
                })
            })
            .collect();
        worst_cases.extend(with_intel);

        let mut max_line_bytes = 0usize;
        let mut max_pregate_lines = 0usize;
        for map in Map::ALL {
            for side in [Side::Alliance, Side::Horde] {
                for team in &worst_cases {
                    let secs = generate(map, side, team);
                    assert_eq!(secs.len(), 4);
                    let pregate_lines: usize = secs[0..2]
                        .iter()
                        .flat_map(|s| s.callouts.iter())
                        .map(|co| split(&co.text, Prefix::Bg).len())
                        .sum();
                    if team.is_empty() {
                        assert_eq!(
                            pregate_lines, 1,
                            "{map:?} {side:?} empty team had {pregate_lines} lines"
                        );
                    } else {
                        assert!(
                            pregate_lines <= 3,
                            "{map:?} {side:?} exceeded 3 pre-gate lines ({pregate_lines}): {:?}",
                            secs[0..2]
                                .iter()
                                .flat_map(|s| s.callouts.iter())
                                .collect::<Vec<_>>()
                        );
                    }
                    max_pregate_lines = max_pregate_lines.max(pregate_lines);

                    for sec in &secs {
                        for co in &sec.callouts {
                            let lines = split(&co.text, Prefix::Bg);
                            assert_eq!(
                                lines.len(),
                                1,
                                "{map:?} {side:?} split into {} lines: {}",
                                lines.len(),
                                co.text
                            );
                            assert!(
                                lines[0].len() <= CHAT_LIMIT,
                                "{map:?} {side:?} >255B ({}): {}",
                                lines[0].len(),
                                lines[0]
                            );
                            max_line_bytes = max_line_bytes.max(lines[0].len());
                            if let Some((tag, _)) = co.text.split_once(':') {
                                let all_caps_tag = tag.chars().any(|ch| ch.is_ascii_uppercase())
                                    && tag.chars().all(|ch| {
                                        ch.is_ascii_uppercase()
                                            || ch.is_ascii_digit()
                                            || " +-".contains(ch)
                                    });
                                assert!(!all_caps_tag, "{map:?} ALL-CAPS TAG: {}", co.text);
                            }
                            let lower = co.text.to_ascii_lowercase();
                            for bad in ["do not", "does not", "cannot"] {
                                assert!(
                                    !lower.contains(bad),
                                    "{map:?} uncontracted {bad:?}: {}",
                                    co.text
                                );
                            }
                            assert!(
                                !co.text.contains(" + "),
                                "{map:?} ' + ' joiner: {}",
                                co.text
                            );
                        }
                    }
                }
            }
        }
        assert!(max_pregate_lines <= 3);
        assert!(max_line_bytes <= CHAT_LIMIT);
        println!("max_pregate_lines={max_pregate_lines} max_line_bytes={max_line_bytes}");
    }

    #[test]
    fn notes_priority_budget_and_one_enemy_clause_cap() {
        use common::{
            ENEMY_CLAUSE_BUDGET, NotePriority, enemy_fc_clause, enemy_knocks_clause,
            enemy_lean_clause, enemy_note_clause, enemy_rot_clause, enemy_stealth_clause,
            enemy_sustain_clause, enemy_tank_clause, note, notes_callout,
        };

        // Explicit priority ordering puts EnemyMatchup -> Healers -> EnemyCounter -> MapUtility -> Support
        // regardless of input push order, and skips an oversized clause instead of dropping a short later one.
        let big = "X".repeat(230);
        let packed = notes_callout(&[
            note(NotePriority::Support, "Short support."),
            note(NotePriority::MapUtility, big),
            note(NotePriority::Healers, "Healer rule."),
            note(NotePriority::EnemyMatchup, "Enemy FC first."),
        ])
        .expect("packed notes");
        assert_eq!(packed.text, "Enemy FC first. Healer rule. Short support.");

        // Every T1-T8 enemy clause across all 9 maps stays within the 75-byte clause budget.
        let mut melee_team = team_of(&STANDARD);
        melee_team.enemy_stealth = 8;
        melee_team.enemy_knocks = 8;
        melee_team.enemy_specs = vec![
            id("Pres Evoker"),
            id("Disc Priest"),
            id("Prot Warrior"),
            id("Unholy DK"),
            id("Frost DK"),
            id("Fury Warrior"),
            id("Arms Warrior"),
            id("Ret Pally"),
        ];
        let mut caster_team = team_of(&STANDARD);
        caster_team.enemy_specs = vec![
            id("Pres Evoker"),
            id("Holy Priest"),
            id("Aff Lock"),
            id("Destro Lock"),
            id("Shadow Priest"),
            id("Balance Druid"),
        ];
        let count_enemy_markers = |s: &str| -> usize {
            s.matches("They've got").count()
                + s.matches("Their FC is slippery").count()
                + s.matches("Heavy enemy").count()
                + s.matches("Strong enemy heals").count()
        };
        for map in Map::ALL {
            for probe in [&melee_team, &caster_team] {
                for clause in [
                    enemy_fc_clause(map, probe),
                    enemy_stealth_clause(map, probe),
                    enemy_knocks_clause(map, probe),
                    enemy_rot_clause(map, probe),
                    enemy_lean_clause(map, probe),
                    enemy_sustain_clause(map, probe),
                    enemy_tank_clause(map, probe),
                ]
                .into_iter()
                .flatten()
                {
                    assert!(
                        clause.len() <= ENEMY_CLAUSE_BUDGET,
                        "{map:?} enemy clause exceeds {ENEMY_CLAUSE_BUDGET}B ({}B): {clause}",
                        clause.len()
                    );
                }
            }
            // At most one enemy clause is emitted per map even when T1-T8 all trigger together.
            let chosen = enemy_note_clause(map, &melee_team)
                .expect("every map emits one enemy clause when all intel set");
            assert!(chosen.text.len() <= ENEMY_CLAUSE_BUDGET);
            let notes = assignment_texts(map, &melee_team)
                .into_iter()
                .find(|c| c.label == "Notes")
                .expect("Notes present");
            assert_eq!(
                count_enemy_markers(&notes.text),
                1,
                "{map:?} must emit exactly 1 enemy clause: {}",
                notes.text
            );
        }
    }

    #[test]
    fn b1_eots_interim_capture_wording_has_no_banned_phrases() {
        let mut teams = vec![
            Team::new(),
            team_of(&STANDARD),
            team_of(&ONE_HEALER),
            team_of(&NO_HEALER),
        ];
        let mut with_stealth = team_of(&STANDARD);
        with_stealth.enemy_stealth = 3;
        teams.push(with_stealth);
        let mut with_knocks = team_of(&STANDARD);
        with_knocks.enemy_knocks = 3;
        teams.push(with_knocks);
        let mut with_enemy_tank = team_of(&STANDARD);
        with_enemy_tank.enemy_specs = vec![id("Blood DK")];
        teams.push(with_enemy_tank);

        for side in [Side::Alliance, Side::Horde] {
            for team in &teams {
                for sec in generate(Map::Eots, side, team) {
                    for co in sec.callouts {
                        let lower = co.text.to_ascii_lowercase();
                        for banned in ["stand", "no cast", "more bodies"] {
                            assert!(
                                !lower.contains(banned),
                                "EOTS {side:?} contains banned {banned:?}: {}",
                                co.text
                            );
                        }
                    }
                }
            }
        }
        let rules = &generate(Map::Eots, Side::Alliance, &Team::new())[2].callouts;
        assert!(
            rules[0]
                .text
                .contains("All 4 towers are live. Keep 1 on each home tower")
        );
        assert!(rules[0].text.len() + 4 <= 100);
    }

    #[test]
    fn b9_bfg_arrival_line_replaces_symmetric_claim() {
        for side in [Side::Alliance, Side::Horde] {
            let secs = generate(Map::Bfg, side, &team_of(&STANDARD));
            let all: Vec<String> = secs
                .into_iter()
                .flat_map(|s| s.callouts.into_iter().map(|c| c.text))
                .collect();
            assert!(
                all.iter().all(|t| !t.contains("about the same time")),
                "old arrival line remained"
            );
            assert!(all.iter().any(|t| t.contains("Mount straight to WW and stay together. If they get there first, spin the flag until all 7 arrive.")));
        }
    }

    #[test]
    fn b5_flag_maps_include_tiebreak_rule_and_endgame_calls() {
        for map in [Map::Wsg, Map::Tp] {
            let secs = generate(map, Side::Alliance, &Team::new());
            let rules = &secs[2].callouts;
            assert!(
                rules.iter().any(|c| c.text
                    == "Tied on time means the last team to cap wins. 0-0 is a loss for both."),
                "{map:?} missing tie-break rule"
            );
            let quick: Vec<&str> = secs[3].callouts.iter().map(|c| c.text.as_str()).collect();
            for expected in [
                "Tied, last cap wins - protect FC",
                "Tied, they capped last - go now",
                "Under 2 min and ahead - all peel FC",
                "Mobile EFC - group up, no solo chase",
            ] {
                assert!(
                    quick.contains(&expected),
                    "{map:?} missing quick call {expected:?}"
                );
                assert!(expected.len() < 60);
            }
        }
    }

    #[test]
    fn b2_no_tank_mobile_healer_fc_scoring_and_wording() {
        // Preservation carries over Feral in a 2-healer no-tank full team, with offense-has-no-heals note.
        let pres_vs_feral = team_of(&[
            "Feral Druid",
            "Disc Priest",
            "Pres Evoker",
            "Sub Rogue",
            "Frost Mage",
            "Arms Warrior",
            "Ret Pally",
            "BM Hunter",
        ]);
        for map in [Map::Wsg, Map::Tp] {
            assert_eq!(carrier_name(map, &pres_vs_feral), "Pres Evoker");
            let ops = opener_texts(map, &pres_vs_feral);
            let open = ops.iter().find(|c| c.label == "Open").unwrap();
            assert!(
                open.text.contains("call your route for escort"),
                "{}",
                open.text
            );
            assert!(!open.text.contains("no mobile DPS"), "{}", open.text);
            let notes = ops.iter().find(|c| c.label == "Notes").unwrap();
            assert!(
                notes.text.contains("Offense has no heals"),
                "{}",
                notes.text
            );
        }

        // Mistweaver beats Windwalker on the 18-point tie even when Windwalker is listed earlier.
        let ww_before_mw = team_of(&[
            "WW Monk",
            "Holy Pally",
            "BM Hunter",
            "Fire Mage",
            "Havoc DH",
            "Ret Pally",
            "Aff Lock",
            "MW Monk",
        ]);
        for map in [Map::Wsg, Map::Tp] {
            assert_eq!(carrier_name(map, &ww_before_mw), "MW Monk");
        }

        // Balance beats Resto Druid on the 18-point tie even when Resto Druid is listed earlier.
        let rd_before_bal = team_of(&[
            "Resto Druid",
            "Disc Priest",
            "BM Hunter",
            "Fire Mage",
            "Havoc DH",
            "Ret Pally",
            "Aff Lock",
            "Balance Druid",
        ]);
        for map in [Map::Wsg, Map::Tp] {
            assert_eq!(carrier_name(map, &rd_before_bal), "Balance Druid");
        }

        // 1-healer no-tank team keeps the DPS carrier instead of putting the solo healer on FC.
        let one_heal_pres = team_of(&[
            "Pres Evoker",
            "Havoc DH",
            "Sub Rogue",
            "Frost Mage",
            "Arms Warrior",
            "Ret Pally",
            "BM Hunter",
            "Aff Lock",
        ]);
        for map in [Map::Wsg, Map::Tp] {
            assert_eq!(carrier_name(map, &one_heal_pres), "Havoc DH");
        }

        // Tank still carries even when Preservation is on the team.
        let tank_and_pres = team_of(&[
            "Pres Evoker",
            "Disc Priest",
            "Prot Warrior",
            "Feral Druid",
            "Frost Mage",
            "Arms Warrior",
            "Ret Pally",
            "BM Hunter",
        ]);
        for map in [Map::Wsg, Map::Tp] {
            assert_eq!(carrier_name(map, &tank_and_pres), "Prot Warrior");
        }

        // EOTS and DHR carriers (`take_runner`) still pick non-healer mobile DPS over Pres/MW.
        let pres_mw_havoc = team_of(&[
            "Pres Evoker",
            "MW Monk",
            "Havoc DH",
            "Frost Mage",
            "Arms Warrior",
            "Ret Pally",
            "BM Hunter",
            "Aff Lock",
        ]);
        assert_eq!(carrier_name(Map::Eots, &pres_mw_havoc), "Havoc DH");
        assert_eq!(carrier_name(Map::Dhr, &pres_mw_havoc), "Havoc DH");

        // Weak-roster no-tank fallback (only slow DPS + non-FC healers) retains the "no mobile DPS" wording.
        let slow_roster = team_of(&[
            "Holy Pally",
            "Disc Priest",
            "Aff Lock",
            "Demo Lock",
            "Destro Lock",
            "Ret Pally",
            "Ele Shaman",
            "Frost DK",
        ]);
        let open = opener_texts(Map::Wsg, &slow_roster)
            .into_iter()
            .find(|c| c.label == "Open")
            .unwrap();
        assert!(
            open.text
                .contains("no mobile DPS so everyone escorts together"),
            "{}",
            open.text
        );

        // F1 regression: when Frost Mage (mobility 2) is present alongside higher-fc_key slow DPS
        // (Ele Shaman, Frost DK), neither 2-healer nor 1-healer lobbies emit "no mobile DPS".
        let frost_mage_two_heal = team_of(&[
            "Holy Pally",
            "Disc Priest",
            "Frost Mage",
            "Ele Shaman",
            "Frost DK",
            "Aff Lock",
            "Demo Lock",
            "Ret Pally",
        ]);
        let frost_mage_one_heal = team_of(&[
            "Holy Pally",
            "Frost Mage",
            "Ele Shaman",
            "Frost DK",
            "Unholy DK",
            "Aff Lock",
            "Demo Lock",
            "Ret Pally",
        ]);
        for team in [&frost_mage_two_heal, &frost_mage_one_heal] {
            for map in [Map::Wsg, Map::Tp] {
                let open = opener_texts(map, team)
                    .into_iter()
                    .find(|c| c.label == "Open")
                    .unwrap();
                assert!(
                    !open.text.contains("no mobile DPS"),
                    "{map:?} with Frost Mage must not say no mobile DPS: {}",
                    open.text
                );
            }
        }
        // Exhaustive invariant: across all sample comps, "no mobile DPS" never fires if any non-healer has mobility >= 2.
        for team in sample_teams() {
            let has_mobile_non_healer = (0..team.len()).any(|i| {
                let s = team.spec(i);
                s.role != Role::Healer && s.mobility >= 2
            });
            if has_mobile_non_healer {
                for map in [Map::Wsg, Map::Tp] {
                    let open = opener_texts(map, &team)
                        .into_iter()
                        .find(|c| c.label == "Open")
                        .unwrap();
                    assert!(
                        !open.text.contains("no mobile DPS"),
                        "{map:?} false 'no mobile DPS' for {:?}: {}",
                        team.ids(),
                        open.text
                    );
                }
            }
        }
    }

    #[test]
    fn b4_enemy_mobile_fc_counter_gated_on_t3_specs_and_first_in_notes() {
        // Without enemy_specs (unknown), T3 FC clause must NOT appear.
        let mut base = team_of(&ONE_HEALER);
        base.enemy_stealth = 2;
        base.enemy_knocks = 2;
        for map in [Map::Wsg, Map::Tp] {
            let notes = assignment_texts(map, &base)
                .into_iter()
                .find(|c| c.label == "Notes")
                .unwrap();
            assert!(
                !notes.text.contains("Their FC is slippery"),
                "{map:?}: {}",
                notes.text
            );
        }

        // With non-T3 enemy specs only, T3 FC clause must NOT appear.
        let mut non_t3 = base.clone();
        non_t3.enemy_specs = vec![
            id("Frost Mage"),
            id("Arms Warrior"),
            id("Sub Rogue"),
            id("Disc Priest"),
        ];
        for map in [Map::Wsg, Map::Tp] {
            let notes = assignment_texts(map, &non_t3)
                .into_iter()
                .find(|c| c.label == "Notes")
                .unwrap();
            assert!(
                !notes.text.contains("Their FC is slippery"),
                "{map:?}: {}",
                notes.text
            );
        }

        // With any T3 enemy spec (e.g. Pres Evoker) on 1-healer team: appears FIRST in Notes, 1 line, not dropped.
        let mut with_t3 = base.clone();
        with_t3.enemy_specs = vec![id("Pres Evoker"), id("Sub Rogue"), id("Feral Druid")];
        for map in [Map::Wsg, Map::Tp] {
            let notes = assignment_texts(map, &with_t3)
                .into_iter()
                .find(|c| c.label == "Notes")
                .unwrap();
            assert!(
                notes.text.starts_with(
                    "Their FC is slippery, stick together, stack slows and burst at 5 stacks."
                ),
                "{map:?} T3 must be first in Notes: {}",
                notes.text
            );
            assert!(
                notes.text.contains("stays on FC"),
                "{map:?} 1-healer note must survive alongside T3: {}",
                notes.text
            );
            assert!(
                !notes.text.contains("They've got"),
                "{map:?} 1-enemy-clause cap: {}",
                notes.text
            );
            assert_eq!(split(&notes.text, Prefix::Bg).len(), 1);
        }
    }

    #[test]
    fn b8_enemy_clauses_cover_dhr_knocks_ssm_stealth_and_tok_stealth() {
        let mut knocks_only = team_of(&STANDARD);
        knocks_only.enemy_knocks = 2;
        let dhr_notes = assignment_texts(Map::Dhr, &knocks_only)
            .into_iter()
            .find(|c| c.label == "Notes")
            .unwrap();
        assert!(
            dhr_notes.text.contains(
                "They've got 2 knocks, stay on the inside of the cart and get back on fast."
            ),
            "{}",
            dhr_notes.text
        );

        let mut stealth_only = team_of(&STANDARD);
        stealth_only.enemy_stealth = 2;
        let ssm_notes = assignment_texts(Map::Ssm, &stealth_only)
            .into_iter()
            .find(|c| c.label == "Notes")
            .unwrap();
        assert!(
            ssm_notes
                .text
                .contains("They've got 2 stealth, watch the third cart and our healer at mid."),
            "{}",
            ssm_notes.text
        );
        let tok_notes = assignment_texts(Map::Tok, &stealth_only)
            .into_iter()
            .find(|c| c.label == "Notes")
            .unwrap();
        assert!(
            tok_notes
                .text
                .contains("They've got 2 stealth, keep a peel on our weakest carrier."),
            "{}",
            tok_notes.text
        );
    }

    #[test]
    fn b6_ab_and_dwg_include_fourth_node_window_and_thin_heals_variant() {
        let two_heal = team_of(&STANDARD);
        let one_heal = team_of(&ONE_HEALER);
        for map in [Map::Ab, Map::Dwg] {
            let mid_two = &generate(map, Side::Alliance, &two_heal)[2].callouts;
            assert!(
                mid_two.iter().any(|c| c.text.contains(
                    "When 2 of ours are shielded, push the 4th. It pays over 3x what 3 nodes do."
                )),
                "{map:?} 2-healer missing 4th-node push window"
            );
            let mid_one = &generate(map, Side::Alliance, &one_heal)[2].callouts;
            assert!(
                mid_one.iter().any(|c| c.text.contains(
                    "Our heals are thin, so hold 3 while even or ahead and skip the 4th."
                )),
                "{map:?} 1-healer missing thin-heals variant"
            );
        }
    }

    #[test]
    fn b7_dhr_mid_values_quick_call_and_crystal_watcher() {
        let tank_team = team_of(&ROGUE_HAVOC);
        let secs = generate(Map::Dhr, Side::Alliance, &tank_team);
        let mid = &secs[2].callouts;
        assert!(
            mid.iter().any(|c| c.text == "1 cart gives 4 a tick and both give 9. Cart cap is 100, crystal is 200, so hold both carts."),
            "DHR missing values line"
        );
        assert!(
            secs[3]
                .callouts
                .iter()
                .any(|c| c.text == "Have crystal - win this cart, then run"),
            "DHR missing crystal-win-cart quick call"
        );
        let main = secs[1].callouts.iter().find(|c| c.label == "Main").unwrap();
        assert!(
            main.text
                .contains("Prot Warrior stays mid to watch crystal."),
            "tank watches crystal: {}",
            main.text
        );

        // Without a tank, a stealth DPS is named to watch crystal after mid.
        let stealth_no_tank = team_of(&[
            "Resto Druid",
            "Disc Priest",
            "Havoc DH",
            "Sub Rogue",
            "Frost Mage",
            "Arms Warrior",
            "Ret Pally",
            "BM Hunter",
        ]);
        let main_s = assignment_texts(Map::Dhr, &stealth_no_tank)
            .into_iter()
            .find(|c| c.label == "Main")
            .unwrap();
        assert!(
            main_s.text.contains("Sub Rogue watches crystal after mid."),
            "stealth watches crystal: {}",
            main_s.text
        );

        // F3a regression: heavy-melee tank comp never contradicts itself ("everyone push carts" + "stays mid").
        let heavy_melee_tank = team_of(&[
            "Resto Druid",
            "Disc Priest",
            "Prot Warrior",
            "Havoc DH",
            "Sub Rogue",
            "Arms Warrior",
            "Ret Pally",
            "Unholy DK",
        ]);
        let main_hm = assignment_texts(Map::Dhr, &heavy_melee_tank)
            .into_iter()
            .find(|c| c.label == "Main")
            .unwrap();
        assert!(
            main_hm
                .text
                .contains("Prot Warrior stays mid to watch crystal, rest push carts after mid."),
            "{}",
            main_hm.text
        );
        assert!(
            !main_hm.text.contains("everyone push carts"),
            "contradictory heavy-melee line: {}",
            main_hm.text
        );
        assert!(main_hm.text.len() + 4 <= CHAT_LIMIT);

        // F3b regression: tank-as-carrier comp (Guardian Druid carries, no stealth) still assigns a non-carrier watcher.
        let tank_carrier = team_of(&[
            "Resto Druid",
            "Disc Priest",
            "Guardian Druid",
            "Frost Mage",
            "Ele Shaman",
            "Arms Warrior",
            "Ret Pally",
            "Aff Lock",
        ]);
        assert_eq!(carrier_name(Map::Dhr, &tank_carrier), "Guardian Druid");
        let main_tc = assignment_texts(Map::Dhr, &tank_carrier)
            .into_iter()
            .find(|c| c.label == "Main")
            .unwrap();
        assert!(
            main_tc.text.contains("watches crystal after mid."),
            "tank-carrier must still name a non-carrier watcher: {}",
            main_tc.text
        );
        assert!(
            !main_tc.text.contains("Guardian Druid watches crystal"),
            "carrier cannot also watch crystal: {}",
            main_tc.text
        );
        assert!(main_tc.text.len() + 4 <= CHAT_LIMIT);

        // Non-tank, no-stealth full comp also names a valid crystal watcher without contradicting cart pushes.
        let no_tank_no_stealth = team_of(&NO_TANK_NO_STEALTH);
        let main_nt = assignment_texts(Map::Dhr, &no_tank_no_stealth)
            .into_iter()
            .find(|c| c.label == "Main")
            .unwrap();
        assert!(
            main_nt.text.contains("watches crystal after mid."),
            "non-tank comp needs a watcher: {}",
            main_nt.text
        );
        assert!(
            !main_nt.text.contains("everyone push carts"),
            "{}",
            main_nt.text
        );
    }

    #[test]
    fn b10_ssm_tank_goes_mid_and_balance_stays_lava() {
        let team = team_of(&[
            "Resto Druid",
            "Disc Priest",
            "Prot Warrior",
            "Balance Druid",
            "Unholy DK",
            "WW Monk",
            "Arms Warrior",
            "Aff Lock",
        ]);
        let ops = opener_texts(Map::Ssm, &team);
        let open = ops.iter().find(|c| c.label == "Open").unwrap();
        let main = ops.iter().find(|c| c.label == "Main").unwrap();
        assert!(
            !open.text.contains("Prot Warrior"),
            "tank goes mid, not Lava anchor: {}",
            open.text
        );
        assert!(
            main.text.contains("Prot Warrior"),
            "tank must be in mid line: {}",
            main.text
        );
        assert!(
            !main.text.contains("Balance Druid"),
            "Balance Druid must stay on Lava, not mid: {}",
            main.text
        );

        // No-tank team with Balance Druid keeps Balance on Lava too.
        let no_tank_bal = team_of(&[
            "Resto Druid",
            "Disc Priest",
            "Balance Druid",
            "Unholy DK",
            "Havoc DH",
            "Sub Rogue",
            "Aff Lock",
            "Ret Pally",
        ]);
        let main_nt = assignment_texts(Map::Ssm, &no_tank_bal)
            .into_iter()
            .find(|c| c.label == "Main")
            .unwrap();
        assert!(
            !main_nt.text.contains("Balance Druid"),
            "Balance Druid stays on Lava without tank: {}",
            main_nt.text
        );

        // F4 regression: even when all alternate DPS are rot/cleave casters/DKs, Balance stays Lava
        // BOTH with a tank and without a tank.
        let all_rot_with_tank = team_of(&[
            "Resto Druid",
            "Disc Priest",
            "Prot Warrior",
            "Balance Druid",
            "Unholy DK",
            "Aff Lock",
            "Ele Shaman",
            "Shadow Priest",
        ]);
        let main_rot_t = assignment_texts(Map::Ssm, &all_rot_with_tank)
            .into_iter()
            .find(|c| c.label == "Main")
            .unwrap();
        assert!(
            main_rot_t.text.contains("Prot Warrior"),
            "tank still goes mid: {}",
            main_rot_t.text
        );
        assert!(
            !main_rot_t.text.contains("Balance Druid"),
            "Balance must stay on Lava with tank + rot DPS: {}",
            main_rot_t.text
        );

        let all_rot_no_tank = team_of(&[
            "Resto Druid",
            "Disc Priest",
            "Balance Druid",
            "Unholy DK",
            "Aff Lock",
            "Ele Shaman",
            "Shadow Priest",
            "Destro Lock",
        ]);
        let main_rot_nt = assignment_texts(Map::Ssm, &all_rot_no_tank)
            .into_iter()
            .find(|c| c.label == "Main")
            .unwrap();
        assert!(
            !main_rot_nt.text.contains("Balance Druid"),
            "Balance must stay on Lava without tank + rot DPS: {}",
            main_rot_nt.text
        );

        // Exhaustive F4 invariant: against EVERY other DPS spec in the game, Balance Druid stays Lava
        // both with a tank and without a tank.
        let bal = id("Balance Druid");
        let rd = id("Resto Druid");
        let dp = id("Disc Priest");
        let pw = id("Prot Warrior");
        for (idx, s) in SPECS.iter().enumerate() {
            if !s.role.is_dps() || idx as u8 == bal {
                continue;
            }
            let alt = idx as u8;
            let with_tank = Team::from_ids(&[rd, dp, pw, bal, alt, alt, alt, alt]);
            let main_t = assignment_texts(Map::Ssm, &with_tank)
                .into_iter()
                .find(|c| c.label == "Main")
                .unwrap();
            assert!(
                !main_t.text.contains("Balance Druid"),
                "with tank + {}: {}",
                s.short,
                main_t.text
            );

            let no_tank = Team::from_ids(&[rd, dp, bal, alt, alt, alt, alt, alt]);
            let main_n = assignment_texts(Map::Ssm, &no_tank)
                .into_iter()
                .find(|c| c.label == "Main")
                .unwrap();
            assert!(
                !main_n.text.contains("Balance Druid"),
                "no tank + {}: {}",
                s.short,
                main_n.text
            );
        }
    }

    #[test]
    fn b11_retribution_sitter_prefers_ret_as_home_holder() {
        // Ret Pally (sitter=3, duel=3 -> sitter_key 15) beats BM Hunter (11), Ele Shaman (13), Arms Warrior (12).
        let team = team_of(&[
            "Resto Druid",
            "Disc Priest",
            "BM Hunter",
            "Ele Shaman",
            "Arms Warrior",
            "Frost Mage",
            "Havoc DH",
            "Ret Pally",
        ]);
        let ab_open = opener_texts(Map::Ab, &team)
            .into_iter()
            .find(|c| c.label == "Open")
            .unwrap();
        assert!(
            ab_open.text.starts_with("Ret Pally caps ST"),
            "AB should pick Ret Pally as home capper: {}",
            ab_open.text
        );

        let eots_open = opener_texts(Map::Eots, &team)
            .into_iter()
            .find(|c| c.label == "Open")
            .unwrap();
        assert!(
            eots_open.text.starts_with("Ret Pally holds DR"),
            "EOTS should pick Ret Pally as first tower holder: {}",
            eots_open.text
        );

        let dwg_open = opener_texts(Map::Dwg, &team)
            .into_iter()
            .find(|c| c.label == "Open")
            .unwrap();
        assert!(
            dwg_open.text.starts_with("Ret Pally takes Farm"),
            "DWG should pick Ret Pally as first near sitter: {}",
            dwg_open.text
        );
    }

    #[test]
    fn b12_enemy_summary_t4_to_t8_priority_and_one_clause_cap() {
        let base = team_of(&STANDARD);

        // Empty enemy_specs never triggers T4-T8 clauses (unknown != none).
        for map in Map::ALL {
            let notes = assignment_texts(map, &base)
                .into_iter()
                .find(|c| c.label == "Notes")
                .map(|c| c.text)
                .unwrap_or_default();
            for marker in [
                "Heavy enemy",
                "melee, peel",
                "casters, use walls",
                "Strong enemy heals",
                "tank mid",
            ] {
                assert!(
                    !notes.contains(marker),
                    "{map:?} emitted {marker:?} with empty enemy_specs: {notes}"
                );
            }
        }

        // WSG / TP: T3 > T1 > T2 (TP only) > T7.
        // Without an enemy tank, Pres Evoker triggers T3 and wins over T7 on WSG/TP.
        let mut sustain_enemy = base.clone();
        sustain_enemy.enemy_specs = vec![
            id("Pres Evoker"),
            id("Disc Priest"),
            id("Arms Warrior"),
            id("Frost Mage"),
        ];
        for map in [Map::Wsg, Map::Tp] {
            let notes = assignment_texts(map, &sustain_enemy)
                .into_iter()
                .find(|c| c.label == "Notes")
                .unwrap();
            assert!(
                notes.text.starts_with("Their FC is slippery"),
                "{map:?} T3 beats T7: {}",
                notes.text
            );
            assert!(
                !notes.text.contains("Strong enemy heals"),
                "{map:?} 1-enemy-clause cap: {}",
                notes.text
            );
        }

        // F1 regression: in a tank match with slow tank [Blood DK, Pres Evoker] + enemy_stealth=2,
        // Pres Evoker does NOT carry, so WSG/TP emit the stealth clause (NOT "Their FC is slippery").
        let mut slow_tank_and_pres = base.clone();
        slow_tank_and_pres.enemy_specs = vec![id("Blood DK"), id("Pres Evoker")];
        slow_tank_and_pres.enemy_stealth = 2;
        for map in [Map::Wsg, Map::Tp] {
            let notes = assignment_texts(map, &slow_tank_and_pres)
                .into_iter()
                .find(|c| c.label == "Notes")
                .unwrap();
            assert!(
                notes.text.contains("2 stealth"),
                "{map:?} expected stealth clause: {}",
                notes.text
            );
            assert!(
                !notes.text.contains("Their FC is slippery"),
                "{map:?} must not emit FC clause: {}",
                notes.text
            );
        }

        // F1 regression: [Pres Evoker] alone (no enemy tank) DOES trigger "Their FC is slippery".
        let mut pres_no_tank = base.clone();
        pres_no_tank.enemy_specs = vec![id("Pres Evoker")];
        pres_no_tank.enemy_stealth = 2;
        for map in [Map::Wsg, Map::Tp] {
            let notes = assignment_texts(map, &pres_no_tank)
                .into_iter()
                .find(|c| c.label == "Notes")
                .unwrap();
            assert!(
                notes.text.starts_with("Their FC is slippery"),
                "{map:?} expected FC clause: {}",
                notes.text
            );
            assert!(
                !notes.text.contains("2 stealth"),
                "{map:?} T3 outranks T1: {}",
                notes.text
            );
        }

        // AB / BFG / DWG: T1 > T5/T6 > T2 (AB only).
        let mut melee_rush = base.clone();
        melee_rush.enemy_knocks = 2; // AB has T2 knocks, but T5 outranks T2
        melee_rush.enemy_specs = vec![
            id("Arms Warrior"),
            id("Fury Warrior"),
            id("Ret Pally"),
            id("Havoc DH"),
        ];
        for map in [Map::Ab, Map::Bfg, Map::Dwg] {
            let notes = assignment_texts(map, &melee_rush)
                .into_iter()
                .find(|c| c.label == "Notes")
                .unwrap();
            assert!(
                notes.text.contains("They've got 4 melee"),
                "{map:?} T5 melee rush: {}",
                notes.text
            );
            assert!(
                !notes.text.contains("knocks"),
                "{map:?} T5 outranks T2: {}",
                notes.text
            );
        }
        // Adding T1 stealth overrides T5 on AB/BFG/DWG.
        let mut stealth_over_melee = melee_rush.clone();
        stealth_over_melee.enemy_stealth = 2;
        for map in [Map::Ab, Map::Bfg, Map::Dwg] {
            let notes = assignment_texts(map, &stealth_over_melee)
                .into_iter()
                .find(|c| c.label == "Notes")
                .unwrap();
            assert!(
                notes.text.contains("2 stealth") && !notes.text.contains("4 melee"),
                "{map:?} T1 beats T5: {}",
                notes.text
            );
        }
        // T6 caster cleave on AB/BFG/DWG.
        let mut caster_cleave = base.clone();
        caster_cleave.enemy_knocks = 2;
        caster_cleave.enemy_specs = vec![
            id("Frost Mage"),
            id("Fire Mage"),
            id("MM Hunter"),
            id("Devourer DH"),
        ];
        for map in [Map::Ab, Map::Bfg, Map::Dwg] {
            let notes = assignment_texts(map, &caster_cleave)
                .into_iter()
                .find(|c| c.label == "Notes")
                .unwrap();
            assert!(
                notes.text.contains("They've got 4 casters"),
                "{map:?} T6 caster cleave: {}",
                notes.text
            );
            assert!(
                !notes.text.contains("knocks"),
                "{map:?} T6 outranks T2: {}",
                notes.text
            );
        }

        // EOTS: T2 > T1 > T8.
        let mut tank_only = base.clone();
        tank_only.enemy_specs = vec![id("Blood DK"), id("Arms Warrior"), id("Frost Mage")];
        let eots_t8 = assignment_texts(Map::Eots, &tank_only)
            .into_iter()
            .find(|c| c.label == "Notes")
            .unwrap();
        assert!(
            eots_t8
                .text
                .contains("They've got a tank mid, ignore the tank and focus their healers."),
            "{}",
            eots_t8.text
        );
        let mut stealth_over_tank = tank_only.clone();
        stealth_over_tank.enemy_stealth = 2;
        let eots_t1 = assignment_texts(Map::Eots, &stealth_over_tank)
            .into_iter()
            .find(|c| c.label == "Notes")
            .unwrap();
        assert!(
            eots_t1.text.contains("2 stealth") && !eots_t1.text.contains("tank mid"),
            "{}",
            eots_t1.text
        );

        // SSM & TOK: T4 > T7 > T2 (SSM only) > T1.
        let mut rot_and_sustain = base.clone();
        rot_and_sustain.enemy_stealth = 2;
        rot_and_sustain.enemy_knocks = 2;
        rot_and_sustain.enemy_specs = vec![
            id("Unholy DK"),
            id("Aff Lock"),
            id("Shadow Priest"),
            id("Pres Evoker"),
            id("Disc Priest"),
        ];
        let ssm_t4 = assignment_texts(Map::Ssm, &rot_and_sustain)
            .into_iter()
            .find(|c| c.label == "Notes")
            .unwrap();
        assert!(
            ssm_t4.text.contains("Heavy enemy rot") && !ssm_t4.text.contains("Strong enemy heals"),
            "{}",
            ssm_t4.text
        );
        let tok_t4 = assignment_texts(Map::Tok, &rot_and_sustain)
            .into_iter()
            .find(|c| c.label == "Notes")
            .unwrap();
        assert!(
            tok_t4.text.contains("Heavy enemy cleave")
                && !tok_t4.text.contains("Strong enemy heals"),
            "{}",
            tok_t4.text
        );

        // Without T4, T7 sustain beats T2 knocks and T1 stealth on SSM and TOK.
        let mut sustain_only = base.clone();
        sustain_only.enemy_stealth = 2;
        sustain_only.enemy_knocks = 2;
        sustain_only.enemy_specs = vec![id("MW Monk"), id("Holy Priest"), id("Arms Warrior")];
        for map in [Map::Ssm, Map::Tok] {
            let notes = assignment_texts(map, &sustain_only)
                .into_iter()
                .find(|c| c.label == "Notes")
                .unwrap();
            assert!(
                notes.text.contains("Strong enemy heals"),
                "{map:?} T7 beats T2/T1: {}",
                notes.text
            );
            assert!(
                !notes.text.contains("knocks") && !notes.text.contains("stealth"),
                "{map:?} 1-clause cap: {}",
                notes.text
            );
        }

        // DHR: T1 > T4 > T2.
        let mut dhr_rot = base.clone();
        dhr_rot.enemy_knocks = 2;
        dhr_rot.enemy_specs = vec![id("Unholy DK"), id("Aff Lock"), id("Shadow Priest")];
        let dhr_t4 = assignment_texts(Map::Dhr, &dhr_rot)
            .into_iter()
            .find(|c| c.label == "Notes")
            .unwrap();
        assert!(
            dhr_t4.text.contains("Heavy enemy cleave") && !dhr_t4.text.contains("knocks"),
            "{}",
            dhr_t4.text
        );
        let mut dhr_stealth = dhr_rot.clone();
        dhr_stealth.enemy_stealth = 2;
        let dhr_t1 = assignment_texts(Map::Dhr, &dhr_stealth)
            .into_iter()
            .find(|c| c.label == "Notes")
            .unwrap();
        assert!(
            dhr_t1.text.contains("2 stealth") && !dhr_t1.text.contains("Heavy enemy cleave"),
            "{}",
            dhr_t1.text
        );
    }

    #[test]
    fn b13_eots_tank_job_only_with_tank_and_survives_one_healer_notes() {
        // No tank: never emits tank mid job.
        let no_tank = team_of(&NO_TANK_NO_STEALTH);
        let nt_notes = assignment_texts(Map::Eots, &no_tank)
            .into_iter()
            .find(|c| c.label == "Notes")
            .map(|c| c.text)
            .unwrap_or_default();
        assert!(
            !nt_notes.contains("stops their flag pickups"),
            "no-tank team emitted tank job: {nt_notes}"
        );

        // Tank in mid group (Havoc DH carries, Prot Warrior stays mid).
        let mid_tank = team_of(&ROGUE_HAVOC);
        let mt_notes = assignment_texts(Map::Eots, &mid_tank)
            .into_iter()
            .find(|c| c.label == "Notes")
            .unwrap();
        assert!(
            mt_notes
                .text
                .contains("Prot Warrior stays mid and stops their flag pickups."),
            "{}",
            mt_notes.text
        );

        // Tank in 1-healer comp + max enemy intel + grips: B13 is prioritized at MapUtility so it fits in Notes.
        let mut one_heal_tank = team_of(&ONE_HEALER);
        one_heal_tank.enemy_stealth = 3;
        one_heal_tank.enemy_knocks = 3;
        let oh_notes = assignment_texts(Map::Eots, &one_heal_tank)
            .into_iter()
            .find(|c| c.label == "Notes")
            .unwrap();
        assert!(
            oh_notes
                .text
                .contains("Guardian Druid stops their flag pickups at mid before capping."),
            "{}",
            oh_notes.text
        );
        assert!(oh_notes.text.len() + 4 <= CHAT_LIMIT);

        // F2 regression: all-stealth DPS + solo tank still keeps the solo tank on B13 mid denial
        // (fills home towers from remaining DPS instead of pulling the solo tank onto a tower).
        let stealth_heavy_with_tank = team_of(&[
            "Resto Druid",
            "Disc Priest",
            "Prot Warrior",
            "Sub Rogue",
            "Sin Rogue",
            "Outlaw Rogue",
            "Feral Druid",
            "Havoc DH",
        ]);
        let sh_open = opener_texts(Map::Eots, &stealth_heavy_with_tank)
            .into_iter()
            .find(|c| c.label == "Open")
            .unwrap();
        assert!(
            !sh_open.text.contains("Prot Warrior holds"),
            "solo tank must not be pulled onto a home tower: {}",
            sh_open.text
        );
        let sh_notes = assignment_texts(Map::Eots, &stealth_heavy_with_tank)
            .into_iter()
            .find(|c| c.label == "Notes")
            .unwrap();
        assert!(
            sh_notes
                .text
                .contains("Prot Warrior stays mid and stops their flag pickups."),
            "solo tank keeps B13 mid denial: {}",
            sh_notes.text
        );

        // Exhaustive F2 invariant: for EVERY tank spec in a legal 2-healer + 1-tank + 5-stealth-DPS
        // comp, the solo tank never holds a tower and always gets its B13 mid-denial job.
        for tank_name in [
            "Prot Warrior",
            "Guardian Druid",
            "Blood DK",
            "Prot Pally",
            "Brew Monk",
            "Veng DH",
        ] {
            let team = team_of(&[
                "Resto Druid",
                "Disc Priest",
                tank_name,
                "Sub Rogue",
                "Sin Rogue",
                "Outlaw Rogue",
                "Feral Druid",
                "Havoc DH",
            ]);
            let ops = opener_texts(Map::Eots, &team);
            let open = ops.iter().find(|c| c.label == "Open").unwrap();
            let notes = ops
                .iter()
                .find(|c| c.label == "Notes")
                .expect("EOTS Notes with tank");
            assert!(
                !open.text.contains(&format!("{tank_name} holds")),
                "{tank_name} should not hold a tower when DPS are available: {}",
                open.text
            );
            assert!(
                notes.text.contains(&format!(
                    "{tank_name} stays mid and stops their flag pickups."
                )) || notes.text.contains(&format!(
                    "{tank_name} stops their flag pickups at mid before capping."
                )),
                "{tank_name} missing B13 mid-denial job: {}",
                notes.text
            );
        }

        // Synthetic extreme fallback (6 healers + 1 tank + 1 DPS): tank must hold a tower because no DPS
        // remains after FC, and Notes must NOT emit a contradictory mid-denial line.
        let extreme_no_dps = team_of(&[
            "Resto Druid",
            "Disc Priest",
            "Holy Priest",
            "Holy Pally",
            "Resto Shaman",
            "MW Monk",
            "Prot Warrior",
            "Havoc DH",
        ]);
        let ex_open = opener_texts(Map::Eots, &extreme_no_dps)
            .into_iter()
            .find(|c| c.label == "Open")
            .unwrap();
        assert!(
            ex_open.text.contains("Prot Warrior holds"),
            "{}",
            ex_open.text
        );
        let ex_notes = assignment_texts(Map::Eots, &extreme_no_dps)
            .into_iter()
            .find(|c| c.label == "Notes")
            .map(|c| c.text)
            .unwrap_or_default();
        assert!(
            !ex_notes.contains("stops their flag pickups"),
            "tower-holding tank must not be told to stay mid: {ex_notes}"
        );
    }

    #[test]
    fn b14_tok_orbs_quick_calls() {
        let secs = generate(Map::Tok, Side::Alliance, &Team::new());
        let quick: Vec<&str> = secs[3].callouts.iter().map(|c| c.text.as_str()).collect();
        assert!(
            !quick.contains(&"Grab orbs before we fight"),
            "old broad orb quick call remained"
        );
        for expected in [
            "Take 2 near orbs, then group",
            "Low carrier - walk out of center",
        ] {
            assert!(
                quick.contains(&expected),
                "TOK missing quick call {expected:?}"
            );
            assert!(expected.len() < 40);
        }

        // F1 regression: TOK opening assigns 2 near orb carriers (never 3) so Open never contradicts
        // B14 ("Take 2 near orbs, then group") or T4 Notes ("Heavy enemy cleave, hold 2 orbs").
        let normal = team_of(&STANDARD);
        let normal_open = opener_texts(Map::Tok, &normal)
            .into_iter()
            .find(|c| c.label == "Open")
            .unwrap();
        let lead = normal_open.text.split(" grab near orbs").next().unwrap();
        assert!(
            lead.contains(" and ") && !lead.contains(", and "),
            "TOK normal opener should name 2 opening carriers, not 3: {}",
            normal_open.text
        );
        assert!(
            normal_open
                .text
                .contains("2 near first, 3rd after we win fight, never 4"),
            "{}",
            normal_open.text
        );

        let mut t4_team = team_of(&STANDARD);
        t4_team.enemy_specs = vec![id("Unholy DK"), id("Aff Lock"), id("Shadow Priest")];
        let t4_ops = opener_texts(Map::Tok, &t4_team);
        let t4_open = t4_ops.iter().find(|c| c.label == "Open").unwrap();
        let t4_notes = t4_ops.iter().find(|c| c.label == "Notes").unwrap();
        let t4_lead = t4_open.text.split(" grab near orbs").next().unwrap();
        assert!(
            t4_lead.contains(" and ") && !t4_lead.contains(", and "),
            "TOK T4 opener must assign 2 carriers, not 3: {}",
            t4_open.text
        );
        assert!(
            t4_open.text.contains("heavy enemy cleave so only hold 2"),
            "{}",
            t4_open.text
        );
        assert!(
            !t4_open.text.contains("hold 2-3") && !t4_open.text.contains("3rd"),
            "{}",
            t4_open.text
        );
        assert!(
            t4_notes.text.contains("Heavy enemy cleave, hold 2 orbs"),
            "{}",
            t4_notes.text
        );

        // Even with 3+ distinct top ranged DPS, TOK opening still assigns exactly 2 near orb carriers.
        let mut three_ranged = team_of(&[
            "Resto Druid",
            "Disc Priest",
            "Shadow Priest",
            "Aff Lock",
            "Balance Druid",
            "Devourer DH",
            "Arms Warrior",
            "Sub Rogue",
        ]);
        three_ranged.enemy_specs = vec![id("Unholy DK"), id("Aff Lock"), id("Shadow Priest")];
        let tr_open = opener_texts(Map::Tok, &three_ranged)
            .into_iter()
            .find(|c| c.label == "Open")
            .unwrap();
        let tr_lead = tr_open.text.split(" grab near orbs").next().unwrap();
        assert_eq!(tr_lead, "Shadow Priest and Aff Lock", "{}", tr_open.text);
    }

    #[test]
    fn b15_node_maps_include_two_cc_dr_mid_line() {
        let expected = "They're immune after 2 of the same CC, so start the cap on the first one.";
        assert_eq!(expected.len(), 73);
        for map in [Map::Ab, Map::Bfg, Map::Dwg] {
            let secs = generate(map, Side::Alliance, &team_of(&STANDARD));
            assert!(
                secs[2].callouts.iter().any(|c| c.text == expected),
                "{map:?} missing B15 two-CC DR line in Rules & mid-game"
            );
            assert!(
                secs[1]
                    .callouts
                    .iter()
                    .all(|c| !c.text.contains("immune after 2")),
                "{map:?} B15 belongs in mid, not Notes"
            );
        }
        for map in [Map::Eots, Map::Ssm, Map::Tok, Map::Dhr, Map::Wsg, Map::Tp] {
            let secs = generate(map, Side::Alliance, &team_of(&STANDARD));
            assert!(
                secs.iter()
                    .flat_map(|s| s.callouts.iter())
                    .all(|c| c.text != expected),
                "non-node map {map:?} should not include B15 node-cap DR line"
            );
        }
    }

    #[test]
    fn b18_deduped_lines_and_carrier_rule_by_tank_presence() {
        // EOTS: overstated "3 towers beats any flag race" removed, replaced with deny-the-flag wording.
        let eots_all: Vec<String> = generate(Map::Eots, Side::Alliance, &team_of(&STANDARD))
            .into_iter()
            .flat_map(|s| s.callouts.into_iter().map(|c| c.text))
            .collect();
        assert!(
            eots_all
                .iter()
                .all(|t| !t.contains("3 towers beats any flag race"))
        );
        assert!(
            eots_all
                .iter()
                .any(|t| t.contains("3 towers wins if we also deny the flag."))
        );

        // TOK: Bubble/BoP is not duplicated when a Paladin is present, and omitted on full no-Paladin teams.
        let with_pally = team_of(&NO_TANK_NO_STEALTH);
        let tok_pally = generate(Map::Tok, Side::Alliance, &with_pally);
        let pally_bop_count: usize = tok_pally
            .iter()
            .flat_map(|s| s.callouts.iter())
            .filter(|c| c.text.contains("Bubble") || c.text.contains("BoP"))
            .count();
        assert_eq!(
            pally_bop_count, 1,
            "Paladin team should see Bubble/BoP exactly once (in Notes)"
        );
        assert!(
            tok_pally[1]
                .callouts
                .iter()
                .any(|c| c.label == "Notes" && c.text.contains("Bubble/BoP"))
        );

        let no_pally_full = team_of(&STANDARD);
        let tok_no_pally = generate(Map::Tok, Side::Alliance, &no_pally_full);
        assert!(
            tok_no_pally[2]
                .callouts
                .iter()
                .all(|c| !c.text.contains("Bubble")),
            "full no-Paladin team should not see Bubble/BoP rule"
        );
        let tok_empty = generate(Map::Tok, Side::Alliance, &Team::new());
        assert!(
            tok_empty[2]
                .callouts
                .iter()
                .any(|c| c.text.contains("Bubble and BoP don't work on carriers.")),
            "empty team keeps general Bubble/BoP rule"
        );

        // WSG / TP: Carrier rule tailors by tank presence.
        let tank_full = team_of(&STANDARD);
        let tank_partial = team_of(&["Prot Warrior", "Resto Druid"]);
        let no_tank_full = team_of(&NO_TANK_NO_STEALTH);
        let no_tank_partial = team_of(&["Resto Druid", "Frost Mage"]);
        for map in [Map::Wsg, Map::Tp] {
            let carrier_of = |t: &Team| -> String {
                generate(map, Side::Alliance, t)[2]
                    .callouts
                    .iter()
                    .find(|c| c.label == "Carrier")
                    .expect("Carrier rule")
                    .text
                    .clone()
            };
            for t in [&tank_full, &tank_partial] {
                let c_rule = carrier_of(t);
                assert!(
                    c_rule
                        .starts_with("Tank match, so tank carries with no Empowered Carrier buff"),
                    "{map:?}: {c_rule}"
                );
                assert!(!c_rule.contains("No tank"), "{map:?}: {c_rule}");
            }
            let nt_rule = carrier_of(&no_tank_full);
            assert!(
                nt_rule.starts_with("No tank match, so our FC gets Empowered Carrier"),
                "{map:?}: {nt_rule}"
            );
            assert!(!nt_rule.contains("Tank match"), "{map:?}: {nt_rule}");
            for t in [&Team::new(), &no_tank_partial] {
                let gen_rule = carrier_of(t);
                assert!(
                    gen_rule.contains("Tank match means") && gen_rule.contains("No tank means"),
                    "{map:?}: {gen_rule}"
                );
            }
        }

        // DHR: cart quick calls name the source ("mid").
        let dhr_secs = generate(Map::Dhr, Side::Alliance, &Team::new());
        let dhr_quick: Vec<&str> = dhr_secs[3]
            .callouts
            .iter()
            .map(|c| c.text.as_str())
            .collect();
        assert!(dhr_quick.contains(&"Their cart free - 2 from mid"));
        assert!(dhr_quick.contains(&"Our cart neutral - 2 from mid"));
    }

    #[test]
    fn enemy_intel_all_nine_maps_priority_boundaries_and_chat_budget() {
        let five_label_specs = vec![
            id("Guardian Druid"),
            id("Pres Evoker"),
            id("Disc Priest"),
            id("Unholy DK"),
            id("Frost DK"),
            id("Fury Warrior"),
            id("Arms Warrior"),
        ];
        let caster_specs = vec![
            id("Frost Mage"),
            id("Fire Mage"),
            id("MM Hunter"),
            id("Devourer DH"),
        ];

        // 1. Empty team guard: even with max enemy counts and 5-label enemy specs, no orphan Notes.
        let mut empty_with_intel = Team::new();
        empty_with_intel.enemy_stealth = 8;
        empty_with_intel.enemy_knocks = 8;
        empty_with_intel.enemy_specs = five_label_specs.clone();
        for map in Map::ALL {
            for side in [Side::Alliance, Side::Horde] {
                let secs = generate(map, side, &empty_with_intel);
                assert!(
                    secs[1].callouts.is_empty(),
                    "{map:?} empty team emitted orphan assignments"
                );
                assert!(secs[1].note.is_some());
            }
        }

        // 2. Knock-sensitive maps (AB, DHR, EOTS, SSM, TP) emit knock clauses at knocks >= 2;
        //    non-knock maps (BFG, DWG, TOK, WSG) never emit knock clauses even at knocks == 8.
        for map in Map::ALL {
            let mut knocks_only = team_of(&STANDARD);
            knocks_only.enemy_knocks = 8;
            let notes = assignment_texts(map, &knocks_only)
                .into_iter()
                .find(|c| c.label == "Notes")
                .map(|c| c.text)
                .unwrap_or_default();
            let has_knock_clause = notes.contains("8 knocks");
            let knock_sensitive =
                matches!(map, Map::Ab | Map::Dhr | Map::Eots | Map::Ssm | Map::Tp);
            assert_eq!(
                has_knock_clause, knock_sensitive,
                "{map:?} knock clause mismatch (notes={notes:?})"
            );
        }

        // 3. Per-map priority precedence (1-enemy-clause cap):
        //    WSG/TP: Mobile FC > stealth; EOTS/SSM: knocks > stealth; AB/DHR/TP: stealth > knocks.
        let mut both_counts = team_of(&STANDARD);
        both_counts.enemy_stealth = 2;
        both_counts.enemy_knocks = 2;
        for map in [Map::Eots, Map::Ssm] {
            let notes = assignment_texts(map, &both_counts)
                .into_iter()
                .find(|c| c.label == "Notes")
                .expect("Notes");
            assert!(
                notes.text.contains("2 knocks") && !notes.text.contains("2 stealth"),
                "{map:?}: {}",
                notes.text
            );
        }
        for map in [Map::Ab, Map::Dhr, Map::Tp] {
            let notes = assignment_texts(map, &both_counts)
                .into_iter()
                .find(|c| c.label == "Notes")
                .expect("Notes");
            assert!(
                notes.text.contains("2 stealth") && !notes.text.contains("2 knocks"),
                "{map:?}: {}",
                notes.text
            );
        }
        let mut fc_and_stealth = team_of(&STANDARD);
        fc_and_stealth.enemy_stealth = 4;
        fc_and_stealth.enemy_specs = vec![id("Guardian Druid")];
        for map in [Map::Wsg, Map::Tp] {
            let notes = assignment_texts(map, &fc_and_stealth)
                .into_iter()
                .find(|c| c.label == "Notes")
                .expect("Notes");
            assert!(
                notes.text.contains("Their FC is slippery") && !notes.text.contains("4 stealth"),
                "{map:?}: {}",
                notes.text
            );
        }

        // 4. All 9 maps x both sides x manual 0..=8 stealth/knocks x imported enemy specs stay <= 255 bytes.
        let configs: [(u8, u8, &[u8]); 7] = [
            (0, 0, &[]),
            (2, 0, &[]),
            (0, 2, &[]),
            (8, 8, &[]),
            (8, 2, &five_label_specs),
            (2, 8, &five_label_specs),
            (8, 8, &caster_specs),
        ];
        for (st, kn, especs) in configs {
            let mut t = team_of(&STANDARD);
            t.enemy_stealth = st;
            t.enemy_knocks = kn;
            t.enemy_specs = especs.to_vec();
            for map in Map::ALL {
                for side in [Side::Alliance, Side::Horde] {
                    let secs = generate(map, side, &t);
                    let mut pregate_and_assign_lines = 0usize;
                    for (s_idx, sec) in secs.iter().enumerate() {
                        for co in &sec.callouts {
                            for prefix in Prefix::ALL {
                                let lines = split(&co.text, prefix);
                                if s_idx <= 1 && prefix == Prefix::Bg {
                                    pregate_and_assign_lines += lines.len();
                                }
                                for line in lines {
                                    assert!(
                                        line.len() <= CHAT_LIMIT,
                                        "{map:?} {side:?} ({st},{kn}) >255B: {line}"
                                    );
                                    assert!(line.is_ascii() && !line.contains('|'), "{line}");
                                }
                            }
                        }
                    }
                    assert!(
                        pregate_and_assign_lines <= 3,
                        "{map:?} {side:?} ({st},{kn}) exceeded 3 pregate/assignment lines: {pregate_and_assign_lines}"
                    );
                }
            }
        }
    }

    /// `cargo test print_samples -- --ignored --nocapture` prints sample output for review.
    #[test]
    #[ignore]
    fn print_samples() {
        let comps: [(&str, Vec<&str>); 16] = [
            ("empty", vec![]),
            ("rogue + havoc", ROGUE_HAVOC.to_vec()),
            ("standard", STANDARD.to_vec()),
            ("no tank, no stealth", NO_TANK_NO_STEALTH.to_vec()),
            ("one healer", ONE_HEALER.to_vec()),
            ("no healer", NO_HEALER.to_vec()),
            (
                "three healers",
                vec![
                    "Holy Priest",
                    "Resto Shaman",
                    "MW Monk",
                    "Brew Monk",
                    "Outlaw Rogue",
                    "Demo Lock",
                    "Fury Warrior",
                    "Dev Evoker",
                ],
            ),
            (
                "heavy melee",
                vec![
                    "Holy Pally",
                    "Disc Priest",
                    "Veng DH",
                    "Sub Rogue",
                    "Arms Warrior",
                    "Ret Pally",
                    "Unholy DK",
                    "Frost Mage",
                ],
            ),
            ("partial", vec!["Sub Rogue", "Sub Rogue", "Resto Druid"]),
            (
                "heavy ranged",
                vec![
                    "Resto Shaman",
                    "Pres Evoker",
                    "Frost Mage",
                    "Fire Mage",
                    "Ele Shaman",
                    "Aff Lock",
                    "MM Hunter",
                    "Balance Druid",
                ],
            ),
            (
                "double rogue",
                vec![
                    "Resto Druid",
                    "Holy Priest",
                    "Sub Rogue",
                    "Sin Rogue",
                    "Frost Mage",
                    "Arms Warrior",
                    "Ret Pally",
                    "BM Hunter",
                ],
            ),
            (
                "partial 4",
                vec!["Frost Mage", "Ret Pally", "Disc Priest", "Blood DK"],
            ),
            ("solo healer", vec!["Resto Druid"]),
            ("solo rogue", vec!["Sub Rogue"]),
            ("solo mage", vec!["Frost Mage"]),
            (
                "seven, no tank yet",
                vec![
                    "Resto Druid",
                    "Disc Priest",
                    "Sub Rogue",
                    "Frost Mage",
                    "Frost Mage",
                    "Ele Shaman",
                    "Havoc DH",
                ],
            ),
        ];
        for (label, names) in comps {
            let team = team_of(&names);
            for map in Map::ALL {
                println!("=== {} [{label}] {:?}", map.code(), names);
                for sec in generate(map, Side::Alliance, &team) {
                    println!("  -- {}", sec.title);
                    for co in &sec.callouts {
                        for l in split(&co.text, Prefix::Bg) {
                            println!("  [{}] {}", l.len(), l);
                        }
                    }
                }
            }
        }
    }
}
