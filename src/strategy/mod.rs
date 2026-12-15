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
}

/// One logical chat message. `text` has no prefix; the splitter adds it.
#[derive(Clone, Debug)]
pub struct Callout {
    pub label: &'static str,
    pub text: String,
}

pub fn c(label: &'static str, text: impl Into<String>) -> Callout {
    Callout { label, text: text.into() }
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
    let (mut openers, mut rules): (Vec<Callout>, Vec<Callout>) =
        plan.pregate.into_iter().partition(|co| co.label.eq_ignore_ascii_case("Open"));
    if openers.is_empty() {
        openers = std::mem::take(&mut rules);
    }
    let mut mid_and_rules = rules;
    mid_and_rules.extend(plan.mid);
    vec![
        Section { title: "Pre-gate", note: None, callouts: openers },
        Section { title: "Assignments", note, callouts: assignments },
        Section { title: "Rules & mid-game", note: None, callouts: mid_and_rules },
        Section { title: "Quick calls", note: None, callouts: plan.quick },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chat::{split, Prefix, CHAT_LIMIT};
    use crate::comp::MAX_TEAM;
    use crate::specs::{Role, SPECS, SPEC_COUNT};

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
        (0..SPEC_COUNT as u8).filter(|&i| f(SPECS[i as usize].role)).collect()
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
            let stealthy: Vec<u8> = (0..SPEC_COUNT as u8).filter(|&i| SPECS[i as usize].stealth >= 2).collect();
            let none: Vec<u8> = (0..SPEC_COUNT as u8).filter(|&i| SPECS[i as usize].stealth == 0).collect();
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
                            assert!(!sec.callouts.is_empty(), "{map:?} {side:?} {} empty", sec.title);
                        }
                        for co in &sec.callouts {
                            for prefix in Prefix::ALL {
                                let lines = split(&co.text, prefix);
                                assert!(!lines.is_empty(), "{map:?} {:?} gave no lines", co.text);
                                for line in lines {
                                    checked += 1;
                                    assert!(line.len() <= CHAT_LIMIT, "{} bytes: {line}", line.len());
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
            generate(m, s, &t).iter().flat_map(|x| x.callouts.iter().map(|c| c.text.clone())).collect::<Vec<_>>().join(" ")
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

    const STANDARD: [&str; 8] = ["Resto Druid", "Disc Priest", "Prot Warrior", "Sub Rogue", "Frost Mage", "Frost Mage", "Ele Shaman", "Arms Warrior"];
    const NO_TANK_NO_STEALTH: [&str; 8] = ["Holy Pally", "MW Monk", "BM Hunter", "Fire Mage", "Havoc DH", "Ret Pally", "Aff Lock", "WW Monk"];
    const ONE_HEALER: [&str; 8] = ["Pres Evoker", "Guardian Druid", "Sin Rogue", "Arms Warrior", "Balance Druid", "Unholy DK", "MM Hunter", "Destro Lock"];
    const NO_HEALER: [&str; 8] = ["Blood DK", "Sub Rogue", "Arms Warrior", "Ret Pally", "Frost Mage", "Ele Shaman", "BM Hunter", "Havoc DH"];

    #[test]
    fn tank_carries_and_no_empowered_carrier() {
        let team = team_of(&STANDARD);
        for map in [Map::Wsg, Map::Tp] {
            let ops = opener_texts(map, &team);
            let open = ops.iter().find(|c| c.label == "Open").expect("Open line");
            assert!(open.text.starts_with("Prot Warrior is FC (tank match so no carrier buff"), "{}", open.text);
            assert!(ops.iter().all(|c| !c.text.contains("carrier buff is up")));
        }
    }

    #[test]
    fn no_tank_gives_non_tank_carrier_and_buff() {
        let team = team_of(&NO_TANK_NO_STEALTH);
        for map in [Map::Wsg, Map::Tp] {
            let ops = opener_texts(map, &team);
            let open = ops.iter().find(|c| c.label == "Open").expect("Open line");
            let fc_name = open.text.split(" is FC").next().unwrap();
            let s = SPECS.iter().find(|s| s.short == fc_name).expect("FC is one named spec");
            assert_ne!(s.role, Role::Tank);
            assert_ne!(s.role, Role::Healer, "a mobile DPS exists, so a healer should not carry");
            assert!(open.text.contains("carrier buff is up"), "{}", open.text);
        }
    }

    #[test]
    fn healer_count_changes_wording() {
        let two = team_of(&STANDARD);
        let one = team_of(&ONE_HEALER);
        let zero = team_of(&NO_HEALER);
        for map in Map::ALL {
            let join = |t: &Team| opener_texts(map, t).iter().map(|c| c.text.clone()).collect::<Vec<_>>().join(" ");
            let z = join(&zero);
            assert!(z.contains("No healer,"), "{map:?} zero healers: {z}");
            let o = join(&one);
            assert!(
                o.contains("peel them first") || o.contains("stays on FC") || o.contains("thin heals so only hold 2"),
                "{map:?} one healer: {o}"
            );
            let t = join(&two);
            assert!(
                !t.contains("No healer,") && !t.contains("peel them first") && !t.contains("thin heals"),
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
            let all = opener_texts(map, &team).iter().map(|c| c.text.clone()).collect::<Vec<_>>().join(" ");
            for bad in ["No healer,", "No stealth,", "No knocks,", "thin heals", "no mobile DPS", "FC runs solo", "No fast carrier"] {
                assert!(!all.contains(bad), "{map:?} partial team says {bad:?}: {all}");
            }
        }
    }

    #[test]
    fn quick_calls_are_short() {
        for map in Map::ALL {
            for side in [Side::Alliance, Side::Horde] {
                for co in &generate(map, side, &Team::new())[3].callouts {
                    assert!(co.text.len() < 60, "{map:?} quick call too long: {}", co.text);
                    let words = co.text.split_whitespace().filter(|w| *w != "-").count();
                    assert!((3..=8).contains(&words), "{map:?} quick call has {words} words: {}", co.text);
                }
            }
        }
    }

    /// Leap of Faith and Rescue move allies only: a Priest must never be told to pull an enemy.
    #[test]
    fn ally_grip_never_pulls_enemies() {
        let team = team_of(&["Disc Priest", "Resto Shaman", "Arms Warrior", "Sub Rogue", "Frost Mage", "Ret Pally", "BM Hunter", "Havoc DH"]);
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
            notes.text.contains("Holy Priest pulls our FC out") && notes.text.contains("Frost DK grips EFC into us"),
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
            "FC", "EFC", "BS", "LM", "GM", "ST", "WW", "LH", "DR", "MT", "FR", "FRR", "BE", "GY", "BGs", "HP", "DPS", "DH", "DK", "MW",
            "BM", "MM", "AB", "BFG", "DWG", "EOTS", "SSM", "TOK", "TP", "WSG", "DHR", "BoP", "CDs",
        ];
        let teams = sample_teams();
        for map in Map::ALL {
            for side in [Side::Alliance, Side::Horde] {
                for team in &teams {
                    for sec in generate(map, side, team) {
                        for co in &sec.callouts {
                            let t = &co.text;
                            assert!(t.len() + 4 <= CHAT_LIMIT, "{map:?} needs a split ({} bytes): {t}", t.len());
                            assert!(t.matches('!').count() <= 1, "{t}");
                            if let Some((tag, _)) = t.split_once(':') {
                                let all_caps_tag = tag.chars().any(|ch| ch.is_ascii_uppercase())
                                    && tag.chars().all(|ch| ch.is_ascii_uppercase() || ch.is_ascii_digit() || " +-".contains(ch));
                                assert!(!all_caps_tag, "{map:?} has ALL-CAPS TAG prefix: {t}");
                            }
                            let lower = t.to_ascii_lowercase();
                            for bad in ["do not", "does not", "cannot"] {
                                assert!(!lower.contains(bad), "{map:?} has uncontracted {bad:?}: {t}");
                            }
                            assert!(!t.contains(" + "), "{map:?} has ' + ' joiner: {t}");
                            let shouty = t
                                .split(|ch: char| !ch.is_ascii_alphanumeric())
                                .filter(|w| w.len() >= 3 && w.chars().all(|ch| ch.is_ascii_uppercase()) && !ABBR.contains(w))
                                .count();
                            assert_eq!(shouty, 0, "{map:?} has shouty caps word: {t}");
                        }
                    }
                }
            }
        }
    }

    fn all_texts(map: Map, team: &Team) -> Vec<Callout> {
        generate(map, Side::Alliance, team).into_iter().flat_map(|s| s.callouts).collect()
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
        let with_knocker = team_of(&["Resto Druid", "Disc Priest", "Prot Warrior", "Sub Rogue", "BM Hunter", "Dev Evoker", "Ele Shaman", "Arms Warrior"]);
        let lm_k = assignment_texts(Map::Ab, &with_knocker).into_iter().find(|c| c.label == "Main").unwrap();
        assert!(lm_k.text.contains("knocks them off the cliff before anyone fears"), "{}", lm_k.text);

        // Mages, Hunters, and Enh/Resto Shamans are never called out as cliff knockers.
        let no_knocks = team_of(&["Resto Shaman", "Disc Priest", "Arcane Mage", "Fire Mage", "Frost Mage", "BM Hunter", "MM Hunter", "Enh Shaman"]);
        let eots = assignment_texts(Map::Eots, &no_knocks);
        assert!(eots.iter().any(|c| c.text.contains("No knocks, so stay off mid edges")), "{eots:?}");
        let lm_std = assignment_texts(Map::Ab, &team_of(&STANDARD)).into_iter().find(|c| c.label == "Main").unwrap();
        assert!(lm_std.text.contains("stay off the cliff edge"), "{}", lm_std.text);
    }

    /// The EOTS FC is never told to cap at one tower: that pays the least.
    #[test]
    fn eots_fc_waits_for_two_towers() {
        for names in [&STANDARD[..], &ONE_HEALER[..], &NO_HEALER[..]] {
            let ops = opener_texts(Map::Eots, &team_of(names));
            let open = ops.iter().find(|c| c.label == "Open").unwrap();
            assert!(open.text.contains("cap only once we hold 2 towers") && !open.text.contains("nearest held tower"), "{}", open.text);
        }
        let pre = &generate(Map::Eots, Side::Alliance, &Team::new())[0].callouts;
        assert!(pre.iter().all(|c| !c.text.contains("75, 85")), "Blitz flag values are unverified");
    }

    /// Grips come from players in the fight, not from a tower holder or the cart pair.
    #[test]
    fn grips_skip_players_on_other_jobs() {
        let team = team_of(&ONE_HEALER);
        let eots = opener_texts(Map::Eots, &team);
        assert!(eots.iter().find(|c| c.label == "Open").unwrap().text.contains("Unholy DK holds"));
        assert!(eots.iter().filter(|c| c.label == "Notes").all(|c| !c.text.contains("Unholy DK")));
        let dhr = opener_texts(Map::Dhr, &team);
        assert!(dhr.iter().find(|c| c.label == "Open").unwrap().text.contains("Unholy DK"));
        assert!(dhr.iter().filter(|c| c.label == "Notes").all(|c| !c.text.contains("Unholy DK")));
    }

    /// With few players entered, a Rogue is never named for a job most fillers would
    /// do better (carrier, holder, sitter), and missing-player claims never fire.
    #[test]
    fn partial_teams_do_not_hand_jobs_to_poor_fits() {
        for names in [&["Sub Rogue"][..], &["Sub Rogue", "Sub Rogue", "Resto Druid"][..]] {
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
        let team = team_of(&["Resto Druid", "Disc Priest", "Sub Rogue", "Frost Mage", "Frost Mage", "Ele Shaman", "Havoc DH", "Arms Warrior"]);
        let eots = opener_texts(Map::Eots, &team);
        assert!(eots.iter().any(|c| c.text.contains("Havoc DH grabs flag at mid")), "{eots:?}");
        let dhr = opener_texts(Map::Dhr, &team);
        assert!(dhr.iter().any(|c| c.text.starts_with("Havoc DH carries crystal")), "{dhr:?}");
    }

    /// With no tank on SSM, a Rogue does not anchor the cart circle over a durable melee.
    #[test]
    fn ssm_anchor_prefers_durable_over_stealth() {
        let team = team_of(&["Resto Druid", "Holy Priest", "Sub Rogue", "Sin Rogue", "Frost Mage", "Arms Warrior", "Ret Pally", "BM Hunter"]);
        let open = opener_texts(Map::Ssm, &team).into_iter().find(|c| c.label == "Open").unwrap();
        assert!(open.text.contains("no tank, Ret Pally anchor circle"), "{}", open.text);
    }

    const ROGUE_HAVOC: [&str; 8] = ["Resto Druid", "Disc Priest", "Prot Warrior", "Sub Rogue", "Frost Mage", "Havoc DH", "Ele Shaman", "Arms Warrior"];

    /// The flag-map defender fights mid first and is never parked in the flag room
    /// from the gate, and is not also named as FC or escort.
    #[test]
    fn flag_defender_fights_mid_first() {
        for names in [&ROGUE_HAVOC[..], &["Resto Druid", "Holy Priest", "Sub Rogue", "Sin Rogue", "Frost Mage", "Arms Warrior", "Ret Pally", "BM Hunter"][..]] {
            let team = team_of(names);
            for map in [Map::Wsg, Map::Tp] {
                for co in all_texts(map, &team) {
                    let lower = co.text.to_ascii_lowercase();
                    for bad in ["flag room", "stop the pickup", "stops the pickup", "stays near", "stays home"] {
                        assert!(!lower.contains(bad), "{map:?}: {}", co.text);
                    }
                }
                let ops = opener_texts(map, &team);
                let open = ops.iter().find(|c| c.label == "Open").expect("Open line");
                let main = ops.iter().find(|c| c.label == "Main").expect("Main line");
                let who = main.text.split(". ").nth(1).unwrap().split(" fights").next().unwrap();
                assert!(main.text.contains("fights mid first, then drops back to catch EFC on the way out"), "{}", main.text);
                assert!(!open.text.contains(who), "{map:?} defender {who} also in Open: {}", open.text);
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
                main.text.split(" carries crystal").next().unwrap().to_string()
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
        let guardian = team_of(&["Resto Druid", "Disc Priest", "Guardian Druid", "Frost Mage", "Ele Shaman", "Arms Warrior", "Ret Pally", "Aff Lock"]);
        let brew = team_of(&["Holy Priest", "Resto Shaman", "Brew Monk", "Havoc DH", "Frost Mage", "Arms Warrior", "Ret Pally", "Aff Lock"]);
        let blood_ww = team_of(&["Holy Priest", "Resto Shaman", "Blood DK", "WW Monk", "Frost Mage", "Arms Warrior", "Ret Pally", "Aff Lock"]);
        for map in [Map::Eots, Map::Dhr] {
            assert_eq!(carrier_name(map, &fast), "Havoc DH", "{map:?}");
            assert_eq!(carrier_name(map, &guardian), "Guardian Druid", "{map:?}");
            assert_eq!(carrier_name(map, &brew), "Brew Monk", "{map:?}");
            assert_eq!(carrier_name(map, &blood_ww), "WW Monk", "{map:?}");
        }
        // A healer carries only when no non-healer has mobility 2+.
        let slow = team_of(&["Resto Druid", "Holy Pally", "Blood DK", "Ret Pally", "Ele Shaman", "Aff Lock", "Demo Lock", "Unholy DK"]);
        assert_eq!(carrier_name(Map::Eots, &slow), "Resto Druid");
        assert_eq!(carrier_name(Map::Dhr, &slow), "Resto Druid");
        let mage = team_of(&["Resto Druid", "Holy Pally", "Blood DK", "Ret Pally", "Frost Mage", "Aff Lock", "Demo Lock", "Unholy DK"]);
        assert_eq!(carrier_name(Map::Eots, &mage), "Frost Mage");
    }

    /// WSG and TP still hand the flag to the tank when the team has one.
    #[test]
    fn flag_maps_keep_tank_carrier() {
        for names in [&ROGUE_HAVOC[..], &STANDARD[..], &["Holy Priest", "Resto Shaman", "Blood DK", "WW Monk", "Havoc DH", "Arms Warrior", "Ret Pally", "Aff Lock"][..]] {
            let team = team_of(names);
            let tank = names.iter().find(|n| SPECS[id(n) as usize].role == Role::Tank).unwrap();
            for map in [Map::Wsg, Map::Tp] {
                assert_eq!(carrier_name(map, &team), *tank, "{map:?}");
            }
        }
    }

    #[test]
    fn enemy_intel_adds_counter_warnings() {
        let mut team = team_of(&STANDARD);
        team.enemy_stealth = 2;
        team.enemy_knocks = 3;
        let eots = assignment_texts(Map::Eots, &team);
        let notes = eots.iter().find(|c| c.label == "Notes").expect("EOTS Notes");
        assert!(notes.text.contains("2 stealth") && notes.text.contains("3 knocks"), "{}", notes.text);
        // TOK has neither stealth-cap warning nor cliff-knock warning.
        let tok = assignment_texts(Map::Tok, &team);
        assert!(tok.iter().all(|c| !c.text.contains("2 stealth") && !c.text.contains("3 knocks")));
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
            team_of(&["Pres Evoker", "Guardian Druid", "Balance Druid", "Shadow Priest", "Devourer DH", "Destro Lock", "Ret Pally", "Blood DK"]),
            // 3 healers + grips + knocks + DH + Warlock + Paladin
            team_of(&["Pres Evoker", "Resto Shaman", "Holy Priest", "Veng DH", "Balance Druid", "Demo Lock", "Ret Pally", "Sin Rogue"]),
            // 6 unique knockers (stress-tests EOTS Msg 2 length)
            team_of(&["Balance Druid", "Guardian Druid", "Resto Druid", "Dev Evoker", "Pres Evoker", "Aug Evoker", "Ele Shaman", "WW Monk"]),
            // Heavy melee no tank
            team_of(&["Resto Shaman", "Disc Priest", "Sin Rogue", "Outlaw Rogue", "Arms Warrior", "Fury Warrior", "Ret Pally", "Unholy DK"]),
            // Heavy ranged no tank
            team_of(&["Resto Shaman", "Pres Evoker", "Balance Druid", "Shadow Priest", "Destro Lock", "Demo Lock", "Arcane Mage", "Devourer DH"]),
        ];
        // Duplicate-spec team with max-length 16-char bridge player names.
        let mut dup_named = Team::new();
        for (spec_short, nm) in [
            ("Pres Evoker", "Longplayername01"),
            ("Pres Evoker", "Longplayername02"),
            ("Balance Druid", "Longplayername03"),
            ("Balance Druid", "Longplayername04"),
            ("Shadow Priest", "Longplayername05"),
            ("Shadow Priest", "Longplayername06"),
            ("Destro Lock", "Longplayername07"),
            ("Destro Lock", "Longplayername08"),
        ] {
            dup_named.add_named(id(spec_short), Some(nm.to_string()));
        }
        worst_cases.push(dup_named);

        // Clone every non-empty team with max enemy intel (enemy_stealth=3, enemy_knocks=3).
        let with_intel: Vec<Team> = worst_cases
            .iter()
            .filter(|t| !t.is_empty())
            .cloned()
            .map(|mut t| {
                t.enemy_stealth = 3;
                t.enemy_knocks = 3;
                t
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
                        assert_eq!(pregate_lines, 1, "{map:?} {side:?} empty team had {pregate_lines} lines");
                    } else {
                        assert!(
                            pregate_lines <= 3,
                            "{map:?} {side:?} exceeded 3 pre-gate lines ({pregate_lines}): {:?}",
                            secs[0..2].iter().flat_map(|s| s.callouts.iter()).collect::<Vec<_>>()
                        );
                    }
                    max_pregate_lines = max_pregate_lines.max(pregate_lines);

                    for sec in &secs {
                        for co in &sec.callouts {
                            let lines = split(&co.text, Prefix::Bg);
                            assert_eq!(lines.len(), 1, "{map:?} {side:?} split into {} lines: {}", lines.len(), co.text);
                            assert!(lines[0].len() <= CHAT_LIMIT, "{map:?} {side:?} >255B ({}): {}", lines[0].len(), lines[0]);
                            max_line_bytes = max_line_bytes.max(lines[0].len());
                            if let Some((tag, _)) = co.text.split_once(':') {
                                let all_caps_tag = tag.chars().any(|ch| ch.is_ascii_uppercase())
                                    && tag.chars().all(|ch| ch.is_ascii_uppercase() || ch.is_ascii_digit() || " +-".contains(ch));
                                assert!(!all_caps_tag, "{map:?} ALL-CAPS TAG: {}", co.text);
                            }
                            let lower = co.text.to_ascii_lowercase();
                            for bad in ["do not", "does not", "cannot"] {
                                assert!(!lower.contains(bad), "{map:?} uncontracted {bad:?}: {}", co.text);
                            }
                            assert!(!co.text.contains(" + "), "{map:?} ' + ' joiner: {}", co.text);
                        }
                    }
                }
            }
        }
        assert!(max_pregate_lines <= 3);
        assert!(max_line_bytes <= CHAT_LIMIT);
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
            ("three healers", vec!["Holy Priest", "Resto Shaman", "MW Monk", "Brew Monk", "Outlaw Rogue", "Demo Lock", "Fury Warrior", "Dev Evoker"]),
            ("heavy melee", vec!["Holy Pally", "Disc Priest", "Veng DH", "Sub Rogue", "Arms Warrior", "Ret Pally", "Unholy DK", "Frost Mage"]),
            ("partial", vec!["Sub Rogue", "Sub Rogue", "Resto Druid"]),
            ("heavy ranged", vec!["Resto Shaman", "Pres Evoker", "Frost Mage", "Fire Mage", "Ele Shaman", "Aff Lock", "MM Hunter", "Balance Druid"]),
            ("double rogue", vec!["Resto Druid", "Holy Priest", "Sub Rogue", "Sin Rogue", "Frost Mage", "Arms Warrior", "Ret Pally", "BM Hunter"]),
            ("partial 4", vec!["Frost Mage", "Ret Pally", "Disc Priest", "Blood DK"]),
            ("solo healer", vec!["Resto Druid"]),
            ("solo rogue", vec!["Sub Rogue"]),
            ("solo mage", vec!["Frost Mage"]),
            ("seven, no tank yet", vec!["Resto Druid", "Disc Priest", "Sub Rogue", "Frost Mage", "Frost Mage", "Ele Shaman", "Havoc DH"]),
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
