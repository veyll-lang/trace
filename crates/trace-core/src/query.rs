use crate::breakpoint::{eval_cmp, parse_comparison, strip_prefix_ci, CmpOp};
use crate::cursor::compute_deltas;
use crate::error::TraceError;
use crate::model::{hash_str_matches, StateValue, TraceTimeline, VylTrace};
use crate::watch::{eval_watch_expr, resolve_value_path};
use regex::Regex;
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

#[derive(Debug, Clone)]
enum BoolNode {
    Or(Box<BoolNode>, Box<BoolNode>),
    And(Box<BoolNode>, Box<BoolNode>),
    Not(Box<BoolNode>),
    BetweenTicks(i64, i64),
    Changed(String),
    ChangedAny,
    IsEmpty(String),
    NotEmpty(String),
    IsFinal,
    IsInitial,
    HasBranch,
    HasKey(String),
    RegexMatch {
        path: String,
        regex: Regex,
        negated: bool,
    },
    Compare {
        lhs: String,
        op: CmpOp,
        rhs: String,
    },
    StrPred {
        path: String,
        kind: StrPredKind,
        needle: String,
    },
    InSet {
        expr: String,
        items: Vec<StateValue>,
    },
}

#[derive(Debug, Clone, Copy)]
enum StrPredKind {
    Contains,
    StartsWith,
    EndsWith,
}

/// Execute a temporal query over a `.vyltrace` bundle.
///
/// Supported syntax:
/// - `where <bool_expr> [select Var1, Var2]`
///   - Boolean combinators: `AND` (`&&`), `OR` (`||`), `NOT` (`!`), parentheses `(...)`
///   - Comparisons: `<expr> ==|!=|<|<=|>|>= <expr>` (supports paths, `t`, `tick`, `timeline`, `delta(X)`, `X(t) - X(t-1)`)
///   - Regex: `<path> =~ /pattern/` or `<path> =~ "pattern"` and `!~`
///   - Window: `between t=<start>..<end>`
///   - Change: `changed(<path>)`
/// - `pruned` / `pruned where constraint == <Name>` (or `!=`)
/// - `converged`
/// - `timeline #<id> [at t=<tick> | at t=<start>..<end>]`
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
        let (cond_str, select_cols, order_desc, limit_n) = split_query_clauses(rest, expr)?;
        let ast = parse_bool_query(cond_str, expr)?;
        for tl in &trace.timelines {
            for (idx, tk) in tl.ticks.iter().enumerate() {
                if eval_bool_node(&ast, tl, idx) {
                    let values = project_values(&tk.values, &select_cols);
                    let summary = format_hit_summary(&values, tl.id, tk.tick);
                    hits.push(QueryHit {
                        timeline_id: tl.id,
                        tick: tk.tick,
                        marker: "●".to_string(),
                        root_hash: tk.root_hash.clone(),
                        summary,
                        values,
                    });
                }
            }
        }
        if let Some(desc) = order_desc {
            hits.sort_by(|a, b| {
                let ord = a
                    .tick
                    .cmp(&b.tick)
                    .then_with(|| a.timeline_id.cmp(&b.timeline_id));
                if desc {
                    ord.reverse()
                } else {
                    ord
                }
            });
        }
        if let Some(lim) = limit_n {
            hits.truncate(lim);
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
            Some(r) => parse_tick_range(r, expr)?,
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

type QueryClauses<'a> = (&'a str, Option<Vec<String>>, Option<bool>, Option<usize>);

fn split_query_clauses<'a>(
    input: &'a str,
    full_expr: &str,
) -> Result<QueryClauses<'a>, TraceError> {
    let mut rest = input.trim();
    let mut limit_n = None;
    let mut order_desc = None;
    let mut select_cols = None;

    let lower = rest.to_ascii_lowercase();
    if let Some(idx) = lower.rfind(" limit ") {
        let lim_str = rest[idx + 7..].trim();
        let n = lim_str.parse::<usize>().map_err(|_| {
            TraceError::InvalidQuery(full_expr.to_string(), "invalid `limit` integer".into())
        })?;
        limit_n = Some(n);
        rest = rest[..idx].trim();
    }

    let lower = rest.to_ascii_lowercase();
    if let Some(idx) = lower.rfind(" order by ") {
        let ord_str = rest[idx + 10..].trim().to_ascii_lowercase();
        let desc = match ord_str.as_str() {
            "tick desc" | "desc" => true,
            "tick asc" | "asc" | "tick" => false,
            "timeline desc" => {
                // Sort by timeline_id descending
                return Ok((rest[..idx].trim(), select_cols, Some(true), limit_n));
            }
            "timeline asc" | "timeline" => {
                return Ok((rest[..idx].trim(), select_cols, Some(false), limit_n));
            }
            _ => {
                return Err(TraceError::InvalidQuery(
                    full_expr.to_string(),
                    "expected `order by tick|timeline [asc|desc]`".into(),
                ));
            }
        };
        order_desc = Some(desc);
        rest = rest[..idx].trim();
    }

    let (cond, cols) = split_select_clause(rest);
    if cols.is_some() {
        select_cols = cols;
    }

    Ok((cond, select_cols, order_desc, limit_n))
}

fn split_select_clause(input: &str) -> (&str, Option<Vec<String>>) {
    let lower = input.to_ascii_lowercase();
    if let Some(idx) = lower.rfind(" select ") {
        let cond = input[..idx].trim();
        let cols = input[idx + 8..]
            .split(',')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>();
        if !cols.is_empty() {
            return (cond, Some(cols));
        }
    }
    (input.trim(), None)
}

fn project_values(
    values: &BTreeMap<String, StateValue>,
    select_cols: &Option<Vec<String>>,
) -> BTreeMap<String, StateValue> {
    match select_cols {
        None => values.clone(),
        Some(cols) => {
            let mut projected = BTreeMap::new();
            for col in cols {
                if let Some(v) = resolve_value_path(values, col) {
                    projected.insert(col.clone(), v);
                }
            }
            projected
        }
    }
}

fn format_hit_summary(values: &BTreeMap<String, StateValue>, tl_id: u64, tick: i64) -> String {
    if values.is_empty() {
        return format!("timeline #{tl_id:02} t={tick}");
    }
    values
        .iter()
        .map(|(k, v)| format!("{k}={v}"))
        .collect::<Vec<_>>()
        .join(", ")
}

fn parse_tick_range(raw: &str, full_expr: &str) -> Result<(i64, i64), TraceError> {
    let r = strip_prefix_ci(raw.trim(), "t=")
        .unwrap_or(raw.trim())
        .trim();
    if let Some((a, b)) = r.split_once("..") {
        let s = a.trim().parse::<i64>().map_err(|_| {
            TraceError::InvalidQuery(full_expr.to_string(), "invalid start tick".into())
        })?;
        let e = b.trim().parse::<i64>().map_err(|_| {
            TraceError::InvalidQuery(full_expr.to_string(), "invalid end tick".into())
        })?;
        Ok((s, e))
    } else {
        let single = r
            .parse::<i64>()
            .map_err(|_| TraceError::InvalidQuery(full_expr.to_string(), "invalid tick".into()))?;
        Ok((single, single))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum QToken {
    LParen,
    RParen,
    And,
    Or,
    Not,
    Atom(String),
}

fn tokenize_bool_query(input: &str, full_expr: &str) -> Result<Vec<QToken>, TraceError> {
    let mut tokens = Vec::new();
    let bytes = input.as_bytes();
    let mut i = 0;
    let mut atom_buf = String::new();
    let mut paren_depth_in_atom = 0usize;

    let flush_atom = |buf: &mut String, out: &mut Vec<QToken>| {
        let s = buf.trim();
        if !s.is_empty() {
            out.push(QToken::Atom(s.to_string()));
        }
        buf.clear();
    };

    while i < bytes.len() {
        let ch = bytes[i] as char;

        // Preserve string literals and /regex/ literals intact inside atoms
        if ch == '"' || ch == '\'' || ch == '/' {
            let delim = ch;
            atom_buf.push(ch);
            i += 1;
            while i < bytes.len() {
                let c = bytes[i] as char;
                atom_buf.push(c);
                i += 1;
                if c == '\\' && i < bytes.len() {
                    atom_buf.push(bytes[i] as char);
                    i += 1;
                } else if c == delim {
                    break;
                }
            }
            continue;
        }

        if ch == '(' {
            // If atom_buf already ends with a function/temporal prefix like `changed`, `delta`, `Balance`, keep '(' inside the atom.
            let trimmed_end = atom_buf.trim_end();
            let is_call = trimmed_end
                .chars()
                .last()
                .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_' || c == ']');
            if is_call {
                paren_depth_in_atom += 1;
                atom_buf.push(ch);
                i += 1;
                continue;
            }
            flush_atom(&mut atom_buf, &mut tokens);
            tokens.push(QToken::LParen);
            i += 1;
            continue;
        }

        if ch == ')' {
            if paren_depth_in_atom > 0 {
                paren_depth_in_atom -= 1;
                atom_buf.push(ch);
                i += 1;
                continue;
            }
            flush_atom(&mut atom_buf, &mut tokens);
            tokens.push(QToken::RParen);
            i += 1;
            continue;
        }

        if paren_depth_in_atom == 0 {
            if input[i..].starts_with("&&") {
                flush_atom(&mut atom_buf, &mut tokens);
                tokens.push(QToken::And);
                i += 2;
                continue;
            }
            if input[i..].starts_with("||") {
                flush_atom(&mut atom_buf, &mut tokens);
                tokens.push(QToken::Or);
                i += 2;
                continue;
            }
            if ch == '!' && !input[i..].starts_with("!=") && !input[i..].starts_with("!~") {
                flush_atom(&mut atom_buf, &mut tokens);
                tokens.push(QToken::Not);
                i += 1;
                continue;
            }
            if is_kw_at(input, i, "AND") {
                flush_atom(&mut atom_buf, &mut tokens);
                tokens.push(QToken::And);
                i += 3;
                continue;
            }
            if is_kw_at(input, i, "OR") {
                flush_atom(&mut atom_buf, &mut tokens);
                tokens.push(QToken::Or);
                i += 2;
                continue;
            }
            if is_kw_at(input, i, "NOT") {
                flush_atom(&mut atom_buf, &mut tokens);
                tokens.push(QToken::Not);
                i += 3;
                continue;
            }
        }

        atom_buf.push(ch);
        i += 1;
    }

    if paren_depth_in_atom > 0 {
        return Err(TraceError::InvalidQuery(
            full_expr.to_string(),
            "unclosed '(' in predicate".to_string(),
        ));
    }
    flush_atom(&mut atom_buf, &mut tokens);
    Ok(tokens)
}

fn is_kw_at(input: &str, idx: usize, kw: &str) -> bool {
    let slice = &input[idx..];
    if slice.len() < kw.len() || !slice[..kw.len()].eq_ignore_ascii_case(kw) {
        return false;
    }
    let is_ident_byte = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
    let before_ok = idx == 0 || !is_ident_byte(input.as_bytes()[idx - 1]);
    let after_ok = slice.len() == kw.len() || !is_ident_byte(slice.as_bytes()[kw.len()]);
    before_ok && after_ok
}

fn parse_bool_query(input: &str, full_expr: &str) -> Result<BoolNode, TraceError> {
    let tokens = tokenize_bool_query(input, full_expr)?;
    if tokens.is_empty() {
        return Err(TraceError::InvalidQuery(
            full_expr.to_string(),
            "empty `where` predicate".to_string(),
        ));
    }
    let mut pos = 0usize;
    let node = parse_or(&tokens, &mut pos, full_expr)?;
    if pos < tokens.len() {
        return Err(TraceError::InvalidQuery(
            full_expr.to_string(),
            "unexpected trailing tokens in query".to_string(),
        ));
    }
    Ok(node)
}

fn parse_or(tokens: &[QToken], pos: &mut usize, full_expr: &str) -> Result<BoolNode, TraceError> {
    let mut lhs = parse_and(tokens, pos, full_expr)?;
    while matches!(tokens.get(*pos), Some(QToken::Or)) {
        *pos += 1;
        let rhs = parse_and(tokens, pos, full_expr)?;
        lhs = BoolNode::Or(Box::new(lhs), Box::new(rhs));
    }
    Ok(lhs)
}

fn parse_and(tokens: &[QToken], pos: &mut usize, full_expr: &str) -> Result<BoolNode, TraceError> {
    let mut lhs = parse_not(tokens, pos, full_expr)?;
    while matches!(tokens.get(*pos), Some(QToken::And)) {
        *pos += 1;
        let rhs = parse_not(tokens, pos, full_expr)?;
        lhs = BoolNode::And(Box::new(lhs), Box::new(rhs));
    }
    Ok(lhs)
}

fn parse_not(tokens: &[QToken], pos: &mut usize, full_expr: &str) -> Result<BoolNode, TraceError> {
    if matches!(tokens.get(*pos), Some(QToken::Not)) {
        *pos += 1;
        let inner = parse_not(tokens, pos, full_expr)?;
        return Ok(BoolNode::Not(Box::new(inner)));
    }
    parse_atom_or_group(tokens, pos, full_expr)
}

fn parse_atom_or_group(
    tokens: &[QToken],
    pos: &mut usize,
    full_expr: &str,
) -> Result<BoolNode, TraceError> {
    match tokens.get(*pos).cloned() {
        Some(QToken::LParen) => {
            *pos += 1;
            let inner = parse_or(tokens, pos, full_expr)?;
            if !matches!(tokens.get(*pos), Some(QToken::RParen)) {
                return Err(TraceError::InvalidQuery(
                    full_expr.to_string(),
                    "expected ')'".to_string(),
                ));
            }
            *pos += 1;
            Ok(inner)
        }
        Some(QToken::Atom(atom)) => {
            *pos += 1;
            parse_predicate_atom(&atom, full_expr)
        }
        _ => Err(TraceError::InvalidQuery(
            full_expr.to_string(),
            "expected predicate or '('".to_string(),
        )),
    }
}

fn parse_predicate_atom(atom: &str, full_expr: &str) -> Result<BoolNode, TraceError> {
    let trimmed = atom.trim();

    if let Some(rest) = strip_prefix_ci(trimmed, "between ") {
        let (s, e) = parse_tick_range(rest, full_expr)?;
        return Ok(BoolNode::BetweenTicks(s, e));
    }

    if let Some(rest) = strip_prefix_ci(trimmed, "changed(") {
        let inner = rest.strip_suffix(')').ok_or_else(|| {
            TraceError::InvalidQuery(full_expr.to_string(), "expected ')' in changed(...)".into())
        })?;
        return Ok(BoolNode::Changed(inner.trim().to_string()));
    }

    if trimmed.eq_ignore_ascii_case("is_final") {
        return Ok(BoolNode::IsFinal);
    }

    if trimmed.eq_ignore_ascii_case("is_initial") {
        return Ok(BoolNode::IsInitial);
    }

    if trimmed.eq_ignore_ascii_case("has_branch") {
        return Ok(BoolNode::HasBranch);
    }

    if trimmed.eq_ignore_ascii_case("changed_any") {
        return Ok(BoolNode::ChangedAny);
    }

    if let Some(rest) = strip_prefix_ci(trimmed, "not_empty(") {
        let inner = rest.strip_suffix(')').ok_or_else(|| {
            TraceError::InvalidQuery(
                full_expr.to_string(),
                "expected ')' in not_empty(...)".into(),
            )
        })?;
        return Ok(BoolNode::NotEmpty(inner.trim().to_string()));
    }

    if let Some(rest) = strip_prefix_ci(trimmed, "is_empty(") {
        let inner = rest.strip_suffix(')').ok_or_else(|| {
            TraceError::InvalidQuery(
                full_expr.to_string(),
                "expected ')' in is_empty(...)".into(),
            )
        })?;
        return Ok(BoolNode::IsEmpty(inner.trim().to_string()));
    }

    if let Some(rest) = strip_prefix_ci(trimmed, "has_key(") {
        let inner = rest.strip_suffix(')').ok_or_else(|| {
            TraceError::InvalidQuery(full_expr.to_string(), "expected ')' in has_key(...)".into())
        })?;
        return Ok(BoolNode::HasKey(inner.trim().to_string()));
    }

    for (sym, negated) in [("!~", true), ("=~", false)] {
        if let Some(idx) = trimmed.find(sym) {
            let lhs = trimmed[..idx].trim();
            let rhs = trimmed[idx + 2..].trim();
            let pattern = if (rhs.starts_with('/') && rhs.ends_with('/'))
                || (rhs.starts_with('"') && rhs.ends_with('"'))
                || (rhs.starts_with('\'') && rhs.ends_with('\''))
            {
                if rhs.len() < 2 {
                    ""
                } else {
                    &rhs[1..rhs.len() - 1]
                }
            } else {
                rhs
            };
            let regex = Regex::new(pattern).map_err(|e| {
                TraceError::InvalidQuery(full_expr.to_string(), format!("invalid regex: {e}"))
            })?;
            return Ok(BoolNode::RegexMatch {
                path: lhs.to_string(),
                regex,
                negated,
            });
        }
    }

    for (kw, kind) in [
        (" contains ", StrPredKind::Contains),
        (" starts_with ", StrPredKind::StartsWith),
        (" ends_with ", StrPredKind::EndsWith),
    ] {
        if let Some(idx) = trimmed.to_ascii_lowercase().find(kw) {
            let lhs = trimmed[..idx].trim();
            let rhs = trimmed[idx + kw.len()..].trim();
            let needle = rhs.trim_matches('"').trim_matches('\'').to_string();
            return Ok(BoolNode::StrPred {
                path: lhs.to_string(),
                kind,
                needle,
            });
        }
    }

    if let Some(idx) = trimmed.to_ascii_lowercase().find(" in ") {
        let lhs = trimmed[..idx].trim();
        let rhs = trimmed[idx + 4..].trim();
        if let Some(inner) = rhs.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
            let items = inner
                .split(',')
                .map(|s| crate::breakpoint::parse_literal(s.trim()))
                .collect();
            return Ok(BoolNode::InSet {
                expr: lhs.to_string(),
                items,
            });
        }
    }

    let (lhs, op, rhs) = parse_comparison(trimmed).ok_or_else(|| {
        TraceError::InvalidQuery(
            full_expr.to_string(),
            format!("unrecognized predicate '{trimmed}'"),
        )
    })?;
    let rhs_clean = rhs.trim();
    let rhs_norm = if lhs.trim().eq_ignore_ascii_case("timeline") {
        rhs_clean.strip_prefix('#').unwrap_or(rhs_clean).to_string()
    } else {
        rhs_clean.to_string()
    };

    Ok(BoolNode::Compare {
        lhs: lhs.trim().to_string(),
        op,
        rhs: rhs_norm,
    })
}

fn eval_bool_node(node: &BoolNode, timeline: &TraceTimeline, idx: usize) -> bool {
    match node {
        BoolNode::Or(a, b) => eval_bool_node(a, timeline, idx) || eval_bool_node(b, timeline, idx),
        BoolNode::And(a, b) => eval_bool_node(a, timeline, idx) && eval_bool_node(b, timeline, idx),
        BoolNode::Not(inner) => !eval_bool_node(inner, timeline, idx),
        BoolNode::BetweenTicks(s, e) => {
            let t = timeline.ticks[idx].tick;
            t >= *s && t <= *e
        }
        BoolNode::Changed(path) => {
            if idx == 0 {
                return false;
            }
            let prev = resolve_value_path(&timeline.ticks[idx - 1].values, path);
            let curr = resolve_value_path(&timeline.ticks[idx].values, path);
            prev != curr
        }
        BoolNode::ChangedAny => {
            if idx == 0 {
                return false;
            }
            !compute_deltas(&timeline.ticks[idx - 1].values, &timeline.ticks[idx].values).is_empty()
        }
        BoolNode::IsEmpty(path) => match resolve_value_path(&timeline.ticks[idx].values, path) {
            None => true,
            Some(StateValue::List(v)) | Some(StateValue::Tuple(v)) => v.is_empty(),
            Some(StateValue::Map(m)) => m.is_empty(),
            Some(StateValue::String(s)) => s.is_empty(),
            Some(StateValue::Struct { fields, .. }) => fields.is_empty(),
            _ => false,
        },
        BoolNode::NotEmpty(path) => match resolve_value_path(&timeline.ticks[idx].values, path) {
            None => false,
            Some(StateValue::List(v)) | Some(StateValue::Tuple(v)) => !v.is_empty(),
            Some(StateValue::Map(m)) => !m.is_empty(),
            Some(StateValue::String(s)) => !s.is_empty(),
            Some(StateValue::Struct { fields, .. }) => !fields.is_empty(),
            _ => true,
        },
        BoolNode::IsFinal => idx + 1 == timeline.ticks.len(),
        BoolNode::IsInitial => idx == 0,
        BoolNode::HasBranch => timeline.ticks[idx].branch_event.is_some(),
        BoolNode::HasKey(path) => resolve_value_path(&timeline.ticks[idx].values, path).is_some(),
        BoolNode::RegexMatch {
            path,
            regex,
            negated,
        } => {
            let Some(val) = resolve_value_path(&timeline.ticks[idx].values, path) else {
                return false;
            };
            let matched = regex.is_match(&val.display_string());
            if *negated {
                !matched
            } else {
                matched
            }
        }
        BoolNode::Compare { lhs, op, rhs } => {
            let Ok(lval) = eval_watch_expr(timeline, idx, lhs) else {
                return false;
            };
            let rval = eval_watch_expr(timeline, idx, rhs)
                .unwrap_or_else(|_| crate::breakpoint::parse_literal(rhs));
            eval_cmp(*op, &lval, &rval)
        }
        BoolNode::StrPred { path, kind, needle } => {
            let Ok(val) = eval_watch_expr(timeline, idx, path) else {
                return false;
            };
            let s = val.display_string();
            match kind {
                StrPredKind::Contains => s.contains(needle.as_str()),
                StrPredKind::StartsWith => s.starts_with(needle.as_str()),
                StrPredKind::EndsWith => s.ends_with(needle.as_str()),
            }
        }
        BoolNode::InSet { expr, items } => {
            let Ok(val) = eval_watch_expr(timeline, idx, expr) else {
                return false;
            };
            items.iter().any(|item| eval_cmp(CmpOp::Eq, &val, item))
        }
    }
}
