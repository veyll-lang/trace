use crate::breakpoint::{eval_cmp, Breakpoint};
use crate::error::TraceError;
use crate::model::{hash_str_matches, StateValue, TraceTick, TraceTimeline, VylTrace};
use crate::watch::resolve_value_path;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// A single state difference between two ticks.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StateDelta {
    pub state: String,
    pub before: Option<StateValue>,
    pub after: Option<StateValue>,
}

/// Compute deterministic state deltas between two snapshots (`before -> after`).
pub fn compute_deltas(
    before: &BTreeMap<String, StateValue>,
    after: &BTreeMap<String, StateValue>,
) -> Vec<StateDelta> {
    let mut keys = BTreeSet::new();
    for k in before.keys() {
        keys.insert(k.clone());
    }
    for k in after.keys() {
        keys.insert(k.clone());
    }
    let mut deltas = Vec::new();
    for k in keys {
        let b = before.get(&k);
        let a = after.get(&k);
        if b != a {
            deltas.push(StateDelta {
                state: k,
                before: b.cloned(),
                after: a.cloned(),
            });
        }
    }
    deltas
}

/// Timeline execution status paired with WCAG-compliant geometric markers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum TimelineStatus {
    Active,
    Converged {
        into: u64,
        at_tick: i64,
    },
    Pruned {
        constraint_name: String,
        violation_tick: i64,
        violation_value: String,
    },
}

impl TimelineStatus {
    pub fn marker(&self) -> &'static str {
        match self {
            TimelineStatus::Active => "●",
            TimelineStatus::Converged { .. } => "▲",
            TimelineStatus::Pruned { .. } => "✕",
        }
    }

    pub fn label(&self) -> String {
        match self {
            TimelineStatus::Active => "VERIFIED".to_string(),
            TimelineStatus::Converged { into, at_tick } => {
                format!("CONVERGED -> #{into:02} @ t={at_tick}")
            }
            TimelineStatus::Pruned {
                constraint_name,
                violation_tick,
                violation_value,
            } => format!("PRUNED ({constraint_name} @ t={violation_tick}: {violation_value})"),
        }
    }
}

/// Summary of any timeline (surviving, converged, or pruned).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TimelineSummary {
    pub id: u64,
    pub max_tick: i64,
    pub final_hash: String,
    pub status: TimelineStatus,
    pub has_snapshots: bool,
}

/// Result of a step or jump operation on `TraceCursor`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CursorMove {
    pub timeline_id: u64,
    pub from_tick: i64,
    pub to_tick: i64,
    pub direction: String,
    pub root_hash: String,
    pub deltas: Vec<StateDelta>,
    pub breakpoint_hit: Option<String>,
}

/// O(1) bidirectional time-travel cursor over a `VylTrace`.
#[derive(Debug, Clone)]
pub struct TraceCursor {
    trace: VylTrace,
    timelines: BTreeMap<u64, TraceTimeline>,
    tick_indices: BTreeMap<u64, BTreeMap<i64, usize>>,
    active_timeline: u64,
    cursor_idx: usize,
    breakpoints: Vec<Breakpoint>,
}

impl TraceCursor {
    pub fn new(trace: VylTrace) -> Result<Self, TraceError> {
        let mut timelines = BTreeMap::new();
        let mut tick_indices = BTreeMap::new();
        for tl in &trace.timelines {
            let mut idx_map = BTreeMap::new();
            for (idx, tk) in tl.ticks.iter().enumerate() {
                idx_map.insert(tk.tick, idx);
            }
            tick_indices.insert(tl.id, idx_map);
            timelines.insert(tl.id, tl.clone());
        }
        let active_timeline = timelines
            .keys()
            .next()
            .copied()
            .ok_or(TraceError::EmptyTrace)?;
        Ok(Self {
            trace,
            timelines,
            tick_indices,
            active_timeline,
            cursor_idx: 0,
            breakpoints: Vec::new(),
        })
    }

    pub fn trace(&self) -> &VylTrace {
        &self.trace
    }

    pub fn timeline_ids(&self) -> Vec<u64> {
        self.timelines.keys().copied().collect()
    }

    pub fn active_timeline(&self) -> &TraceTimeline {
        &self.timelines[&self.active_timeline]
    }

    pub fn current_timeline_id(&self) -> u64 {
        self.active_timeline
    }

    pub fn current_idx(&self) -> usize {
        self.cursor_idx
    }

    pub fn tick_count(&self) -> usize {
        self.active_timeline().ticks.len()
    }

    pub fn progress_pct(&self) -> f64 {
        let len = self.tick_count();
        if len <= 1 {
            100.0
        } else {
            (self.cursor_idx as f64 / (len - 1) as f64) * 100.0
        }
    }

    pub fn current_tick(&self) -> i64 {
        self.current_snapshot().map(|tk| tk.tick).unwrap_or(0)
    }

    pub fn current_snapshot(&self) -> Option<&TraceTick> {
        self.active_timeline().ticks.get(self.cursor_idx)
    }

    pub fn previous_snapshot(&self) -> Option<&TraceTick> {
        if self.cursor_idx == 0 {
            None
        } else {
            self.active_timeline().ticks.get(self.cursor_idx - 1)
        }
    }

    pub fn current_deltas(&self) -> Vec<StateDelta> {
        match (self.previous_snapshot(), self.current_snapshot()) {
            (Some(prev), Some(curr)) => compute_deltas(&prev.values, &curr.values),
            (None, Some(curr)) => compute_deltas(&BTreeMap::new(), &curr.values),
            _ => Vec::new(),
        }
    }

    pub fn timeline_status(&self, id: u64) -> TimelineStatus {
        if let Some(p) = self.trace.pruned.iter().find(|p| p.timeline_id == id) {
            return TimelineStatus::Pruned {
                constraint_name: p.constraint_name.clone(),
                violation_tick: p.violation_tick,
                violation_value: p.violation_value.clone(),
            };
        }
        if let Some(c) = self.trace.converged.iter().find(|c| c.from == id) {
            return TimelineStatus::Converged {
                into: c.into,
                at_tick: c.at_tick,
            };
        }
        TimelineStatus::Active
    }

    pub fn all_timeline_summaries(&self) -> Vec<TimelineSummary> {
        let mut by_id: BTreeMap<u64, TimelineSummary> = BTreeMap::new();
        for tl in self.timelines.values() {
            by_id.insert(
                tl.id,
                TimelineSummary {
                    id: tl.id,
                    max_tick: tl.max_tick,
                    final_hash: tl.final_hash.clone(),
                    status: self.timeline_status(tl.id),
                    has_snapshots: !tl.ticks.is_empty(),
                },
            );
        }
        for p in &self.trace.pruned {
            by_id
                .entry(p.timeline_id)
                .or_insert_with(|| TimelineSummary {
                    id: p.timeline_id,
                    max_tick: p.violation_tick,
                    final_hash: String::new(),
                    status: TimelineStatus::Pruned {
                        constraint_name: p.constraint_name.clone(),
                        violation_tick: p.violation_tick,
                        violation_value: p.violation_value.clone(),
                    },
                    has_snapshots: false,
                });
        }
        by_id.into_values().collect()
    }

    pub fn switch_timeline(&mut self, id: u64) -> Result<CursorMove, TraceError> {
        if !self.timelines.contains_key(&id) {
            return Err(TraceError::TimelineNotFound(id));
        }
        let from_tick = self.current_tick();
        self.active_timeline = id;
        self.cursor_idx = 0;
        let curr = self
            .current_snapshot()
            .ok_or(TraceError::TickNotFound {
                timeline_id: id,
                tick: 0,
            })?
            .clone();
        Ok(CursorMove {
            timeline_id: id,
            from_tick,
            to_tick: curr.tick,
            direction: "switch".to_string(),
            root_hash: curr.root_hash,
            deltas: Vec::new(),
            breakpoint_hit: None,
        })
    }

    /// O(1) forward step (`t -> t + 1`).
    pub fn step_forward(&mut self) -> Option<CursorMove> {
        let len = self.active_timeline().ticks.len();
        if self.cursor_idx + 1 >= len {
            return None;
        }
        let prev = self.active_timeline().ticks[self.cursor_idx].clone();
        self.cursor_idx += 1;
        let next = self.active_timeline().ticks[self.cursor_idx].clone();
        Some(self.build_move(&prev, &next, "forward"))
    }

    /// O(1) backward step (`t -> t - 1`).
    pub fn step_back(&mut self) -> Option<CursorMove> {
        if self.cursor_idx == 0 {
            return None;
        }
        let prev = self.active_timeline().ticks[self.cursor_idx].clone();
        self.cursor_idx -= 1;
        let next = self.active_timeline().ticks[self.cursor_idx].clone();
        Some(self.build_move(&prev, &next, "backward"))
    }

    /// O(1) jump to logical tick `t` on the active timeline.
    pub fn goto_tick(&mut self, tick: i64) -> Result<CursorMove, TraceError> {
        let idx = self
            .tick_indices
            .get(&self.active_timeline)
            .and_then(|m| m.get(&tick).copied())
            .ok_or(TraceError::TickNotFound {
                timeline_id: self.active_timeline,
                tick,
            })?;
        let prev = self.active_timeline().ticks[self.cursor_idx].clone();
        let dir = if idx >= self.cursor_idx {
            "forward"
        } else {
            "backward"
        };
        self.cursor_idx = idx;
        let next = self.active_timeline().ticks[self.cursor_idx].clone();
        Ok(self.build_move(&prev, &next, dir))
    }

    /// Jump to the first `(timeline_id, tick)` matching a state hash query.
    pub fn goto_hash(&mut self, query: &str) -> Result<CursorMove, TraceError> {
        for (&tl_id, tl) in &self.timelines {
            for (idx, tk) in tl.ticks.iter().enumerate() {
                if hash_str_matches(&tk.root_hash, query) {
                    let prev_tick = self.current_tick();
                    self.active_timeline = tl_id;
                    self.cursor_idx = idx;
                    return Ok(CursorMove {
                        timeline_id: tl_id,
                        from_tick: prev_tick,
                        to_tick: tk.tick,
                        direction: "goto_hash".to_string(),
                        root_hash: tk.root_hash.clone(),
                        deltas: self.current_deltas(),
                        breakpoint_hit: None,
                    });
                }
            }
        }
        Err(TraceError::HashNotFound(query.to_string()))
    }

    pub fn continue_forward(&mut self) -> Vec<CursorMove> {
        let mut moves = Vec::new();
        while let Some(mv) = self.step_forward() {
            let hit = mv.breakpoint_hit.is_some();
            moves.push(mv);
            if hit {
                break;
            }
        }
        moves
    }

    pub fn reverse_continue(&mut self) -> Vec<CursorMove> {
        let mut moves = Vec::new();
        while let Some(mv) = self.step_back() {
            let hit = mv.breakpoint_hit.is_some();
            moves.push(mv);
            if hit {
                break;
            }
        }
        moves
    }

    /// Jump forward to the next tick where `path` changes value compared to its predecessor.
    pub fn goto_next_change(&mut self, path: &str) -> Option<CursorMove> {
        let ticks = &self.active_timeline().ticks;
        let start = self.cursor_idx;
        let mut target_idx = None;
        for idx in (start + 1)..ticks.len() {
            let prev = resolve_value_path(&ticks[idx - 1].values, path);
            let curr = resolve_value_path(&ticks[idx].values, path);
            if prev != curr {
                target_idx = Some(idx);
                break;
            }
        }
        let idx = target_idx?;
        let prev = ticks[start].clone();
        self.cursor_idx = idx;
        let next = self.active_timeline().ticks[idx].clone();
        Some(self.build_move(&prev, &next, "forward"))
    }

    /// Jump backward to the previous tick where `path` changed value compared to its predecessor.
    pub fn goto_prev_change(&mut self, path: &str) -> Option<CursorMove> {
        if self.cursor_idx == 0 {
            return None;
        }
        let ticks = &self.active_timeline().ticks;
        let start = self.cursor_idx;
        let mut target_idx = None;
        for idx in (1..start).rev() {
            let prev = resolve_value_path(&ticks[idx - 1].values, path);
            let curr = resolve_value_path(&ticks[idx].values, path);
            if prev != curr {
                target_idx = Some(idx);
                break;
            }
        }
        let idx = target_idx?;
        let prev = ticks[start].clone();
        self.cursor_idx = idx;
        let next = self.active_timeline().ticks[idx].clone();
        Some(self.build_move(&prev, &next, "backward"))
    }

    pub fn add_breakpoint(&mut self, bp: Breakpoint) {
        if !self.breakpoints.contains(&bp) {
            self.breakpoints.push(bp);
        }
    }

    pub fn remove_breakpoint(&mut self, index: usize) -> Option<Breakpoint> {
        if index < self.breakpoints.len() {
            Some(self.breakpoints.remove(index))
        } else {
            None
        }
    }

    pub fn clear_breakpoints(&mut self) {
        self.breakpoints.clear();
    }

    pub fn breakpoints(&self) -> &[Breakpoint] {
        &self.breakpoints
    }

    fn build_move(&self, prev: &TraceTick, next: &TraceTick, direction: &str) -> CursorMove {
        let breakpoint_hit = self.check_breakpoints(prev, next);
        CursorMove {
            timeline_id: self.active_timeline,
            from_tick: prev.tick,
            to_tick: next.tick,
            direction: direction.to_string(),
            root_hash: next.root_hash.clone(),
            deltas: compute_deltas(&prev.values, &next.values),
            breakpoint_hit,
        }
    }

    fn check_breakpoints(&self, prev: &TraceTick, next: &TraceTick) -> Option<String> {
        for bp in &self.breakpoints {
            match bp {
                Breakpoint::AtTick(t) if next.tick == *t => {
                    return Some(bp.to_string());
                }
                Breakpoint::OnStateChange(name)
                    if prev.values.get(name) != next.values.get(name) =>
                {
                    return Some(bp.to_string());
                }
                Breakpoint::OnPrune => {
                    if self.trace.pruned.iter().any(|p| {
                        p.timeline_id == self.active_timeline && p.violation_tick == next.tick
                    }) {
                        return Some(bp.to_string());
                    }
                }
                Breakpoint::OnConstraintViolation(cname) => {
                    if self.trace.pruned.iter().any(|p| {
                        p.timeline_id == self.active_timeline
                            && p.violation_tick == next.tick
                            && p.constraint_name == *cname
                    }) {
                        return Some(bp.to_string());
                    }
                }
                Breakpoint::OnConverge => {
                    if self.trace.converged.iter().any(|c| {
                        (c.from == self.active_timeline || c.into == self.active_timeline)
                            && c.at_tick == next.tick
                    }) {
                        return Some(bp.to_string());
                    }
                }
                Breakpoint::OnBranch(name) => {
                    if let Some(ev) = &next.branch_event {
                        if ev.branch_name == *name {
                            return Some(bp.to_string());
                        }
                    }
                }
                Breakpoint::OnStateCondition { state, op, value } => {
                    if let Some(actual) = next.values.get(state) {
                        if eval_cmp(*op, actual, value) {
                            return Some(bp.to_string());
                        }
                    }
                }
                _ => {}
            }
        }
        None
    }
}
