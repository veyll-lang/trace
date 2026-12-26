//! Deterministic `.vyl` source-span mapper for DAP stack frames and constraints.

use std::collections::BTreeMap;
use std::path::Path;
use trace_core::TraceTick;

/// 1-indexed `(line, column)` location inside a `.vyl` source file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SourceSpan {
    pub line: usize,
    pub column: usize,
}

/// Deterministic index of `state`, `constraint`/`invariant`, and `branch` declarations in `.vyl` source.
#[derive(Debug, Clone, Default)]
pub struct VylSourceIndex {
    pub source_path: String,
    pub states: BTreeMap<String, SourceSpan>,
    pub constraints: BTreeMap<String, SourceSpan>,
    pub branches: BTreeMap<String, SourceSpan>,
    pub arms: BTreeMap<String, SourceSpan>,
}

impl VylSourceIndex {
    /// Parse `.vyl` source text into deterministic `SourceSpan` tables.
    pub fn parse_source(source_path: impl Into<String>, src: &str) -> Self {
        let mut index = Self {
            source_path: source_path.into(),
            ..Self::default()
        };

        for (zero_line, raw_line) in src.lines().enumerate() {
            let line_no = zero_line + 1;
            let trimmed = raw_line.trim_start();
            if trimmed.is_empty() || trimmed.starts_with("//") {
                continue;
            }
            let leading_ws = raw_line.len() - trimmed.len();
            let col_no = leading_ws + 1;

            if let Some(rest) = strip_pub_and_kw(trimmed, "state ") {
                if let Some(ident) = extract_ident(rest) {
                    index.states.entry(ident).or_insert(SourceSpan {
                        line: line_no,
                        column: col_no,
                    });
                }
            } else if let Some(rest) = strip_pub_and_kw(trimmed, "constraint ")
                .or_else(|| strip_pub_and_kw(trimmed, "invariant "))
            {
                if let Some(ident) = extract_ident(rest) {
                    index.constraints.entry(ident).or_insert(SourceSpan {
                        line: line_no,
                        column: col_no,
                    });
                }
            } else if let Some(rest) = strip_pub_and_kw(trimmed, "branch ") {
                if let Some(ident) = extract_ident(rest) {
                    index.branches.entry(ident).or_insert(SourceSpan {
                        line: line_no,
                        column: col_no,
                    });
                }
            } else if let Some((lhs, _)) = trimmed.split_once("~>") {
                if let Some(ident) = extract_ident(lhs.trim()) {
                    index.arms.entry(ident).or_insert(SourceSpan {
                        line: line_no,
                        column: col_no,
                    });
                }
            }
        }

        index
    }

    /// Load a `.vyl` source file if it exists on disk.
    pub fn from_file(path: &Path) -> Option<Self> {
        let ext = path.extension().and_then(|e| e.to_str())?;
        if !ext.eq_ignore_ascii_case("vyl") && !ext.eq_ignore_ascii_case("vyltest") {
            return None;
        }
        let content = std::fs::read_to_string(path).ok()?;
        Some(Self::parse_source(path.display().to_string(), &content))
    }

    /// Resolve the best `.vyl` source span for a given `TraceTick`.
    pub fn resolve_tick_span(
        &self,
        tick: &TraceTick,
        changed_keys: &[String],
    ) -> Option<SourceSpan> {
        if let Some(ev) = &tick.branch_event {
            if let Some(span) = self.arms.get(&ev.arm_kind) {
                return Some(*span);
            }
            if let Some(span) = self.branches.get(&ev.branch_name) {
                return Some(*span);
            }
        }
        for key in changed_keys {
            if let Some(span) = self.states.get(key) {
                return Some(*span);
            }
        }
        for key in tick.values.keys() {
            if let Some(span) = self.states.get(key) {
                return Some(*span);
            }
        }
        None
    }
}

fn strip_pub_and_kw<'a>(trimmed: &'a str, kw: &str) -> Option<&'a str> {
    let s = trimmed.strip_prefix("pub ").unwrap_or(trimmed).trim_start();
    s.strip_prefix(kw)
}

fn extract_ident(s: &str) -> Option<String> {
    let ident: String = s
        .trim_start()
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
        .collect();
    if ident.is_empty() {
        None
    } else {
        Some(ident)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use trace_core::{StateValue, TraceBranchEvent};

    #[test]
    fn test_vyl_source_index_resolution() {
        let src = r#"
state Balance(t): Int = 1000
constraint NonNeg { Balance(t) >= 0 }
branch Transfer(amt: Int) {
    Deposit ~> Balance(t + 1) = Balance(t) + amt
}
"#;
        let idx = VylSourceIndex::parse_source("ledger.vyl", src);
        assert_eq!(
            idx.states.get("Balance"),
            Some(&SourceSpan { line: 2, column: 1 })
        );
        assert_eq!(
            idx.constraints.get("NonNeg"),
            Some(&SourceSpan { line: 3, column: 1 })
        );
        assert_eq!(
            idx.branches.get("Transfer"),
            Some(&SourceSpan { line: 4, column: 1 })
        );
        assert_eq!(
            idx.arms.get("Deposit"),
            Some(&SourceSpan { line: 5, column: 5 })
        );

        let mut values = BTreeMap::new();
        values.insert("Balance".to_string(), StateValue::Int(1200));
        let tick = TraceTick {
            tick: 1,
            root_hash: "0x00".to_string(),
            values,
            branch_event: Some(TraceBranchEvent {
                branch_name: "Transfer".to_string(),
                arm_kind: "Deposit".to_string(),
            }),
        };
        assert_eq!(
            idx.resolve_tick_span(&tick, &[]),
            Some(SourceSpan { line: 5, column: 5 })
        );
    }
}
