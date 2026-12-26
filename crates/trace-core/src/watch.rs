use crate::error::TraceError;
use crate::model::{StateValue, TraceTimeline};
use std::collections::BTreeMap;

/// Resolve a dotted/indexed path such as `Balance`, `Account.Balance`, `Queue[0]`, or
/// `Orders[0].Meta["id"]` against a tick's state map.
pub fn resolve_value_path(values: &BTreeMap<String, StateValue>, path: &str) -> Option<StateValue> {
    let trimmed = path.trim();
    if trimmed.is_empty() {
        return None;
    }

    let (root, rest) = split_root_ident(trimmed);
    let mut current = values.get(root)?.clone();
    let mut remaining = rest;

    while !remaining.is_empty() {
        if let Some(after_dot) = remaining.strip_prefix('.') {
            let (field, next_rest) = split_root_ident(after_dot);
            if field.is_empty() {
                return None;
            }
            current = match current {
                StateValue::Struct { fields, .. } => fields.get(field)?.clone(),
                StateValue::Map(map) => map.get(field)?.clone(),
                StateValue::Enum {
                    enum_name, variant, ..
                } => match field {
                    "variant" => StateValue::String(variant),
                    "enum_name" => StateValue::String(enum_name),
                    _ => return None,
                },
                _ => return None,
            };
            remaining = next_rest;
        } else {
            let after_bracket = remaining.strip_prefix('[')?;
            let close = after_bracket.find(']')?;
            let inside = after_bracket[..close].trim();
            remaining = &after_bracket[close + 1..];

            if inside.len() >= 2
                && ((inside.starts_with('"') && inside.ends_with('"'))
                    || (inside.starts_with('\'') && inside.ends_with('\'')))
            {
                let key = &inside[1..inside.len() - 1];
                current = match current {
                    StateValue::Map(map) => map.get(key)?.clone(),
                    StateValue::Struct { fields, .. } => fields.get(key)?.clone(),
                    _ => return None,
                };
            } else {
                let idx = inside.parse::<usize>().ok()?;
                current = match current {
                    StateValue::List(elems) | StateValue::Tuple(elems) => elems.get(idx)?.clone(),
                    StateValue::Enum { payload, .. } => payload.get(idx)?.clone(),
                    _ => return None,
                };
            }
        }
    }

    Some(current)
}

fn split_root_ident(input: &str) -> (&str, &str) {
    let mut end = 0;
    for (idx, ch) in input.char_indices() {
        if ch.is_ascii_alphanumeric() || ch == '_' {
            end = idx + ch.len_utf8();
        } else {
            break;
        }
    }
    (&input[..end], &input[end..])
}

#[derive(Debug, Clone, PartialEq)]
enum ExprToken {
    Ident(String),
    Int(i64),
    Float(f64),
    Bool(bool),
    Str(String),
    Plus,
    Minus,
    Star,
    Slash,
    LParen,
    RParen,
    Comma,
}

/// Evaluate a watch / temporal arithmetic expression at `(timeline, cursor_idx)`.
///
/// Supports:
/// - `tick` / `t`, `timeline`, `hash`
/// - Nested paths: `Account.Balance`, `Queue[0]`, `Map["key"]`
/// - Temporal indexing: `Balance(t)`, `Balance(t - 1)`, `Balance(t + 1)`, `Balance(0)`
/// - `delta(Path)` shorthand for `Path(t) - Path(t - 1)`
/// - Arithmetic `+`, `-`, `*`, `/` and parentheses `(...)`
pub fn eval_watch_expr(
    timeline: &TraceTimeline,
    cursor_idx: usize,
    expr: &str,
) -> Result<StateValue, TraceError> {
    let trimmed = expr.trim();
    if trimmed.is_empty() {
        return Err(TraceError::InvalidWatch(
            expr.to_string(),
            "empty expression".to_string(),
        ));
    }
    let tokens = tokenize_expr(trimmed)?;
    let mut parser = ExprParser {
        tokens: &tokens,
        pos: 0,
        timeline,
        cursor_idx,
        raw: expr,
    };
    let val = parser.parse_add_sub()?;
    if parser.pos < parser.tokens.len() {
        return Err(TraceError::InvalidWatch(
            expr.to_string(),
            format!("unexpected token {:?}", parser.tokens[parser.pos]),
        ));
    }
    Ok(val)
}

/// Format the result of `eval_watch_expr` for display in TUI/Engine.
pub fn eval_watch_display(timeline: &TraceTimeline, cursor_idx: usize, expr: &str) -> String {
    match eval_watch_expr(timeline, cursor_idx, expr) {
        Ok(v) => v.display_string(),
        Err(e) => format!("<{e}>"),
    }
}

fn tokenize_expr(input: &str) -> Result<Vec<ExprToken>, TraceError> {
    let mut tokens = Vec::new();
    let bytes = input.as_bytes();
    let mut i = 0;

    while i < bytes.len() {
        let ch = bytes[i] as char;
        if ch.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        match ch {
            '+' => {
                tokens.push(ExprToken::Plus);
                i += 1;
            }
            '-' => {
                tokens.push(ExprToken::Minus);
                i += 1;
            }
            '*' => {
                tokens.push(ExprToken::Star);
                i += 1;
            }
            '/' => {
                tokens.push(ExprToken::Slash);
                i += 1;
            }
            '(' => {
                tokens.push(ExprToken::LParen);
                i += 1;
            }
            ')' => {
                tokens.push(ExprToken::RParen);
                i += 1;
            }
            ',' => {
                tokens.push(ExprToken::Comma);
                i += 1;
            }
            '"' | '\'' => {
                let quote = ch;
                i += 1;
                let start = i;
                while i < bytes.len() && bytes[i] as char != quote {
                    i += 1;
                }
                if i >= bytes.len() {
                    return Err(TraceError::InvalidWatch(
                        input.to_string(),
                        "unterminated string literal".to_string(),
                    ));
                }
                let s = String::from_utf8_lossy(&bytes[start..i]).to_string();
                tokens.push(ExprToken::Str(s));
                i += 1;
            }
            '0'..='9' => {
                let start = i;
                let mut has_dot = false;
                while i < bytes.len() {
                    let c = bytes[i] as char;
                    if c.is_ascii_digit() {
                        i += 1;
                    } else if c == '.' && !has_dot {
                        has_dot = true;
                        i += 1;
                    } else {
                        break;
                    }
                }
                let num_str = &input[start..i];
                if has_dot {
                    let f = num_str.parse::<f64>().map_err(|_| {
                        TraceError::InvalidWatch(
                            input.to_string(),
                            format!("invalid float '{num_str}'"),
                        )
                    })?;
                    tokens.push(ExprToken::Float(f));
                } else {
                    let n = num_str.parse::<i64>().map_err(|_| {
                        TraceError::InvalidWatch(
                            input.to_string(),
                            format!("invalid int '{num_str}'"),
                        )
                    })?;
                    tokens.push(ExprToken::Int(n));
                }
            }
            c if c.is_ascii_alphabetic() || c == '_' => {
                let start = i;
                while i < bytes.len() {
                    let c2 = bytes[i] as char;
                    if c2.is_ascii_alphanumeric() || c2 == '_' || c2 == '.' {
                        i += 1;
                    } else if c2 == '[' {
                        // Consume balanced [...] segment as part of the path
                        while i < bytes.len() && bytes[i] as char != ']' {
                            i += 1;
                        }
                        if i < bytes.len() {
                            i += 1;
                        }
                    } else {
                        break;
                    }
                }
                let ident = &input[start..i];
                if ident == "true" {
                    tokens.push(ExprToken::Bool(true));
                } else if ident == "false" {
                    tokens.push(ExprToken::Bool(false));
                } else {
                    tokens.push(ExprToken::Ident(ident.to_string()));
                }
            }
            other => {
                return Err(TraceError::InvalidWatch(
                    input.to_string(),
                    format!("unexpected character '{other}'"),
                ));
            }
        }
    }

    Ok(tokens)
}

struct ExprParser<'a> {
    tokens: &'a [ExprToken],
    pos: usize,
    timeline: &'a TraceTimeline,
    cursor_idx: usize,
    raw: &'a str,
}

impl<'a> ExprParser<'a> {
    fn peek(&self) -> Option<&ExprToken> {
        self.tokens.get(self.pos)
    }

    fn next(&mut self) -> Option<&ExprToken> {
        let tok = self.tokens.get(self.pos);
        if tok.is_some() {
            self.pos += 1;
        }
        tok
    }

    fn parse_add_sub(&mut self) -> Result<StateValue, TraceError> {
        let mut lhs = self.parse_mul_div()?;
        while let Some(tok) = self.peek() {
            match tok {
                ExprToken::Plus => {
                    self.next();
                    let rhs = self.parse_mul_div()?;
                    lhs = apply_arith(lhs, rhs, '+', self.raw)?;
                }
                ExprToken::Minus => {
                    self.next();
                    let rhs = self.parse_mul_div()?;
                    lhs = apply_arith(lhs, rhs, '-', self.raw)?;
                }
                _ => break,
            }
        }
        Ok(lhs)
    }

    fn parse_mul_div(&mut self) -> Result<StateValue, TraceError> {
        let mut lhs = self.parse_unary()?;
        while let Some(tok) = self.peek() {
            match tok {
                ExprToken::Star => {
                    self.next();
                    let rhs = self.parse_unary()?;
                    lhs = apply_arith(lhs, rhs, '*', self.raw)?;
                }
                ExprToken::Slash => {
                    self.next();
                    let rhs = self.parse_unary()?;
                    lhs = apply_arith(lhs, rhs, '/', self.raw)?;
                }
                _ => break,
            }
        }
        Ok(lhs)
    }

    fn parse_unary(&mut self) -> Result<StateValue, TraceError> {
        if matches!(self.peek(), Some(ExprToken::Minus)) {
            self.next();
            let val = self.parse_unary()?;
            return match val {
                StateValue::Int(i) => Ok(StateValue::Int(-i)),
                StateValue::Float(f) => Ok(StateValue::Float(-f)),
                _ => Err(TraceError::InvalidWatch(
                    self.raw.to_string(),
                    "unary '-' requires numeric value".to_string(),
                )),
            };
        }
        self.parse_primary()
    }

    fn parse_primary(&mut self) -> Result<StateValue, TraceError> {
        match self.next().cloned() {
            Some(ExprToken::Int(i)) => Ok(StateValue::Int(i)),
            Some(ExprToken::Float(f)) => Ok(StateValue::Float(f)),
            Some(ExprToken::Bool(b)) => Ok(StateValue::Bool(b)),
            Some(ExprToken::Str(s)) => Ok(StateValue::String(s)),
            Some(ExprToken::LParen) => {
                let inner = self.parse_add_sub()?;
                if !matches!(self.next(), Some(ExprToken::RParen)) {
                    return Err(TraceError::InvalidWatch(
                        self.raw.to_string(),
                        "expected ')'".to_string(),
                    ));
                }
                Ok(inner)
            }
            Some(ExprToken::Ident(name)) => {
                if name == "delta" && matches!(self.peek(), Some(ExprToken::LParen)) {
                    self.next(); // '('
                    let path = match self.next().cloned() {
                        Some(ExprToken::Ident(p)) => p,
                        _ => {
                            return Err(TraceError::InvalidWatch(
                                self.raw.to_string(),
                                "expected path inside delta(...)".to_string(),
                            ));
                        }
                    };
                    let step_k = if matches!(self.peek(), Some(ExprToken::Comma)) {
                        self.next(); // ','
                        match self.next().cloned() {
                            Some(ExprToken::Int(k)) if k >= 0 => k as usize,
                            _ => {
                                return Err(TraceError::InvalidWatch(
                                    self.raw.to_string(),
                                    "expected non-negative integer offset in delta(path, k)"
                                        .to_string(),
                                ));
                            }
                        }
                    } else {
                        1
                    };
                    if !matches!(self.next(), Some(ExprToken::RParen)) {
                        return Err(TraceError::InvalidWatch(
                            self.raw.to_string(),
                            "expected ')' after delta(...)".to_string(),
                        ));
                    }
                    let cur_val = self.lookup_at_idx(&path, self.cursor_idx)?;
                    if self.cursor_idx < step_k {
                        return Ok(StateValue::Int(0));
                    }
                    let prev_val = self.lookup_at_idx(&path, self.cursor_idx - step_k)?;
                    return apply_arith(cur_val, prev_val, '-', self.raw);
                }

                if matches!(
                    name.as_str(),
                    "abs"
                        | "min"
                        | "max"
                        | "len"
                        | "clamp"
                        | "round"
                        | "floor"
                        | "ceil"
                        | "to_int"
                        | "to_float"
                        | "sqrt"
                        | "pow"
                        | "sign"
                        | "mod"
                        | "to_str"
                        | "avg"
                        | "neg"
                        | "contains"
                        | "starts_with"
                        | "ends_with"
                ) && matches!(self.peek(), Some(ExprToken::LParen))
                {
                    return self.parse_builtin_call(&name);
                }

                if matches!(self.peek(), Some(ExprToken::LParen)) {
                    self.next(); // '('
                    let target_idx = self.parse_temporal_arg()?;
                    if !matches!(self.next(), Some(ExprToken::RParen)) {
                        return Err(TraceError::InvalidWatch(
                            self.raw.to_string(),
                            "expected ')' after temporal index".to_string(),
                        ));
                    }
                    return self.lookup_at_idx(&name, target_idx);
                }

                match name.as_str() {
                    "tick" | "t" => {
                        let tick = self
                            .timeline
                            .ticks
                            .get(self.cursor_idx)
                            .map(|tk| tk.tick)
                            .unwrap_or(0);
                        Ok(StateValue::Int(tick))
                    }
                    "timeline" => Ok(StateValue::Int(self.timeline.id as i64)),
                    "hash" => {
                        let hash = self
                            .timeline
                            .ticks
                            .get(self.cursor_idx)
                            .map(|tk| tk.root_hash.clone())
                            .unwrap_or_default();
                        Ok(StateValue::String(hash))
                    }
                    _ => self.lookup_at_idx(&name, self.cursor_idx),
                }
            }
            other => Err(TraceError::InvalidWatch(
                self.raw.to_string(),
                format!("unexpected token {other:?}"),
            )),
        }
    }

    fn parse_builtin_call(&mut self, name: &str) -> Result<StateValue, TraceError> {
        self.next(); // '('
        let arg1 = self.parse_add_sub()?;
        match name {
            "abs" => {
                if !matches!(self.next(), Some(ExprToken::RParen)) {
                    return Err(TraceError::InvalidWatch(
                        self.raw.to_string(),
                        "expected ')' after abs(...)".to_string(),
                    ));
                }
                match arg1 {
                    StateValue::Int(i) => Ok(StateValue::Int(i.saturating_abs())),
                    StateValue::Float(f) => Ok(StateValue::Float(f.abs())),
                    _ => Err(TraceError::InvalidWatch(
                        self.raw.to_string(),
                        "abs() requires numeric argument".to_string(),
                    )),
                }
            }
            "round" | "floor" | "ceil" | "to_int" | "to_float" => {
                if !matches!(self.next(), Some(ExprToken::RParen)) {
                    return Err(TraceError::InvalidWatch(
                        self.raw.to_string(),
                        format!("expected ')' after {name}(...)"),
                    ));
                }
                match (name, arg1) {
                    ("to_float", StateValue::Int(i)) => Ok(StateValue::Float(i as f64)),
                    ("to_float", StateValue::Float(f)) => Ok(StateValue::Float(f)),
                    (_, StateValue::Int(i)) => Ok(StateValue::Int(i)),
                    ("round", StateValue::Float(f)) => Ok(StateValue::Int(f.round() as i64)),
                    ("floor", StateValue::Float(f)) => Ok(StateValue::Int(f.floor() as i64)),
                    ("ceil", StateValue::Float(f)) => Ok(StateValue::Int(f.ceil() as i64)),
                    ("to_int", StateValue::Float(f)) => Ok(StateValue::Int(f as i64)),
                    ("to_int", StateValue::String(s)) => {
                        s.trim().parse::<i64>().map(StateValue::Int).map_err(|_| {
                            TraceError::InvalidWatch(
                                self.raw.to_string(),
                                format!("cannot cast '{s}' to Int"),
                            )
                        })
                    }
                    ("to_float", StateValue::String(s)) => {
                        s.trim().parse::<f64>().map(StateValue::Float).map_err(|_| {
                            TraceError::InvalidWatch(
                                self.raw.to_string(),
                                format!("cannot cast '{s}' to Float"),
                            )
                        })
                    }
                    _ => Err(TraceError::InvalidWatch(
                        self.raw.to_string(),
                        format!("{name}() requires numeric or numeric-string argument"),
                    )),
                }
            }
            "clamp" => {
                if !matches!(self.next(), Some(ExprToken::Comma)) {
                    return Err(TraceError::InvalidWatch(
                        self.raw.to_string(),
                        "expected ',' after value in clamp(val, lo, hi)".to_string(),
                    ));
                }
                let lo = self.parse_add_sub()?;
                if !matches!(self.next(), Some(ExprToken::Comma)) {
                    return Err(TraceError::InvalidWatch(
                        self.raw.to_string(),
                        "expected ',' after lo in clamp(val, lo, hi)".to_string(),
                    ));
                }
                let hi = self.parse_add_sub()?;
                if !matches!(self.next(), Some(ExprToken::RParen)) {
                    return Err(TraceError::InvalidWatch(
                        self.raw.to_string(),
                        "expected ')' after clamp(val, lo, hi)".to_string(),
                    ));
                }
                match (arg1, lo, hi) {
                    (StateValue::Int(v), StateValue::Int(l), StateValue::Int(h)) => {
                        Ok(StateValue::Int(v.clamp(l, h)))
                    }
                    (StateValue::Float(v), StateValue::Float(l), StateValue::Float(h)) => {
                        Ok(StateValue::Float(v.clamp(l, h)))
                    }
                    _ => Err(TraceError::InvalidWatch(
                        self.raw.to_string(),
                        "clamp() requires matching Int or Float arguments".to_string(),
                    )),
                }
            }
            "sqrt" => {
                if !matches!(self.next(), Some(ExprToken::RParen)) {
                    return Err(TraceError::InvalidWatch(
                        self.raw.to_string(),
                        "expected ')' after sqrt(...)".to_string(),
                    ));
                }
                let val = match arg1 {
                    StateValue::Int(i) => i as f64,
                    StateValue::Float(f) => f,
                    _ => {
                        return Err(TraceError::InvalidWatch(
                            self.raw.to_string(),
                            "sqrt() requires numeric argument".to_string(),
                        ));
                    }
                };
                if val < 0.0 {
                    return Err(TraceError::InvalidWatch(
                        self.raw.to_string(),
                        "sqrt() of negative number".to_string(),
                    ));
                }
                Ok(StateValue::Float(val.sqrt()))
            }
            "pow" => {
                if !matches!(self.next(), Some(ExprToken::Comma)) {
                    return Err(TraceError::InvalidWatch(
                        self.raw.to_string(),
                        "expected ',' in pow(base, exp)".to_string(),
                    ));
                }
                let arg2 = self.parse_add_sub()?;
                if !matches!(self.next(), Some(ExprToken::RParen)) {
                    return Err(TraceError::InvalidWatch(
                        self.raw.to_string(),
                        "expected ')' after pow(base, exp)".to_string(),
                    ));
                }
                match (arg1, arg2) {
                    (StateValue::Int(b), StateValue::Int(e)) if e >= 0 => {
                        Ok(StateValue::Int(b.saturating_pow(e as u32)))
                    }
                    (StateValue::Int(b), StateValue::Int(e)) => {
                        Ok(StateValue::Float((b as f64).powi(e as i32)))
                    }
                    (StateValue::Float(b), StateValue::Float(e)) => {
                        Ok(StateValue::Float(b.powf(e)))
                    }
                    (StateValue::Int(b), StateValue::Float(e)) => {
                        Ok(StateValue::Float((b as f64).powf(e)))
                    }
                    (StateValue::Float(b), StateValue::Int(e)) => {
                        Ok(StateValue::Float(b.powi(e as i32)))
                    }
                    _ => Err(TraceError::InvalidWatch(
                        self.raw.to_string(),
                        "pow() requires numeric arguments".to_string(),
                    )),
                }
            }
            "sign" => {
                if !matches!(self.next(), Some(ExprToken::RParen)) {
                    return Err(TraceError::InvalidWatch(
                        self.raw.to_string(),
                        "expected ')' after sign(...)".to_string(),
                    ));
                }
                match arg1 {
                    StateValue::Int(i) => Ok(StateValue::Int(i.signum())),
                    StateValue::Float(f) => {
                        let s = if f > 0.0 {
                            1
                        } else if f < 0.0 {
                            -1
                        } else {
                            0
                        };
                        Ok(StateValue::Int(s))
                    }
                    _ => Err(TraceError::InvalidWatch(
                        self.raw.to_string(),
                        "sign() requires numeric argument".to_string(),
                    )),
                }
            }
            "mod" => {
                if !matches!(self.next(), Some(ExprToken::Comma)) {
                    return Err(TraceError::InvalidWatch(
                        self.raw.to_string(),
                        "expected ',' in mod(a, b)".to_string(),
                    ));
                }
                let arg2 = self.parse_add_sub()?;
                if !matches!(self.next(), Some(ExprToken::RParen)) {
                    return Err(TraceError::InvalidWatch(
                        self.raw.to_string(),
                        "expected ')' after mod(a, b)".to_string(),
                    ));
                }
                match (arg1, arg2) {
                    (StateValue::Int(_), StateValue::Int(0)) => Err(TraceError::InvalidWatch(
                        self.raw.to_string(),
                        "mod() division by zero".to_string(),
                    )),
                    (StateValue::Int(a), StateValue::Int(b)) => Ok(StateValue::Int(a % b)),
                    (StateValue::Float(a), StateValue::Float(b)) => {
                        if b == 0.0 {
                            Err(TraceError::InvalidWatch(
                                self.raw.to_string(),
                                "mod() division by zero".to_string(),
                            ))
                        } else {
                            Ok(StateValue::Float(a % b))
                        }
                    }
                    (StateValue::Int(a), StateValue::Float(b)) => {
                        if b == 0.0 {
                            Err(TraceError::InvalidWatch(
                                self.raw.to_string(),
                                "mod() division by zero".to_string(),
                            ))
                        } else {
                            Ok(StateValue::Float((a as f64) % b))
                        }
                    }
                    (StateValue::Float(a), StateValue::Int(b)) => {
                        if b == 0 {
                            Err(TraceError::InvalidWatch(
                                self.raw.to_string(),
                                "mod() division by zero".to_string(),
                            ))
                        } else {
                            Ok(StateValue::Float(a % (b as f64)))
                        }
                    }
                    _ => Err(TraceError::InvalidWatch(
                        self.raw.to_string(),
                        "mod() requires numeric arguments".to_string(),
                    )),
                }
            }
            "to_str" => {
                if !matches!(self.next(), Some(ExprToken::RParen)) {
                    return Err(TraceError::InvalidWatch(
                        self.raw.to_string(),
                        "expected ')' after to_str(...)".to_string(),
                    ));
                }
                Ok(StateValue::String(arg1.display_string()))
            }
            "neg" => {
                if !matches!(self.next(), Some(ExprToken::RParen)) {
                    return Err(TraceError::InvalidWatch(
                        self.raw.to_string(),
                        "expected ')' after neg(...)".to_string(),
                    ));
                }
                match arg1 {
                    StateValue::Int(i) => Ok(StateValue::Int(i.saturating_neg())),
                    StateValue::Float(f) => Ok(StateValue::Float(-f)),
                    _ => Err(TraceError::InvalidWatch(
                        self.raw.to_string(),
                        "neg() requires numeric argument".to_string(),
                    )),
                }
            }
            "avg" => {
                if !matches!(self.next(), Some(ExprToken::Comma)) {
                    return Err(TraceError::InvalidWatch(
                        self.raw.to_string(),
                        "expected ',' in avg(a, b)".to_string(),
                    ));
                }
                let arg2 = self.parse_add_sub()?;
                if !matches!(self.next(), Some(ExprToken::RParen)) {
                    return Err(TraceError::InvalidWatch(
                        self.raw.to_string(),
                        "expected ')' after avg(a, b)".to_string(),
                    ));
                }
                match (arg1, arg2) {
                    (StateValue::Int(a), StateValue::Int(b)) => {
                        Ok(StateValue::Float((a as f64 + b as f64) / 2.0))
                    }
                    (StateValue::Float(a), StateValue::Float(b)) => {
                        Ok(StateValue::Float((a + b) / 2.0))
                    }
                    (StateValue::Int(a), StateValue::Float(b)) => {
                        Ok(StateValue::Float((a as f64 + b) / 2.0))
                    }
                    (StateValue::Float(a), StateValue::Int(b)) => {
                        Ok(StateValue::Float((a + b as f64) / 2.0))
                    }
                    _ => Err(TraceError::InvalidWatch(
                        self.raw.to_string(),
                        "avg() requires numeric arguments".to_string(),
                    )),
                }
            }
            "contains" | "starts_with" | "ends_with" => {
                if !matches!(self.next(), Some(ExprToken::Comma)) {
                    return Err(TraceError::InvalidWatch(
                        self.raw.to_string(),
                        format!("expected ',' in {name}(a, b)"),
                    ));
                }
                let arg2 = self.parse_add_sub()?;
                if !matches!(self.next(), Some(ExprToken::RParen)) {
                    return Err(TraceError::InvalidWatch(
                        self.raw.to_string(),
                        format!("expected ')' after {name}(a, b)"),
                    ));
                }
                let res = match (name, &arg1, &arg2) {
                    ("starts_with", a, b) => a.display_string().starts_with(&b.display_string()),
                    ("ends_with", a, b) => a.display_string().ends_with(&b.display_string()),
                    ("contains", StateValue::List(items), needle)
                    | ("contains", StateValue::Tuple(items), needle) => items.contains(needle),
                    ("contains", StateValue::Map(map), needle)
                    | ("contains", StateValue::Struct { fields: map, .. }, needle) => {
                        map.contains_key(&needle.display_string())
                    }
                    ("contains", a, b) => a.display_string().contains(&b.display_string()),
                    _ => false,
                };
                Ok(StateValue::Bool(res))
            }
            "len" => {
                if !matches!(self.next(), Some(ExprToken::RParen)) {
                    return Err(TraceError::InvalidWatch(
                        self.raw.to_string(),
                        "expected ')' after len(...)".to_string(),
                    ));
                }
                let n = match arg1 {
                    StateValue::List(v) | StateValue::Tuple(v) => v.len(),
                    StateValue::Map(m) => m.len(),
                    StateValue::String(s) => s.len(),
                    StateValue::Struct { fields, .. } => fields.len(),
                    _ => {
                        return Err(TraceError::InvalidWatch(
                            self.raw.to_string(),
                            "len() requires collection, string, or struct".to_string(),
                        ));
                    }
                };
                Ok(StateValue::Int(n as i64))
            }
            "min" | "max" => {
                if !matches!(self.next(), Some(ExprToken::Comma)) {
                    return Err(TraceError::InvalidWatch(
                        self.raw.to_string(),
                        format!("expected ',' in {name}(a, b)"),
                    ));
                }
                let arg2 = self.parse_add_sub()?;
                if !matches!(self.next(), Some(ExprToken::RParen)) {
                    return Err(TraceError::InvalidWatch(
                        self.raw.to_string(),
                        format!("expected ')' after {name}(a, b)"),
                    ));
                }
                let is_min = name == "min";
                match (arg1, arg2) {
                    (StateValue::Int(a), StateValue::Int(b)) => {
                        Ok(StateValue::Int(if is_min { a.min(b) } else { a.max(b) }))
                    }
                    (StateValue::Float(a), StateValue::Float(b)) => {
                        Ok(StateValue::Float(if is_min { a.min(b) } else { a.max(b) }))
                    }
                    (StateValue::Int(a), StateValue::Float(b)) => {
                        let af = a as f64;
                        Ok(StateValue::Float(if is_min {
                            af.min(b)
                        } else {
                            af.max(b)
                        }))
                    }
                    (StateValue::Float(a), StateValue::Int(b)) => {
                        let bf = b as f64;
                        Ok(StateValue::Float(if is_min {
                            a.min(bf)
                        } else {
                            a.max(bf)
                        }))
                    }
                    _ => Err(TraceError::InvalidWatch(
                        self.raw.to_string(),
                        format!("{name}() requires numeric arguments"),
                    )),
                }
            }
            _ => unreachable!(),
        }
    }

    fn parse_temporal_arg(&mut self) -> Result<usize, TraceError> {
        match self.next().cloned() {
            Some(ExprToken::Ident(t)) if t == "t" => {
                if matches!(self.peek(), Some(ExprToken::Minus)) {
                    self.next();
                    let offset = match self.next().cloned() {
                        Some(ExprToken::Int(k)) if k >= 0 => k as usize,
                        _ => {
                            return Err(TraceError::InvalidWatch(
                                self.raw.to_string(),
                                "expected integer offset after 't -'".to_string(),
                            ));
                        }
                    };
                    self.cursor_idx.checked_sub(offset).ok_or_else(|| {
                        TraceError::InvalidWatch(
                            self.raw.to_string(),
                            "temporal index underflow before t=0".to_string(),
                        )
                    })
                } else if matches!(self.peek(), Some(ExprToken::Plus)) {
                    self.next();
                    let offset = match self.next().cloned() {
                        Some(ExprToken::Int(k)) if k >= 0 => k as usize,
                        _ => {
                            return Err(TraceError::InvalidWatch(
                                self.raw.to_string(),
                                "expected integer offset after 't +'".to_string(),
                            ));
                        }
                    };
                    let idx = self.cursor_idx + offset;
                    if idx >= self.timeline.ticks.len() {
                        return Err(TraceError::InvalidWatch(
                            self.raw.to_string(),
                            "temporal index beyond max tick".to_string(),
                        ));
                    }
                    Ok(idx)
                } else {
                    Ok(self.cursor_idx)
                }
            }
            Some(ExprToken::Int(abs_tick)) => self
                .timeline
                .ticks
                .iter()
                .position(|tk| tk.tick == abs_tick)
                .ok_or_else(|| {
                    TraceError::InvalidWatch(
                        self.raw.to_string(),
                        format!("tick t={abs_tick} not found"),
                    )
                }),
            _ => Err(TraceError::InvalidWatch(
                self.raw.to_string(),
                "expected temporal index (t, t - k, t + k, or integer)".to_string(),
            )),
        }
    }

    fn lookup_at_idx(&self, path: &str, idx: usize) -> Result<StateValue, TraceError> {
        let tick = self.timeline.ticks.get(idx).ok_or_else(|| {
            TraceError::InvalidWatch(self.raw.to_string(), "tick index out of bounds".to_string())
        })?;
        resolve_value_path(&tick.values, path).ok_or_else(|| {
            TraceError::InvalidWatch(
                self.raw.to_string(),
                format!("undefined state path '{path}'"),
            )
        })
    }
}

fn apply_arith(
    lhs: StateValue,
    rhs: StateValue,
    op: char,
    raw: &str,
) -> Result<StateValue, TraceError> {
    match (lhs, rhs) {
        (StateValue::Int(a), StateValue::Int(b)) => match op {
            '+' => Ok(StateValue::Int(a.saturating_add(b))),
            '-' => Ok(StateValue::Int(a.saturating_sub(b))),
            '*' => Ok(StateValue::Int(a.saturating_mul(b))),
            '/' => {
                if b == 0 {
                    Err(TraceError::InvalidWatch(
                        raw.to_string(),
                        "division by zero".to_string(),
                    ))
                } else {
                    Ok(StateValue::Int(a / b))
                }
            }
            _ => unreachable!(),
        },
        (StateValue::Float(a), StateValue::Float(b)) => apply_float_arith(a, b, op, raw),
        (StateValue::Int(a), StateValue::Float(b)) => apply_float_arith(a as f64, b, op, raw),
        (StateValue::Float(a), StateValue::Int(b)) => apply_float_arith(a, b as f64, op, raw),
        _ => Err(TraceError::InvalidWatch(
            raw.to_string(),
            format!("arithmetic operator '{op}' requires numeric operands"),
        )),
    }
}

fn apply_float_arith(a: f64, b: f64, op: char, raw: &str) -> Result<StateValue, TraceError> {
    match op {
        '+' => Ok(StateValue::Float(a + b)),
        '-' => Ok(StateValue::Float(a - b)),
        '*' => Ok(StateValue::Float(a * b)),
        '/' => {
            if b == 0.0 {
                Err(TraceError::InvalidWatch(
                    raw.to_string(),
                    "division by zero".to_string(),
                ))
            } else {
                Ok(StateValue::Float(a / b))
            }
        }
        _ => unreachable!(),
    }
}
