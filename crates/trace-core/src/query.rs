use crate::breakpoint::{eval_cmp, parse_comparison, parse_literal, strip_prefix_ci, CmpOp};
use crate::error::TraceError;
use crate::model::{hash_str_matches, StateValue, VylTrace};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Single matched entry from a temporal query.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QueryHit {
    pub timeline_id: u64,
    pub tick: i64,
    pub marker: String,
    pub root_hash: String,
    pub summary: String,
    pub values: BTreeMap<String, StateValue>,
}

/// Structured result of `veyl-trace query`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QueryResult {
    pub query: String,
    pub count: usize,
    pub hits: Vec<QueryHit>,
}

/// Execute a temporal query over a `.vyltrace` bundle.
///
/// Supported syntax:
/// - `where <Var> <op> <val>` (e.g. `where Balance < 200`, `where Balance(t) == 1000`)
/// - `pruned`
/// - `pruned where constraint == <Name>` (or `!=`)
/// - `converged`
/// - `timeline #<id>` / `timeline #<id> at t=<tick>` / `timeline #<id> at t=<start>..<end>`
/// - `hash <prefix_or_full_or_short>`
pub fn execute_query(trace: &VylTrace, expr: &str) -> Result<QueryResult, TraceError> {
    let trimmed = expr.trim();
    if trimmed.is_empty() {
        return Err(TraceError::InvalidQuery(
            expr.to_string(),
            "empty query".to_string(),
        ));
    }

    let mut hits = Vec::new();

    if trimmed.eq_ignore_ascii_case("pruned") {
        for p in &trace.pruned {
            hits.push(QueryHit {
                timeline_id: p.timeline_id,
                tick: p.violation_tick,
                marker: "✕".to_string(),
                root_hash: String::new(),
                summary: format!(
                    "PRUNED constraint={} value={}",
                    p.constraint_name, p.violation_value
                ),
                values: BTreeMap::new(),
            });
        }
    } else if let Some(rest) = strip_prefix_ci(trimmed, "pruned where ") {
        let (lhs, op, rhs) = parse_comparison(rest).ok_or_else(|| {
            TraceError::InvalidQuery(expr.to_string(), "expected comparison after `where`".into())
        })?;
        if !lhs.trim().eq_ignore_ascii_case("constraint") {
            return Err(TraceError::InvalidQuery(
                expr.to_string(),
                "expected `constraint == <name>`".into(),
            ));
        }
        let target = rhs.trim().trim_matches('"').trim_matches('\'');
        for p in &trace.pruned {
            let matched = match op {
                CmpOp::Eq => p.constraint_name == target,
                CmpOp::Ne => p.constraint_name != target,
                _ => {
                    return Err(TraceError::InvalidQuery(
                        expr.to_string(),
                        "only == and != are supported for constraint names".into(),
                    ));
                }
            };
            if matched {
                hits.push(QueryHit {
                    timeline_id: p.timeline_id,
                    tick: p.violation_tick,
                    marker: "✕".to_string(),
                    root_hash: String::new(),
                    summary: format!(
                        "PRUNED constraint={} value={}",
                        p.constraint_name, p.violation_value
                    ),
                    values: BTreeMap::new(),
                });
            }
        }
    } else if trimmed.eq_ignore_ascii_case("converged") {
        for c in &trace.converged {
            hits.push(QueryHit {
                timeline_id: c.from,
                tick: c.at_tick,
                marker: "▲".to_string(),
                root_hash: c.state_hash.clone(),
                summary: format!("CONVERGED into #{:02}", c.into),
                values: BTreeMap::new(),
            });
        }
    } else if let Some(rest) = strip_prefix_ci(trimmed, "where ") {
        let (lhs, op, rhs) = parse_comparison(rest).ok_or_else(|| {
            TraceError::InvalidQuery(expr.to_string(), "expected `<var> <op> <val>`".into())
        })?;
        let var = lhs.trim().strip_suffix("(t)").unwrap_or(lhs.trim()).trim();
        let target = parse_literal(rhs);
        for tl in &trace.timelines {
            for tk in &tl.ticks {
                if let Some(actual) = tk.values.get(var) {
                    if eval_cmp(op, actual, &target) {
                        hits.push(QueryHit {
                            timeline_id: tl.id,
                            tick: tk.tick,
                            marker: "●".to_string(),
                            root_hash: tk.root_hash.clone(),
                            summary: format!("{var}={actual}"),
                            values: tk.values.clone(),
                        });
                    }
                }
            }
        }
    } else if let Some(rest) = strip_prefix_ci(trimmed, "timeline ") {
        let (tl_part, range_part) = if let Some(idx) = rest.to_ascii_lowercase().find(" at ") {
            (&rest[..idx], Some(rest[idx + 4..].trim()))
        } else {
            (rest, None)
        };
        let tl_id = tl_part
            .trim()
            .strip_prefix('#')
            .unwrap_or(tl_part.trim())
            .parse::<u64>()
            .map_err(|_| {
                TraceError::InvalidQuery(expr.to_string(), "invalid timeline id".into())
            })?;
        let (t_min, t_max) = match range_part {
            None => (i64::MIN, i64::MAX),
            Some(r) => {
                let r = strip_prefix_ci(r, "t=").unwrap_or(r).trim();
                if let Some((a, b)) = r.split_once("..") {
                    let s = a.trim().parse::<i64>().map_err(|_| {
                        TraceError::InvalidQuery(expr.to_string(), "invalid start tick".into())
                    })?;
                    let e = b.trim().parse::<i64>().map_err(|_| {
                        TraceError::InvalidQuery(expr.to_string(), "invalid end tick".into())
                    })?;
                    (s, e)
                } else {
                    let single = r.parse::<i64>().map_err(|_| {
                        TraceError::InvalidQuery(expr.to_string(), "invalid tick".into())
                    })?;
                    (single, single)
                }
            }
        };
        for tl in &trace.timelines {
            if tl.id == tl_id {
                for tk in &tl.ticks {
                    if tk.tick >= t_min && tk.tick <= t_max {
                        hits.push(QueryHit {
                            timeline_id: tl.id,
                            tick: tk.tick,
                            marker: "●".to_string(),
                            root_hash: tk.root_hash.clone(),
                            summary: format!("timeline #{:02} t={}", tl.id, tk.tick),
                            values: tk.values.clone(),
                        });
                    }
                }
            }
        }
    } else if let Some(rest) = strip_prefix_ci(trimmed, "hash ") {
        let q = rest.trim();
        for tl in &trace.timelines {
            for tk in &tl.ticks {
                if hash_str_matches(&tk.root_hash, q) {
                    hits.push(QueryHit {
                        timeline_id: tl.id,
                        tick: tk.tick,
                        marker: "●".to_string(),
                        root_hash: tk.root_hash.clone(),
                        summary: format!("hash match {}", tk.root_hash),
                        values: tk.values.clone(),
                    });
                }
            }
        }
    } else {
        return Err(TraceError::InvalidQuery(
            expr.to_string(),
            "expected `where ...`, `pruned`, `converged`, `timeline ...`, or `hash ...`".into(),
        ));
    }

    Ok(QueryResult {
        query: trimmed.to_string(),
        count: hits.len(),
        hits,
    })
}
