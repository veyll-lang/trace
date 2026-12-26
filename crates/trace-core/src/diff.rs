use crate::cursor::{compute_deltas, StateDelta};
use crate::model::{TraceConverged, TracePruned, VylTrace};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Structured diff report between two `.vyltrace` bundles.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TraceDiffReport {
    pub identical: bool,
    pub first_diverging_timeline: Option<u64>,
    pub first_diverging_tick: Option<i64>,
    pub left_hash: String,
    pub right_hash: String,
    pub reason: Option<String>,
    pub key_diffs: Vec<StateDelta>,
    pub pruned_diff: Vec<TracePruned>,
    pub converged_diff: Vec<TraceConverged>,
}

/// Deterministic structural and cryptographic diff between two `.vyltrace` bundles.
pub fn diff_traces(left: &VylTrace, right: &VylTrace) -> TraceDiffReport {
    let pruned_diff: Vec<TracePruned> = left
        .pruned
        .iter()
        .filter(|p| !right.pruned.contains(p))
        .chain(right.pruned.iter().filter(|p| !left.pruned.contains(p)))
        .cloned()
        .collect();

    let converged_diff: Vec<TraceConverged> = left
        .converged
        .iter()
        .filter(|c| !right.converged.contains(c))
        .chain(
            right
                .converged
                .iter()
                .filter(|c| !left.converged.contains(c)),
        )
        .cloned()
        .collect();

    let max_tl = left.timelines.len().max(right.timelines.len());
    for idx in 0..max_tl {
        match (left.timelines.get(idx), right.timelines.get(idx)) {
            (Some(l), Some(r)) => {
                if l.id != r.id {
                    return TraceDiffReport {
                        identical: false,
                        first_diverging_timeline: Some(l.id.min(r.id)),
                        first_diverging_tick: Some(0),
                        left_hash: l.final_hash.clone(),
                        right_hash: r.final_hash.clone(),
                        reason: Some(format!(
                            "Timeline ID mismatch: #{:02} vs #{:02}",
                            l.id, r.id
                        )),
                        key_diffs: Vec::new(),
                        pruned_diff,
                        converged_diff,
                    };
                }
                let max_t = l.ticks.len().max(r.ticks.len());
                for t_idx in 0..max_t {
                    match (l.ticks.get(t_idx), r.ticks.get(t_idx)) {
                        (Some(lt), Some(rt)) => {
                            if lt.tick != rt.tick
                                || lt.root_hash != rt.root_hash
                                || lt.values != rt.values
                            {
                                return TraceDiffReport {
                                    identical: false,
                                    first_diverging_timeline: Some(l.id),
                                    first_diverging_tick: Some(lt.tick),
                                    left_hash: lt.root_hash.clone(),
                                    right_hash: rt.root_hash.clone(),
                                    reason: Some("State or Merkle root divergence".to_string()),
                                    key_diffs: compute_deltas(&lt.values, &rt.values),
                                    pruned_diff,
                                    converged_diff,
                                };
                            }
                        }
                        (Some(lt), None) => {
                            return TraceDiffReport {
                                identical: false,
                                first_diverging_timeline: Some(l.id),
                                first_diverging_tick: Some(lt.tick),
                                left_hash: lt.root_hash.clone(),
                                right_hash: "<missing>".to_string(),
                                reason: Some("Right trace ended early".to_string()),
                                key_diffs: compute_deltas(&lt.values, &BTreeMap::new()),
                                pruned_diff,
                                converged_diff,
                            };
                        }
                        (None, Some(rt)) => {
                            return TraceDiffReport {
                                identical: false,
                                first_diverging_timeline: Some(r.id),
                                first_diverging_tick: Some(rt.tick),
                                left_hash: "<missing>".to_string(),
                                right_hash: rt.root_hash.clone(),
                                reason: Some("Left trace ended early".to_string()),
                                key_diffs: compute_deltas(&BTreeMap::new(), &rt.values),
                                pruned_diff,
                                converged_diff,
                            };
                        }
                        (None, None) => {}
                    }
                }
            }
            (Some(l), None) => {
                return TraceDiffReport {
                    identical: false,
                    first_diverging_timeline: Some(l.id),
                    first_diverging_tick: Some(0),
                    left_hash: l.final_hash.clone(),
                    right_hash: "<missing>".to_string(),
                    reason: Some("Missing timeline in right trace".to_string()),
                    key_diffs: Vec::new(),
                    pruned_diff,
                    converged_diff,
                };
            }
            (None, Some(r)) => {
                return TraceDiffReport {
                    identical: false,
                    first_diverging_timeline: Some(r.id),
                    first_diverging_tick: Some(0),
                    left_hash: "<missing>".to_string(),
                    right_hash: r.final_hash.clone(),
                    reason: Some("Missing timeline in left trace".to_string()),
                    key_diffs: Vec::new(),
                    pruned_diff,
                    converged_diff,
                };
            }
            (None, None) => {}
        }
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
        pruned_diff,
        converged_diff,
    }
}
