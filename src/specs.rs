//! Content file: classes, roles and the 40-spec table (Midnight, patch 12.1.7).
//!
//! Scores are 0-3 and come from `research/spec_traits.md` (updated 2026-12-12). They are
//! relative within a column, not across columns. Rows marked LOW had the weakest
//! sources. Keep one row per spec on one line so the table can be replaced wholesale.
//!
//! `knock` scale from the research: 2-3 true knockbacks or group pulls, 1 a
//! single-target grip or fear. Grips are split by who they move: `grip_enemy`
//! (Death Grip, Gorefiend's Grasp, Sigil of Chains) moves enemies only, and
//! `grip_ally` (Leap of Faith, Rescue) moves allies only.

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, PartialOrd, Ord)]
pub enum Class {
    DeathKnight,
    DemonHunter,
    Druid,
    Evoker,
    Hunter,
    Mage,
    Monk,
    Paladin,
    Priest,
    Rogue,
    Shaman,
    Warlock,
    Warrior,
}

impl Class {
    pub const ALL: [Class; 13] = [
        Class::DeathKnight,
        Class::DemonHunter,
        Class::Druid,
        Class::Evoker,
        Class::Hunter,
        Class::Mage,
        Class::Monk,
        Class::Paladin,
        Class::Priest,
        Class::Rogue,
        Class::Shaman,
        Class::Warlock,
        Class::Warrior,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Class::DeathKnight => "Death Knight",
            Class::DemonHunter => "Demon Hunter",
            Class::Druid => "Druid",
            Class::Evoker => "Evoker",
            Class::Hunter => "Hunter",
            Class::Mage => "Mage",
            Class::Monk => "Monk",
            Class::Paladin => "Paladin",
            Class::Priest => "Priest",
            Class::Rogue => "Rogue",
            Class::Shaman => "Shaman",
            Class::Warlock => "Warlock",
            Class::Warrior => "Warrior",
        }
    }

    /// Official class color as RGB.
    pub fn rgb(self) -> [u8; 3] {
        match self {
            Class::DeathKnight => [0xC4, 0x1E, 0x3A],
            Class::DemonHunter => [0xA3, 0x30, 0xC9],
            Class::Druid => [0xFF, 0x7C, 0x0A],
            Class::Evoker => [0x33, 0x93, 0x7F],
            Class::Hunter => [0xAA, 0xD3, 0x72],
            Class::Mage => [0x3F, 0xC7, 0xEB],
            Class::Monk => [0x00, 0xFF, 0x98],
            Class::Paladin => [0xF4, 0x8C, 0xBA],
            Class::Priest => [0xFF, 0xFF, 0xFF],
            Class::Rogue => [0xFF, 0xF4, 0x68],
            Class::Shaman => [0x00, 0x70, 0xDD],
            Class::Warlock => [0x87, 0x88, 0xEE],
            Class::Warrior => [0xC6, 0x9B, 0x6D],
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Role {
    Tank,
    Healer,
    Melee,
    Ranged,
}

impl Role {
    pub fn is_dps(self) -> bool {
        matches!(self, Role::Melee | Role::Ranged)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Spec {
    /// Official WoW specializationID (e.g. 261 = Subtlety Rogue, 1480 = Devourer DH).
    pub wow_spec_id: u16,
    pub class: Class,
    /// Full spec name, e.g. "Subtlety".
    pub name: &'static str,
    /// Chat name that is unambiguous on its own, e.g. "Sub Rogue".
    pub short: &'static str,
    pub role: Role,
    pub stealth: u8,
    pub mobility: u8,
    pub fc: u8,
    pub sitter: u8,
    pub ninja: u8,
    pub knock: u8,
    pub orb: u8,
    pub duel: u8,
    /// Can pull an enemy at range (EFC, capper, orb carrier).
    pub grip_enemy: bool,
    /// Can pull an ally at range (our FC or orb carrier out of danger).
    pub grip_ally: bool,
}

/// Grip column values: which way the spec's grip moves a target.
#[derive(Clone, Copy)]
enum Grip {
    No,
    Enemy,
    Ally,
}

#[allow(clippy::too_many_arguments)]
const fn s(
    wow_spec_id: u16,
    class: Class,
    name: &'static str,
    short: &'static str,
    role: Role,
    stealth: u8,
    mobility: u8,
    fc: u8,
    sitter: u8,
    ninja: u8,
    knock: u8,
    orb: u8,
    duel: u8,
    grip: Grip,
) -> Spec {
    let grip_enemy = matches!(grip, Grip::Enemy);
    let grip_ally = matches!(grip, Grip::Ally);
    Spec {
        wow_spec_id,
        class,
        name,
        short,
        role,
        stealth,
        mobility,
        fc,
        sitter,
        ninja,
        knock,
        orb,
        duel,
        grip_enemy,
        grip_ally,
    }
}

use Class::*;
use Grip::{Ally, Enemy, No};
use Role::*;

pub const SPEC_COUNT: usize = 40;

#[rustfmt::skip]
pub static SPECS: [Spec; SPEC_COUNT] = [
    //wow_id class       full name        chat name          role    stl mob fc sit nin knk orb duel grip
    s(250,  DeathKnight, "Blood",         "Blood DK",       Tank,   0, 1, 2, 3, 0, 2, 3, 2, Enemy), // Death Grip, Gorefiend's Grasp
    s(251,  DeathKnight, "Frost",         "Frost DK",       Melee,  0, 1, 1, 2, 0, 1, 2, 2, Enemy), // Death Grip
    s(252,  DeathKnight, "Unholy",        "Unholy DK",      Melee,  0, 1, 1, 2, 0, 1, 2, 3, Enemy), // Death Grip
    s(577,  DemonHunter, "Havoc",         "Havoc DH",       Melee,  0, 3, 1, 2, 1, 0, 1, 2, No),
    s(581,  DemonHunter, "Vengeance",     "Veng DH",        Tank,   0, 3, 3, 2, 0, 2, 2, 1, Enemy), // Sigil of Chains
    s(1480, DemonHunter, "Devourer",      "Devourer DH",    Ranged, 0, 3, 1, 2, 1, 0, 1, 2, No),
    s(102,  Druid,       "Balance",       "Balance Druid",  Ranged, 2, 2, 2, 2, 2, 3, 2, 2, No),
    s(103,  Druid,       "Feral",         "Feral Druid",    Melee,  3, 3, 2, 2, 3, 1, 2, 2, No),
    s(104,  Druid,       "Guardian",      "Guardian Druid", Tank,   2, 2, 3, 3, 1, 2, 3, 2, No),
    s(105,  Druid,       "Restoration",   "Resto Druid",    Healer, 2, 2, 2, 2, 2, 2, 2, 1, No),
    s(1467, Evoker,      "Devastation",   "Dev Evoker",     Ranged, 0, 2, 1, 1, 0, 3, 1, 1, Ally),  // Rescue
    s(1468, Evoker,      "Preservation",  "Pres Evoker",    Healer, 0, 2, 3, 2, 0, 3, 1, 1, Ally),  // Rescue
    // LOW: Aug talents were cut in Midnight and no Blitz source was found.
    s(1473, Evoker,      "Augmentation",  "Aug Evoker",     Ranged, 0, 2, 1, 1, 0, 3, 1, 1, Ally),  // Rescue
    s(253,  Hunter,      "Beast Mastery", "BM Hunter",      Ranged, 1, 2, 1, 3, 2, 0, 1, 2, No),
    s(254,  Hunter,      "Marksmanship",  "MM Hunter",      Ranged, 1, 2, 1, 2, 2, 0, 1, 2, No),
    // LOW: 12.1 PvP slow nerfs; Bursting Shot and High Explosive/Implosive Trap removed in Midnight.
    s(255,  Hunter,      "Survival",      "Surv Hunter",    Melee,  1, 2, 1, 2, 2, 0, 1, 2, No),
    s(62,   Mage,        "Arcane",        "Arcane Mage",    Ranged, 1, 2, 1, 2, 2, 0, 0, 1, No),
    s(63,   Mage,        "Fire",          "Fire Mage",      Ranged, 1, 2, 1, 2, 2, 0, 0, 2, No),
    s(64,   Mage,        "Frost",         "Frost Mage",     Ranged, 1, 2, 1, 2, 2, 0, 0, 2, No),
    s(268,  Monk,        "Brewmaster",    "Brew Monk",      Tank,   0, 3, 3, 2, 0, 3, 3, 1, No),
    s(270,  Monk,        "Mistweaver",    "MW Monk",        Healer, 0, 3, 2, 2, 1, 3, 1, 1, No),
    s(269,  Monk,        "Windwalker",    "WW Monk",        Melee,  0, 3, 2, 2, 1, 3, 1, 2, No),
    s(65,   Paladin,     "Holy",          "Holy Pally",     Healer, 0, 1, 1, 2, 0, 0, 2, 1, No),
    s(66,   Paladin,     "Protection",    "Prot Pally",     Tank,   0, 2, 2, 3, 0, 0, 2, 2, No),
    s(70,   Paladin,     "Retribution",   "Ret Pally",      Melee,  0, 1, 1, 3, 1, 0, 1, 3, No),
    s(256,  Priest,      "Discipline",    "Disc Priest",    Healer, 0, 2, 1, 2, 0, 1, 1, 1, Ally),  // Leap of Faith
    s(257,  Priest,      "Holy",          "Holy Priest",    Healer, 0, 2, 1, 2, 0, 1, 1, 1, Ally),  // Leap of Faith
    s(258,  Priest,      "Shadow",        "Shadow Priest",  Ranged, 0, 2, 1, 2, 0, 1, 2, 2, Ally),  // Leap of Faith
    s(259,  Rogue,       "Assassination", "Sin Rogue",      Melee,  3, 3, 1, 2, 3, 0, 0, 2, No),
    s(260,  Rogue,       "Outlaw",        "Outlaw Rogue",   Melee,  3, 3, 1, 2, 3, 0, 1, 2, No),
    s(261,  Rogue,       "Subtlety",      "Sub Rogue",      Melee,  3, 3, 1, 2, 3, 0, 0, 3, No),
    s(262,  Shaman,      "Elemental",     "Ele Shaman",     Ranged, 0, 1, 1, 3, 1, 3, 1, 2, No),
    // Thunderstorm moved to Elemental baseline in Midnight; Enhancement and Restoration have no knockback.
    s(263,  Shaman,      "Enhancement",   "Enh Shaman",     Melee,  0, 2, 1, 2, 1, 0, 1, 2, No),
    s(264,  Shaman,      "Restoration",   "Resto Shaman",   Healer, 0, 1, 1, 2, 1, 0, 1, 1, No),
    // LOW: Midnight kit rework cut Malefic Rapture and Soul Rot; duel score unverified.
    s(265,  Warlock,     "Affliction",    "Aff Lock",       Ranged, 0, 1, 0, 3, 1, 1, 2, 3, No),
    s(266,  Warlock,     "Demonology",    "Demo Lock",      Ranged, 0, 1, 0, 3, 1, 1, 2, 2, No),
    s(267,  Warlock,     "Destruction",   "Destro Lock",    Ranged, 0, 1, 0, 2, 1, 1, 2, 2, No),
    s(71,   Warrior,     "Arms",          "Arms Warrior",   Melee,  0, 2, 1, 2, 0, 1, 2, 3, No),
    s(72,   Warrior,     "Fury",          "Fury Warrior",   Melee,  0, 2, 1, 2, 0, 1, 1, 2, No),
    s(73,   Warrior,     "Protection",    "Prot Warrior",   Tank,   0, 2, 3, 3, 0, 1, 2, 2, No),
];

pub fn spec(id: u8) -> &'static Spec {
    &SPECS[id as usize]
}

/// Resolves an official WoW numeric specializationID to our internal 0..40 index.
pub fn spec_id_by_wow_id(wow_id: u16) -> Option<u8> {
    SPECS
        .iter()
        .position(|s| s.wow_spec_id == wow_id)
        .map(|i| i as u8)
}

/// Spec ids for one class, in table order.
pub fn specs_of(class: Class) -> impl Iterator<Item = u8> {
    SPECS
        .iter()
        .enumerate()
        .filter(move |(_, s)| s.class == class)
        .map(|(i, _)| i as u8)
}

impl Spec {
    /// Spec part of the chat name, used on the class-row buttons ("Sub", "Resto").
    pub fn button(&self) -> &'static str {
        self.short.split(' ').next().unwrap_or(self.short)
    }

    /// T4 enemy rot/cleave deathball specs (used by `Team::enemy_summary`).
    /// Includes Devourer DH (1480); excludes Demo Lock (266) and Fire Mage (63).
    pub fn is_enemy_rot_cleave(&self) -> bool {
        matches!(
            self.wow_spec_id,
            252 | 251 | 265 | 267 | 258 | 102 | 262 | 1467 | 1480 | 72
        )
    }

    /// Silvershard Mines Lava rot/cleave specs kept on the main 5v5 Lava fight rather than
    /// pulled to the mid off-cart by `knock_key`. Distinct from `is_enemy_rot_cleave`:
    /// includes Demo Lock (266) and Fire Mage (63); excludes Devourer DH (1480).
    pub fn is_ssm_lava_rot_cleave(&self) -> bool {
        matches!(
            self.wow_spec_id,
            251 | 252 | 258 | 262 | 265 | 266 | 267 | 1467 | 72 | 63
        )
    }

    /// Balance Druid — premier Silvershard Mines Lava DPS.
    pub fn is_balance_druid(&self) -> bool {
        self.wow_spec_id == 102
    }

    /// Mistweaver Monk — top tie-breaker for no-tank flag carrying.
    pub fn is_mistweaver(&self) -> bool {
        self.wow_spec_id == 270
    }

    /// T3 mobile tank flag carriers (Guardian Druid, Prot Warrior, Brewmaster Monk, Veng DH).
    pub fn is_mobile_tank_fc(&self) -> bool {
        matches!(self.wow_spec_id, 104 | 73 | 268 | 581)
    }

    /// T3/T7 mobile healer flag carriers (Preservation Evoker, Mistweaver Monk).
    pub fn is_mobile_healer_fc(&self) -> bool {
        matches!(self.wow_spec_id, 1468 | 270)
    }

    /// T7 Priest healers (Discipline, Holy) paired with a mobile healer for High Sustain.
    pub fn is_priest_healer(&self) -> bool {
        matches!(self.wow_spec_id, 256 | 257)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn enemy_rot_cleave_and_ssm_lava_rot_cleave_preserve_exact_distinct_sets() {
        let enemy_rot: BTreeSet<u16> = SPECS
            .iter()
            .filter(|s| s.is_enemy_rot_cleave())
            .map(|s| s.wow_spec_id)
            .collect();
        let expected_enemy_rot: BTreeSet<u16> =
            [72, 102, 251, 252, 258, 262, 265, 267, 1467, 1480].into();
        assert_eq!(enemy_rot, expected_enemy_rot);

        let lava_rot: BTreeSet<u16> = SPECS
            .iter()
            .filter(|s| s.is_ssm_lava_rot_cleave())
            .map(|s| s.wow_spec_id)
            .collect();
        let expected_lava_rot: BTreeSet<u16> =
            [63, 72, 251, 252, 258, 262, 265, 266, 267, 1467].into();
        assert_eq!(lava_rot, expected_lava_rot);

        // Explicitly confirm the intentional differences remain distinct.
        assert!(enemy_rot.contains(&1480) && !lava_rot.contains(&1480));
        assert!(lava_rot.contains(&266) && !enemy_rot.contains(&266));
        assert!(lava_rot.contains(&63) && !enemy_rot.contains(&63));
    }

    #[test]
    fn mobile_fc_and_sustain_spec_traits_match_expected_ids() {
        let mobile_tanks: BTreeSet<u16> = SPECS
            .iter()
            .filter(|s| s.is_mobile_tank_fc())
            .map(|s| s.wow_spec_id)
            .collect();
        assert_eq!(mobile_tanks, [73, 104, 268, 581].into());

        let mobile_healers: BTreeSet<u16> = SPECS
            .iter()
            .filter(|s| s.is_mobile_healer_fc())
            .map(|s| s.wow_spec_id)
            .collect();
        assert_eq!(mobile_healers, [270, 1468].into());

        let priest_healers: BTreeSet<u16> = SPECS
            .iter()
            .filter(|s| s.is_priest_healer())
            .map(|s| s.wow_spec_id)
            .collect();
        assert_eq!(priest_healers, [256, 257].into());
    }

    #[test]
    fn specs_table_has_complete_unique_ids_names_and_round_trips() {
        assert_eq!(SPECS.len(), SPEC_COUNT);
        assert_eq!(SPEC_COUNT, 40);

        let mut wow_ids = BTreeSet::new();
        let mut class_spec_names = BTreeSet::new();
        let mut short_names = BTreeSet::new();

        for (idx, s) in SPECS.iter().enumerate() {
            assert!(
                wow_ids.insert(s.wow_spec_id),
                "duplicate wow_spec_id {}",
                s.wow_spec_id
            );
            assert!(
                class_spec_names.insert((s.class, s.name)),
                "duplicate (class, name): ({:?}, {})",
                s.class,
                s.name
            );
            assert!(
                short_names.insert(s.short),
                "duplicate short chat name: {}",
                s.short
            );
            assert!(!s.name.is_empty() && s.name.is_ascii() && !s.name.contains('|'));
            assert!(!s.short.is_empty() && s.short.is_ascii() && !s.short.contains('|'));
            assert!(!s.button().is_empty() && s.short.starts_with(s.button()));
            assert_eq!(spec_id_by_wow_id(s.wow_spec_id), Some(idx as u8));
            assert_eq!(spec(idx as u8).wow_spec_id, s.wow_spec_id);
        }

        assert_eq!(spec_id_by_wow_id(0), None);
        assert_eq!(spec_id_by_wow_id(9999), None);
    }

    #[test]
    fn all_thirteen_classes_have_valid_specs_names_and_colors() {
        assert_eq!(Class::ALL.len(), 13);
        let mut classes = BTreeSet::new();
        let mut names = BTreeSet::new();
        let mut total_specs = 0usize;

        for class in Class::ALL {
            assert!(classes.insert(class));
            assert!(!class.name().is_empty());
            assert!(names.insert(class.name()));
            let rgb = class.rgb();
            assert!(
                rgb[0] > 0 || rgb[1] > 0 || rgb[2] > 0,
                "{class:?} rgb must not be black"
            );

            let ids: Vec<u8> = specs_of(class).collect();
            let expected_count = if class == Class::Druid { 4 } else { 3 };
            assert_eq!(
                ids.len(),
                expected_count,
                "{class:?} expected {expected_count} specs"
            );
            for id in ids {
                assert_eq!(spec(id).class, class);
            }
            total_specs += expected_count;
        }
        assert_eq!(total_specs, SPEC_COUNT);
    }

    #[test]
    fn spec_scores_roles_and_grip_exclusivity_stay_within_invariants() {
        assert!(!Role::Tank.is_dps());
        assert!(!Role::Healer.is_dps());
        assert!(Role::Melee.is_dps());
        assert!(Role::Ranged.is_dps());

        let (mut tanks, mut healers, mut melee, mut ranged) = (0usize, 0usize, 0usize, 0usize);
        for s in &SPECS {
            for score in [
                s.stealth, s.mobility, s.fc, s.sitter, s.ninja, s.knock, s.orb, s.duel,
            ] {
                assert!(score <= 3, "{} has score {score} > 3", s.short);
            }
            assert!(
                !(s.grip_enemy && s.grip_ally),
                "{} cannot grip both enemies and allies",
                s.short
            );
            match s.role {
                Role::Tank => tanks += 1,
                Role::Healer => healers += 1,
                Role::Melee => melee += 1,
                Role::Ranged => ranged += 1,
            }
        }
        assert_eq!(tanks, 6);
        assert_eq!(healers, 7);
        assert_eq!(melee + ranged, 27);
        assert_eq!(SPECS.iter().filter(|s| s.is_balance_druid()).count(), 1);
        assert_eq!(SPECS.iter().filter(|s| s.is_mistweaver()).count(), 1);
    }
}
