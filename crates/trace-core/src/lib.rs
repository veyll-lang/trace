#![forbid(unsafe_code)]

pub mod breakpoint;
pub mod cursor;
pub mod diff;
pub mod error;
pub mod export;
pub mod merkle;
pub mod model;
pub mod ndjson;
pub mod query;

pub use breakpoint::{eval_cmp, parse_breakpoint, Breakpoint, CmpOp};
pub use cursor::{
    compute_deltas, CursorMove, StateDelta, TimelineStatus, TimelineSummary, TraceCursor,
};
pub use diff::{diff_traces, TraceDiffReport};
pub use error::TraceError;
pub use export::{export_trace, ExportFormat};
pub use merkle::{
    canonical_f64_bits, hash_state_value, verify_trace, IntegrityMismatch, MerkleProof, MerkleTree,
    MismatchKind, VerificationReport,
};
pub use model::{
    hash_str_matches, StateHash, StateValue, TraceBranchEvent, TraceConverged, TracePruned,
    TraceTick, TraceTimeline, VylTrace, CANONICAL_FLOAT_MODE, VYLTRACE_SCHEMA_VERSION,
};
pub use ndjson::{NdjsonIngestor, TraceStreamEvent};
pub use query::{execute_query, QueryHit, QueryResult};

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;
    use std::path::PathBuf;

    fn fixture_path(name: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("fixtures")
            .join(name)
    }

    #[test]
    fn test_verify_real_fixtures() {
        for name in ["ledger.vyltrace", "consensus.vyltrace", "pendulum.vyltrace"] {
            let trace = VylTrace::from_file(&fixture_path(name)).expect("load fixture");
            let report = verify_trace(&trace);
            assert!(
                report.valid,
                "fixture {name} failed verification: {report:?}"
            );
            assert!(report.verified_ticks > 0);
            assert_eq!(report.verified_ticks, report.total_ticks);
        }
    }

    #[test]
    fn test_tamper_detection() {
        let mut trace = VylTrace::from_file(&fixture_path("ledger.vyltrace")).unwrap();
        let tl_id = trace.timelines[0].id;
        let tick = trace.timelines[0].ticks[1].tick;
        trace.timelines[0].ticks[1]
            .values
            .insert("Balance".to_string(), StateValue::Int(999_999));

        let report = verify_trace(&trace);
        assert!(!report.valid);
        assert!(report.mismatches.iter().any(|m| {
            m.timeline_id == tl_id && m.tick == tick && m.kind == MismatchKind::TickRootHash
        }));
    }

    #[test]
    fn test_canonical_float_normalization() {
        let pos_zero = hash_state_value(&StateValue::Float(0.0));
        let neg_zero = hash_state_value(&StateValue::Float(-0.0));
        assert_eq!(pos_zero, neg_zero);

        let nan1 = hash_state_value(&StateValue::Float(f64::NAN));
        let nan2 = hash_state_value(&StateValue::Float(f64::from_bits(0x7ff0_0000_0000_0001)));
        assert_eq!(nan1, nan2);
    }

    #[test]
    fn test_cursor_bidirectional_and_breakpoints() {
        let trace = VylTrace::from_file(&fixture_path("ledger.vyltrace")).unwrap();
        let mut cursor = TraceCursor::new(trace).unwrap();
        let first_tl = cursor.current_timeline_id();
        assert_eq!(cursor.current_tick(), 0);

        let mv = cursor.step_forward().unwrap();
        assert_eq!(mv.to_tick, 1);
        assert_eq!(cursor.current_tick(), 1);

        let back = cursor.step_back().unwrap();
        assert_eq!(back.to_tick, 0);
        assert_eq!(cursor.current_tick(), 0);

        let bp = parse_breakpoint("Balance(t) < 700").unwrap();
        cursor.add_breakpoint(bp);
        let fwd = cursor.continue_forward();
        assert!(!fwd.is_empty());
        assert_eq!(cursor.current_timeline_id(), first_tl);

        let jumped = cursor.goto_tick(0).unwrap();
        assert_eq!(jumped.to_tick, 0);

        cursor.clear_breakpoints();
        cursor.add_breakpoint(parse_breakpoint("at tick 1").unwrap());
        let _ = cursor.goto_tick(3).unwrap();
        let rev = cursor.reverse_continue();
        assert_eq!(cursor.current_tick(), 1);
        assert!(rev.last().unwrap().breakpoint_hit.is_some());
    }

    #[test]
    fn test_diff_query_ndjson_and_exports() {
        let left = VylTrace::from_file(&fixture_path("ledger.vyltrace")).unwrap();
        assert!(diff_traces(&left, &left).identical);

        let mut right = left.clone();
        right.timelines[0].ticks[1]
            .values
            .insert("Balance".to_string(), StateValue::Int(42));
        let d = diff_traces(&left, &right);
        assert!(!d.identical);
        assert_eq!(d.first_diverging_timeline, Some(left.timelines[0].id));
        assert_eq!(d.first_diverging_tick, Some(1));
        assert!(!d.key_diffs.is_empty());

        let q1 = execute_query(&left, "pruned where constraint == NonNeg").unwrap();
        assert!(q1.count > 0);
        let q2 = execute_query(&left, "where Balance < 1000").unwrap();
        assert!(q2.count > 0);
        let hash_prefix = &left.timelines[0].ticks[0].root_hash[..8];
        let q3 = execute_query(&left, &format!("hash {hash_prefix}")).unwrap();
        assert!(q3.count > 0);

        let ndjson = export_trace(&left, ExportFormat::Ndjson);
        let mut ingestor = NdjsonIngestor::new();
        for line in ndjson.lines() {
            ingestor.feed_line(line).unwrap();
        }
        let rebuilt = ingestor.into_trace(&left.source_file);
        assert_eq!(rebuilt.timelines.len(), left.timelines.len());

        assert!(export_trace(&left, ExportFormat::Dot).contains("digraph veyl_trace"));
        assert!(export_trace(&left, ExportFormat::Mermaid).contains("flowchart LR"));
        assert!(export_trace(&left, ExportFormat::Csv).contains("timeline_id,tick,root_hash"));
    }

    #[test]
    fn test_legacy_schema_migration() {
        let mut trace = VylTrace {
            schema_version: "0.3".to_string(),
            source_file: "legacy.vyl".to_string(),
            canonical_float_mode: CANONICAL_FLOAT_MODE.to_string(),
            timelines: vec![TraceTimeline {
                id: 1,
                max_tick: 0,
                final_hash: MerkleTree::from_values(&BTreeMap::new())
                    .root_hash()
                    .to_string(),
                ticks: vec![TraceTick {
                    tick: 0,
                    root_hash: MerkleTree::from_values(&BTreeMap::new())
                        .root_hash()
                        .to_string(),
                    values: BTreeMap::new(),
                    branch_event: None,
                }],
            }],
            pruned: vec![],
            converged: vec![],
        };
        let report = verify_trace(&trace);
        assert!(report.valid);
        assert!(report.legacy_upgrade_hint.is_some());
        assert!(trace.migrate_to_v1());
        assert_eq!(trace.schema_version, VYLTRACE_SCHEMA_VERSION);
    }
}
