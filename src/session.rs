//! Headless match session state, plan reconciliation, undo history, and bridge import logic.
//!
//! Owns active map, side, chat prefix, ally roster, pinned spec, enemy intel, custom quick calls,
//! generated `Plan`, copied markers, flash/last-clipboard readouts, and undo snapshots.
//! Every mutator reconciles `Plan` and `copied` synchronously before returning `SessionEffects`,
//! eliminating manual dirty flags and mid-frame rebuild flushes.

use std::collections::HashSet;
use std::ops::Range;

use crate::bridge::{self, BridgeImport};
use crate::chat::{CHAT_LIMIT, Prefix, sanitize, split};
use crate::comp::{MAX_TEAM, Team};
use crate::strategy::{Map, Side, generate};

pub const FLASH_SECS: f64 = 1.2;
pub const MAX_UNDO: usize = 32;
pub const MAX_CUSTOM_QUICK: usize = 4;
pub const MAX_CUSTOM_QUICK_LEN: usize = CHAT_LIMIT - 4;

/// Sanitizes and caps a custom quick call to `MAX_CUSTOM_QUICK_LEN` (251) ASCII bytes
/// so each custom call fits one `/bg ` chat line and cannot bloat `prefs.txt`.
pub fn clean_custom_quick(raw: &str) -> String {
    let mut clean = sanitize(raw);
    if clean.len() > MAX_CUSTOM_QUICK_LEN {
        clean.truncate(MAX_CUSTOM_QUICK_LEN);
        while clean.ends_with(' ') {
            clean.pop();
        }
    }
    clean
}

pub fn truncate_chars(s: &str, max_chars: usize) -> String {
    let mut chars = s.chars();
    let head: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        let trimmed: String = head.chars().take(max_chars.saturating_sub(1)).collect();
        format!("{trimmed}…")
    } else {
        head
    }
}

/// One copyable chat line, prefix included.
pub struct Line {
    pub label: &'static str,
    /// Full string copied to clipboard (includes prefix).
    pub text: String,
    /// Prefix slice length in bytes so we can dim or strip it visually.
    pub prefix_len: usize,
    /// Prefix-free body used to preserve copied and flash state across edits.
    pub body: String,
    /// (part, of) when a callout was split into several lines.
    pub part: Option<(usize, usize)>,
    /// Quick-call lines are repeatable and never mark as copied or move NEXT.
    pub repeatable: bool,
    /// Zero-based personal custom quick-call slot (`0..MAX_CUSTOM_QUICK`) on the primary line of a custom call.
    pub custom_slot: Option<usize>,
}

impl Line {
    /// Label drawn inside 1-line dense Quick Call tiles and compact status readouts.
    /// Built-in calls use their concise action label; custom calls display their own text.
    pub fn dense_label(&self) -> &str {
        if self.label == "Custom" {
            &self.body
        } else {
            self.label
        }
    }
}

pub struct ViewSection {
    pub title: &'static str,
    pub note: Option<&'static str>,
    pub lines: Range<usize>,
    pub is_quick: bool,
}

/// Generated output for one `(map, side, team, prefix, custom_quick)`.
pub struct Plan {
    pub lines: Vec<Line>,
    pub sections: Vec<ViewSection>,
    /// Exclusive end index of Pre-gate + Assignments (scoped NEXT / Space range).
    pub opener_end: usize,
}

impl Plan {
    pub fn build(
        map: Map,
        side: Side,
        team: &Team,
        prefix: Prefix,
        custom_quick: &[String],
    ) -> Self {
        let mut lines = Vec::new();
        let mut sections = Vec::new();
        let mut opener_end = 0;
        let p_str = prefix.as_str();
        for (idx, sec) in generate(map, side, team).into_iter().enumerate() {
            let start = lines.len();
            let is_quick = sec.title == "Quick calls";
            for co in &sec.callouts {
                let parts = split(&co.text, prefix);
                let n = parts.len();
                for (i, text) in parts.into_iter().enumerate() {
                    let prefix_len = if !p_str.is_empty() && text.starts_with(p_str) {
                        p_str.len()
                    } else {
                        0
                    };
                    let body = text[prefix_len..].to_string();
                    lines.push(Line {
                        label: co.label,
                        text,
                        prefix_len,
                        body,
                        part: (n > 1).then_some((i + 1, n)),
                        repeatable: is_quick,
                        custom_slot: None,
                    });
                }
            }
            if is_quick {
                for (slot_idx, raw) in custom_quick.iter().take(MAX_CUSTOM_QUICK).enumerate() {
                    let parts = split(raw, prefix);
                    let n = parts.len();
                    for (i, text) in parts.into_iter().enumerate() {
                        let prefix_len = if !p_str.is_empty() && text.starts_with(p_str) {
                            p_str.len()
                        } else {
                            0
                        };
                        let body = text[prefix_len..].to_string();
                        lines.push(Line {
                            label: "Custom",
                            text,
                            prefix_len,
                            body,
                            part: (n > 1).then_some((i + 1, n)),
                            repeatable: true,
                            custom_slot: (i == 0).then_some(slot_idx),
                        });
                    }
                }
            }
            let end = lines.len();
            if idx <= 1 {
                opener_end = end;
            }
            sections.push(ViewSection {
                title: sec.title,
                note: sec.note,
                lines: start..end,
                is_quick,
            });
        }
        Plan {
            lines,
            sections,
            opener_end,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub enum NoticeEffect {
    #[default]
    Keep,
    Clear,
    ClearIfError,
    Info(String),
    Error(String),
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub enum HoverCollapseEffect {
    #[default]
    Keep,
    Clear,
    Hold {
        body: String,
        prev_flash: Option<String>,
    },
}

/// Lifecycle signal for `PlanStore` emitted by atomic `MatchSession` mutators.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum PlanEffect {
    #[default]
    None,
    /// Clear active plan handle so the next save starts a new plan file.
    Reset,
    /// Same-context bridge import applied; `PlanStore` checks lobby continuation and updates or rotates.
    SameContextBridgeImport,
}

/// Compact UI side effects emitted by atomic `MatchSession` mutators.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct SessionEffects {
    pub prefs_dirty: bool,
    pub reset_scroll: bool,
    pub clear_scroll_and_realign: bool,
    pub scroll_to_next: Option<bool>,
    pub pending_realign: bool,
    pub hover_collapse: HoverCollapseEffect,
    pub clear_full_spec_bounce: bool,
    /// Bidirectional Match view transition (`Some(false)` on New match, `Some(true)` on Undo).
    pub set_match_view: Option<bool>,
    pub notice: NoticeEffect,
    pub plan_effect: PlanEffect,
}

#[derive(Clone)]
struct UndoSnap {
    action: &'static str,
    team: Team,
    copied_bodies: HashSet<String>,
    restore_copied: bool,
    restore_view: bool,
    match_view: bool,
    prefix: Prefix,
    map: Map,
    side: Side,
}

pub struct MatchSession {
    map: Map,
    side: Side,
    prefix: Prefix,
    team: Team,
    my_spec: Option<u8>,
    custom_quick: Vec<String>,
    plan: Plan,
    copied: Vec<bool>,
    copied_bodies: HashSet<String>,
    undo_stack: Vec<UndoSnap>,
    pending_partial_import: Option<(BridgeImport, String)>,
    last_imported_nbc: Option<String>,
    /// `(body, label, timestamp, is_opener, is_quick)` — keyed by body so roster edits cannot flash
    /// the wrong index, `label` feeds collapsed-dock confirmation, `is_opener` tracks opener flashes,
    /// and `is_quick` restricts hidden Quick Calls confirmation strictly to repeatable Quick Calls.
    flash: Option<(String, String, f64, bool, bool)>,
    /// `(full_text, label, is_quick)` of the line most recently written to the system clipboard,
    /// matched against full prefixed text so changing `/bg` to `/i` never mislabels an old copy.
    last_clipboard: Option<(String, String, bool)>,
}

impl MatchSession {
    pub fn new(
        map: Map,
        side: Side,
        team: Team,
        prefix: Prefix,
        my_spec: Option<u8>,
        custom_quick: Vec<String>,
    ) -> Self {
        let plan = Plan::build(map, side, &team, prefix, &custom_quick);
        let copied = vec![false; plan.lines.len()];
        Self {
            map,
            side,
            prefix,
            team,
            my_spec,
            custom_quick,
            plan,
            copied,
            copied_bodies: HashSet::new(),
            undo_stack: Vec::new(),
            pending_partial_import: None,
            last_imported_nbc: None,
            flash: None,
            last_clipboard: None,
        }
    }

    // -------------------------------------------------------------- queries

    pub fn map(&self) -> Map {
        self.map
    }

    pub fn side(&self) -> Side {
        self.side
    }

    pub fn prefix(&self) -> Prefix {
        self.prefix
    }

    pub fn team(&self) -> &Team {
        &self.team
    }

    pub fn my_spec(&self) -> Option<u8> {
        self.my_spec
    }

    pub fn custom_quick(&self) -> &[String] {
        &self.custom_quick
    }

    pub fn plan(&self) -> &Plan {
        &self.plan
    }

    pub fn copied(&self) -> &[bool] {
        &self.copied
    }

    pub fn any_copied(&self) -> bool {
        self.copied.iter().any(|&c| c)
    }

    pub fn line_text(&self, idx: usize) -> Option<&str> {
        self.plan.lines.get(idx).map(|l| l.text.as_str())
    }

    pub fn line_is_repeatable(&self, idx: usize) -> bool {
        self.plan.lines.get(idx).is_some_and(|l| l.repeatable)
    }

    /// Next uncopied line inside Pre-gate + Assignments only.
    pub fn next_opener_line(&self) -> Option<usize> {
        (0..self.plan.opener_end).find(|&i| !self.copied[i])
    }

    pub fn custom_quick_line_index(&self, slot: usize) -> Option<usize> {
        let quick_sec = self.plan.sections.get(3)?;
        quick_sec
            .lines
            .clone()
            .find(|&idx| self.plan.lines[idx].custom_slot == Some(slot))
    }

    pub fn quick_line_index(&self, q_idx: usize) -> Option<usize> {
        let quick_sec = self.plan.sections.get(3)?;
        let target = quick_sec.lines.start + q_idx;
        (target < quick_sec.lines.end).then_some(target)
    }

    pub fn can_clear_team(&self) -> bool {
        !self.team.is_empty()
    }

    pub fn can_reset_match(&self) -> bool {
        !self.team.is_empty() || self.team.has_enemy_intel() || self.any_copied()
    }

    pub fn has_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn last_undo_action(&self) -> Option<&'static str> {
        self.undo_stack.last().map(|s| s.action)
    }

    pub fn can_undo(&self, in_match_view: bool) -> bool {
        self.undo_stack
            .last()
            .is_some_and(|s| !in_match_view || s.match_view)
    }

    pub fn pending_partial_import(&self) -> Option<&BridgeImport> {
        self.pending_partial_import.as_ref().map(|(imp, _)| imp)
    }

    pub fn last_imported_nbc(&self) -> Option<&str> {
        self.last_imported_nbc.as_deref()
    }

    pub fn is_flashing(&self, body: &str) -> bool {
        self.flash.as_ref().is_some_and(|(b, ..)| b == body)
    }

    pub fn opener_flashing(&self) -> bool {
        self.flash
            .as_ref()
            .is_some_and(|(_, _, _, is_op, _)| *is_op)
    }

    pub fn quick_flash_label(&self) -> Option<&str> {
        self.flash.as_ref().and_then(|(b, lbl, _, _, is_q)| {
            (*is_q && self.plan.lines.iter().any(|l| l.repeatable && l.body == *b))
                .then_some(lbl.as_str())
        })
    }

    pub fn active_quick_last_label(&self) -> Option<&str> {
        self.last_clipboard.as_ref().and_then(|(t, lbl, is_q)| {
            (*is_q && self.plan.lines.iter().any(|l| l.repeatable && l.text == *t))
                .then_some(lbl.as_str())
        })
    }

    pub fn active_last_clipboard(&self) -> Option<(&str, bool)> {
        self.last_clipboard.as_ref().and_then(|(t, lbl, is_q)| {
            self.plan
                .lines
                .iter()
                .any(|l| l.text == *t)
                .then_some((lbl.as_str(), *is_q))
        })
    }

    pub fn is_last_clipboard_text(&self, text: &str) -> bool {
        self.last_clipboard
            .as_ref()
            .is_some_and(|(t, ..)| t == text)
    }

    /// Expires the active flash if `FLASH_SECS` has elapsed since it started, returning the
    /// remaining seconds if still flashing so the UI can schedule one repaint.
    pub fn tick_flash(&mut self, now: f64) -> Option<f64> {
        let (_, _, t, _, _) = self.flash.as_ref()?;
        let left = FLASH_SECS - (now - *t);
        if left <= 0.0 {
            self.flash = None;
            None
        } else {
            Some(left)
        }
    }

    // --------------------------------------------------- internal helpers

    fn push_undo_labeled(
        &mut self,
        action: &'static str,
        restore_copied: bool,
        restore_view: bool,
        in_match_view: bool,
    ) {
        if self.undo_stack.len() >= MAX_UNDO {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(UndoSnap {
            action,
            team: self.team.clone(),
            copied_bodies: if restore_copied {
                self.copied_bodies.clone()
            } else {
                HashSet::new()
            },
            restore_copied,
            restore_view,
            match_view: in_match_view,
            prefix: self.prefix,
            map: self.map,
            side: self.side,
        });
    }

    fn clear_copied_state(&mut self, eff: &mut SessionEffects) {
        self.copied = vec![false; self.plan.lines.len()];
        self.copied_bodies.clear();
        self.flash = None;
        self.last_clipboard = None;
        eff.hover_collapse = HoverCollapseEffect::Clear;
        eff.clear_scroll_and_realign = true;
        eff.reset_scroll = true;
    }

    /// Rebuilds `plan` and reconciles `copied` + `copied_bodies` synchronously.
    /// Prunes obsolete bodies so an A -> B -> A roster edit never revives stale copied markers.
    fn reconcile_preserving_copied(&mut self) {
        self.plan = Plan::build(
            self.map,
            self.side,
            &self.team,
            self.prefix,
            &self.custom_quick,
        );
        self.copied_bodies.retain(|b| {
            self.plan
                .lines
                .iter()
                .any(|l| !l.repeatable && l.body == *b)
        });
        self.copied = self
            .plan
            .lines
            .iter()
            .map(|l| !l.repeatable && self.copied_bodies.contains(&l.body))
            .collect();
    }

    /// Rebuilds `plan` for a fresh map context, clearing map-scoped copied/flash/pending state.
    fn reconcile_for_new_map(&mut self, eff: &mut SessionEffects) {
        self.plan = Plan::build(
            self.map,
            self.side,
            &self.team,
            self.prefix,
            &self.custom_quick,
        );
        self.copied_bodies.clear();
        self.copied = vec![false; self.plan.lines.len()];
        self.flash = None;
        self.last_clipboard = None;
        self.pending_partial_import = None;
        eff.hover_collapse = HoverCollapseEffect::Clear;
        eff.reset_scroll = true;
    }

    fn apply_bridge_import(
        &mut self,
        mut imp: BridgeImport,
        raw: &str,
        in_match_view: bool,
    ) -> SessionEffects {
        let mut eff = SessionEffects::default();
        let same_context = self.map == imp.map && self.side == imp.side;
        if same_context
            && self.team.same_roster(&imp.team)
            && imp.team.enemy_specs.is_empty()
            && imp.team.enemy_stealth == 0
            && imp.team.enemy_knocks == 0
        {
            imp.team.enemy_specs = self.team.enemy_specs.clone();
            imp.team.enemy_stealth = self.team.enemy_stealth;
            imp.team.enemy_knocks = self.team.enemy_knocks;
        }
        let unchanged = same_context && self.team == imp.team;
        if !unchanged {
            self.push_undo_labeled("bridge import", true, false, in_match_view);
        }
        let imported_count = imp.team.len();
        let skipped = imp.skipped;
        self.map = imp.map;
        self.side = imp.side;
        self.team = imp.team;
        self.pending_partial_import = None;
        self.last_imported_nbc = Some(raw.trim().to_string());
        if !same_context {
            self.clear_copied_state(&mut eff);
            eff.plan_effect = PlanEffect::Reset;
        } else {
            eff.plan_effect = PlanEffect::SameContextBridgeImport;
        }
        self.reconcile_preserving_copied();
        if skipped > 0 {
            let noun = if skipped == 1 {
                "unknown spec"
            } else {
                "unknown specs"
            };
            eff.notice = NoticeEffect::Info(format!(
                "Imported {imported_count}/{MAX_TEAM}, {skipped} {noun}"
            ));
        } else {
            eff.notice = NoticeEffect::Clear;
        }
        eff
    }

    // ------------------------------------------------------ atomic mutators

    pub fn select_map(&mut self, map: Map, in_match_view: bool) -> SessionEffects {
        if self.map == map {
            return SessionEffects::default();
        }
        let mut eff = SessionEffects {
            plan_effect: PlanEffect::Reset,
            ..Default::default()
        };
        self.push_undo_labeled("map change", true, false, in_match_view);
        self.map = map;
        self.reconcile_for_new_map(&mut eff);
        eff
    }

    pub fn select_side(&mut self, side: Side, in_match_view: bool) -> SessionEffects {
        if self.side == side {
            return SessionEffects::default();
        }
        let mut eff = SessionEffects {
            plan_effect: PlanEffect::Reset,
            ..Default::default()
        };
        self.push_undo_labeled("side change", true, false, in_match_view);
        self.side = side;
        self.pending_partial_import = None;
        self.clear_copied_state(&mut eff);
        self.reconcile_preserving_copied();
        eff
    }

    pub fn cycle_prefix(&mut self, in_match_view: bool) -> SessionEffects {
        let mut eff = SessionEffects {
            prefs_dirty: true,
            ..Default::default()
        };
        self.push_undo_labeled("chat prefix change", true, false, in_match_view);
        self.prefix = self.prefix.next();
        self.clear_copied_state(&mut eff);
        self.reconcile_preserving_copied();
        eff
    }

    pub fn reset_prefix(&mut self, in_match_view: bool) -> SessionEffects {
        if self.prefix == Prefix::Bg {
            return SessionEffects::default();
        }
        let mut eff = SessionEffects {
            prefs_dirty: true,
            ..Default::default()
        };
        self.push_undo_labeled("chat prefix change", true, false, in_match_view);
        self.prefix = Prefix::Bg;
        self.clear_copied_state(&mut eff);
        self.reconcile_preserving_copied();
        eff
    }

    pub fn add_spec(&mut self, id: u8, in_match_view: bool) -> (bool, SessionEffects) {
        if self.team.len() >= MAX_TEAM {
            return (false, SessionEffects::default());
        }
        self.push_undo_labeled("roster edit", false, false, in_match_view);
        let added = self.team.add(id);
        debug_assert!(added);
        self.reconcile_preserving_copied();
        (true, SessionEffects::default())
    }

    pub fn remove_slot(&mut self, slot: usize, in_match_view: bool) -> (bool, SessionEffects) {
        if slot >= self.team.len() {
            return (false, SessionEffects::default());
        }
        self.push_undo_labeled("roster edit", false, false, in_match_view);
        self.team.remove(slot);
        self.reconcile_preserving_copied();
        (true, SessionEffects::default())
    }

    pub fn remove_last_spec(&mut self, id: u8, in_match_view: bool) -> (bool, SessionEffects) {
        if self.team.count_spec(id) == 0 {
            return (false, SessionEffects::default());
        }
        self.push_undo_labeled("roster edit", false, false, in_match_view);
        let removed = self.team.remove_last_spec(id);
        debug_assert!(removed);
        self.reconcile_preserving_copied();
        (true, SessionEffects::default())
    }

    pub fn toggle_my_spec(&mut self, id: u8) -> SessionEffects {
        self.my_spec = if self.my_spec == Some(id) {
            None
        } else {
            Some(id)
        };
        SessionEffects {
            prefs_dirty: true,
            ..Default::default()
        }
    }

    pub fn clear_team(&mut self, in_match_view: bool) -> (bool, SessionEffects) {
        if !self.can_clear_team() {
            return (false, SessionEffects::default());
        }
        self.push_undo_labeled("clear team", false, false, in_match_view);
        self.team.clear();
        self.reconcile_preserving_copied();
        (
            true,
            SessionEffects {
                plan_effect: PlanEffect::Reset,
                ..Default::default()
            },
        )
    }

    pub fn inc_enemy_stealth(&mut self, in_match_view: bool) -> (bool, SessionEffects) {
        if self.team.enemy_stealth >= MAX_TEAM as u8 {
            return (false, SessionEffects::default());
        }
        self.push_undo_labeled("enemy intel", false, false, in_match_view);
        let changed = self.team.adjust_enemy_stealth(1);
        debug_assert!(changed);
        self.reconcile_preserving_copied();
        (true, SessionEffects::default())
    }

    pub fn dec_enemy_stealth(&mut self, in_match_view: bool) -> (bool, SessionEffects) {
        if self.team.enemy_stealth == 0 {
            return (false, SessionEffects::default());
        }
        self.push_undo_labeled("enemy intel", false, false, in_match_view);
        let changed = self.team.adjust_enemy_stealth(-1);
        debug_assert!(changed);
        self.reconcile_preserving_copied();
        (true, SessionEffects::default())
    }

    pub fn inc_enemy_knocks(&mut self, in_match_view: bool) -> (bool, SessionEffects) {
        if self.team.enemy_knocks >= MAX_TEAM as u8 {
            return (false, SessionEffects::default());
        }
        self.push_undo_labeled("enemy intel", false, false, in_match_view);
        let changed = self.team.adjust_enemy_knocks(1);
        debug_assert!(changed);
        self.reconcile_preserving_copied();
        (true, SessionEffects::default())
    }

    pub fn dec_enemy_knocks(&mut self, in_match_view: bool) -> (bool, SessionEffects) {
        if self.team.enemy_knocks == 0 {
            return (false, SessionEffects::default());
        }
        self.push_undo_labeled("enemy intel", false, false, in_match_view);
        let changed = self.team.adjust_enemy_knocks(-1);
        debug_assert!(changed);
        self.reconcile_preserving_copied();
        (true, SessionEffects::default())
    }

    pub fn reset_enemy_intel(&mut self, in_match_view: bool) -> (bool, SessionEffects) {
        if !self.team.has_enemy_intel() {
            return (false, SessionEffects::default());
        }
        self.push_undo_labeled("clear enemy intel", false, false, in_match_view);
        self.team.clear_enemy_intel();
        self.reconcile_preserving_copied();
        (true, SessionEffects::default())
    }

    pub fn add_custom_quick(&mut self, raw: &str) -> (bool, SessionEffects) {
        if self.custom_quick.len() >= MAX_CUSTOM_QUICK {
            return (false, SessionEffects::default());
        }
        let clean = clean_custom_quick(raw);
        if clean.is_empty() {
            return (false, SessionEffects::default());
        }
        self.custom_quick.push(clean);
        self.reconcile_preserving_copied();
        (
            true,
            SessionEffects {
                prefs_dirty: true,
                ..Default::default()
            },
        )
    }

    pub fn remove_custom_quick(&mut self, idx: usize) -> (bool, SessionEffects) {
        if idx >= self.custom_quick.len() {
            return (false, SessionEffects::default());
        }
        self.custom_quick.remove(idx);
        self.reconcile_preserving_copied();
        (
            true,
            SessionEffects {
                prefs_dirty: true,
                ..Default::default()
            },
        )
    }

    pub fn reset_copied(&mut self, in_match_view: bool) -> SessionEffects {
        let mut eff = SessionEffects::default();
        if self.any_copied() || !self.copied_bodies.is_empty() {
            self.push_undo_labeled("reset copied", true, false, in_match_view);
        }
        self.clear_copied_state(&mut eff);
        eff
    }

    pub fn new_match(&mut self, in_match_view: bool) -> SessionEffects {
        let mut eff = SessionEffects {
            plan_effect: PlanEffect::Reset,
            ..Default::default()
        };
        self.push_undo_labeled("new match", true, true, in_match_view);
        self.team.clear();
        if let Some(id) = self.my_spec {
            self.team.add(id);
        }
        self.pending_partial_import = None;
        self.clear_copied_state(&mut eff);
        self.reconcile_preserving_copied();
        if in_match_view {
            eff.set_match_view = Some(false);
        }
        eff
    }

    pub fn undo(&mut self, in_match_view: bool) -> SessionEffects {
        if !self.can_undo(in_match_view) {
            return SessionEffects::default();
        }
        let Some(prev) = self.undo_stack.pop() else {
            return SessionEffects::default();
        };
        let mut eff = SessionEffects {
            clear_full_spec_bounce: true,
            ..Default::default()
        };
        self.team = prev.team;
        if prev.restore_copied {
            self.copied_bodies = prev.copied_bodies;
            let context_changed =
                self.map != prev.map || self.side != prev.side || self.prefix != prev.prefix;
            if self.map != prev.map || self.side != prev.side {
                eff.reset_scroll = true;
            }
            if context_changed {
                self.flash = None;
                eff.hover_collapse = HoverCollapseEffect::Clear;
            }
            self.map = prev.map;
            self.side = prev.side;
            if self.prefix != prev.prefix {
                self.prefix = prev.prefix;
                eff.prefs_dirty = true;
            }
        }
        if prev.restore_view && in_match_view != prev.match_view {
            eff.set_match_view = Some(prev.match_view);
        }
        self.reconcile_preserving_copied();
        eff
    }

    pub fn import_bridge_text(
        &mut self,
        raw: &str,
        from_watch: bool,
        in_match_view: bool,
    ) -> (bool, SessionEffects) {
        let Some(imp) = bridge::parse(raw) else {
            let mut eff = SessionEffects::default();
            if !from_watch {
                eff.notice =
                    NoticeEffect::Error("No valid Blitz Bridge comp on clipboard".to_string());
            }
            return (false, eff);
        };
        if from_watch
            && imp.map == self.map
            && imp.side == self.side
            && imp.team.len() < self.team.len()
            && imp.team.is_roster_subset_of(&self.team)
        {
            let trimmed = raw.trim().to_string();
            self.last_imported_nbc = Some(trimmed.clone());
            self.pending_partial_import = Some((imp, trimmed));
            return (false, SessionEffects::default());
        }
        let eff = self.apply_bridge_import(imp, raw, in_match_view);
        (true, eff)
    }

    pub fn accept_pending_partial_import(&mut self, in_match_view: bool) -> (bool, SessionEffects) {
        let Some((pending_imp, pending_raw)) = self.pending_partial_import.take() else {
            return (false, SessionEffects::default());
        };
        let eff = self.apply_bridge_import(pending_imp, &pending_raw, in_match_view);
        (true, eff)
    }

    pub fn dismiss_pending_partial_import(&mut self) {
        self.pending_partial_import = None;
    }

    /// Commits copy feedback and copied-opener state AFTER the clipboard write has succeeded.
    pub fn commit_copy(&mut self, idx: usize, from_keyboard: bool, now: f64) -> SessionEffects {
        let Some(line) = self.plan.lines.get(idx) else {
            return SessionEffects::default();
        };
        let mut eff = SessionEffects {
            notice: NoticeEffect::ClearIfError,
            ..Default::default()
        };
        let text = line.text.clone();
        let body = line.body.clone();
        let label = truncate_chars(line.dense_label(), 26);
        let is_opener = idx < self.plan.opener_end;
        let is_quick = line.repeatable;
        if !is_quick {
            self.copied_bodies.retain(|b| {
                self.plan
                    .lines
                    .iter()
                    .any(|l| !l.repeatable && l.body == *b)
            });
            self.copied[idx] = true;
            self.copied_bodies.insert(body.clone());
            if from_keyboard {
                eff.hover_collapse = HoverCollapseEffect::Clear;
            } else {
                eff.hover_collapse = HoverCollapseEffect::Hold {
                    body: body.clone(),
                    prev_flash: self.flash.as_ref().map(|(b, ..)| b.clone()),
                };
            }
            if is_opener {
                eff.scroll_to_next = Some(from_keyboard);
                eff.pending_realign = true;
            }
        }
        self.last_clipboard = Some((text, label.clone(), is_quick));
        self.flash = Some((body, label, now, is_opener, is_quick));
        eff
    }

    #[cfg(test)]
    pub fn set_enemy_intel_for_test(&mut self, stealth: u8, knocks: u8, specs: Vec<u8>) {
        self.team.enemy_stealth = stealth;
        self.team.enemy_knocks = knocks;
        self.team.enemy_specs = specs;
        self.reconcile_preserving_copied();
    }

    #[cfg(test)]
    pub fn set_custom_quick_for_test(&mut self, custom: Vec<String>) {
        self.custom_quick = custom;
        self.reconcile_preserving_copied();
    }

    #[cfg(test)]
    pub fn clear_flash_for_test(&mut self) {
        self.flash = None;
    }

    #[cfg(test)]
    pub fn is_flashing_any(&self) -> bool {
        self.flash.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_team() -> Team {
        let mut team = Team::new();
        for id in [8u8, 5, 9, 27, 32, 38, 17, 13] {
            team.add(id);
        }
        team
    }

    fn test_session(map: Map, side: Side) -> MatchSession {
        MatchSession::new(map, side, sample_team(), Prefix::Bg, None, Vec::new())
    }

    #[test]
    fn new_match_undo_restores_map_side_team_and_copied() {
        let mut s = test_session(Map::Eots, Side::Horde);
        s.commit_copy(0, true, 1.0);
        assert!(s.copied()[0]);

        let eff = s.new_match(false);
        assert_eq!(eff.set_match_view, None);
        assert!(eff.reset_scroll);
        assert!(s.team().is_empty());

        // Switching map/side after New match pushes two more snapshots, so test direct Undo first,
        // and verify map/side restoration by switching before New match or undoing back through them.
        let _ = s.select_map(Map::Ab, false);
        let _ = s.select_side(Side::Alliance, false);
        assert_eq!(s.map(), Map::Ab);
        assert_eq!(s.side(), Side::Alliance);

        let _ = s.undo(false); // undo side change
        let _ = s.undo(false); // undo map change
        let _ = s.undo(false); // undo new match
        assert_eq!(s.map(), Map::Eots);
        assert_eq!(s.side(), Side::Horde);
        assert_eq!(s.team().len(), 8);
        assert!(s.copied()[0]);
    }

    #[test]
    fn new_match_from_match_view_undo_restores_match_view() {
        let mut s = test_session(Map::Eots, Side::Horde);
        s.commit_copy(0, true, 1.0);
        assert!(s.copied()[0]);

        // Trigger New match while in Match view -> instructs UI to leave Match view.
        let new_eff = s.new_match(true);
        assert_eq!(new_eff.set_match_view, Some(false));
        assert!(new_eff.reset_scroll);
        assert!(s.team().is_empty());
        assert!(!s.copied()[0]);

        // Now in Setup view (in_match_view = false), Undo must restore Match view AND previous match state.
        assert!(s.can_undo(false));
        let undo_eff = s.undo(false);
        assert_eq!(
            undo_eff.set_match_view,
            Some(true),
            "undoing a New match triggered from Match view must restore Match view"
        );
        assert_eq!(s.map(), Map::Eots);
        assert_eq!(s.side(), Side::Horde);
        assert_eq!(s.team().len(), 8);
        assert!(s.copied()[0]);
    }

    #[test]
    fn prefix_change_undo_is_atomic() {
        let mut s = test_session(Map::Eots, Side::Alliance);
        s.commit_copy(0, true, 1.0);
        let orig_text = s.plan().lines[0].text.clone();
        assert!(s.is_last_clipboard_text(&orig_text));

        let eff = s.cycle_prefix(false);
        assert!(eff.prefs_dirty);
        assert!(eff.reset_scroll);
        assert_eq!(s.prefix(), Prefix::Instance);
        assert!(!s.copied()[0]);
        assert!(s.active_last_clipboard().is_none());

        let undo_eff = s.undo(false);
        assert!(undo_eff.prefs_dirty);
        assert_eq!(s.prefix(), Prefix::Bg);
        assert!(s.copied()[0]);

        // Right-click reset_prefix from non-/bg returns to /bg and is undoable.
        let _ = s.cycle_prefix(false);
        assert_eq!(s.prefix(), Prefix::Instance);
        let reset_eff = s.reset_prefix(false);
        assert!(reset_eff.prefs_dirty);
        assert_eq!(s.prefix(), Prefix::Bg);
        // Calling reset_prefix when already /bg is a strict no-op.
        let noop_eff = s.reset_prefix(false);
        assert!(!noop_eff.prefs_dirty);
    }

    #[test]
    fn collapsed_quick_call_retains_last_label_after_flash() {
        let mut s = test_session(Map::Eots, Side::Alliance);
        let q_idx = s.plan().sections[3].lines.start;
        let q_lbl = s.plan().lines[q_idx].label;
        s.commit_copy(q_idx, true, 1.0);
        assert_eq!(s.quick_flash_label(), Some(q_lbl));
        assert!(s.tick_flash(1.0 + FLASH_SECS + 0.1).is_none());
        assert_eq!(s.quick_flash_label(), None);
        assert_eq!(s.active_quick_last_label(), Some(q_lbl));

        // Switching side suppresses side-specific Quick Call feedback from the previous side.
        let _ = s.select_side(Side::Horde, false);
        assert_eq!(s.active_quick_last_label(), None);
        assert_eq!(s.active_last_clipboard(), None);
        assert_eq!(s.quick_flash_label(), None);

        // Undoing the side switch restores Alliance cleanly.
        let _ = s.undo(false);
        assert_eq!(s.side(), Side::Alliance);
    }

    #[test]
    fn map_switch_undo_restores_previous_map_and_copied() {
        let mut s = test_session(Map::Ab, Side::Alliance);
        s.commit_copy(0, true, 1.0);
        assert!(s.copied()[0]);

        let eff = s.select_map(Map::Eots, false);
        assert!(eff.reset_scroll);
        assert_eq!(s.map(), Map::Eots);
        assert!(!s.copied()[0]);

        let undo_eff = s.undo(false);
        assert!(undo_eff.reset_scroll);
        assert_eq!(s.map(), Map::Ab);
        assert!(s.copied()[0]);
    }

    #[test]
    fn side_round_trip_clears_stale_copied_and_undo_restores() {
        let mut s = test_session(Map::Eots, Side::Alliance);
        s.commit_copy(0, true, 1.0);
        assert!(s.copied()[0]);

        let _ = s.select_side(Side::Horde, false);
        assert!(!s.copied()[0]);

        // Switching back explicitly starts clean (does not revive stale Alliance markers).
        let _ = s.select_side(Side::Alliance, false);
        assert!(!s.copied()[0]);

        // Two undo steps restore Horde then original Alliance with copied state intact.
        let _ = s.undo(false);
        assert_eq!(s.side(), Side::Horde);
        let _ = s.undo(false);
        assert_eq!(s.side(), Side::Alliance);
        assert!(s.copied()[0]);
    }

    #[test]
    fn match_view_blocks_setup_undo_but_allows_match_view_undo() {
        let mut s = test_session(Map::Eots, Side::Alliance);
        // Setup-view map change (in_match_view = false on snapshot) must NOT undo inside Match view.
        let _ = s.select_map(Map::Ab, false);
        s.commit_copy(0, true, 1.0);
        assert!(s.copied()[0]);
        assert!(!s.can_undo(true));
        let blocked = s.undo(true);
        assert_eq!(blocked, SessionEffects::default());
        assert_eq!(s.map(), Map::Ab);

        // Reset copied inside Match view (in_match_view = true on snapshot) IS undoable.
        let _ = s.reset_copied(true);
        assert!(!s.copied()[0]);
        assert!(s.can_undo(true));
        let _ = s.undo(true);
        assert!(s.copied()[0]);
        assert_eq!(s.team().len(), 8);
    }

    #[test]
    fn my_spec_refills_on_new_match() {
        let mut s = test_session(Map::Ab, Side::Alliance);
        let eff = s.toggle_my_spec(30); // Sub Rogue
        assert!(eff.prefs_dirty);
        assert_eq!(s.my_spec(), Some(30));

        let _ = s.new_match(false);
        assert_eq!(s.team().ids(), &[30]);

        let _ = s.undo(false);
        assert_eq!(s.team().len(), 8);
    }

    #[test]
    fn custom_quick_calls_append_to_quick_section() {
        let mut s = test_session(Map::Wsg, Side::Alliance);
        let base_quick = s.plan().sections[3].lines.len();
        let (added, eff) = s.add_custom_quick("Focus enemy healers first");
        assert!(added);
        assert!(eff.prefs_dirty);
        assert_eq!(s.plan().sections[3].lines.len(), base_quick + 1);
        let last = s.plan().lines.last().unwrap();
        assert_eq!(last.label, "Custom");
        assert_eq!(last.text, "/bg Focus enemy healers first");
        assert!(last.repeatable);

        let (removed, rm_eff) = s.remove_custom_quick(0);
        assert!(removed);
        assert!(rm_eff.prefs_dirty);
        assert_eq!(s.plan().sections[3].lines.len(), base_quick);
    }

    #[test]
    fn custom_quick_calls_show_distinct_dense_labels_and_collapsed_status() {
        let mut s = test_session(Map::Wsg, Side::Alliance);
        assert!(s.add_custom_quick("Peel healers first").0);
        assert!(s.add_custom_quick("Swap onto enemy FC now").0);

        let len = s.plan().lines.len();
        let first_idx = len - 2;
        let second_idx = len - 1;
        assert_eq!(s.plan().lines[first_idx].label, "Custom");
        assert_eq!(
            s.plan().lines[first_idx].dense_label(),
            "Peel healers first"
        );
        assert_eq!(
            s.plan().lines[second_idx].dense_label(),
            "Swap onto enemy FC now"
        );
        assert_ne!(
            s.plan().lines[first_idx].dense_label(),
            s.plan().lines[second_idx].dense_label()
        );

        s.commit_copy(first_idx, true, 1.0);
        assert_eq!(s.quick_flash_label(), Some("Peel healers first"));
        s.clear_flash_for_test();
        assert_eq!(s.active_quick_last_label(), Some("Peel healers first"));

        s.commit_copy(second_idx, true, 2.0);
        assert_eq!(s.quick_flash_label(), Some("Swap onto enemy FC now"));
    }

    #[test]
    fn bridge_import_preserves_roster_on_empty_and_reports_unknown_specs() {
        let mut s = test_session(Map::Eots, Side::Horde);
        assert_eq!(s.team().len(), 8);

        // Zero-slot NBC1 must NOT replace the existing roster.
        let (ok, eff) = s.import_bridge_text("NBC1|AB|A||0|0", false, false);
        assert!(!ok);
        assert_eq!(
            eff.notice,
            NoticeEffect::Error("No valid Blitz Bridge comp on clipboard".to_string())
        );
        assert_eq!(s.map(), Map::Eots);
        assert_eq!(s.team().len(), 8);

        // Partial import with 7 known + 1 unknown surfaces a clear status notice.
        let partial_7 = "NBC1|AB|A|105:A,256:B,64:C,261:D,103:E,259:F,262:G,9999:H|1|2";
        let (ok, eff) = s.import_bridge_text(partial_7, false, false);
        assert!(ok);
        assert_eq!(s.map(), Map::Ab);
        assert_eq!(s.side(), Side::Alliance);
        assert_eq!(s.team().len(), 7);
        assert_eq!(
            eff.notice,
            NoticeEffect::Info("Imported 7/8, 1 unknown spec".to_string())
        );

        // Multiple unknown specs pluralize cleanly.
        let (ok, eff) = s.import_bridge_text("NBC1|WSG|H|9998:X,9999:Y,64:Jaina|0|0", false, false);
        assert!(ok);
        assert_eq!(s.team().len(), 1);
        assert_eq!(
            eff.notice,
            NoticeEffect::Info("Imported 1/8, 2 unknown specs".to_string())
        );
    }

    #[test]
    fn same_map_side_bridge_import_preserves_unchanged_copied_lines() {
        let mut s = test_session(Map::Eots, Side::Alliance);
        let initial_rule_idx = s.plan().sections[2].lines.start;
        s.commit_copy(initial_rule_idx, true, 1.0);
        assert!(s.copied()[initial_rule_idx]);

        // Re-importing on the same map and side with an updated comp preserves unchanged copied lines.
        let updated = "NBC1|EOTS|A|104:Tank,1480:Dh,105:Heals,258:Spriest,263:Enh,72:Fury,63:Mage,253:Hunt|0|1";
        assert!(s.import_bridge_text(updated, false, false).0);
        let new_rule_idx = s.plan().sections[2].lines.start;
        assert!(
            s.copied()[new_rule_idx],
            "unchanged copied line should survive same-map/side re-import"
        );

        // Switching map via bridge import still clears copied state cleanly.
        assert!(
            s.import_bridge_text("NBC1|AB|A|104:Tank,105:Heals|0|0", false, false)
                .0
        );
        assert!(s.copied().iter().all(|&c| !c));
    }

    #[test]
    fn same_map_side_empty_enemy_import_preserves_only_for_identical_roster() {
        let mut s = test_session(Map::Wsg, Side::Alliance);

        let match_a = "NBC1|WSG|A|105:Malfurion,256:Anduin,64:Jaina|2|1|1468,261,103";
        assert!(s.import_bridge_text(match_a, false, false).0);
        assert_eq!(s.team().enemy_stealth, 2);
        assert_eq!(s.team().enemy_knocks, 1);
        assert_eq!(s.team().enemy_specs.len(), 3);

        // Identical ally roster re-imported on the same map & side with empty enemy fields preserves intel.
        let same_roster_empty = "NBC1|WSG|A|64:Jaina,105:Malfurion,256:Anduin|0|0|";
        assert!(s.import_bridge_text(same_roster_empty, false, false).0);
        assert_eq!(s.team().enemy_stealth, 2);
        assert_eq!(s.team().enemy_knocks, 1);
        assert_eq!(s.team().enemy_specs.len(), 3);

        // Different ally roster B on the SAME map & side with empty 7th field must CLEAR stale intel.
        let match_b_empty_7th = "NBC1|WSG|A|105:Tyrande,256:Velen,71:Varian|0|0|";
        assert!(s.import_bridge_text(match_b_empty_7th, false, false).0);
        assert_eq!(s.team().len(), 3);
        assert_eq!(s.team().enemy_stealth, 0);
        assert_eq!(s.team().enemy_knocks, 0);
        assert!(s.team().enemy_specs.is_empty());

        // Re-populate intel, then test watch-origin import of a different roster with legacy 6-field string.
        assert!(s.import_bridge_text(match_a, false, false).0);
        assert_eq!(s.team().enemy_specs.len(), 3);
        assert!(
            s.import_bridge_text(
                "NBC1|WSG|A|105:Malfurion,256:Anduin,64:Jaina,71:Varian|0|0",
                true,
                false
            )
            .0
        );
        assert_eq!(s.team().len(), 4);
        assert_eq!(s.team().enemy_stealth, 0);
        assert_eq!(s.team().enemy_knocks, 0);
        assert!(s.team().enemy_specs.is_empty());
    }

    #[test]
    fn watch_import_holds_partial_subset_until_accepted_dismissed_or_manual_paste() {
        let mut s = test_session(Map::Eots, Side::Alliance);
        assert_eq!(s.team().len(), 8);

        // Subset of current roster (Resto Druid 105 + Fire Mage 63) IS held until manual Paste or Replace.
        let partial_subset = "NBC1|EOTS|A|105:Malfurion,63:Jaina|0|0";
        assert!(!s.import_bridge_text(partial_subset, true, false).0);
        assert_eq!(s.team().len(), 8);
        assert_eq!(
            s.pending_partial_import().map(|imp| imp.team.len()),
            Some(2)
        );

        // Explicit Replace applies the held import cleanly.
        assert!(s.accept_pending_partial_import(false).0);
        assert_eq!(s.team().len(), 2);
        assert!(s.pending_partial_import().is_none());
        let _ = s.undo(false);
        assert_eq!(s.team().len(), 8);

        // Non-subset short roster (Frost Mage 64 not in current 8/8 roster) applies IMMEDIATELY.
        assert!(
            s.import_bridge_text("NBC1|EOTS|A|105:Malfurion,64:Jaina|0|0", true, false)
                .0
        );
        assert_eq!(s.side(), Side::Alliance);
        assert_eq!(s.team().len(), 2);
        assert!(s.pending_partial_import().is_none());
        let _ = s.undo(false);
        assert_eq!(s.team().len(), 8);

        // Opposite-side watched import on the same map IS a new match and imports immediately.
        assert!(
            s.import_bridge_text("NBC1|EOTS|H|105:Malfurion,63:Jaina|0|0", true, false)
                .0
        );
        assert_eq!(s.side(), Side::Horde);
        assert_eq!(s.team().len(), 2);
        assert!(s.pending_partial_import().is_none());
        let _ = s.undo(false);
        assert_eq!(s.side(), Side::Alliance);
        assert_eq!(s.team().len(), 8);

        // Manual import overrides the hold.
        assert!(!s.import_bridge_text(partial_subset, true, false).0);
        assert!(s.pending_partial_import().is_some());
        assert!(s.import_bridge_text(partial_subset, false, false).0);
        assert_eq!(s.team().len(), 2);
        assert!(s.pending_partial_import().is_none());

        // Named-vs-named check: same specs with DIFFERENT player names applies immediately,
        // whereas matching names IS held.
        assert!(
            s.import_bridge_text(
                "NBC1|EOTS|A|104:BearA,1480:DhA,105:DruidA,258:PriestA,263:ShamA,72:WarA,63:MageA,253:HuntA|0|0",
                false,
                false,
            )
            .0
        );
        assert!(
            !s.import_bridge_text("NBC1|EOTS|A|105:DruidA,63:MageA|0|0", true, false)
                .0
        );
        assert!(s.pending_partial_import().is_some());
        s.dismiss_pending_partial_import();
        assert!(s.pending_partial_import().is_none());

        assert!(
            s.import_bridge_text("NBC1|EOTS|A|105:NewDruid,63:NewMage|0|0", true, false)
                .0
        );
        assert_eq!(s.team().len(), 2);
        let _ = s.undo(false);
        assert_eq!(s.team().len(), 8);
    }

    #[test]
    fn roster_a_to_b_to_a_does_not_revive_obsolete_copied_body() {
        let mut s = test_session(Map::Eots, Side::Alliance);
        s.commit_copy(0, true, 1.0);
        assert!(s.copied()[0]);
        let orig_body = s.plan().lines[0].body.clone();

        // Roster B: remove slot 7 (BM Hunter, currently named in OPEN) so line 0 changes.
        let removed_spec = s.team().ids()[7];
        assert!(s.remove_slot(7, false).0);
        assert_ne!(s.plan().lines[0].body, orig_body);
        assert!(!s.copied()[0]);

        // Roster A again without any intervening copy: line 0 must stay fresh/uncopied.
        assert!(s.add_spec(removed_spec, false).0);
        assert_eq!(s.plan().lines[0].body, orig_body);
        assert!(
            !s.copied()[0],
            "A -> B -> A edit must not revive obsolete copied state"
        );
    }

    #[test]
    fn repeated_identical_bridge_import_is_idempotent() {
        let mut s = test_session(Map::Eots, Side::Alliance);
        let nbc = "NBC1|AB|H|105:Malfurion,64:Jaina,261:Valeera|1|2|1468,103";
        assert!(s.import_bridge_text(nbc, false, false).0);
        let team_after_first = s.team().clone();
        let lines_after_first: Vec<String> =
            s.plan().lines.iter().map(|l| l.text.clone()).collect();
        let undo_len_after_first = s.undo_stack.len();

        for _ in 0..4 {
            assert!(s.import_bridge_text(nbc, false, false).0);
        }
        assert_eq!(s.team(), &team_after_first);
        let lines_after_repeat: Vec<String> =
            s.plan().lines.iter().map(|l| l.text.clone()).collect();
        assert_eq!(lines_after_repeat, lines_after_first);
        assert_eq!(
            s.undo_stack.len(),
            undo_len_after_first,
            "identical repeated manual import must not spam undo_stack with no-op snapshots"
        );
    }

    #[test]
    fn enemy_stealth_and_knocks_controller_updates_notes_prunes_copied_and_handles_undo_and_boundaries()
     {
        let mut s = test_session(Map::Ab, Side::Alliance);
        assert!(!s.has_undo());

        // Boundary decrement at 0 is a strict no-op: no undo entry.
        assert!(!s.dec_enemy_stealth(false).0);
        assert!(!s.dec_enemy_knocks(false).0);
        assert!(!s.has_undo());

        // Increment stealth to 2 on AB -> pushes "enemy intel" undo snapshots and emits stealth Notes.
        assert!(s.inc_enemy_stealth(false).0);
        assert_eq!(s.last_undo_action(), Some("enemy intel"));
        assert!(s.inc_enemy_stealth(false).0);
        let notes_idx = s
            .plan()
            .lines
            .iter()
            .position(|l| l.label == "Notes")
            .expect("AB should emit Notes at 2 stealth");
        assert!(s.plan().lines[notes_idx].text.contains("2 stealth"));
        assert!(s.plan().lines[notes_idx].text.len() <= CHAT_LIMIT);

        // Copy Notes, then increment stealth to 3 -> Notes changes and stale copied marker is pruned.
        s.commit_copy(notes_idx, true, 1.0);
        assert!(s.copied()[notes_idx]);
        assert!(s.inc_enemy_stealth(false).0);
        let notes_idx_3 = s
            .plan()
            .lines
            .iter()
            .position(|l| l.label == "Notes")
            .expect("Notes after 3 stealth");
        assert!(s.plan().lines[notes_idx_3].text.contains("3 stealth"));
        assert!(
            !s.copied()[notes_idx_3],
            "stale copied marker must be pruned when Notes changes"
        );

        // EOTS prioritizes knocks over stealth: setting knocks to 2 switches Notes to knocks.
        let _ = s.select_map(Map::Eots, false);
        assert!(s.inc_enemy_knocks(false).0);
        assert!(s.inc_enemy_knocks(false).0);
        let eots_notes = s
            .plan()
            .lines
            .iter()
            .find(|l| l.label == "Notes")
            .expect("EOTS Notes");
        assert!(eots_notes.text.contains("2 knocks") && !eots_notes.text.contains("3 stealth"));

        // WSG has no knock clause: knocks >= 2 does not emit a knock warning.
        let _ = s.select_map(Map::Wsg, false);
        s.set_enemy_intel_for_test(0, 2, Vec::new());
        assert!(
            s.plan().lines.iter().all(|l| !l.text.contains("knocks")),
            "WSG must not emit a knock clause"
        );

        // Boundary increment at 8 is a strict no-op: no undo entry.
        s.set_enemy_intel_for_test(8, 8, Vec::new());
        let undo_len_before = s.undo_stack.len();
        assert!(!s.inc_enemy_stealth(false).0);
        assert!(!s.inc_enemy_knocks(false).0);
        assert_eq!(s.undo_stack.len(), undo_len_before);

        // Undo reverts manual enemy count changes cleanly.
        assert!(s.dec_enemy_stealth(false).0);
        assert_eq!(s.team().enemy_stealth, 7);
        let _ = s.undo(false);
        assert_eq!(s.team().enemy_stealth, 8);

        // Clear and New match both clear enemy intel alongside the ally roster.
        assert!(s.can_clear_team());
        assert!(s.clear_team(false).0);
        assert_eq!(s.last_undo_action(), Some("clear team"));
        assert!(!s.team().has_enemy_intel());
        assert!(s.team().is_empty());

        // Restore via undo, then verify New match also clears enemy intel alongside the ally roster.
        let _ = s.undo(false);
        assert_eq!(s.team().enemy_stealth, 8);
        let _ = s.new_match(false);
        assert!(!s.team().has_enemy_intel());
        assert!(s.team().is_empty());
    }

    #[test]
    fn intel_only_empty_team_enables_new_match_while_keeping_clear_disabled() {
        let mut s = MatchSession::new(
            Map::Ab,
            Side::Alliance,
            Team::new(),
            Prefix::Bg,
            None,
            Vec::new(),
        );
        assert!(!s.can_reset_match());
        assert!(!s.can_clear_team());

        assert!(s.inc_enemy_stealth(false).0);
        assert!(s.inc_enemy_stealth(false).0);
        assert!(!s.can_clear_team());
        assert!(!s.clear_team(false).0);
        assert_eq!(s.team().enemy_stealth, 2);
        assert!(s.plan().sections[1].lines.is_empty());
        assert!(s.plan().sections[1].note.is_some());
        assert!(s.can_reset_match());

        // Adding an ally activates Notes and enables Clear.
        assert!(s.add_spec(8, false).0);
        assert!(s.can_clear_team());
        assert!(
            s.plan()
                .lines
                .iter()
                .any(|l| l.label == "Notes" && l.text.contains("2 stealth"))
        );
        assert!(s.clear_team(false).0);
        assert!(s.team().is_empty() && !s.team().has_enemy_intel());
    }

    #[test]
    fn reset_enemy_intel_preserves_named_allies_updates_notes_and_undoes_cleanly() {
        let mut s = test_session(Map::Eots, Side::Alliance);
        let nbc = "NBC1|EOTS|A|105:Malfurion,64:Jaina,256:Anduin,71:Varian,261:Valeera,262:Thrall,104:Ursoc,70:Tirion|2|3|104,1468,256,252,251,72,71";
        assert!(s.import_bridge_text(nbc, false, false).0);

        let orig_ids = s.team().ids().to_vec();
        let orig_names: Vec<Option<String>> = (0..s.team().len())
            .map(|i| s.team().name(i).map(str::to_string))
            .collect();
        let orig_enemy_specs = s.team().enemy_specs.clone();
        assert_eq!(s.team().enemy_stealth, 2);
        assert_eq!(s.team().enemy_knocks, 3);
        assert_eq!(orig_enemy_specs.len(), 7);
        assert!(
            s.plan()
                .lines
                .iter()
                .any(|l| l.label == "Notes" && l.text.contains("3 knocks"))
        );

        // Reset enemy clears only enemy intel, preserves allies + names, updates Notes, pushes undo.
        assert!(s.reset_enemy_intel(false).0);
        assert_eq!(s.last_undo_action(), Some("clear enemy intel"));

        assert!(!s.team().has_enemy_intel());
        assert_eq!(s.team().enemy_stealth, 0);
        assert_eq!(s.team().enemy_knocks, 0);
        assert!(s.team().enemy_specs.is_empty());
        assert_eq!(s.team().ids(), orig_ids.as_slice());
        let after_names: Vec<Option<String>> = (0..s.team().len())
            .map(|i| s.team().name(i).map(str::to_string))
            .collect();
        assert_eq!(after_names, orig_names);
        assert!(s.plan().lines.iter().all(|l| !l.text.contains("3 knocks")));

        // Calling reset_enemy_intel when no enemy intel is set is a strict no-op.
        let undo_len = s.undo_stack.len();
        assert!(!s.reset_enemy_intel(false).0);
        assert_eq!(s.undo_stack.len(), undo_len);

        // Undo restores exact prior enemy counts and imported enemy specs.
        let _ = s.undo(false);
        assert_eq!(s.team().enemy_stealth, 2);
        assert_eq!(s.team().enemy_knocks, 3);
        assert_eq!(s.team().enemy_specs, orig_enemy_specs);

        // Intel-only empty-team state is also resettable by reset_enemy_intel.
        assert!(s.clear_team(false).0);
        assert!(s.inc_enemy_stealth(false).0);
        assert!(s.team().has_enemy_intel());
        assert!(s.reset_enemy_intel(false).0);
        assert!(!s.team().has_enemy_intel());
    }

    #[test]
    fn bridge_import_preserves_or_overwrites_manual_enemy_intel_and_keeps_watch_partial_hold() {
        let mut s = test_session(Map::Ab, Side::Alliance);
        let base_nbc = "NBC1|AB|A|105:Malfurion,64:Jaina,256:Anduin,71:Varian|0|0";
        assert!(s.import_bridge_text(base_nbc, false, false).0);

        // Manually enter enemy stealth=2, knocks=3.
        assert!(s.inc_enemy_stealth(false).0);
        assert!(s.inc_enemy_stealth(false).0);
        assert!(s.inc_enemy_knocks(false).0);
        assert!(s.inc_enemy_knocks(false).0);
        assert!(s.inc_enemy_knocks(false).0);

        // 1. Empty-enemy re-import of identical ally roster on same map/side preserves manual counts.
        assert!(s.import_bridge_text(base_nbc, false, false).0);
        assert_eq!(s.team().enemy_stealth, 2);
        assert_eq!(s.team().enemy_knocks, 3);

        // 2. Watch-sourced partial subset import holds in pending_partial_import without overwriting manual intel.
        let partial_nbc = "NBC1|AB|A|105:Malfurion,64:Jaina|1|1|104";
        assert!(!s.import_bridge_text(partial_nbc, true, false).0);
        assert!(s.pending_partial_import().is_some());
        assert_eq!(s.team().len(), 4);
        assert_eq!(s.team().enemy_stealth, 2);
        assert_eq!(s.team().enemy_knocks, 3);

        // 3. Non-empty enemy import on same roster overwrites manual intel cleanly and is undoable.
        let enemy_nbc = "NBC1|AB|A|105:Malfurion,64:Jaina,256:Anduin,71:Varian|1|2|104,1468";
        assert!(s.import_bridge_text(enemy_nbc, false, false).0);
        assert_eq!(s.team().enemy_stealth, 1);
        assert_eq!(s.team().enemy_knocks, 2);
        assert_eq!(s.team().enemy_specs.len(), 2);
        assert_eq!(s.last_undo_action(), Some("bridge import"));

        let _ = s.undo(false);
        assert_eq!(s.team().enemy_stealth, 2);
        assert_eq!(s.team().enemy_knocks, 3);
        assert!(s.team().enemy_specs.is_empty());

        // 4. Changed ally roster with empty enemy intel overwrites manual enemy intel cleanly.
        let changed_roster =
            "NBC1|AB|A|105:Malfurion,64:Jaina,256:Anduin,71:Varian,261:Valeera|0|0";
        assert!(s.import_bridge_text(changed_roster, false, false).0);
        assert_eq!(s.team().len(), 5);
        assert_eq!(s.team().enemy_stealth, 0);
        assert_eq!(s.team().enemy_knocks, 0);
    }
}
