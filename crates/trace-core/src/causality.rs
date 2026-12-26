use crate::breakpoint::{eval_cmp, parse_breakpoint, parse_literal, Breakpoint};
use crate::cursor::compute_deltas;
use crate::error::TraceError;
use crate::model::{StateValue, TraceBranchEvent, TracePruned, TraceTick, TraceTimeline, VylTrace};
use crate::watch::eval_watch_expr;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// A single contributing tick retained in a backward temporal slice.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SliceStep {
    pub tick: i64,
    pub reason: String,
    pub changed_keys: BTreeMap<String, StateValue>,
    pub branch_event: Option<TraceBranchEvent>,
    pub root_hash: String,
}

/// Minimal backward temporal slice leading to `(timeline_id, target_tick)`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TemporalSlice {
    pub timeline_id: u64,
    pub target_tick: i64,
    pub focus_keys: Vec<String>,
    pub steps: Vec<SliceStep>,
    pub total_ticks_examined: usize,
}

/// Explanation of where a timeline diverged from the nearest surviving timeline.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DivergenceExplanation {
    pub timeline_id: u64,
    pub nearest_surviving_timeline: Option<u64>,
    pub common_prefix_tick: Option<i64>,
    pub diverging_tick: Option<i64>,
    pub branch_decision: Option<TraceBranchEvent>,
    pub summary: String,
}

/// Observed parameter bounds across surviving timelines for a witness variable.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParameterBounds {
    pub key: String,
    pub min: Option<String>,
    pub max: Option<String>,
    pub observed_values: usize,
}

/// Counterexample witness extracted from a pruned trajectory.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CounterexampleWitness {
    pub timeline_id: u64,
    pub constraint_name: String,
    pub violation_tick: i64,
    pub raw_violation: String,
    pub parsed_bindings: BTreeMap<String, StateValue>,
    pub parameter_bounds: Vec<ParameterBounds>,
    pub nearest_surviving_snapshot: Option<BTreeMap<String, StateValue>>,
}

/// Single-variable counterfactual mutation at a given tick.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WhatIfMutation {
    pub key: String,
    pub new_value: StateValue,
    pub at_tick: i64,
}

/// Simulated state and constraint satisfaction at one tick of a what-if replay.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WhatIfTick {
    pub tick: i64,
    pub value: StateValue,
    pub satisfied: bool,
}

/// Result of counterfactual re-evaluation on a local temporal slice.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WhatIfResult {
    pub timeline_id: u64,
    pub constraint: String,
    pub mutation: WhatIfMutation,
    pub original_satisfied: bool,
    pub counterfactual_satisfied: bool,
    pub survives: bool,
    pub simulated_ticks: Vec<WhatIfTick>,
    pub summary: String,
}

/// Exportable root-cause violation report combining witness, slice, divergence, and optional what-if.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ViolationReport {
    pub timeline_id: u64,
    pub tick: i64,
    pub summary: String,
    pub witness: Option<CounterexampleWitness>,
    pub slice: TemporalSlice,
    pub divergence: DivergenceExplanation,
    pub what_if: Option<WhatIfResult>,
}

impl ViolationReport {
    /// Render a deterministic, WCAG-accessible Markdown report suitable for CI comments.
    pub fn to_markdown(&self) -> String {
        let mut out = String::new();
        out.push_str(&format!(
            "## Veyll Trace Violation Report — Timeline `#{:02}` @ `t={}`\n\n",
            self.timeline_id, self.tick
        ));
        out.push_str(&format!("**Status:** {}\n\n", self.summary));

        if let Some(w) = &self.witness {
            out.push_str("### ✕ Counterexample Witness\n\n");
            out.push_str(&format!(
                "- **Constraint:** `{}`\n- **Violation Tick:** `t={}`\n- **Witness:** `{}`\n",
                w.constraint_name, w.violation_tick, w.raw_violation
            ));
            if !w.parameter_bounds.is_empty() {
                out.push_str("\n| Parameter | Surviving Min | Surviving Max | Samples |\n| :--- | :--- | :--- | ---: |\n");
                for b in &w.parameter_bounds {
                    out.push_str(&format!(
                        "| `{}` | `{}` | `{}` | {} |\n",
                        b.key,
                        b.min.as_deref().unwrap_or("∅"),
                        b.max.as_deref().unwrap_or("∅"),
                        b.observed_values
                    ));
                }
            }
            out.push('\n');
        }

        out.push_str("### ▲ Minimal Divergence\n\n");
        out.push_str(&format!("{}\n\n", self.divergence.summary));

        out.push_str("### Backward Temporal Slice\n\n");
        out.push_str("| Tick | Reason | Branch | Mutated Keys |\n| ---: | :--- | :--- | :--- |\n");
        for step in &self.slice.steps {
            let branch = step
                .branch_event
                .as_ref()
                .map(|b| format!("{} ({})", b.branch_name, b.arm_kind))
                .unwrap_or_else(|| "—".to_string());
            let keys = if step.changed_keys.is_empty() {
                "—".to_string()
            } else {
                step.changed_keys
                    .iter()
                    .map(|(k, v)| format!("{k}={v}"))
                    .collect::<Vec<_>>()
                    .join(", ")
            };
            out.push_str(&format!(
                "| `t={}` | {} | {} | `{}` |\n",
                step.tick, step.reason, branch, keys
            ));
        }

        if let Some(wi) = &self.what_if {
            out.push_str("\n### What-If Counterfactual Re-evaluation\n\n");
            out.push_str(&format!(
                "- **Mutation:** `{} = {}` at `t={}`\n- **Constraint:** `{}`\n- **Outcome:** {}\n",
                wi.mutation.key,
                wi.mutation.new_value,
                wi.mutation.at_tick,
                wi.constraint,
                wi.summary
            ));
        }

        out
    }
}

/// Parse `<KEY>=<VALUE>@<TICK>` (e.g. `Balance=1500@0`) into a `WhatIfMutation`.
pub fn parse_what_if_spec(spec: &str) -> Result<WhatIfMutation, TraceError> {
    let trimmed = spec.trim();
    let (lhs, tick_str) = trimmed.rsplit_once('@').ok_or_else(|| {
        TraceError::InvalidQuery(
            spec.to_string(),
            "expected `<KEY>=<VALUE>@<TICK>` (e.g. `Balance=1500@0`)".to_string(),
        )
    })?;
    let at_tick = tick_str.trim().parse::<i64>().map_err(|_| {
        TraceError::InvalidQuery(spec.to_string(), format!("invalid tick '{tick_str}'"))
    })?;
    let (key, val_str) = lhs.split_once('=').ok_or_else(|| {
        TraceError::InvalidQuery(
            spec.to_string(),
            "expected `<KEY>=<VALUE>@<TICK>`".to_string(),
        )
    })?;
    let key = key.trim();
    if key.is_empty() {
        return Err(TraceError::InvalidQuery(
            spec.to_string(),
            "empty variable key in what-if spec".to_string(),
        ));
    }
    let new_value = parse_literal(val_str.trim());
    Ok(WhatIfMutation {
        key: key.to_string(),
        new_value,
        at_tick,
    })
}

fn parse_violation_bindings(raw: &str) -> BTreeMap<String, StateValue> {
    let mut out = BTreeMap::new();
    for part in raw.split([',', ';']) {
        let trimmed = part.trim();
        if let Some((k, v)) = trimmed.split_once('=') {
            let key = k.trim();
            if !key.is_empty() {
                out.insert(key.to_string(), parse_literal(v.trim()));
            }
        }
    }
    out
}

fn surviving_timelines(trace: &VylTrace) -> Vec<&TraceTimeline> {
    let pruned_ids: BTreeSet<u64> = trace.pruned.iter().map(|p| p.timeline_id).collect();
    let mut surviving: Vec<&TraceTimeline> = trace
        .timelines
        .iter()
        .filter(|tl| !pruned_ids.contains(&tl.id))
        .collect();
    if surviving.is_empty() {
        surviving = trace.timelines.iter().collect();
    }
    surviving
}

fn find_pruned_record(
    trace: &VylTrace,
    timeline_id: u64,
    tick: Option<i64>,
) -> Option<&TracePruned> {
    trace.pruned.iter().find(|p| {
        p.timeline_id == timeline_id && tick.map(|t| p.violation_tick == t).unwrap_or(true)
    })
}

/// Reconstruct an effective tick sequence for `timeline_id`, synthesizing the terminal
/// violation tick when a pruned timeline is recorded in `trace.pruned` but omitted from `trace.timelines`.
fn effective_ticks(
    trace: &VylTrace,
    timeline_id: u64,
) -> Result<(Vec<TraceTick>, bool), TraceError> {
    if let Some(tl) = trace.timelines.iter().find(|t| t.id == timeline_id) {
        return Ok((tl.ticks.clone(), false));
    }
    let Some(pruned) = find_pruned_record(trace, timeline_id, None) else {
        return Err(TraceError::TimelineNotFound(timeline_id));
    };

    let bindings = parse_violation_bindings(&pruned.violation_value);
    let mut ticks = Vec::new();
    if let Some(base) = surviving_timelines(trace).first().copied() {
        for tk in &base.ticks {
            if tk.tick < pruned.violation_tick {
                ticks.push(tk.clone());
            }
        }
    }

    let mut final_values = ticks.last().map(|tk| tk.values.clone()).unwrap_or_default();
    for (k, v) in bindings {
        final_values.insert(k, v);
    }

    ticks.push(TraceTick {
        tick: pruned.violation_tick,
        root_hash: format!("pruned:{}:t{}", timeline_id, pruned.violation_tick),
        values: final_values,
        branch_event: Some(TraceBranchEvent {
            branch_name: pruned.constraint_name.clone(),
            arm_kind: "pruned".to_string(),
        }),
    });

    Ok((ticks, true))
}

fn compare_numeric(a: &StateValue, b: &StateValue) -> Option<std::cmp::Ordering> {
    match (a, b) {
        (StateValue::Int(x), StateValue::Int(y)) => Some(x.cmp(y)),
        (StateValue::Float(x), StateValue::Float(y)) => x.partial_cmp(y),
        (StateValue::Int(x), StateValue::Float(y)) => (*x as f64).partial_cmp(y),
        (StateValue::Float(x), StateValue::Int(y)) => x.partial_cmp(&(*y as f64)),
        _ => None,
    }
}

/// Extract counterexample witness bindings and observed surviving parameter bounds.
pub fn extract_counterexample_witness(
    trace: &VylTrace,
    timeline_id: u64,
    tick: Option<i64>,
) -> Option<CounterexampleWitness> {
    let pruned = find_pruned_record(trace, timeline_id, tick)?;
    let parsed_bindings = parse_violation_bindings(&pruned.violation_value);
    let surviving = surviving_timelines(trace);

    let mut bounds = Vec::new();
    for key in parsed_bindings.keys() {
        let mut min_val: Option<StateValue> = None;
        let mut max_val: Option<StateValue> = None;
        let mut count = 0usize;

        for tl in &surviving {
            for tk in &tl.ticks {
                if let Some(val) = tk.values.get(key) {
                    count += 1;
                    min_val = Some(match min_val {
                        None => val.clone(),
                        Some(cur) => {
                            if compare_numeric(val, &cur) == Some(std::cmp::Ordering::Less) {
                                val.clone()
                            } else {
                                cur
                            }
                        }
                    });
                    max_val = Some(match max_val {
                        None => val.clone(),
                        Some(cur) => {
                            if compare_numeric(val, &cur) == Some(std::cmp::Ordering::Greater) {
                                val.clone()
                            } else {
                                cur
                            }
                        }
                    });
                }
            }
        }

        bounds.push(ParameterBounds {
            key: key.clone(),
            min: min_val.map(|v| v.display_string()),
            max: max_val.map(|v| v.display_string()),
            observed_values: count,
        });
    }

    let nearest_surviving_snapshot = surviving.first().and_then(|tl| {
        tl.ticks
            .iter()
            .rfind(|tk| tk.tick <= pruned.violation_tick)
            .or_else(|| tl.ticks.last())
            .map(|tk| tk.values.clone())
    });

    Some(CounterexampleWitness {
        timeline_id,
        constraint_name: pruned.constraint_name.clone(),
        violation_tick: pruned.violation_tick,
        raw_violation: pruned.violation_value.clone(),
        parsed_bindings,
        parameter_bounds: bounds,
        nearest_surviving_snapshot,
    })
}

/// Compute the minimal backward temporal slice contributing to `(timeline_id, target_tick)`.
pub fn backward_temporal_slice(
    trace: &VylTrace,
    timeline_id: u64,
    target_tick: i64,
    focus_keys: Option<&BTreeSet<String>>,
    predicate: Option<&str>,
) -> Result<TemporalSlice, TraceError> {
    let (ticks, _) = effective_ticks(trace, timeline_id)?;
    let mut keys: BTreeSet<String> = focus_keys.cloned().unwrap_or_default();

    if let Some(pred) = predicate {
        if let Ok(Breakpoint::OnStateCondition { state, .. }) = parse_breakpoint(pred) {
            keys.insert(state);
        }
    }
    if keys.is_empty() {
        if let Some(pruned) = find_pruned_record(trace, timeline_id, Some(target_tick)) {
            for k in parse_violation_bindings(&pruned.violation_value).keys() {
                keys.insert(k.clone());
            }
        }
    }
    if keys.is_empty() {
        if let Some(target_rec) = ticks.iter().rfind(|tk| tk.tick <= target_tick) {
            for k in target_rec.values.keys() {
                keys.insert(k.clone());
            }
        }
    }

    let mut steps = Vec::new();
    let mut prev_values: Option<&BTreeMap<String, StateValue>> = None;
    let mut examined = 0usize;

    for (idx, tk) in ticks.iter().enumerate() {
        if tk.tick > target_tick {
            break;
        }
        examined += 1;
        let is_initial = idx == 0;
        let is_target = tk.tick == target_tick;
        let has_branch = tk.branch_event.is_some();

        let mut changed_keys = BTreeMap::new();
        if let Some(prev) = prev_values {
            for d in compute_deltas(prev, &tk.values) {
                if keys.is_empty() || keys.contains(&d.state) {
                    if let Some(after) = d.after {
                        changed_keys.insert(d.state, after);
                    }
                }
            }
        } else {
            for k in &keys {
                if let Some(v) = tk.values.get(k) {
                    changed_keys.insert(k.clone(), v.clone());
                }
            }
        }

        if is_initial || is_target || has_branch || !changed_keys.is_empty() {
            let mut reasons = Vec::new();
            if is_initial {
                reasons.push("initial state");
            }
            if !changed_keys.is_empty() && !is_initial {
                reasons.push("state mutation");
            }
            if has_branch {
                reasons.push("branch decision");
            }
            if is_target {
                reasons.push("target tick");
            }
            steps.push(SliceStep {
                tick: tk.tick,
                reason: reasons.join(" + "),
                changed_keys,
                branch_event: tk.branch_event.clone(),
                root_hash: tk.root_hash.clone(),
            });
        }

        prev_values = Some(&tk.values);
    }

    Ok(TemporalSlice {
        timeline_id,
        target_tick,
        focus_keys: keys.into_iter().collect(),
        steps,
        total_ticks_examined: examined,
    })
}

/// Identify the exact branch decision where `timeline_id` diverged from the nearest surviving (`●`) timeline.
pub fn minimal_divergence_analysis(
    trace: &VylTrace,
    timeline_id: u64,
) -> Result<DivergenceExplanation, TraceError> {
    let (target_ticks, is_synthesized) = effective_ticks(trace, timeline_id)?;
    let surviving = surviving_timelines(trace);
    let candidate = surviving
        .into_iter()
        .find(|tl| tl.id != timeline_id)
        .or_else(|| trace.timelines.iter().find(|tl| tl.id != timeline_id));

    let Some(base) = candidate else {
        return Ok(DivergenceExplanation {
            timeline_id,
            nearest_surviving_timeline: None,
            common_prefix_tick: target_ticks.last().map(|tk| tk.tick),
            diverging_tick: None,
            branch_decision: None,
            summary: format!(
                "● Timeline #{:02} has no sibling timeline to compare.",
                timeline_id
            ),
        });
    };

    let mut common_prefix_tick: Option<i64> = None;
    let mut diverging_tick: Option<i64> = None;
    let mut branch_decision: Option<TraceBranchEvent> = None;

    let min_len = target_ticks.len().min(base.ticks.len());
    for i in 0..min_len {
        let a = &target_ticks[i];
        let b = &base.ticks[i];
        if a.tick == b.tick
            && a.values == b.values
            && (!is_synthesized || i + 1 < target_ticks.len())
        {
            common_prefix_tick = Some(a.tick);
        } else {
            diverging_tick = Some(a.tick);
            branch_decision = a.branch_event.clone().or_else(|| b.branch_event.clone());
            break;
        }
    }

    if diverging_tick.is_none() && target_ticks.len() != base.ticks.len() {
        let idx = min_len;
        if let Some(tk) = target_ticks.get(idx).or_else(|| base.ticks.get(idx)) {
            diverging_tick = Some(tk.tick);
            branch_decision = tk.branch_event.clone();
        }
    }

    let summary = match (diverging_tick, &branch_decision) {
        (Some(dt), Some(br)) => format!(
            "▲ Timeline #{:02} diverged from surviving #{:02} at t={} via ~> {} ({})",
            timeline_id, base.id, dt, br.branch_name, br.arm_kind
        ),
        (Some(dt), None) => format!(
            "▲ Timeline #{:02} diverged from surviving #{:02} at t={}",
            timeline_id, base.id, dt
        ),
        (None, _) => format!(
            "● Timeline #{:02} matches surviving #{:02} across all {} ticks",
            timeline_id,
            base.id,
            target_ticks.len()
        ),
    };

    Ok(DivergenceExplanation {
        timeline_id,
        nearest_surviving_timeline: Some(base.id),
        common_prefix_tick,
        diverging_tick,
        branch_decision,
        summary,
    })
}

fn add_value_delta(base: &StateValue, orig_prev: &StateValue, orig_cur: &StateValue) -> StateValue {
    match (base, orig_prev, orig_cur) {
        (StateValue::Int(b), StateValue::Int(p), StateValue::Int(c)) => {
            StateValue::Int(b.saturating_add(c.saturating_sub(*p)))
        }
        (StateValue::Float(b), StateValue::Float(p), StateValue::Float(c)) => {
            StateValue::Float(b + (c - p))
        }
        (StateValue::Float(b), StateValue::Int(p), StateValue::Int(c)) => {
            StateValue::Float(b + ((c - p) as f64))
        }
        _ => orig_cur.clone(),
    }
}

fn eval_constraint_on_timeline(tl: &TraceTimeline, idx: usize, constraint: &str) -> bool {
    match parse_breakpoint(constraint) {
        Ok(Breakpoint::OnStateCondition { state, op, value }) => {
            if let Ok(actual) = eval_watch_expr(tl, idx, &state) {
                eval_cmp(op, &actual, &value)
            } else {
                false
            }
        }
        _ => true,
    }
}

/// Counterfactually mutate one variable at `mutation.at_tick` and replay transitions
/// through `target_tick` to test whether `constraint_expr` is satisfied.
pub fn evaluate_what_if(
    trace: &VylTrace,
    timeline_id: u64,
    target_tick: i64,
    mutation: WhatIfMutation,
    constraint_expr: Option<&str>,
) -> Result<WhatIfResult, TraceError> {
    let (orig_ticks, _) = effective_ticks(trace, timeline_id)?;
    let constraint = match constraint_expr {
        Some(c) if !c.trim().is_empty() => c.trim().to_string(),
        _ => format!("{} >= 0", mutation.key),
    };

    let mut sim_ticks = Vec::new();
    let mut running_val: Option<StateValue> = None;
    let mut prev_orig_val: Option<StateValue> = None;

    for tk in &orig_ticks {
        if tk.tick > target_tick {
            break;
        }
        let orig_val = tk.values.get(&mutation.key).cloned();
        let next_val = if tk.tick < mutation.at_tick {
            orig_val.clone().unwrap_or(StateValue::Unit)
        } else if tk.tick == mutation.at_tick || running_val.is_none() {
            mutation.new_value.clone()
        } else {
            match (&running_val, &prev_orig_val, &orig_val) {
                (Some(r), Some(po), Some(oc)) => add_value_delta(r, po, oc),
                (Some(r), _, _) => r.clone(),
                _ => mutation.new_value.clone(),
            }
        };

        running_val = Some(next_val.clone());
        if let Some(ov) = orig_val {
            prev_orig_val = Some(ov);
        }

        let mut sim_values = tk.values.clone();
        sim_values.insert(mutation.key.clone(), next_val);
        sim_ticks.push(TraceTick {
            tick: tk.tick,
            root_hash: tk.root_hash.clone(),
            values: sim_values,
            branch_event: tk.branch_event.clone(),
        });
    }

    let orig_tl = TraceTimeline {
        id: timeline_id,
        max_tick: target_tick,
        final_hash: String::new(),
        ticks: orig_ticks
            .into_iter()
            .filter(|tk| tk.tick <= target_tick)
            .collect(),
    };
    let sim_tl = TraceTimeline {
        id: timeline_id,
        max_tick: target_tick,
        final_hash: String::new(),
        ticks: sim_ticks,
    };

    let original_satisfied =
        (0..orig_tl.ticks.len()).all(|idx| eval_constraint_on_timeline(&orig_tl, idx, &constraint));

    let mut simulated_ticks = Vec::with_capacity(sim_tl.ticks.len());
    let mut counterfactual_satisfied = true;
    for idx in 0..sim_tl.ticks.len() {
        let sat = eval_constraint_on_timeline(&sim_tl, idx, &constraint);
        if !sat {
            counterfactual_satisfied = false;
        }
        let val = sim_tl.ticks[idx]
            .values
            .get(&mutation.key)
            .cloned()
            .unwrap_or(StateValue::Unit);
        simulated_ticks.push(WhatIfTick {
            tick: sim_tl.ticks[idx].tick,
            value: val,
            satisfied: sat,
        });
    }

    let survives = counterfactual_satisfied;
    let summary = if survives {
        format!(
            "● SURVIVES: setting {}={} at t={} satisfies `{}` through t={}",
            mutation.key, mutation.new_value, mutation.at_tick, constraint, target_tick
        )
    } else {
        format!(
            "✕ STILL VIOLATED: setting {}={} at t={} still violates `{}`",
            mutation.key, mutation.new_value, mutation.at_tick, constraint
        )
    };

    Ok(WhatIfResult {
        timeline_id,
        constraint,
        mutation,
        original_satisfied,
        counterfactual_satisfied,
        survives,
        simulated_ticks,
        summary,
    })
}

/// Produce a unified root-cause violation report for `(timeline_id, tick)`.
pub fn explain_violation(
    trace: &VylTrace,
    timeline_id: u64,
    tick: Option<i64>,
    predicate: Option<&str>,
    what_if: Option<(WhatIfMutation, Option<String>)>,
) -> Result<ViolationReport, TraceError> {
    let witness = extract_counterexample_witness(trace, timeline_id, tick);
    let target_tick = tick
        .or_else(|| witness.as_ref().map(|w| w.violation_tick))
        .or_else(|| {
            trace
                .timelines
                .iter()
                .find(|t| t.id == timeline_id)
                .map(|t| t.max_tick)
        })
        .ok_or(TraceError::TimelineNotFound(timeline_id))?;

    let slice = backward_temporal_slice(trace, timeline_id, target_tick, None, predicate)?;
    let divergence = minimal_divergence_analysis(trace, timeline_id)?;
    let what_if_res = match what_if {
        Some((mutation, constraint)) => Some(evaluate_what_if(
            trace,
            timeline_id,
            target_tick,
            mutation,
            constraint.as_deref(),
        )?),
        None => None,
    };

    let summary = if let Some(w) = &witness {
        format!(
            "✕ PRUNED at t={} by constraint `{}` ({})",
            w.violation_tick, w.constraint_name, w.raw_violation
        )
    } else {
        format!(
            "● ACTIVE at t={} ({} contributing steps in backward slice)",
            target_tick,
            slice.steps.len()
        )
    };

    Ok(ViolationReport {
        timeline_id,
        tick: target_tick,
        summary,
        witness,
        slice,
        divergence,
        what_if: what_if_res,
    })
}

/// Produce deterministic violation reports for every pruned trajectory in `trace.pruned`,
/// sorted by `(timeline_id, violation_tick)`.
pub fn explain_all_pruned(trace: &VylTrace) -> Result<Vec<ViolationReport>, TraceError> {
    let mut pruned = trace.pruned.clone();
    pruned.sort_by_key(|p| (p.timeline_id, p.violation_tick));
    let mut reports = Vec::with_capacity(pruned.len());
    for p in pruned {
        reports.push(explain_violation(
            trace,
            p.timeline_id,
            Some(p.violation_tick),
            None,
            None,
        )?);
    }
    Ok(reports)
}
