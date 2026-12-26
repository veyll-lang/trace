use crate::error::TraceError;
use crate::model::StateValue;
use serde::{Deserialize, Serialize};

/// Comparison operator for conditional temporal breakpoints and queries.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CmpOp {
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}

impl CmpOp {
    pub fn symbol(self) -> &'static str {
        match self {
            CmpOp::Eq => "==",
            CmpOp::Ne => "!=",
            CmpOp::Lt => "<",
            CmpOp::Le => "<=",
            CmpOp::Gt => ">",
            CmpOp::Ge => ">=",
        }
    }
}

/// Conditional temporal breakpoint specification.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Breakpoint {
    AtTick(i64),
    OnStateChange(String),
    OnPrune,
    OnConstraintViolation(String),
    OnConverge,
    OnBranch(String),
    OnStateCondition {
        state: String,
        op: CmpOp,
        value: StateValue,
    },
}

impl std::fmt::Display for Breakpoint {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Breakpoint::AtTick(t) => write!(f, "at tick {t}"),
            Breakpoint::OnStateChange(s) => write!(f, "on change {s}"),
            Breakpoint::OnPrune => write!(f, "on prune"),
            Breakpoint::OnConstraintViolation(c) => write!(f, "on constraint {c}"),
            Breakpoint::OnConverge => write!(f, "on converge"),
            Breakpoint::OnBranch(b) => write!(f, "on branch {b}"),
            Breakpoint::OnStateCondition { state, op, value } => {
                write!(f, "{state}(t) {} {value}", op.symbol())
            }
        }
    }
}

/// Parse an optional `[label]` prefix followed by any breakpoint expression.
pub fn parse_labeled_breakpoint(expr: &str) -> Result<(Option<String>, Breakpoint), TraceError> {
    let trimmed = expr.trim();
    if let Some(after_open) = trimmed.strip_prefix('[') {
        if let Some(close) = after_open.find(']') {
            let label = after_open[..close].trim().to_string();
            let rest = after_open[close + 1..].trim();
            let bp = parse_breakpoint(rest)?;
            let label_opt = if label.is_empty() { None } else { Some(label) };
            return Ok((label_opt, bp));
        }
    }
    Ok((None, parse_breakpoint(trimmed)?))
}

/// Parse a breakpoint expression such as:
/// - `Balance(t) < 200`
/// - `Balance >= 1000`
/// - `on prune`
/// - `on constraint NonNeg`
/// - `on converge`
/// - `on branch Commit`
/// - `on change Balance`
/// - `at tick 3` or `t=3`
pub fn parse_breakpoint(expr: &str) -> Result<Breakpoint, TraceError> {
    let trimmed = expr.trim();
    if trimmed.is_empty() {
        return Err(TraceError::InvalidBreakpoint(
            expr.to_string(),
            "empty expression".to_string(),
        ));
    }

    let lower = trimmed.to_ascii_lowercase();
    if lower == "on prune" {
        return Ok(Breakpoint::OnPrune);
    }
    if lower == "on converge" {
        return Ok(Breakpoint::OnConverge);
    }
    if let Some(rest) = strip_prefix_ci(trimmed, "on constraint ") {
        let name = rest.trim();
        if name.is_empty() {
            return Err(TraceError::InvalidBreakpoint(
                expr.to_string(),
                "missing constraint name".to_string(),
            ));
        }
        return Ok(Breakpoint::OnConstraintViolation(name.to_string()));
    }
    if let Some(rest) = strip_prefix_ci(trimmed, "on branch ") {
        let name = rest.trim();
        if name.is_empty() {
            return Err(TraceError::InvalidBreakpoint(
                expr.to_string(),
                "missing branch name".to_string(),
            ));
        }
        return Ok(Breakpoint::OnBranch(name.to_string()));
    }
    if let Some(rest) = strip_prefix_ci(trimmed, "on change ") {
        let name = rest.trim();
        if name.is_empty() {
            return Err(TraceError::InvalidBreakpoint(
                expr.to_string(),
                "missing state variable".to_string(),
            ));
        }
        return Ok(Breakpoint::OnStateChange(name.to_string()));
    }
    if let Some(rest) = strip_prefix_ci(trimmed, "at tick ") {
        let tick = rest.trim().parse::<i64>().map_err(|_| {
            TraceError::InvalidBreakpoint(expr.to_string(), "expected integer tick".to_string())
        })?;
        return Ok(Breakpoint::AtTick(tick));
    }
    if let Some(rest) = strip_prefix_ci(trimmed, "t=") {
        let tick = rest.trim().parse::<i64>().map_err(|_| {
            TraceError::InvalidBreakpoint(expr.to_string(), "expected integer tick".to_string())
        })?;
        return Ok(Breakpoint::AtTick(tick));
    }

    let (lhs, op, rhs) = parse_comparison(trimmed).ok_or_else(|| {
        TraceError::InvalidBreakpoint(expr.to_string(), "unrecognized syntax".to_string())
    })?;
    let state = lhs.trim().strip_suffix("(t)").unwrap_or(lhs.trim()).trim();
    if state.is_empty() {
        return Err(TraceError::InvalidBreakpoint(
            expr.to_string(),
            "missing state variable".to_string(),
        ));
    }
    let value = parse_literal(rhs.trim());
    Ok(Breakpoint::OnStateCondition {
        state: state.to_string(),
        op,
        value,
    })
}

pub(crate) fn strip_prefix_ci<'a>(input: &'a str, prefix: &str) -> Option<&'a str> {
    if input.len() >= prefix.len() && input[..prefix.len()].eq_ignore_ascii_case(prefix) {
        Some(&input[prefix.len()..])
    } else {
        None
    }
}

pub(crate) fn parse_comparison(expr: &str) -> Option<(&str, CmpOp, &str)> {
    for (sym, op) in [
        ("==", CmpOp::Eq),
        ("!=", CmpOp::Ne),
        ("<=", CmpOp::Le),
        (">=", CmpOp::Ge),
        ("<", CmpOp::Lt),
        (">", CmpOp::Gt),
    ] {
        if let Some(idx) = expr.find(sym) {
            let lhs = &expr[..idx];
            let rhs = &expr[idx + sym.len()..];
            return Some((lhs, op, rhs));
        }
    }
    None
}

pub(crate) fn parse_literal(raw: &str) -> StateValue {
    let trimmed = raw.trim();
    if trimmed.len() >= 2
        && ((trimmed.starts_with('"') && trimmed.ends_with('"'))
            || (trimmed.starts_with('\'') && trimmed.ends_with('\'')))
    {
        return StateValue::String(trimmed[1..trimmed.len() - 1].to_string());
    }
    if trimmed == "true" {
        return StateValue::Bool(true);
    }
    if trimmed == "false" {
        return StateValue::Bool(false);
    }
    if trimmed == "()" {
        return StateValue::Unit;
    }
    if let Ok(i) = trimmed.parse::<i64>() {
        return StateValue::Int(i);
    }
    if let Ok(f) = trimmed.parse::<f64>() {
        return StateValue::Float(f);
    }
    StateValue::String(trimmed.to_string())
}

/// Evaluate a comparison between two `StateValue`s.
pub fn eval_cmp(op: CmpOp, actual: &StateValue, target: &StateValue) -> bool {
    match (actual, target) {
        (StateValue::Int(a), StateValue::Int(b)) => match op {
            CmpOp::Eq => a == b,
            CmpOp::Ne => a != b,
            CmpOp::Lt => a < b,
            CmpOp::Le => a <= b,
            CmpOp::Gt => a > b,
            CmpOp::Ge => a >= b,
        },
        (StateValue::Float(a), StateValue::Float(b)) => match op {
            CmpOp::Eq => (a - b).abs() < 1e-12,
            CmpOp::Ne => (a - b).abs() >= 1e-12,
            CmpOp::Lt => a < b,
            CmpOp::Le => a <= b,
            CmpOp::Gt => a > b,
            CmpOp::Ge => a >= b,
        },
        (StateValue::Int(a), StateValue::Float(b)) => {
            eval_cmp(op, &StateValue::Float(*a as f64), &StateValue::Float(*b))
        }
        (StateValue::Float(a), StateValue::Int(b)) => {
            eval_cmp(op, &StateValue::Float(*a), &StateValue::Float(*b as f64))
        }
        _ => match op {
            CmpOp::Eq => actual == target,
            CmpOp::Ne => actual != target,
            _ => false,
        },
    }
}
