//! Atomic `schema_version = 1` JSON plan-and-call persistence (`<plans_dir>/<utc_ms>-<map>.json`).
//!
//! Persists the active Battleground Blitz pre-gate plan, roster (translated to official Blizzard
//! numeric `wow_spec_id`), enemy intel, and timestamped copied calls without touching
//! `NemBlitzBridge.lua` or adding external crates.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::comp::Team;
use crate::platform;
use crate::session::MatchSession;
use crate::specs;

pub const PLAN_SCHEMA_VERSION: u32 = 1;
pub const MAX_RETAINED_PLANS: usize = 100;
pub const INACTIVITY_ROTATE_MS: u64 = 20 * 60 * 1000;

const VALID_MAP_CODES_LOWER: [&str; 9] =
    ["ab", "bfg", "dhr", "dwg", "eots", "ssm", "tok", "tp", "wsg"];

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanLine {
    pub label: String,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanCall {
    pub at_utc_ms: u64,
    pub section: String,
    pub label: String,
    pub text: String,
    pub repeatable: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedPlan {
    pub schema_version: u32,
    pub plan_id: String,
    pub created_at_utc_ms: u64,
    pub updated_at_utc_ms: u64,
    pub match_started_at_utc_ms: Option<u64>,
    pub map_code: String,
    pub map_name: String,
    pub instance_ids: Vec<u32>,
    pub side: String,
    pub my_wow_spec_id: Option<u32>,
    pub ally_wow_spec_ids: Vec<u32>,
    pub enemy_wow_spec_ids: Vec<u32>,
    pub opener_lines: Vec<PlanLine>,
    pub assignment_lines: Vec<PlanLine>,
    pub calls: Vec<PlanCall>,
}

struct ActivePlan {
    plan: SavedPlan,
    /// Snapshot of the ally roster (specs + optional player names) for same-lobby subset checks.
    ally_team: Team,
    file_name: String,
}

type ClockFn = Box<dyn Fn() -> u64>;

fn system_now_utc_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis().min(u128::from(u64::MAX)) as u64)
}

/// Strictly matches `<digits>-<map>[-<alnum-suffix>].json` where `<map>` is one of the 9
/// lowercased Battleground Blitz map codes. Unrelated files (e.g. `notes.json`, `2026-notes.json`)
/// return `None` and are never pruned.
pub fn parse_plan_filename(name: &str) -> Option<(u64, &str)> {
    let stem = name.strip_suffix(".json")?;
    let mut parts = stem.split('-');
    let ts_str = parts.next()?;
    let map_str = parts.next()?;
    let suffix = parts.next();
    if parts.next().is_some() {
        return None;
    }
    if ts_str.is_empty() || !ts_str.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let ts = ts_str.parse::<u64>().ok()?;
    if !VALID_MAP_CODES_LOWER.contains(&map_str) {
        return None;
    }
    if let Some(sfx) = suffix
        && (sfx.is_empty()
            || !sfx
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit()))
    {
        return None;
    }
    Some((ts, stem))
}

/// Returns true when an incoming same-map/same-side bridge import is a continuation of the same
/// lobby rather than a fresh match:
/// - Exact same ally roster (specs + player names) always continues (e.g. enemy specs added later).
/// - Strict subset growth (e.g. 4/8 -> 8/8 with matching player names where present) continues
///   only when no calls have been copied yet for a prior lobby.
fn is_same_lobby_continuation(prev_team: &Team, incoming_team: &Team, has_calls: bool) -> bool {
    if prev_team.same_roster(incoming_team) {
        return true;
    }
    !has_calls && prev_team.is_roster_subset_of(incoming_team)
}

fn section_lines(session: &MatchSession, section_idx: usize) -> Vec<PlanLine> {
    let plan = session.plan();
    let Some(sec) = plan.sections.get(section_idx) else {
        return Vec::new();
    };
    sec.lines
        .clone()
        .filter_map(|i| plan.lines.get(i))
        .map(|l| PlanLine {
            label: l.label.to_string(),
            text: l.body.clone(),
        })
        .collect()
}

fn spec_ids_to_wow(ids: &[u8]) -> Vec<u32> {
    ids.iter()
        .map(|&idx| u32::from(specs::spec(idx).wow_spec_id))
        .collect()
}

fn allocate_plan_id(dir: &Path, created_at_utc_ms: u64, map_code: &str) -> (String, String) {
    let base = format!("{created_at_utc_ms}-{}", map_code.to_ascii_lowercase());
    let mut candidate = base.clone();
    let mut suffix = 2u32;
    while dir.join(format!("{candidate}.json")).exists() {
        candidate = format!("{base}-{suffix}");
        suffix += 1;
    }
    let file_name = format!("{candidate}.json");
    (candidate, file_name)
}

/// Prunes `dir` to at most `max_keep` newest files matching `parse_plan_filename`.
/// Non-matching files (such as `notes.json` or `2026-notes.json`) are never touched.
pub fn prune_plan_dir(dir: &Path, max_keep: usize) -> std::io::Result<usize> {
    let mut matching: Vec<(u64, String, PathBuf)> = Vec::new();
    for entry in fs::read_dir(dir)? {
        let entry = match entry {
            Ok(e) => e,
            Err(_) => continue,
        };
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let Some(name) = entry.file_name().to_str().map(str::to_string) else {
            continue;
        };
        if let Some((ts, stem)) = parse_plan_filename(&name) {
            matching.push((ts, stem.to_string(), path));
        }
    }
    if matching.len() <= max_keep {
        return Ok(0);
    }
    matching.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));
    let mut removed = 0usize;
    for (_, _, path) in matching.into_iter().skip(max_keep) {
        if fs::remove_file(&path).is_ok() {
            removed += 1;
        }
    }
    Ok(removed)
}

pub struct PlanStore {
    plans_dir: Option<PathBuf>,
    active: Option<ActivePlan>,
    clock: ClockFn,
}

impl PlanStore {
    pub fn open(plans_dir: Option<PathBuf>) -> Self {
        Self {
            plans_dir,
            active: None,
            clock: Box::new(system_now_utc_ms),
        }
    }

    pub fn open_for_launch(persist_prefs: bool, cli_plans_dir: Option<&Path>) -> Self {
        if persist_prefs {
            Self::open(platform::plans_dir(cli_plans_dir))
        } else {
            Self::disabled()
        }
    }

    pub fn disabled() -> Self {
        Self::open(None)
    }

    #[cfg(test)]
    pub fn with_clock(plans_dir: PathBuf, clock: impl Fn() -> u64 + 'static) -> Self {
        Self {
            plans_dir: Some(plans_dir),
            active: None,
            clock: Box::new(clock),
        }
    }

    #[cfg(test)]
    pub fn is_enabled(&self) -> bool {
        self.plans_dir.is_some()
    }

    #[cfg(test)]
    pub fn active_plan_id(&self) -> Option<&str> {
        self.active.as_ref().map(|a| a.plan.plan_id.as_str())
    }

    /// Clears the active in-memory handle without deleting saved files so the next save
    /// rotates to a brand-new `plan_id` / JSON file.
    pub fn reset_active_plan(&mut self) {
        self.active = None;
    }

    fn now_utc_ms(&self) -> u64 {
        (self.clock)()
    }

    fn should_rotate_at_save(&self, session: &MatchSession, now_utc_ms: u64) -> bool {
        let Some(active) = &self.active else {
            return true;
        };
        if active.plan.map_code != session.map().code()
            || active.plan.side != session.side().as_str()
        {
            return true;
        }
        now_utc_ms.saturating_sub(active.plan.updated_at_utc_ms) > INACTIVITY_ROTATE_MS
    }

    fn build_new_active(
        dir: &Path,
        session: &MatchSession,
        now_utc_ms: u64,
        match_started: bool,
    ) -> ActivePlan {
        let map = session.map();
        let (plan_id, file_name) = allocate_plan_id(dir, now_utc_ms, map.code());
        let plan = SavedPlan {
            schema_version: PLAN_SCHEMA_VERSION,
            plan_id,
            created_at_utc_ms: now_utc_ms,
            updated_at_utc_ms: now_utc_ms,
            match_started_at_utc_ms: match_started.then_some(now_utc_ms),
            map_code: map.code().to_string(),
            map_name: map.name().to_string(),
            instance_ids: map.instance_ids().to_vec(),
            side: session.side().as_str().to_string(),
            my_wow_spec_id: session
                .my_spec()
                .map(|idx| u32::from(specs::spec(idx).wow_spec_id)),
            ally_wow_spec_ids: spec_ids_to_wow(session.team().ids()),
            enemy_wow_spec_ids: spec_ids_to_wow(&session.team().enemy_specs),
            opener_lines: section_lines(session, 0),
            assignment_lines: section_lines(session, 1),
            calls: Vec::new(),
        };
        ActivePlan {
            plan,
            ally_team: session.team().clone(),
            file_name,
        }
    }

    fn refresh_snapshot(
        active: &mut ActivePlan,
        session: &MatchSession,
        now_utc_ms: u64,
        stamp_match_start: bool,
    ) {
        active.plan.updated_at_utc_ms = now_utc_ms;
        if stamp_match_start && active.plan.match_started_at_utc_ms.is_none() {
            active.plan.match_started_at_utc_ms = Some(now_utc_ms);
        }
        active.plan.my_wow_spec_id = session
            .my_spec()
            .map(|idx| u32::from(specs::spec(idx).wow_spec_id));
        active.plan.ally_wow_spec_ids = spec_ids_to_wow(session.team().ids());
        active.plan.enemy_wow_spec_ids = spec_ids_to_wow(&session.team().enemy_specs);
        active.plan.opener_lines = section_lines(session, 0);
        active.plan.assignment_lines = section_lines(session, 1);
        active.ally_team = session.team().clone();
    }

    fn persist_active(&self) -> Result<(), String> {
        let (Some(dir), Some(active)) = (&self.plans_dir, &self.active) else {
            return Ok(());
        };
        fs::create_dir_all(dir)
            .map_err(|e| format!("Failed to create plans dir {}: {e}", dir.display()))?;
        let bytes = serde_json::to_vec_pretty(&active.plan)
            .map_err(|e| format!("Failed to serialize plan JSON: {e}"))?;
        platform::write_file_atomic(dir, &active.file_name, &bytes)?;
        let _ = prune_plan_dir(dir, MAX_RETAINED_PLANS);
        Ok(())
    }

    #[cfg(test)]
    pub(crate) fn write_plan_atomic_with<W, R>(
        dir: &Path,
        plan: &SavedPlan,
        write_tmp: W,
        replace: R,
    ) -> Result<(), String>
    where
        W: FnOnce(&Path, &[u8]) -> std::io::Result<()>,
        R: FnOnce(&Path, &Path) -> std::io::Result<()>,
    {
        fs::create_dir_all(dir)
            .map_err(|e| format!("Failed to create plans dir {}: {e}", dir.display()))?;
        let bytes = serde_json::to_vec_pretty(plan)
            .map_err(|e| format!("Failed to serialize plan JSON: {e}"))?;
        let file_name = format!("{}.json", plan.plan_id);
        platform::write_file_atomic_with(dir, &file_name, &bytes, write_tmp, replace)
    }

    /// Trigger 1: entering Match view (`set_match_view(ctx, true)`).
    /// Starts or updates the active plan, stamping `match_started_at_utc_ms` if absent,
    /// rotating first if any rotation rule fires.
    pub fn on_enter_match_view(&mut self, session: &MatchSession) {
        let Some(dir) = self.plans_dir.clone() else {
            return;
        };
        let now_utc_ms = self.now_utc_ms();
        if self.should_rotate_at_save(session, now_utc_ms) {
            self.active = Some(Self::build_new_active(&dir, session, now_utc_ms, true));
        } else if let Some(active) = &mut self.active {
            Self::refresh_snapshot(active, session, now_utc_ms, true);
        }
        let _ = self.persist_active();
    }

    /// Trigger 2: copying a call line (`commit_copy`).
    /// Rotates first if any rotation rule fires, appends the timestamped call, and saves atomically.
    pub fn record_copy(&mut self, session: &MatchSession, line_idx: usize, in_match_view: bool) {
        let Some(dir) = self.plans_dir.clone() else {
            return;
        };
        let Some(line) = session.plan().lines.get(line_idx) else {
            return;
        };
        let section = session
            .plan()
            .sections
            .iter()
            .find(|s| s.lines.contains(&line_idx))
            .map_or("", |s| s.title)
            .to_string();
        let now_utc_ms = self.now_utc_ms();
        if self.should_rotate_at_save(session, now_utc_ms) {
            self.active = Some(Self::build_new_active(
                &dir,
                session,
                now_utc_ms,
                in_match_view,
            ));
        } else if let Some(active) = &mut self.active {
            Self::refresh_snapshot(active, session, now_utc_ms, in_match_view);
        }
        if let Some(active) = &mut self.active {
            active.plan.calls.push(PlanCall {
                at_utc_ms: now_utc_ms,
                section,
                label: line.label.to_string(),
                text: line.body.clone(),
                repeatable: line.repeatable,
            });
        }
        let _ = self.persist_active();
    }

    /// Trigger 3: same-context `apply_bridge_import` on an already-started plan.
    /// Rotates if the ally roster is not a same-lobby continuation (or inactivity timeout elapsed);
    /// otherwise updates roster/enemy specs on the active started plan and saves atomically.
    pub fn on_same_context_bridge_import(&mut self, session: &MatchSession, in_match_view: bool) {
        let Some(dir) = self.plans_dir.clone() else {
            return;
        };
        let Some(active) = &self.active else {
            return;
        };
        let now_utc_ms = self.now_utc_ms();
        let timed_out_or_mismatch = self.should_rotate_at_save(session, now_utc_ms);
        let same_lobby = is_same_lobby_continuation(
            &active.ally_team,
            session.team(),
            !active.plan.calls.is_empty(),
        );
        if timed_out_or_mismatch || !same_lobby {
            if in_match_view {
                self.active = Some(Self::build_new_active(&dir, session, now_utc_ms, true));
                let _ = self.persist_active();
            } else {
                self.active = None;
            }
            return;
        }
        if let Some(active) = &mut self.active {
            Self::refresh_snapshot(active, session, now_utc_ms, in_match_view);
        }
        let _ = self.persist_active();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chat::Prefix;
    use crate::specs::spec_id_by_wow_id;
    use crate::strategy::{Map, Side};
    use std::cell::Cell;
    use std::rc::Rc;

    fn temp_plans_dir(tag: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!(
            "nbc_plan_store_{tag}_{}_{nanos}",
            std::process::id()
        ))
    }

    fn read_saved_plans(dir: &Path) -> Vec<(String, SavedPlan)> {
        let mut out = Vec::new();
        if !dir.exists() {
            return out;
        }
        for entry in fs::read_dir(dir).unwrap() {
            let entry = entry.unwrap();
            let name = entry.file_name().to_string_lossy().into_owned();
            if parse_plan_filename(&name).is_some() {
                let raw = fs::read_to_string(entry.path()).unwrap();
                let plan: SavedPlan = serde_json::from_str(&raw).unwrap();
                out.push((name, plan));
            }
        }
        out.sort_by(|a, b| a.1.plan_id.cmp(&b.1.plan_id));
        out
    }

    fn team_with_wow_specs(wow_ids: &[u16], names: &[Option<&str>]) -> Team {
        let mut t = Team::new();
        for (i, &wid) in wow_ids.iter().enumerate() {
            let idx = spec_id_by_wow_id(wid).unwrap_or_else(|| panic!("unknown wow_spec_id {wid}"));
            let nm = names.get(i).and_then(|o| *o).map(str::to_string);
            t.add_named(idx, nm);
        }
        t
    }

    #[test]
    fn filename_matcher_accepts_valid_and_rejects_unrelated_files() {
        for map in VALID_MAP_CODES_LOWER {
            assert!(parse_plan_filename(&format!("1766793600000-{map}.json")).is_some());
            assert!(parse_plan_filename(&format!("1766793600000-{map}-2.json")).is_some());
            assert!(parse_plan_filename(&format!("1766793600000-{map}-a9.json")).is_some());
        }
        for bad in [
            "notes.json",
            "2026-notes.json",
            "1766793600000-unknown.json",
            "1766793600000-EOTS.json",
            "1766793600000-eots-.json",
            "1766793600000-eots-2-3.json",
            "1766793600000-eots.txt",
            ".1766793600000-eots.json.tmp.1.0",
            "-eots.json",
        ] {
            assert_eq!(
                parse_plan_filename(bad),
                None,
                "must reject unrelated filename `{bad}`"
            );
        }
    }

    #[test]
    fn saves_wow_spec_ids_and_creates_missing_nested_plans_dir() {
        let base = temp_plans_dir("nested_wow_ids");
        let nested = base.join("deep").join("nested").join("plans");
        assert!(!nested.exists());

        let sub_idx = spec_id_by_wow_id(261).unwrap();
        let dev_idx = spec_id_by_wow_id(1480).unwrap();
        let hpal_idx = spec_id_by_wow_id(65).unwrap();
        let enemy_mage = spec_id_by_wow_id(62).unwrap();
        let enemy_ret = spec_id_by_wow_id(70).unwrap();

        let mut team = Team::new();
        team.add(sub_idx);
        team.add(dev_idx);
        team.add(hpal_idx);
        team.enemy_specs = vec![enemy_mage, enemy_ret];

        let session = MatchSession::new(
            Map::Eots,
            Side::Alliance,
            team,
            Prefix::Bg,
            Some(sub_idx),
            Vec::new(),
        );
        let clock_ms = Rc::new(Cell::new(1_766_793_600_000u64));
        let clk = Rc::clone(&clock_ms);
        let mut store = PlanStore::with_clock(nested.clone(), move || clk.get());

        store.on_enter_match_view(&session);
        assert!(nested.is_dir(), "create_dir_all must create nested dir");

        clock_ms.set(1_766_793_645_000);
        let quick_idx = session.quick_line_index(0).unwrap();
        store.record_copy(&session, quick_idx, true);

        let plans = read_saved_plans(&nested);
        assert_eq!(plans.len(), 1);
        let (fname, plan) = &plans[0];
        assert_eq!(fname, "1766793600000-eots.json");
        assert_eq!(plan.schema_version, 1);
        assert_eq!(plan.plan_id, "1766793600000-eots");
        assert_eq!(plan.created_at_utc_ms, 1_766_793_600_000);
        assert_eq!(plan.match_started_at_utc_ms, Some(1_766_793_600_000));
        assert_eq!(plan.updated_at_utc_ms, 1_766_793_645_000);
        assert_eq!(plan.map_code, "EOTS");
        assert_eq!(plan.map_name, "Eye of the Storm");
        assert_eq!(plan.instance_ids, vec![566, 968]);
        assert_eq!(plan.side, "Alliance");
        assert_eq!(plan.my_wow_spec_id, Some(261));
        assert_eq!(plan.ally_wow_spec_ids, vec![261, 1480, 65]);
        assert_eq!(plan.enemy_wow_spec_ids, vec![62, 70]);
        assert!(!plan.opener_lines.is_empty());
        assert!(!plan.assignment_lines.is_empty());
        assert_eq!(plan.calls.len(), 1);
        assert_eq!(plan.calls[0].at_utc_ms, 1_766_793_645_000);
        assert_eq!(plan.calls[0].section, "Quick calls");
        assert!(plan.calls[0].repeatable);

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn write_plan_atomic_with_preserves_existing_file_on_io_failure() {
        let dir = temp_plans_dir("atomic_fail");
        fs::create_dir_all(&dir).unwrap();
        let existing = dir.join("1766793600000-ab.json");
        let original = b"{\"schema_version\":1,\"plan_id\":\"1766793600000-ab\"}";
        fs::write(&existing, original).unwrap();

        let plan = SavedPlan {
            schema_version: 1,
            plan_id: "1766793600000-ab".to_string(),
            created_at_utc_ms: 1_766_793_600_000,
            updated_at_utc_ms: 1_766_793_610_000,
            match_started_at_utc_ms: Some(1_766_793_600_000),
            map_code: "AB".to_string(),
            map_name: "Arathi Basin".to_string(),
            instance_ids: vec![529, 2107],
            side: "Alliance".to_string(),
            my_wow_spec_id: Some(261),
            ally_wow_spec_ids: vec![261],
            enemy_wow_spec_ids: vec![],
            opener_lines: vec![],
            assignment_lines: vec![],
            calls: vec![],
        };

        let err = PlanStore::write_plan_atomic_with(
            &dir,
            &plan,
            |_tmp, _data| {
                Err(std::io::Error::new(
                    std::io::ErrorKind::StorageFull,
                    "simulated disk full",
                ))
            },
            |_tmp, _dest| Ok(()),
        )
        .expect_err("simulated failure must return Err");
        assert!(err.contains("1766793600000-ab.json"));
        assert_eq!(fs::read(&existing).unwrap(), original);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn retention_prunes_to_100_plans_preserving_notes_and_2026_notes() {
        let dir = temp_plans_dir("prune_100");
        fs::create_dir_all(&dir).unwrap();

        fs::write(dir.join("notes.json"), b"{\"keep\":true}").unwrap();
        fs::write(dir.join("2026-notes.json"), b"{\"keep\":true}").unwrap();

        for i in 0..105u64 {
            let ts = 1_766_793_000_000 + i * 1000;
            fs::write(dir.join(format!("{ts}-ab.json")), b"{}").unwrap();
        }

        let removed = prune_plan_dir(&dir, MAX_RETAINED_PLANS).unwrap();
        assert_eq!(removed, 5);

        assert!(dir.join("notes.json").exists(), "notes.json must survive");
        assert!(
            dir.join("2026-notes.json").exists(),
            "2026-notes.json must survive"
        );

        let mut remaining_plans = Vec::new();
        for entry in fs::read_dir(&dir).unwrap() {
            let name = entry.unwrap().file_name().to_string_lossy().into_owned();
            if let Some((ts, _)) = parse_plan_filename(&name) {
                remaining_plans.push(ts);
            }
        }
        remaining_plans.sort_unstable();
        assert_eq!(remaining_plans.len(), 100);
        assert_eq!(remaining_plans[0], 1_766_793_005_000);
        assert_eq!(remaining_plans[99], 1_766_793_104_000);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn back_to_back_same_map_side_rotates_on_distinct_roster_and_inactivity() {
        let dir = temp_plans_dir("back_to_back");
        let clock_ms = Rc::new(Cell::new(1_766_793_600_000u64));
        let clk = Rc::clone(&clock_ms);
        let mut store = PlanStore::with_clock(dir.clone(), move || clk.get());

        // Game 1: EOTS Alliance with Alice (Sub Rogue 261) and Bob (Holy Pally 65).
        let mut session = MatchSession::new(
            Map::Eots,
            Side::Alliance,
            team_with_wow_specs(&[261, 65], &[Some("Alice"), Some("Bob")]),
            Prefix::Bg,
            None,
            Vec::new(),
        );
        store.on_enter_match_view(&session);
        let first_id = store.active_plan_id().unwrap().to_string();

        // Same-lobby subset continuation (adds Charlie 1480, no calls copied yet) -> stays on first_id.
        clock_ms.set(1_766_793_610_000);
        let (ok, _) = session.import_bridge_text(
            "NBC1|EOTS|A|261:Alice,65:Bob,1480:Charlie|0|0",
            false,
            true,
        );
        assert!(ok);
        store.on_same_context_bridge_import(&session, true);
        assert_eq!(store.active_plan_id(), Some(first_id.as_str()));
        assert_eq!(read_saved_plans(&dir).len(), 1);

        // Game 2 on SAME map/side with SAME specs (261, 65, 1480) but DIFFERENT player names (D2)!
        clock_ms.set(1_766_793_700_000);
        let (ok, _) =
            session.import_bridge_text("NBC1|EOTS|A|261:Dave,65:Erin,1480:Frank|0|0", false, true);
        assert!(ok);
        store.on_same_context_bridge_import(&session, true);
        let second_id = store.active_plan_id().unwrap().to_string();
        assert_ne!(
            second_id, first_id,
            "distinct player names on same map/side must rotate to a new plan file"
        );
        assert_eq!(read_saved_plans(&dir).len(), 2);

        // Game 3: > 20 minutes inactivity on exact same map/side/roster -> rotates to a 3rd file.
        clock_ms.set(1_766_793_700_000 + INACTIVITY_ROTATE_MS + 1);
        store.record_copy(&session, 0, true);
        let third_id = store.active_plan_id().unwrap().to_string();
        assert_ne!(third_id, second_id);
        let plans = read_saved_plans(&dir);
        assert_eq!(plans.len(), 3);
        assert!(plans[1].1.calls.is_empty());
        assert_eq!(plans[2].1.calls.len(), 1);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn ctrl_z_undo_across_maps_never_appends_to_wrong_map_plan() {
        let dir = temp_plans_dir("undo_cross_map");
        let clock_ms = Rc::new(Cell::new(1_766_793_600_000u64));
        let clk = Rc::clone(&clock_ms);
        let mut store = PlanStore::with_clock(dir.clone(), move || clk.get());

        let mut session = MatchSession::new(
            Map::Ab,
            Side::Alliance,
            team_with_wow_specs(&[261, 65], &[None, None]),
            Prefix::Bg,
            None,
            Vec::new(),
        );
        store.record_copy(&session, 0, false);

        // Switch to EOTS -> resets active handle -> copy on EOTS creates an EOTS plan.
        let eff = session.select_map(Map::Eots, false);
        assert_eq!(eff.plan_effect, crate::session::PlanEffect::Reset);
        store.reset_active_plan();
        clock_ms.set(1_766_793_610_000);
        store.record_copy(&session, 0, false);
        let eots_id = store.active_plan_id().unwrap().to_string();
        assert!(eots_id.ends_with("-eots"));

        // Ctrl+Z restores Map::Ab while PlanStore still points at EOTS.
        let _ = session.undo(false);
        assert_eq!(session.map(), Map::Ab);

        // Copying now must rotate at save time (map_code mismatch) instead of appending to EOTS.
        clock_ms.set(1_766_793_620_000);
        store.record_copy(&session, 0, false);
        let post_undo_id = store.active_plan_id().unwrap().to_string();
        assert_ne!(post_undo_id, eots_id);
        assert!(post_undo_id.ends_with("-ab"));

        let plans = read_saved_plans(&dir);
        assert_eq!(plans.len(), 3);
        let eots_plan = plans.iter().find(|(_, p)| p.plan_id == eots_id).unwrap();
        assert_eq!(eots_plan.1.map_code, "EOTS");
        assert_eq!(eots_plan.1.calls.len(), 1);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn disabled_store_writes_nothing() {
        let mut store = PlanStore::disabled();
        assert!(!store.is_enabled());
        let session = MatchSession::new(
            Map::Ab,
            Side::Alliance,
            Team::new(),
            Prefix::Bg,
            None,
            Vec::new(),
        );
        store.on_enter_match_view(&session);
        store.record_copy(&session, 0, true);
        assert!(store.active_plan_id().is_none());

        // --demo-state (persist_prefs = false) disables persistence even when --plans-dir is passed.
        let dir = temp_plans_dir("demo_disabled");
        let mut demo_store = PlanStore::open_for_launch(false, Some(&dir));
        assert!(!demo_store.is_enabled());
        demo_store.on_enter_match_view(&session);
        assert!(!dir.exists());
    }

    #[test]
    fn same_ms_collision_suffix_and_calls_copied_subset_rotation() {
        let dir = temp_plans_dir("same_ms_and_calls");
        // Fixed clock: every rotation occurs within the exact same UTC millisecond.
        let mut store = PlanStore::with_clock(dir.clone(), || 1_766_793_600_000u64);

        let mut session = MatchSession::new(
            Map::Eots,
            Side::Alliance,
            team_with_wow_specs(&[261, 65], &[Some("Alice"), Some("Bob")]),
            Prefix::Bg,
            None,
            Vec::new(),
        );
        store.on_enter_match_view(&session);
        store.record_copy(&session, 0, true);
        assert_eq!(store.active_plan_id(), Some("1766793600000-eots"));

        // Calls already copied + incoming superset roster -> must rotate AND allocate `-2` suffix.
        let (ok, _) = session.import_bridge_text(
            "NBC1|EOTS|A|261:Alice,65:Bob,1480:Charlie|0|0",
            false,
            true,
        );
        assert!(ok);
        store.on_same_context_bridge_import(&session, true);
        assert_eq!(store.active_plan_id(), Some("1766793600000-eots-2"));

        let plans = read_saved_plans(&dir);
        assert_eq!(plans.len(), 2);
        assert_eq!(plans[0].0, "1766793600000-eots.json");
        assert_eq!(plans[0].1.calls.len(), 1);
        assert_eq!(plans[1].0, "1766793600000-eots-2.json");
        assert_eq!(plans[1].1.calls.len(), 0);

        let _ = fs::remove_dir_all(&dir);
    }
}
