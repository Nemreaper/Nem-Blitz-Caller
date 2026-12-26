//! Team model and the helpers that pick players for jobs.

use crate::specs::{Role, SPECS, Spec, spec};

pub const MAX_TEAM: usize = 8;

/// Up to 8 spec ids (with optional player names from NemBlitzBridge) plus optional enemy intel.
#[derive(Clone, Default, PartialEq, Eq, Debug, Hash)]
pub struct Team {
    ids: Vec<u8>,
    names: Vec<Option<String>>,
    pub enemy_stealth: u8,
    pub enemy_knocks: u8,
    /// Optional numeric enemy spec ids (0..40) from the 7th NBC1 field. Empty means unknown.
    pub enemy_specs: Vec<u8>,
}

impl Team {
    pub fn new() -> Self {
        Self::default()
    }

    #[cfg(test)]
    pub fn from_ids(ids: &[u8]) -> Self {
        let taken: Vec<u8> = ids.iter().copied().take(MAX_TEAM).collect();
        let names = vec![None; taken.len()];
        Self {
            ids: taken,
            names,
            enemy_stealth: 0,
            enemy_knocks: 0,
            enemy_specs: Vec::new(),
        }
    }

    pub fn add(&mut self, id: u8) -> bool {
        self.add_named(id, None)
    }

    pub fn add_named(&mut self, id: u8, name: Option<String>) -> bool {
        if self.ids.len() < MAX_TEAM {
            self.ids.push(id);
            self.names.push(name.filter(|s| !s.is_empty()));
            true
        } else {
            false
        }
    }

    pub fn name(&self, slot: usize) -> Option<&str> {
        self.names.get(slot).and_then(|n| n.as_deref())
    }

    pub fn remove(&mut self, slot: usize) {
        if slot < self.ids.len() {
            self.ids.remove(slot);
            if slot < self.names.len() {
                self.names.remove(slot);
            }
        }
    }

    /// Removes the last occurrence of `id` from the roster.
    pub fn remove_last_spec(&mut self, id: u8) -> bool {
        if let Some(pos) = self.ids.iter().rposition(|&x| x == id) {
            self.remove(pos);
            true
        } else {
            false
        }
    }

    /// Counts how many roster slots currently hold `id`.
    pub fn count_spec(&self, id: u8) -> usize {
        self.ids.iter().filter(|&&x| x == id).count()
    }

    pub fn clear(&mut self) {
        self.ids.clear();
        self.names.clear();
        self.clear_enemy_intel();
    }

    pub fn has_enemy_intel(&self) -> bool {
        self.enemy_stealth > 0 || self.enemy_knocks > 0 || !self.enemy_specs.is_empty()
    }

    pub fn clear_enemy_intel(&mut self) {
        self.enemy_stealth = 0;
        self.enemy_knocks = 0;
        self.enemy_specs.clear();
    }

    pub fn adjust_enemy_stealth(&mut self, delta: i8) -> bool {
        let next = (self.enemy_stealth as i16 + delta as i16).clamp(0, MAX_TEAM as i16) as u8;
        if next != self.enemy_stealth {
            self.enemy_stealth = next;
            true
        } else {
            false
        }
    }

    pub fn adjust_enemy_knocks(&mut self, delta: i8) -> bool {
        let next = (self.enemy_knocks as i16 + delta as i16).clamp(0, MAX_TEAM as i16) as u8;
        if next != self.enemy_knocks {
            self.enemy_knocks = next;
            true
        } else {
            false
        }
    }

    pub fn len(&self) -> usize {
        self.ids.len()
    }

    pub fn is_empty(&self) -> bool {
        self.ids.is_empty()
    }

    pub fn ids(&self) -> &[u8] {
        &self.ids
    }

    /// True when both teams contain the exact same ally specs and player names,
    /// ignoring slot order and enemy intel.
    pub fn same_roster(&self, other: &Self) -> bool {
        if self.ids.len() != other.ids.len() {
            return false;
        }
        let mut a: Vec<(u8, Option<&str>)> = (0..self.len())
            .map(|i| (self.ids[i], self.name(i)))
            .collect();
        let mut b: Vec<(u8, Option<&str>)> = (0..other.len())
            .map(|i| (other.ids[i], other.name(i)))
            .collect();
        a.sort_unstable();
        b.sort_unstable();
        a == b
    }

    /// True when `self` is a multiset subset of `other`, matching spec IDs and
    /// requiring equal player names whenever both matched slots have a name.
    /// Ignores slot order and enemy intel.
    pub fn is_roster_subset_of(&self, other: &Self) -> bool {
        if self.len() > other.len() {
            return false;
        }
        let mut checked = [false; MAX_TEAM];
        for i in 0..self.len() {
            if checked[i] {
                continue;
            }
            let spec_id = self.ids[i];
            let mut in_named: Vec<&str> = Vec::new();
            let mut in_total = 0usize;
            for (k, slot_checked) in checked.iter_mut().enumerate().take(self.len()).skip(i) {
                if self.ids[k] == spec_id {
                    *slot_checked = true;
                    in_total += 1;
                    if let Some(nm) = self.name(k) {
                        in_named.push(nm);
                    }
                }
            }
            let mut cur_named: Vec<&str> = Vec::new();
            let mut cur_unnamed = 0usize;
            for j in 0..other.len() {
                if other.ids[j] == spec_id {
                    if let Some(nm) = other.name(j) {
                        cur_named.push(nm);
                    } else {
                        cur_unnamed += 1;
                    }
                }
            }
            if in_total > cur_named.len() + cur_unnamed {
                return false;
            }
            for nm in in_named {
                if let Some(pos) = cur_named.iter().position(|&c| c == nm) {
                    cur_named.swap_remove(pos);
                } else if cur_unnamed > 0 {
                    cur_unnamed -= 1;
                } else {
                    return false;
                }
            }
        }
        true
    }

    pub fn spec(&self, slot: usize) -> &'static Spec {
        spec(self.ids[slot])
    }

    /// How many members share this slot's spec.
    pub fn same_spec_count(&self, slot: usize) -> usize {
        let id = self.ids[slot];
        self.ids.iter().filter(|&&x| x == id).count()
    }

    pub fn slots_where(&self, f: impl Fn(&Spec) -> bool) -> Vec<usize> {
        (0..self.len()).filter(|&i| f(self.spec(i))).collect()
    }

    pub fn healers(&self) -> Vec<usize> {
        self.slots_where(|s| s.role == Role::Healer)
    }

    pub fn tanks(&self) -> Vec<usize> {
        self.slots_where(|s| s.role == Role::Tank)
    }

    pub fn summary(&self) -> Summary {
        let mut sm = Summary::default();
        for i in 0..self.len() {
            let s = self.spec(i);
            match s.role {
                Role::Healer => sm.healers += 1,
                Role::Tank => sm.tanks += 1,
                Role::Melee => {
                    sm.dps += 1;
                    sm.melee += 1
                }
                Role::Ranged => {
                    sm.dps += 1;
                    sm.ranged += 1
                }
            }
            if s.stealth >= 3 {
                sm.stealth += 1;
            }
        }
        sm.unknown = MAX_TEAM - self.len();
        sm
    }

    /// Summarizes known enemy specs from the 7th NBC1 field (`enemy_specs`).
    /// When `enemy_specs` is empty (unknown), all counts are 0 and threat flags are false.
    pub fn enemy_summary(&self) -> EnemySummary {
        let mut es = EnemySummary {
            known: self.enemy_specs.len(),
            ..Default::default()
        };
        let mut has_mobile_tank = false;
        let mut has_mobile_healer = false;
        let mut has_priest_healer = false;
        for &id in &self.enemy_specs {
            let s = spec(id);
            match s.role {
                Role::Tank => es.tanks += 1,
                Role::Healer => es.healers += 1,
                Role::Melee => es.melee += 1,
                Role::Ranged => es.ranged += 1,
            }
            if s.is_enemy_rot_cleave() {
                es.rot_cleave += 1;
            }
            if s.is_mobile_tank_fc() {
                has_mobile_tank = true;
            }
            if s.is_mobile_healer_fc() {
                has_mobile_healer = true;
            }
            if s.is_priest_healer() {
                has_priest_healer = true;
            }
        }
        es.mobile_fc = if es.tanks > 0 {
            has_mobile_tank
        } else {
            has_mobile_healer
        };
        es.sustain = has_mobile_healer && has_priest_healer;
        es
    }
}

/// Enemy comp summary built from `Team::enemy_specs` (7th NBC1 field).
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct EnemySummary {
    pub known: usize,
    pub tanks: usize,
    pub healers: usize,
    pub melee: usize,
    pub ranged: usize,
    pub rot_cleave: usize,
    pub mobile_fc: bool,
    pub sustain: bool,
}

impl EnemySummary {
    /// T3: mobile enemy flag carrier. In tank lobbies (`tanks > 0`), only mobile tanks
    /// (Guardian, Prot War, Brew, Veng DH) qualify because tanks carry; in no-tank lobbies
    /// (`tanks == 0`), mobile healers (Pres, MW) qualify.
    pub fn has_mobile_fc(&self) -> bool {
        self.mobile_fc
    }

    /// T4: 3+ rot/cleave deathball specs.
    pub fn is_rot_cleave(&self) -> bool {
        self.rot_cleave >= 3
    }

    /// T5: 4+ melee DPS specs.
    pub fn is_melee_rush(&self) -> bool {
        self.melee >= 4
    }

    /// T6: 4+ ranged DPS specs.
    pub fn is_caster_cleave(&self) -> bool {
        self.ranged >= 4
    }

    /// T7: Pres Evoker or MW Monk paired with Disc or Holy Priest.
    pub fn is_sustain(&self) -> bool {
        self.sustain
    }

    /// T8: at least one tank spec in enemy_specs.
    pub fn is_tank_lobby(&self) -> bool {
        self.tanks >= 1
    }

    /// Deterministic ordered display labels derived directly from the six threat predicates.
    pub fn threat_labels(&self) -> Vec<&'static str> {
        let mut labels = Vec::new();
        if self.has_mobile_fc() {
            labels.push("Mobile FC");
        }
        if self.is_rot_cleave() {
            labels.push("Rot/Cleave");
        }
        if self.is_melee_rush() {
            labels.push("Melee Rush");
        }
        if self.is_caster_cleave() {
            labels.push("Caster Cleave");
        }
        if self.is_sustain() {
            labels.push("High Sustain");
        }
        if self.is_tank_lobby() {
            labels.push("Tank Lobby");
        }
        labels
    }
}

#[derive(Clone, Copy, Default, Debug)]
pub struct Summary {
    pub healers: usize,
    pub tanks: usize,
    pub dps: usize,
    pub melee: usize,
    pub ranged: usize,
    pub stealth: usize,
    /// Slots not entered yet.
    pub unknown: usize,
}

/// Whether the DPS lean hard one way. Tanks and healers do not count.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lean {
    Melee,
    Ranged,
    Mixed,
}

impl Summary {
    /// Heavy melee or heavy ranged: at least 4 DPS of one kind and at most 1 of the other.
    /// Unknown slots count as the other kind, so a partial team only leans once it is certain.
    pub fn lean(&self) -> Lean {
        if self.melee >= 4 && self.ranged + self.unknown <= 1 {
            Lean::Melee
        } else if self.ranged >= 4 && self.melee + self.unknown <= 1 {
            Lean::Ranged
        } else {
            Lean::Mixed
        }
    }
}

/// Hands out team slots to jobs so no player gets two jobs.
pub struct Picker<'a> {
    team: &'a Team,
    used: [bool; MAX_TEAM],
}

impl<'a> Picker<'a> {
    pub fn new(team: &'a Team) -> Self {
        Self {
            team,
            used: [false; MAX_TEAM],
        }
    }

    /// Takes the unused slot passing `filter` with the highest `key`.
    /// Ties go to the earliest slot, so results are deterministic.
    pub fn take(
        &mut self,
        filter: impl Fn(&Spec) -> bool,
        key: impl Fn(&Spec) -> i32,
    ) -> Option<usize> {
        let best = self.peek(filter, key);
        if let Some(i) = best {
            self.used[i] = true;
        }
        best
    }

    /// Same choice as `take`, without using the slot.
    pub fn peek(
        &self,
        filter: impl Fn(&Spec) -> bool,
        key: impl Fn(&Spec) -> i32,
    ) -> Option<usize> {
        let mut best: Option<(usize, i32)> = None;
        for i in 0..self.team.len() {
            if self.used[i] {
                continue;
            }
            let s = self.team.spec(i);
            if !filter(s) {
                continue;
            }
            let k = key(s);
            if best.is_none_or(|(_, bk)| k > bk) {
                best = Some((i, k));
            }
        }
        best.map(|(i, _)| i)
    }

    pub fn take_n(
        &mut self,
        n: usize,
        filter: impl Fn(&Spec) -> bool,
        key: impl Fn(&Spec) -> i32,
    ) -> Vec<usize> {
        let mut out = Vec::new();
        while out.len() < n {
            match self.take(&filter, &key) {
                Some(i) => out.push(i),
                None => break,
            }
        }
        out
    }

    /// Like `take`, but on a partial team only when the pick would most likely
    /// still hold once the empty slots are filled. `need` is how many unknown
    /// players would have to beat this pick to push it out of the job (1 for a
    /// single job, 3 for the first of 3 orb carriers). On a full team this is `take`.
    pub fn take_if_sure(
        &mut self,
        filter: impl Fn(&Spec) -> bool,
        key: impl Fn(&Spec) -> i32,
        need: usize,
    ) -> Option<usize> {
        let i = self.peek(&filter, &key)?;
        if !self.holds_up(&filter, &key, key(self.team.spec(i)), need) {
            return None;
        }
        self.used[i] = true;
        Some(i)
    }

    pub fn take_sure(
        &mut self,
        filter: impl Fn(&Spec) -> bool,
        key: impl Fn(&Spec) -> i32,
    ) -> Option<usize> {
        self.take_if_sure(filter, key, 1)
    }

    /// Up to `n` sure picks, best first. Stops at the first pick that would not hold.
    pub fn take_n_sure(
        &mut self,
        n: usize,
        filter: impl Fn(&Spec) -> bool,
        key: impl Fn(&Spec) -> i32,
    ) -> Vec<usize> {
        let mut out = Vec::new();
        while out.len() < n {
            match self.take_if_sure(&filter, &key, n - out.len()) {
                Some(i) => out.push(i),
                None => break,
            }
        }
        out
    }

    /// Chance that fewer than `need` of the unknown slots hold a spec that passes
    /// `filter` and beats key `k`, with each unknown drawn evenly from the specs
    /// the team can still add (no second tank, no third healer). True at 50% or more.
    fn holds_up(
        &self,
        filter: &impl Fn(&Spec) -> bool,
        key: &impl Fn(&Spec) -> i32,
        k: i32,
        need: usize,
    ) -> bool {
        let unknown = MAX_TEAM - self.team.len();
        if unknown == 0 {
            return true;
        }
        let no_tanks = !self.team.tanks().is_empty();
        let no_healers = self.team.healers().len() >= 2;
        let pool = SPECS.iter().filter(|s| {
            !(no_tanks && s.role == Role::Tank || no_healers && s.role == Role::Healer)
        });
        let (mut size, mut beat) = (0usize, 0usize);
        for s in pool {
            size += 1;
            if filter(s) && key(s) > k {
                beat += 1;
            }
        }
        let f = beat as f64 / size as f64;
        // P(X < need) for X ~ Binomial(unknown, f).
        let mut p = 0.0;
        let mut choose = 1.0;
        for x in 0..need.min(unknown + 1) {
            if x > 0 {
                choose = choose * (unknown - x + 1) as f64 / x as f64;
            }
            p += choose * f.powi(x as i32) * (1.0 - f).powi((unknown - x) as i32);
        }
        p >= 0.5
    }

    /// Unused slots, in team order.
    pub fn rest(&self) -> Vec<usize> {
        (0..self.team.len()).filter(|&i| !self.used[i]).collect()
    }
}

fn plural(short: &str) -> String {
    format!("{short}s")
}

/// Chat name for one player: "Sub Rogue", or "Jaina" / "1 Frost Mage" when duplicated.
pub fn one(team: &Team, slot: usize) -> String {
    let s = team.spec(slot);
    if team.same_spec_count(slot) > 1 {
        if let Some(nm) = team.name(slot) {
            nm.to_string()
        } else {
            format!("1 {}", s.short)
        }
    } else {
        s.short.to_string()
    }
}

/// Chat name for a group of players using natural English joining:
/// "Resto Druid and both Frost Mages", "Resto Druid, Jaina, and Khadgar",
/// "all 3 Arms Warriors", "2 BM Hunters". Uses player name when picking 1 of a duplicate spec.
pub fn group(team: &Team, slots: &[usize]) -> String {
    let mut seen: Vec<u8> = Vec::new();
    let mut parts: Vec<String> = Vec::new();
    for &slot in slots {
        let id = team.ids()[slot];
        if seen.contains(&id) {
            continue;
        }
        seen.push(id);
        let matching: Vec<usize> = slots
            .iter()
            .copied()
            .filter(|&x| team.ids()[x] == id)
            .collect();
        let n = matching.len();
        let total = team.same_spec_count(slot);
        let short = spec(id).short;
        let part = match (n, total) {
            (1, 1) => short.to_string(),
            (1, _) => {
                if let Some(nm) = team.name(matching[0]) {
                    nm.to_string()
                } else {
                    format!("1 {short}")
                }
            }
            (2, 2) => format!("both {}", plural(short)),
            (n, t) if n == t => format!("all {n} {}", plural(short)),
            (n, _) => format!("{n} {}", plural(short)),
        };
        parts.push(part);
    }
    match parts.len() {
        0 => String::new(),
        1 => parts.into_iter().next().unwrap(),
        2 => format!("{} and {}", parts[0], parts[1]),
        _ => {
            let last = parts.pop().unwrap();
            format!("{}, and {last}", parts.join(", "))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::specs::SPECS;

    fn id(short: &str) -> u8 {
        SPECS.iter().position(|s| s.short == short).unwrap() as u8
    }

    #[test]
    fn caps_at_eight() {
        let mut t = Team::new();
        for _ in 0..10 {
            t.add(0);
        }
        assert_eq!(t.len(), 8);
    }

    #[test]
    fn group_names_duplicates() {
        let fm = id("Frost Mage");
        let rd = id("Resto Druid");
        let aw = id("Arms Warrior");
        let t = Team::from_ids(&[rd, fm, fm]);
        assert_eq!(group(&t, &[0, 1, 2]), "Resto Druid and both Frost Mages");
        assert_eq!(group(&t, &[1]), "1 Frost Mage");
        assert_eq!(one(&t, 0), "Resto Druid");
        let t3 = Team::from_ids(&[fm, fm, fm]);
        assert_eq!(group(&t3, &[0, 1, 2]), "all 3 Frost Mages");
        assert_eq!(group(&t3, &[0, 2]), "2 Frost Mages");
        let t_oxford = Team::from_ids(&[rd, fm, aw]);
        assert_eq!(
            group(&t_oxford, &[0, 1, 2]),
            "Resto Druid, Frost Mage, and Arms Warrior"
        );
    }

    #[test]
    fn lean_needs_four_of_one_kind() {
        let arms = id("Arms Warrior");
        let mage = id("Frost Mage");
        let heal = id("Resto Druid");
        let tank = id("Prot Warrior");
        assert_eq!(
            Team::from_ids(&[arms, arms, arms, arms, arms, mage, heal, heal])
                .summary()
                .lean(),
            Lean::Melee
        );
        assert_eq!(
            Team::from_ids(&[mage, mage, mage, mage, mage, tank, heal, heal])
                .summary()
                .lean(),
            Lean::Ranged
        );
        assert_eq!(
            Team::from_ids(&[arms, arms, arms, mage, mage, tank, heal, heal])
                .summary()
                .lean(),
            Lean::Mixed
        );
        // 7 known with 4 melee + 1 ranged: the last player could be ranged, so no lean yet.
        assert_eq!(
            Team::from_ids(&[arms, arms, arms, arms, mage, heal, heal])
                .summary()
                .lean(),
            Lean::Mixed
        );
        // 7 known with 4 melee + 0 ranged: even a ranged 8th keeps it melee-heavy.
        assert_eq!(
            Team::from_ids(&[arms, arms, arms, arms, tank, heal, heal])
                .summary()
                .lean(),
            Lean::Melee
        );
    }

    #[test]
    fn sure_picks_wait_for_unknown_players() {
        let rogue = id("Sub Rogue");
        let blood = id("Blood DK");
        let fc = |s: &Spec| n_(s.fc) * 6 + n_(s.mobility);
        // A lone Rogue is a poor carrier; most specs that could join would beat it.
        let solo = Team::from_ids(&[rogue]);
        assert_eq!(Picker::new(&solo).take_sure(|_| true, fc), None);
        // A listed tank is always the tank: no second tank can join to beat it.
        let t = Team::from_ids(&[rogue, blood]);
        assert_eq!(
            Picker::new(&t).take_sure(|s| s.role == Role::Tank, fc),
            Some(1)
        );
        // On a full team, sure picks are plain picks.
        let full = Team::from_ids(&[rogue; MAX_TEAM]);
        assert_eq!(Picker::new(&full).take_sure(|_| true, fc), Some(0));
        // A rejected pick leaves the slot free.
        let mut p = Picker::new(&solo);
        assert_eq!(p.take_sure(|_| true, fc), None);
        assert_eq!(p.rest(), vec![0]);
    }

    fn n_(v: u8) -> i32 {
        v as i32
    }

    #[test]
    fn picker_never_reuses() {
        let t = Team::from_ids(&[0, 0, 0]);
        let mut p = Picker::new(&t);
        assert_eq!(p.take(|_| true, |_| 0), Some(0));
        assert_eq!(p.take(|_| true, |_| 0), Some(1));
        assert_eq!(p.take(|_| true, |_| 0), Some(2));
        assert_eq!(p.take(|_| true, |_| 0), None);
    }

    #[test]
    fn enemy_summary_detects_t3_through_t8_and_stays_empty_when_unknown() {
        let mut t = Team::from_ids(&[id("Resto Druid")]);
        let unknown = t.enemy_summary();
        assert_eq!(unknown.known, 0);
        assert!(!unknown.has_mobile_fc());
        assert!(!unknown.is_rot_cleave());
        assert!(!unknown.is_melee_rush());
        assert!(!unknown.is_caster_cleave());
        assert!(!unknown.is_sustain());
        assert!(!unknown.is_tank_lobby());

        // T4 rot/cleave needs 3+ of the 10 rot/cleave specs.
        t.enemy_specs = vec![id("Unholy DK"), id("Aff Lock")];
        assert!(!t.enemy_summary().is_rot_cleave());
        t.enemy_specs.push(id("Shadow Priest"));
        assert!(t.enemy_summary().is_rot_cleave());

        // T5 melee rush needs 4+ melee DPS (tanks do not count).
        t.enemy_specs = vec![
            id("Arms Warrior"),
            id("Fury Warrior"),
            id("Ret Pally"),
            id("Prot Warrior"),
        ];
        assert!(!t.enemy_summary().is_melee_rush());
        assert!(t.enemy_summary().is_tank_lobby());
        t.enemy_specs.push(id("Sub Rogue"));
        assert!(t.enemy_summary().is_melee_rush());

        // T6 caster cleave needs 4+ ranged DPS (healers do not count).
        t.enemy_specs = vec![
            id("Frost Mage"),
            id("MM Hunter"),
            id("Balance Druid"),
            id("Disc Priest"),
        ];
        assert!(!t.enemy_summary().is_caster_cleave());
        t.enemy_specs.push(id("Devourer DH"));
        assert!(t.enemy_summary().is_caster_cleave());

        // T7 sustain requires (Pres or MW) AND (Disc or Holy Priest).
        t.enemy_specs = vec![id("Pres Evoker"), id("MW Monk")];
        assert!(!t.enemy_summary().is_sustain());
        t.enemy_specs = vec![id("Disc Priest"), id("Holy Priest")];
        assert!(!t.enemy_summary().is_sustain());
        t.enemy_specs = vec![id("MW Monk"), id("Holy Priest")];
        assert!(t.enemy_summary().is_sustain());
        assert!(t.enemy_summary().has_mobile_fc());

        // T8 tank lobby triggers on any tank (including slow tanks not in T3 like Blood DK / Prot Pally).
        t.enemy_specs = vec![id("Blood DK")];
        assert!(t.enemy_summary().is_tank_lobby());
        assert!(!t.enemy_summary().has_mobile_fc());

        // F1: in a tank lobby, a mobile healer (Pres/MW) does NOT carry, so slow tank + Pres/MW is NOT mobile_fc.
        t.enemy_specs = vec![id("Blood DK"), id("Pres Evoker")];
        assert!(t.enemy_summary().is_tank_lobby());
        assert!(!t.enemy_summary().has_mobile_fc());

        t.enemy_specs = vec![id("Prot Pally"), id("MW Monk")];
        assert!(t.enemy_summary().is_tank_lobby());
        assert!(!t.enemy_summary().has_mobile_fc());

        // Mobile tanks in tank lobbies DO trigger mobile_fc.
        for tank in ["Guardian Druid", "Prot Warrior", "Brew Monk", "Veng DH"] {
            t.enemy_specs = vec![id(tank), id("Disc Priest")];
            assert!(
                t.enemy_summary().has_mobile_fc(),
                "{tank} should trigger mobile_fc"
            );
        }

        // No-tank lobby with Pres Evoker or MW Monk triggers mobile_fc.
        for heal in ["Pres Evoker", "MW Monk"] {
            t.enemy_specs = vec![id(heal)];
            assert!(!t.enemy_summary().is_tank_lobby());
            assert!(
                t.enemy_summary().has_mobile_fc(),
                "{heal} without tank should trigger mobile_fc"
            );
        }
    }

    #[test]
    fn roster_subset_matches_multiset_specs_and_names() {
        let fm = id("Frost Mage");
        let rd = id("Resto Druid");
        let sub = id("Sub Rogue");

        let mut full = Team::new();
        full.add_named(rd, Some("Malfurion".to_string()));
        full.add_named(fm, Some("Jaina".to_string()));
        full.add_named(fm, Some("Khadgar".to_string()));
        full.add_named(sub, None);

        // Exact named subset in different order -> true.
        let mut sub_named = Team::new();
        sub_named.add_named(fm, Some("Khadgar".to_string()));
        sub_named.add_named(rd, Some("Malfurion".to_string()));
        assert!(sub_named.is_roster_subset_of(&full));

        // Named incoming matching unnamed current slot -> true.
        let mut named_vs_unnamed = Team::new();
        named_vs_unnamed.add_named(sub, Some("Valeera".to_string()));
        assert!(named_vs_unnamed.is_roster_subset_of(&full));

        // Unnamed incoming + named incoming for duplicate spec -> exact match avoids false negative.
        let mut mixed_dup = Team::new();
        mixed_dup.add_named(fm, None);
        mixed_dup.add_named(fm, Some("Jaina".to_string()));
        assert!(mixed_dup.is_roster_subset_of(&full));

        // Different player name when both sides have names -> false.
        let mut wrong_name = Team::new();
        wrong_name.add_named(rd, Some("Tyrande".to_string()));
        assert!(!wrong_name.is_roster_subset_of(&full));

        // Too many copies of a spec -> false.
        let mut too_many = Team::new();
        too_many.add_named(fm, None);
        too_many.add_named(fm, None);
        too_many.add_named(fm, None);
        assert!(!too_many.is_roster_subset_of(&full));
    }

    #[test]
    fn enemy_intel_helpers_clamp_report_changes_and_preserve_allies_on_clear() {
        let mut t = Team::new();
        assert!(!t.has_enemy_intel());

        // Boundary decrement at 0 is a no-op.
        assert!(!t.adjust_enemy_stealth(-1));
        assert_eq!(t.enemy_stealth, 0);
        assert!(!t.adjust_enemy_knocks(-1));
        assert_eq!(t.enemy_knocks, 0);
        assert!(!t.has_enemy_intel());

        // Increment stealth up to 8, then boundary increment at 8 is a no-op.
        for expected in 1..=8u8 {
            assert!(t.adjust_enemy_stealth(1));
            assert_eq!(t.enemy_stealth, expected);
        }
        assert!(t.has_enemy_intel());
        assert!(!t.adjust_enemy_stealth(1));
        assert_eq!(t.enemy_stealth, 8);
        assert!(t.adjust_enemy_stealth(-1));
        assert_eq!(t.enemy_stealth, 7);

        // Increment knocks up to 8, then boundary increment at 8 is a no-op.
        for expected in 1..=8u8 {
            assert!(t.adjust_enemy_knocks(1));
            assert_eq!(t.enemy_knocks, expected);
        }
        assert!(!t.adjust_enemy_knocks(1));
        assert_eq!(t.enemy_knocks, 8);
        assert!(t.adjust_enemy_knocks(-1));
        assert_eq!(t.enemy_knocks, 7);

        // Add named ally slots + imported enemy specs, then clear_enemy_intel preserves allies.
        let fm = id("Frost Mage");
        let rd = id("Resto Druid");
        t.add_named(rd, Some("Malfurion".to_string()));
        t.add_named(fm, Some("Jaina".to_string()));
        t.enemy_specs = vec![id("Sub Rogue"), id("Feral Druid")];
        assert!(t.has_enemy_intel());

        t.clear_enemy_intel();
        assert!(!t.has_enemy_intel());
        assert_eq!(t.enemy_stealth, 0);
        assert_eq!(t.enemy_knocks, 0);
        assert!(t.enemy_specs.is_empty());
        assert_eq!(t.ids(), &[rd, fm]);
        assert_eq!(t.name(0), Some("Malfurion"));
        assert_eq!(t.name(1), Some("Jaina"));

        // enemy_specs alone counts as enemy intel.
        t.enemy_specs.push(id("Blood DK"));
        assert!(t.has_enemy_intel());
    }

    #[test]
    fn enemy_summary_threat_labels_cover_all_six_predicates_and_five_simultaneous() {
        let mut t = Team::from_ids(&[id("Resto Druid")]);
        assert!(t.enemy_summary().threat_labels().is_empty());

        // Tank-aware Mobile FC: slow tank + mobile healer -> Tank Lobby only (no Mobile FC).
        t.enemy_specs = vec![id("Blood DK"), id("Pres Evoker")];
        assert_eq!(t.enemy_summary().threat_labels(), vec!["Tank Lobby"]);

        // No-tank lobby with mobile healer -> Mobile FC.
        t.enemy_specs = vec![id("MW Monk")];
        assert_eq!(t.enemy_summary().threat_labels(), vec!["Mobile FC"]);

        // Caster Cleave (4+ ranged DPS).
        t.enemy_specs = vec![
            id("Frost Mage"),
            id("MM Hunter"),
            id("Balance Druid"),
            id("Devourer DH"),
        ];
        assert_eq!(t.enemy_summary().threat_labels(), vec!["Caster Cleave"]);

        // Simultaneous 5-label comp: Mobile FC, Rot/Cleave, Melee Rush, High Sustain, Tank Lobby.
        t.enemy_specs = vec![
            id("Guardian Druid"),
            id("Pres Evoker"),
            id("Disc Priest"),
            id("Unholy DK"),
            id("Frost DK"),
            id("Fury Warrior"),
            id("Arms Warrior"),
        ];
        assert_eq!(
            t.enemy_summary().threat_labels(),
            vec![
                "Mobile FC",
                "Rot/Cleave",
                "Melee Rush",
                "High Sustain",
                "Tank Lobby"
            ]
        );
    }
}
