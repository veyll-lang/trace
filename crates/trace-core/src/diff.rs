use crate::cursor::{compute_deltas, StateDelta};
use crate::error::TraceError;
use crate::model::{TraceConverged, TracePruned, TraceTimeline, VylTrace};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Configuration options for trace and timeline diffing.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DiffOptions {
    /// Ignore `root_hash` strings and compare state values only.
    pub structural_only: bool,
    /// Ignore `pruned` and `converged` metadata differences.
    pub ignore_metadata: bool,
    /// Collect all diverging ticks instead of stopping at the first.
    pub all_ticks: bool,
    /// State keys to exclude from comparison.
    pub ignore_keys: BTreeSet<String>,
    /// If non-empty, only compare these state keys.
    pub only_keys: BTreeSet<String>,
}

/// A single diverging tick recorded when `DiffOptions::all_ticks` is enabled (or for the first divergence).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DivergingTick {
    pub timeline_id: u64,
    pub tick: i64,
    pub left_hash: String,
    pub right_hash: String,
    pub key_diffs: Vec<StateDelta>,
}

/// Structured diff report between two `.vyltrace` bundles or two timelines.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TraceDiffReport {
    pub identical: bool,
    pub first_diverging_timeline: Option<u64>,
    pub first_diverging_tick: Option<i64>,
    pub left_hash: String,
    pub right_hash: String,
    pub reason: Option<String>,
    pub key_diffs: Vec<StateDelta>,
    pub diverging_ticks: Vec<DivergingTick>,
    pub changed_ticks: usize,
    pub unchanged_ticks: usize,
    pub pruned_diff: Vec<TracePruned>,
    pub converged_diff: Vec<TraceConverged>,
}

impl TraceDiffReport {
    /// One-line WCAG-accessible summary of the diff outcome.
    pub fn summary_line(&self) -> String {
        if self.identical {
            format!("● IDENTICAL ({} unchanged ticks)", self.unchanged_ticks)
        } else {
            let tl = self.first_diverging_timeline.unwrap_or(0);
            let tick = self.first_diverging_tick.unwrap_or(0);
            format!(
                "▲ DIVERGED at #{:02} t={} ({} changed, {} unchanged ticks)",
                tl, tick, self.changed_ticks, self.unchanged_ticks
            )
        }
    }
}

/// Deterministic structural and cryptographic diff between two `.vyltrace` bundles.
pub fn diff_traces(left: &VylTrace, right: &VylTrace) -> TraceDiffReport {
    diff_traces_with_options(left, right, DiffOptions::default())
}

/// Diff two `.vyltrace` bundles using custom `DiffOptions`.
pub fn diff_traces_with_options(
    left: &VylTrace,
    right: &VylTrace,
    opts: DiffOptions,
) -> TraceDiffReport {
    let pruned_diff: Vec<TracePruned> = if opts.ignore_metadata {
        Vec::new()
    } else {
        left.pruned
            .iter()
            .filter(|p| !right.pruned.contains(p))
            .chain(right.pruned.iter().filter(|p| !left.pruned.contains(p)))
            .cloned()
            .collect()
    };

    let converged_diff: Vec<TraceConverged> = if opts.ignore_metadata {
        Vec::new()
    } else {
        left.converged
            .iter()
            .filter(|c| !right.converged.contains(c))
            .chain(
                right
                    .converged
                    .iter()
                    .filter(|c| !left.converged.contains(c)),
            )
            .cloned()
            .collect()
    };

    let mut diverging_ticks = Vec::new();
    let mut changed_ticks = 0usize;
    let mut unchanged_ticks = 0usize;
    let mut first_tl: Option<u64> = None;
    let mut first_tick: Option<i64> = None;
    let mut first_left_hash = String::new();
    let mut first_right_hash = String::new();
    let mut first_reason: Option<String> = None;
    let mut first_key_diffs = Vec::new();

    let max_tl = left.timelines.len().max(right.timelines.len());
    for idx in 0..max_tl {
        match (left.timelines.get(idx), right.timelines.get(idx)) {
            (Some(l), Some(r)) => {
                if l.id != r.id {
                    let div_tl = l.id.min(r.id);
                    if first_tl.is_none() {
                        first_tl = Some(div_tl);
                        first_tick = Some(0);
                        first_left_hash = l.final_hash.clone();
                        first_right_hash = r.final_hash.clone();
                        first_reason = Some(format!(
                            "Timeline ID mismatch: #{:02} vs #{:02}",
                            l.id, r.id
                        ));
                    }
                    if !opts.all_ticks {
                        break;
                    }
                    continue;
                }
                let (mut tl_divs, tl_unchanged) = collect_timeline_divergences(l, r, l.id, &opts);
                changed_ticks += tl_divs.len();
                unchanged_ticks += tl_unchanged;
                if let Some(first) = tl_divs.first() {
                    if first_tl.is_none() {
                        first_tl = Some(first.timeline_id);
                        first_tick = Some(first.tick);
                        first_left_hash = first.left_hash.clone();
                        first_right_hash = first.right_hash.clone();
                        first_reason = Some("State or Merkle root divergence".to_string());
                        first_key_diffs = first.key_diffs.clone();
                    }
                    if !opts.all_ticks {
                        diverging_ticks.push(tl_divs.remove(0));
                        break;
                    }
                    diverging_ticks.extend(tl_divs);
                }
            }
            (Some(l), None) => {
                if first_tl.is_none() {
                    first_tl = Some(l.id);
                    first_tick = Some(0);
                    first_left_hash = l.final_hash.clone();
                    first_right_hash = "<missing>".to_string();
                    first_reason = Some("Missing timeline in right trace".to_string());
                }
                if !opts.all_ticks {
                    break;
                }
            }
            (None, Some(r)) => {
                if first_tl.is_none() {
                    first_tl = Some(r.id);
                    first_tick = Some(0);
                    first_left_hash = "<missing>".to_string();
                    first_right_hash = r.final_hash.clone();
                    first_reason = Some("Missing timeline in left trace".to_string());
                }
                if !opts.all_ticks {
                    break;
                }
            }
            (None, None) => {}
        }
    }

    if let Some(tl) = first_tl {
        return TraceDiffReport {
            identical: false,
            first_diverging_timeline: Some(tl),
            first_diverging_tick: first_tick,
            left_hash: first_left_hash,
            right_hash: first_right_hash,
            reason: first_reason,
            key_diffs: first_key_diffs,
            diverging_ticks,
            changed_ticks,
            unchanged_ticks,
            pruned_diff,
            converged_diff,
        };
    }

    let identical = pruned_diff.is_empty() && converged_diff.is_empty();
    TraceDiffReport {
        identical,
        first_diverging_timeline: None,
        first_diverging_tick: None,
        left_hash: left
            .timelines
            .first()
            .map(|t| t.final_hash.clone())
            .unwrap_or_default(),
        right_hash: right
            .timelines
            .first()
            .map(|t| t.final_hash.clone())
            .unwrap_or_default(),
        reason: if identical {
            None
        } else {
            Some("Pruned or converged metadata differs".to_string())
        },
        key_diffs: Vec::new(),
        diverging_ticks,
        changed_ticks,
        unchanged_ticks,
        pruned_diff,
        converged_diff,
    }
}

/// Compare two timelines within the same `.vyltrace` bundle.
pub fn diff_timelines(
    trace: &VylTrace,
    left_id: u64,
    right_id: u64,
    opts: DiffOptions,
) -> Result<TraceDiffReport, TraceError> {
    let left = trace
        .timelines
        .iter()
        .find(|t| t.id == left_id)
        .ok_or(TraceError::TimelineNotFound(left_id))?;
    let right = trace
        .timelines
        .iter()
        .find(|t| t.id == right_id)
        .ok_or(TraceError::TimelineNotFound(right_id))?;

    let (mut divs, unchanged_ticks) = collect_timeline_divergences(left, right, left_id, &opts);
    let changed_ticks = divs.len();
    if divs.is_empty() {
        return Ok(TraceDiffReport {
            identical: true,
            first_diverging_timeline: None,
            first_diverging_tick: None,
            left_hash: left.final_hash.clone(),
            right_hash: right.final_hash.clone(),
            reason: None,
            key_diffs: Vec::new(),
            diverging_ticks: Vec::new(),
            changed_ticks: 0,
            unchanged_ticks,
            pruned_diff: Vec::new(),
            converged_diff: Vec::new(),
        });
    }

    let first = divs[0].clone();
    if !opts.all_ticks {
        divs.truncate(1);
    }

    Ok(TraceDiffReport {
        identical: false,
        first_diverging_timeline: Some(left_id),
        first_diverging_tick: Some(first.tick),
        left_hash: first.left_hash,
        right_hash: first.right_hash,
        reason: Some(format!(
            "Timeline #{left_id:02} and #{right_id:02} diverge at t={}",
            first.tick
        )),
        key_diffs: first.key_diffs,
        diverging_ticks: divs,
        changed_ticks,
        unchanged_ticks,
        pruned_diff: Vec::new(),
        converged_diff: Vec::new(),
    })
}

fn filter_values(
    values: &BTreeMap<String, crate::model::StateValue>,
    opts: &DiffOptions,
) -> BTreeMap<String, crate::model::StateValue> {
    values
        .iter()
        .filter(|(k, _)| {
            if opts.ignore_keys.contains(*k) {
                return false;
            }
            if !opts.only_keys.is_empty() && !opts.only_keys.contains(*k) {
                return false;
            }
            true
        })
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect()
}

fn collect_timeline_divergences(
    left: &TraceTimeline,
    right: &TraceTimeline,
    label_tl_id: u64,
    opts: &DiffOptions,
) -> (Vec<DivergingTick>, usize) {
    let mut out = Vec::new();
    let mut unchanged = 0usize;
    let has_key_filter = !opts.ignore_keys.is_empty() || !opts.only_keys.is_empty();
    let max_t = left.ticks.len().max(right.ticks.len());
    for t_idx in 0..max_t {
        match (left.ticks.get(t_idx), right.ticks.get(t_idx)) {
            (Some(lt), Some(rt)) => {
                let l_vals = filter_values(&lt.values, opts);
                let r_vals = filter_values(&rt.values, opts);
                let hash_differs =
                    !opts.structural_only && !has_key_filter && lt.root_hash != rt.root_hash;
                if lt.tick != rt.tick || hash_differs || l_vals != r_vals {
                    out.push(DivergingTick {
                        timeline_id: label_tl_id,
                        tick: lt.tick,
                        left_hash: lt.root_hash.clone(),
                        right_hash: rt.root_hash.clone(),
                        key_diffs: compute_deltas(&l_vals, &r_vals),
                    });
                    if !opts.all_ticks {
                        break;
                    }
                } else {
                    unchanged += 1;
                }
            }
            (Some(lt), None) => {
                let l_vals = filter_values(&lt.values, opts);
                out.push(DivergingTick {
                    timeline_id: label_tl_id,
                    tick: lt.tick,
                    left_hash: lt.root_hash.clone(),
                    right_hash: "<missing>".to_string(),
                    key_diffs: compute_deltas(&l_vals, &BTreeMap::new()),
                });
                if !opts.all_ticks {
                    break;
                }
            }
            (None, Some(rt)) => {
                let r_vals = filter_values(&rt.values, opts);
                out.push(DivergingTick {
                    timeline_id: label_tl_id,
                    tick: rt.tick,
                    left_hash: "<missing>".to_string(),
                    right_hash: rt.root_hash.clone(),
                    key_diffs: compute_deltas(&BTreeMap::new(), &r_vals),
                });
                if !opts.all_ticks {
                    break;
                }
            }
            (None, None) => {}
        }
    }
    (out, unchanged)
}

/// Format a `TraceDiffReport` as a deterministic unified text diff.
pub fn format_unified_diff(report: &TraceDiffReport) -> String {
    use std::fmt::Write;
    if report.identical {
        return format!(
            "● IDENTICAL ({} unchanged tick(s))\n",
            report.unchanged_ticks
        );
    }
    let mut out = String::new();
    let _ = writeln!(
        out,
        "--- left  ({})\n+++ right ({})",
        report.left_hash, report.right_hash
    );
    let _ = writeln!(
        out,
        "@@ timeline #{:02}, t={} (changed={}, unchanged={}) @@",
        report.first_diverging_timeline.unwrap_or(0),
        report.first_diverging_tick.unwrap_or(0),
        report.changed_ticks,
        report.unchanged_ticks
    );
    for kd in &report.key_diffs {
        if let Some(b) = &kd.before {
            let _ = writeln!(out, "- {} = {}", kd.state, b);
        }
        if let Some(a) = &kd.after {
            let _ = writeln!(out, "+ {} = {}", kd.state, a);
        }
    }
    out
}
