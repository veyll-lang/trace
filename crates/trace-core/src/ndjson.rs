use crate::cursor::StateDelta;
use crate::error::TraceError;
use crate::model::{
    StateValue, TraceBranchEvent, TraceConverged, TracePruned, TraceTick, TraceTimeline, VylTrace,
    CANONICAL_FLOAT_MODE, VYLTRACE_SCHEMA_VERSION,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// NDJSON event emitted by `veyl debug --stream-json` or `veyl-trace export --format ndjson`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "event")]
pub enum TraceStreamEvent {
    SessionStarted {
        timeline_id: u64,
        max_tick: i64,
        valid_timelines: usize,
        pruned_timelines: usize,
    },
    TickEntered {
        timeline_id: u64,
        tick: i64,
        state_hash: String,
        states: BTreeMap<String, StateValue>,
    },
    StepDiff {
        timeline_id: u64,
        from_tick: i64,
        to_tick: i64,
        direction: String,
        changes: Vec<StateDelta>,
    },
    BreakpointHit {
        timeline_id: u64,
        tick: i64,
        reason: String,
    },
    BranchForked {
        timeline_id: u64,
        tick: i64,
        branch_name: String,
        arm_kind: String,
    },
    ConstraintPruned {
        timeline_id: u64,
        tick: i64,
        constraint_name: String,
        value: String,
    },
    TimelineConverged {
        from_timeline: u64,
        into_timeline: u64,
        at_tick: i64,
        state_hash: String,
    },
    SessionEnded {
        valid_timelines: usize,
        pruned_timelines: usize,
    },
}

/// Bounded ring-buffer retention policy for live NDJSON streams.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RetentionPolicy {
    /// Maximum number of ticks retained per timeline (`None` = unbounded).
    pub max_ticks_per_timeline: Option<usize>,
}

/// Incremental NDJSON stream ingestor building a canonical `VylTrace`.
#[derive(Debug, Default)]
pub struct NdjsonIngestor {
    timelines: BTreeMap<u64, BTreeMap<i64, TraceTick>>,
    pruned: Vec<TracePruned>,
    converged: Vec<TraceConverged>,
    line_no: usize,
    retention: RetentionPolicy,
    evicted_ticks: usize,
}

impl NdjsonIngestor {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_retention(retention: RetentionPolicy) -> Self {
        Self {
            retention,
            ..Self::default()
        }
    }

    pub fn evicted_ticks(&self) -> usize {
        self.evicted_ticks
    }

    pub fn feed_line(&mut self, line: &str) -> Result<Option<TraceStreamEvent>, TraceError> {
        self.line_no += 1;
        let trimmed = line.trim();
        if trimmed.is_empty() {
            return Ok(None);
        }
        let event: TraceStreamEvent =
            serde_json::from_str(trimmed).map_err(|e| TraceError::InvalidNdjson {
                line: self.line_no,
                message: e.to_string(),
            })?;

        match &event {
            TraceStreamEvent::TickEntered {
                timeline_id,
                tick,
                state_hash,
                states,
            } => {
                let ticks = self.timelines.entry(*timeline_id).or_default();
                let entry = ticks.entry(*tick).or_insert_with(|| TraceTick {
                    tick: *tick,
                    root_hash: state_hash.clone(),
                    values: states.clone(),
                    branch_event: None,
                });
                entry.root_hash = state_hash.clone();
                entry.values = states.clone();
                if let Some(max_ticks) = self.retention.max_ticks_per_timeline {
                    let cap = max_ticks.max(1);
                    while ticks.len() > cap {
                        ticks.pop_first();
                        self.evicted_ticks += 1;
                    }
                }
            }
            TraceStreamEvent::BranchForked {
                timeline_id,
                tick,
                branch_name,
                arm_kind,
            } => {
                if let Some(ticks) = self.timelines.get_mut(timeline_id) {
                    if let Some(tk) = ticks.get_mut(tick) {
                        tk.branch_event = Some(TraceBranchEvent {
                            branch_name: branch_name.clone(),
                            arm_kind: arm_kind.clone(),
                        });
                    }
                }
            }
            TraceStreamEvent::ConstraintPruned {
                timeline_id,
                tick,
                constraint_name,
                value,
            } => {
                self.pruned.push(TracePruned {
                    timeline_id: *timeline_id,
                    constraint_name: constraint_name.clone(),
                    violation_tick: *tick,
                    violation_value: value.clone(),
                });
            }
            TraceStreamEvent::TimelineConverged {
                from_timeline,
                into_timeline,
                at_tick,
                state_hash,
            } => {
                self.converged.push(TraceConverged {
                    from: *from_timeline,
                    into: *into_timeline,
                    at_tick: *at_tick,
                    state_hash: state_hash.clone(),
                });
            }
            TraceStreamEvent::SessionStarted { .. }
            | TraceStreamEvent::StepDiff { .. }
            | TraceStreamEvent::BreakpointHit { .. }
            | TraceStreamEvent::SessionEnded { .. } => {}
        }
        Ok(Some(event))
    }

    /// Take a non-consuming `VylTrace` snapshot of all events ingested so far.
    pub fn snapshot_trace(&self, source_file: &str) -> VylTrace {
        let mut timelines = Vec::with_capacity(self.timelines.len());
        for (&id, tick_map) in &self.timelines {
            let ticks: Vec<TraceTick> = tick_map.values().cloned().collect();
            let max_tick = ticks.last().map(|t| t.tick).unwrap_or(0);
            let final_hash = ticks
                .last()
                .map(|t| t.root_hash.clone())
                .unwrap_or_default();
            timelines.push(TraceTimeline {
                id,
                max_tick,
                final_hash,
                ticks,
            });
        }
        VylTrace {
            schema_version: VYLTRACE_SCHEMA_VERSION.to_string(),
            source_file: source_file.to_string(),
            canonical_float_mode: CANONICAL_FLOAT_MODE.to_string(),
            timelines,
            pruned: self.pruned.clone(),
            converged: self.converged.clone(),
        }
    }

    pub fn into_trace(self, source_file: &str) -> VylTrace {
        self.snapshot_trace(source_file)
    }
}
