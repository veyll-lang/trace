#![forbid(unsafe_code)]

pub mod audit;
pub mod breakpoint;
pub mod causality;
pub mod ci_report;
pub mod cursor;
pub mod diff;
pub mod error;
pub mod export;
pub mod indexed;
pub mod merkle;
pub mod model;
pub mod ndjson;
pub mod query;
pub mod watch;

pub use audit::{
    create_audit_receipt, create_proof_attestation, verify_audit_receipt, verify_proof_attestation,
    verify_proof_directory, AuditReceipt, BatchProofReport, ProofAttestation,
    ProofVerificationResult,
};
pub use breakpoint::{eval_cmp, parse_breakpoint, parse_labeled_breakpoint, Breakpoint, CmpOp};
pub use causality::{
    backward_temporal_slice, evaluate_what_if, explain_all_pruned, explain_violation,
    extract_counterexample_witness, minimal_divergence_analysis, parse_what_if_spec,
    CounterexampleWitness, DivergenceExplanation, ParameterBounds, SliceStep, TemporalSlice,
    ViolationReport, WhatIfMutation, WhatIfResult, WhatIfTick,
};
pub use ci_report::{
    query_to_junit, query_to_sarif, verification_to_junit, verification_to_sarif,
    violation_to_sarif, ReportFormat,
};
pub use cursor::{
    compute_deltas, CursorMove, StateDelta, TimelineStatus, TimelineSummary, TraceCursor,
};
pub use diff::{
    diff_timelines, diff_traces, diff_traces_with_options, format_unified_diff, DiffOptions,
    DivergingTick, TraceDiffReport,
};
pub use error::TraceError;
pub use export::{export_trace, ExportFormat};
pub use indexed::{
    CheckpointRecord, IndexedTraceReader, TraceIndex, TraceIndexHeader, INDEX_MAGIC, INDEX_VERSION,
};
pub use merkle::{
    canonical_f64_bits, hash_state_value, prove_tick_key, verify_key_proof, verify_trace,
    verify_trace_strict, IntegrityMismatch, MerkleProof, MerkleTree, MismatchKind,
    VerificationReport,
};
pub use model::{
    hash_str_matches, StateHash, StateValue, TraceBranchEvent, TraceConverged, TracePruned,
    TraceTick, TraceTimeline, VylTrace, CANONICAL_FLOAT_MODE, VYLTRACE_SCHEMA_VERSION,
};
pub use ndjson::{NdjsonIngestor, RetentionPolicy, TraceStreamEvent};
pub use query::{execute_query, QueryHit, QueryResult};
pub use watch::{eval_watch_display, eval_watch_expr, resolve_value_path};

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

    #[test]
    fn test_v020_watch_expressions_and_nested_paths() {
        let mut meta = BTreeMap::new();
        meta.insert(
            "tag".to_string(),
            StateValue::String("escrow-v2".to_string()),
        );
        let mut fields = BTreeMap::new();
        fields.insert("Balance".to_string(), StateValue::Int(450));
        fields.insert("Meta".to_string(), StateValue::Map(meta));

        let mut vals0 = BTreeMap::new();
        vals0.insert(
            "Account".to_string(),
            StateValue::Struct {
                name: "Account".to_string(),
                fields: fields.clone(),
            },
        );
        vals0.insert(
            "Queue".to_string(),
            StateValue::List(vec![StateValue::Int(10), StateValue::Int(25)]),
        );

        let mut fields1 = fields;
        fields1.insert("Balance".to_string(), StateValue::Int(300));
        let mut vals1 = BTreeMap::new();
        vals1.insert(
            "Account".to_string(),
            StateValue::Struct {
                name: "Account".to_string(),
                fields: fields1,
            },
        );
        vals1.insert(
            "Queue".to_string(),
            StateValue::List(vec![StateValue::Int(25), StateValue::Int(40)]),
        );

        let tl = TraceTimeline {
            id: 1,
            max_tick: 1,
            final_hash: "0x00".to_string(),
            ticks: vec![
                TraceTick {
                    tick: 0,
                    root_hash: "0xaa".to_string(),
                    values: vals0,
                    branch_event: None,
                },
                TraceTick {
                    tick: 1,
                    root_hash: "0xbb".to_string(),
                    values: vals1,
                    branch_event: None,
                },
            ],
        };

        assert_eq!(
            eval_watch_expr(&tl, 1, "Account.Balance").unwrap(),
            StateValue::Int(300)
        );
        assert_eq!(
            eval_watch_expr(&tl, 1, "Account.Meta[\"tag\"]").unwrap(),
            StateValue::String("escrow-v2".to_string())
        );
        assert_eq!(
            eval_watch_expr(&tl, 1, "Queue[0] + Queue[1]").unwrap(),
            StateValue::Int(65)
        );
        assert_eq!(
            eval_watch_expr(&tl, 1, "Account.Balance(t) - Account.Balance(t - 1)").unwrap(),
            StateValue::Int(-150)
        );
        assert_eq!(
            eval_watch_expr(&tl, 1, "delta(Account.Balance)").unwrap(),
            StateValue::Int(-150)
        );
    }

    #[test]
    fn test_v020_composable_queries() {
        let trace = VylTrace::from_file(&fixture_path("ledger.vyltrace")).unwrap();

        let q_and = execute_query(&trace, "where Balance < 1000 AND between t=1..3").unwrap();
        assert!(q_and.count > 0);
        assert!(q_and.hits.iter().all(|h| h.tick >= 1 && h.tick <= 3));

        let q_or = execute_query(
            &trace,
            "where (Balance == 1400 OR Balance == 200) AND NOT changed(NonExistent)",
        )
        .unwrap();
        assert!(q_or.count > 0);

        let q_changed = execute_query(&trace, "where changed(Balance) select Balance").unwrap();
        assert!(q_changed.count > 0);
        assert!(q_changed.hits.iter().all(|h| h.values.len() == 1));

        let q_regex = execute_query(&trace, "where Balance =~ /^1[04]00$/").unwrap();
        assert!(q_regex.count > 0);
    }

    #[test]
    fn test_v020_cross_timeline_diff_and_ci_reports() {
        let trace = VylTrace::from_file(&fixture_path("ledger.vyltrace")).unwrap();
        let tl_ids: Vec<u64> = trace.timelines.iter().map(|t| t.id).collect();
        assert!(tl_ids.len() >= 2);

        let diff = diff_timelines(
            &trace,
            tl_ids[0],
            tl_ids[2],
            DiffOptions {
                structural_only: true,
                ignore_metadata: true,
                all_ticks: true,
                ..Default::default()
            },
        )
        .unwrap();
        assert!(!diff.identical);
        assert!(!diff.diverging_ticks.is_empty());

        let report = verify_trace(&trace);
        let sarif = verification_to_sarif("fixtures/ledger.vyltrace", &report);
        assert_eq!(sarif["version"], "2.1.0");
        assert_eq!(sarif["runs"][0]["tool"]["driver"]["name"], "veyl-trace");

        let junit = verification_to_junit("fixtures/ledger.vyltrace", &report);
        assert!(junit.contains("<testsuite name=\"veyl-trace.verify\""));
        assert!(junit.contains("failures=\"0\""));

        let q = execute_query(&trace, "pruned where constraint == NonNeg").unwrap();
        let q_sarif = query_to_sarif("fixtures/ledger.vyltrace", &q);
        assert!(!q_sarif["runs"][0]["results"].as_array().unwrap().is_empty());
        let q_junit = query_to_junit("fixtures/ledger.vyltrace", &q);
        assert!(q_junit.contains("<testsuite name=\"veyl-trace.query\""));
    }

    #[test]
    fn test_patch_batches_watch_query_cursor_strict_proof_and_adversarial() {
        for name in [
            "ledger.vyltrace",
            "consensus.vyltrace",
            "pendulum.vyltrace",
            "escrow.vyltrace",
            "vault.vyltrace",
            "orderbook.vyltrace",
            "protocol_fsm.vyltrace",
            "verified_escrow.vyltrace",
        ] {
            let trace = VylTrace::from_file(&fixture_path(name)).unwrap();
            assert!(verify_trace_strict(&trace).valid);
        }

        let trace = VylTrace::from_file(&fixture_path("ledger.vyltrace")).unwrap();
        let tl = &trace.timelines[2];
        assert_eq!(
            eval_watch_expr(tl, 3, "abs(Balance(t) - Balance(t - 1))").unwrap(),
            StateValue::Int(1200)
        );
        assert_eq!(
            eval_watch_expr(tl, 3, "min(Balance, 500)").unwrap(),
            StateValue::Int(200)
        );
        assert_eq!(
            eval_watch_expr(tl, 3, "max(Balance, 500)").unwrap(),
            StateValue::Int(500)
        );
        assert_eq!(
            eval_watch_expr(tl, 3, "delta(Balance, 2)").unwrap(),
            StateValue::Int(-800)
        );

        let mut enum_map = BTreeMap::new();
        enum_map.insert(
            "Status".to_string(),
            StateValue::Enum {
                enum_name: "State".to_string(),
                variant: "Locked".to_string(),
                payload: vec![StateValue::Int(42)],
            },
        );
        assert_eq!(
            resolve_value_path(&enum_map, "Status.variant"),
            Some(StateValue::String("Locked".to_string()))
        );
        assert_eq!(
            resolve_value_path(&enum_map, "Status[0]"),
            Some(StateValue::Int(42))
        );

        let q_in = execute_query(
            &trace,
            "where Balance in [200, 1400] order by tick desc limit 2",
        )
        .unwrap();
        assert_eq!(q_in.count, 2);
        assert!(q_in.hits[0].tick >= q_in.hits[1].tick);

        let q_str = execute_query(&trace, "where Balance starts_with \"14\"").unwrap();
        assert!(q_str.count > 0);

        let mut cursor = TraceCursor::new(trace.clone()).unwrap();
        let mv_next = cursor.goto_next_change("Balance").unwrap();
        assert!(mv_next.to_tick > 0);
        assert!(cursor.goto_prev_change("Balance").is_none() || cursor.current_tick() >= 0);

        let proof = prove_tick_key(&trace, tl.id, 0, "Balance").unwrap();
        let root = MerkleTree::from_values(&tl.ticks[0].values).root_hash();
        assert!(proof.verify(root, "Balance", &tl.ticks[0].values["Balance"]));

        let md = export_trace(&trace, ExportFormat::Markdown);
        assert!(md.contains("# Veyll Trace Summary"));

        // Adversarial no-panic checks
        for bad in [
            "",
            "(((",
            "where ",
            "where ???",
            "where Balance =~ /[unclosed/",
        ] {
            let _ = parse_breakpoint(bad);
            let _ = eval_watch_expr(tl, 0, bad);
            let _ = execute_query(&trace, bad);
        }
        let mut ing = NdjsonIngestor::new();
        assert!(ing.feed_line("{not valid json").is_err());
    }

    #[test]
    fn test_v030_zstd_roundtrip_preserves_merkle_integrity() {
        let trace = VylTrace::from_file(&fixture_path("ledger.vyltrace")).unwrap();
        let tmp = std::env::temp_dir().join("veyl_trace_roundtrip_test.vyltrace.zst");
        trace.save_file(&tmp, 3).unwrap();

        let reloaded = VylTrace::from_file(&tmp).unwrap();
        let _ = std::fs::remove_file(&tmp);

        assert_eq!(trace, reloaded);
        assert!(verify_trace_strict(&reloaded).valid);
    }

    #[test]
    fn test_v030_checkpoint_index_and_lazy_reader() {
        let trace_path = fixture_path("ledger.vyltrace");
        let full = VylTrace::from_file(&trace_path).unwrap();

        let idx = TraceIndex::build_from_file(&trace_path).unwrap();
        assert_eq!(idx.header.timeline_count as usize, full.timelines.len());

        let idx_path = std::env::temp_dir().join("veyl_trace_test.vyltrace.idx");
        idx.write_to_file(&idx_path).unwrap();

        let mut reader = IndexedTraceReader::open(&trace_path, &idx_path).unwrap();
        for tl in &full.timelines {
            for tk in &tl.ticks {
                let lazy_tk = reader.get_tick(tl.id, tk.tick).unwrap();
                assert_eq!(&lazy_tk, tk);
            }
        }
        let _ = std::fs::remove_file(&idx_path);
    }

    #[test]
    fn test_v030_indexed_5000_ticks_random_access() {
        let mut ticks = Vec::with_capacity(5000);
        for t in 0..5000i64 {
            let mut values = BTreeMap::new();
            values.insert("Counter".to_string(), StateValue::Int(t * 3));
            ticks.push(TraceTick {
                tick: t,
                root_hash: "0x00".to_string(),
                values,
                branch_event: None,
            });
        }
        let big = VylTrace {
            schema_version: VYLTRACE_SCHEMA_VERSION.to_string(),
            source_file: "big.vyl".to_string(),
            canonical_float_mode: CANONICAL_FLOAT_MODE.to_string(),
            timelines: vec![TraceTimeline {
                id: 1,
                max_tick: 4999,
                final_hash: "0x00".to_string(),
                ticks,
            }],
            pruned: vec![],
            converged: vec![],
        };
        let trace_path = std::env::temp_dir().join("veyl_trace_5000.vyltrace");
        let idx_path = std::env::temp_dir().join("veyl_trace_5000.vyltrace.idx");
        big.save_file(&trace_path, 0).unwrap();

        let idx = TraceIndex::build_from_file(&trace_path).unwrap();
        assert_eq!(idx.records.len(), 5000);
        idx.write_to_file(&idx_path).unwrap();

        let mut reader = IndexedTraceReader::open(&trace_path, &idx_path).unwrap();
        let tk4321 = reader.get_tick(1, 4321).unwrap();
        assert_eq!(tk4321.values.get("Counter"), Some(&StateValue::Int(12963)));

        let _ = std::fs::remove_file(&trace_path);
        let _ = std::fs::remove_file(&idx_path);
    }

    #[test]
    fn test_v030_ring_buffer_retention_policy() {
        let full = VylTrace::from_file(&fixture_path("ledger.vyltrace")).unwrap();
        let ndjson = export_trace(&full, ExportFormat::Ndjson);

        let mut ing = NdjsonIngestor::with_retention(RetentionPolicy {
            max_ticks_per_timeline: Some(2),
        });
        for line in ndjson.lines() {
            ing.feed_line(line).unwrap();
        }
        assert!(ing.evicted_ticks() > 0);
        let snap = ing.snapshot_trace(&full.source_file);
        assert!(snap.timelines.iter().all(|tl| tl.ticks.len() <= 2));
    }

    #[test]
    fn test_v031_is_empty_clamp_round_and_progress() {
        let trace = VylTrace::from_file(&fixture_path("ledger.vyltrace")).unwrap();
        let tl = &trace.timelines[0];
        assert_eq!(
            eval_watch_expr(tl, 0, "clamp(Balance, 0, 500)").unwrap(),
            StateValue::Int(500)
        );
        assert_eq!(
            eval_watch_expr(tl, 0, "round(3.6)").unwrap(),
            StateValue::Int(4)
        );

        let q_empty = execute_query(&trace, "where is_empty(MissingKey) limit 2").unwrap();
        assert_eq!(q_empty.count, 2);

        let mut cur = TraceCursor::new(trace).unwrap();
        assert_eq!(cur.progress_pct(), 0.0);
        let _ = cur.goto_tick(cur.active_timeline().max_tick);
        assert_eq!(cur.progress_pct(), 100.0);
    }

    #[test]
    fn test_v041_watch_casts_has_key_and_labeled_breakpoints() {
        let trace = VylTrace::from_file(&fixture_path("ledger.vyltrace")).unwrap();
        let tl = &trace.timelines[0];
        assert_eq!(
            eval_watch_expr(tl, 0, "floor(3.9)").unwrap(),
            StateValue::Int(3)
        );
        assert_eq!(
            eval_watch_expr(tl, 0, "ceil(3.1)").unwrap(),
            StateValue::Int(4)
        );
        assert_eq!(
            eval_watch_expr(tl, 0, "to_float(Balance)").unwrap(),
            StateValue::Float(1000.0)
        );
        assert_eq!(
            eval_watch_expr(tl, 0, "to_int(\"42\")").unwrap(),
            StateValue::Int(42)
        );

        let q = execute_query(&trace, "where has_key(Balance) limit 1").unwrap();
        assert_eq!(q.count, 1);

        let (lbl, bp) = parse_labeled_breakpoint("[low_bal] Balance(t) < 200").unwrap();
        assert_eq!(lbl.as_deref(), Some("low_bal"));
        assert!(matches!(bp, Breakpoint::OnStateCondition { .. }));
    }

    #[test]
    fn test_v042_verify_key_proof_and_ci_properties() {
        let trace = VylTrace::from_file(&fixture_path("ledger.vyltrace")).unwrap();
        let tl_id = trace.timelines[0].id;
        let proof = prove_tick_key(&trace, tl_id, 0, "Balance").unwrap();
        assert!(verify_key_proof(&trace, tl_id, 0, "Balance", &proof).unwrap());

        let rep = verify_trace(&trace);
        let sarif = verification_to_sarif("fixtures/ledger.vyltrace", &rep);
        assert_eq!(sarif["runs"][0]["properties"]["valid"], true);
        let junit = verification_to_junit("fixtures/ledger.vyltrace", &rep);
        assert!(junit.contains("<properties>"));
    }

    #[test]
    fn test_v032_index_verify_blake3_and_unified_diff() {
        let trace_path = fixture_path("ledger.vyltrace");
        let idx = TraceIndex::build_from_file(&trace_path).unwrap();
        let idx_path = std::env::temp_dir().join("veyl_trace_v032.vyltrace.idx");
        idx.write_to_file(&idx_path).unwrap();

        let mut reader = IndexedTraceReader::open(&trace_path, &idx_path).unwrap();
        assert!(reader.verify_source_blake3().unwrap());
        let _ = std::fs::remove_file(&idx_path);

        let full = VylTrace::from_file(&trace_path).unwrap();
        let diff = diff_timelines(&full, 9, 12, DiffOptions::default()).unwrap();
        let unified = format_unified_diff(&diff);
        assert!(unified.contains("--- left"));
        assert!(unified.contains("+++ right"));
    }

    #[test]
    fn test_v034_corrupted_index_and_zstd_return_err() {
        assert!(TraceIndex::decode_bytes(b"BAD").is_err());
        assert!(TraceIndex::decode_bytes(b"VYLIDX01\x01\x00\x00\x00\x00\x00\x00\x00").is_err());
        assert!(VylTrace::from_zstd_bytes(b"not zstd bytes").is_err());
    }

    #[test]
    fn test_v051_pow_sqrt_not_empty_and_is_final() {
        let trace = VylTrace::from_file(&fixture_path("ledger.vyltrace")).unwrap();
        let tl = &trace.timelines[0];
        assert_eq!(
            eval_watch_expr(tl, 0, "pow(2, 10)").unwrap(),
            StateValue::Int(1024)
        );
        assert_eq!(
            eval_watch_expr(tl, 0, "sqrt(81)").unwrap(),
            StateValue::Float(9.0)
        );
        assert!(eval_watch_expr(tl, 0, "sqrt(-1)").is_err());

        let q = execute_query(&trace, "where not_empty(Balance) AND is_final").unwrap();
        assert_eq!(q.count, trace.timelines.len());
    }

    #[test]
    fn test_v052_json_diff_export_and_summary_line() {
        let trace = VylTrace::from_file(&fixture_path("ledger.vyltrace")).unwrap();
        let rep = verify_trace(&trace);
        assert!(rep.summary_line().starts_with("● VERIFIED"));

        let jdiff = export_trace(&trace, ExportFormat::JsonDiff);
        assert!(jdiff.contains("\"from_tick\":0"));
        assert!(jdiff.contains("\"to_tick\":1"));
    }

    #[test]
    fn test_v061_sign_mod_to_str_and_initial_branch_queries() {
        let trace = VylTrace::from_file(&fixture_path("ledger.vyltrace")).unwrap();
        let tl = &trace.timelines[0];
        assert_eq!(
            eval_watch_expr(tl, 0, "sign(-42)").unwrap(),
            StateValue::Int(-1)
        );
        assert_eq!(
            eval_watch_expr(tl, 0, "sign(0.0)").unwrap(),
            StateValue::Int(0)
        );
        assert_eq!(
            eval_watch_expr(tl, 0, "mod(17, 5)").unwrap(),
            StateValue::Int(2)
        );
        assert!(eval_watch_expr(tl, 0, "mod(10, 0)").is_err());
        assert_eq!(
            eval_watch_expr(tl, 0, "to_str(Balance)").unwrap(),
            StateValue::String("1000".to_string())
        );

        let q_init = execute_query(&trace, "where is_initial").unwrap();
        assert_eq!(q_init.count, trace.timelines.len());
        let q_branch = execute_query(&trace, "where has_branch").unwrap();
        assert!(q_branch.count > 0);
    }

    #[test]
    fn test_v062_diff_summary_line() {
        let trace = VylTrace::from_file(&fixture_path("ledger.vyltrace")).unwrap();
        let same = diff_traces(&trace, &trace);
        assert!(same.summary_line().starts_with("● IDENTICAL"));

        let left_id = trace.timelines[0].id;
        let right_id = trace.timelines[1].id;
        let diff_tls = diff_timelines(&trace, left_id, right_id, DiffOptions::default()).unwrap();
        assert!(diff_tls.summary_line().starts_with("▲ DIVERGED"));
    }

    #[test]
    fn test_v070_causality_slice_divergence_witness_and_what_if() {
        let trace = VylTrace::from_file(&fixture_path("ledger.vyltrace")).unwrap();
        let mutation = parse_what_if_spec("Balance=1500@0").unwrap();
        let report = explain_violation(
            &trace,
            8,
            None,
            None,
            Some((mutation, Some("Balance >= 0".to_string()))),
        )
        .unwrap();

        assert!(report.summary.starts_with("✕ PRUNED"));
        let witness = report.witness.as_ref().unwrap();
        assert_eq!(witness.constraint_name, "NonNeg");
        assert_eq!(witness.violation_tick, 3);
        assert!(!witness.parameter_bounds.is_empty());
        assert!(!report.slice.steps.is_empty());
        assert!(report.divergence.summary.contains("diverged"));

        let wi = report.what_if.as_ref().unwrap();
        assert!(!wi.original_satisfied);
        assert!(wi.counterfactual_satisfied);
        assert!(wi.survives);
        assert!(wi.summary.starts_with("● SURVIVES"));

        let md_a = report.to_markdown();
        let md_b = report.to_markdown();
        assert_eq!(md_a, md_b);
        assert!(md_a.contains("Counterexample Witness"));
        assert!(md_a.contains("What-If Counterfactual Re-evaluation"));
    }

    #[test]
    fn test_v071_avg_neg_and_explain_all_pruned() {
        let trace = VylTrace::from_file(&fixture_path("ledger.vyltrace")).unwrap();
        let tl = &trace.timelines[0];
        assert_eq!(
            eval_watch_expr(tl, 0, "avg(10, 20)").unwrap(),
            StateValue::Float(15.0)
        );
        assert_eq!(
            eval_watch_expr(tl, 0, "neg(Balance)").unwrap(),
            StateValue::Int(-1000)
        );

        let all = explain_all_pruned(&trace).unwrap();
        assert_eq!(all.len(), trace.pruned.len());
        assert!(all.windows(2).all(|w| w[0].timeline_id <= w[1].timeline_id));
    }

    #[test]
    fn test_v072_violation_to_sarif() {
        let trace = VylTrace::from_file(&fixture_path("ledger.vyltrace")).unwrap();
        let report = explain_violation(&trace, 8, None, None, None).unwrap();
        let sarif = violation_to_sarif("fixtures/ledger.vyltrace", &report);
        assert_eq!(sarif["version"], serde_json::json!("2.1.0"));
        assert_eq!(
            sarif["runs"][0]["results"][0]["ruleId"],
            serde_json::json!("VYL-CAUSAL-001")
        );
        assert_eq!(
            sarif["runs"][0]["results"][0]["level"],
            serde_json::json!("error")
        );
        assert_eq!(
            sarif["runs"][0]["properties"]["constraint_name"],
            serde_json::json!("NonNeg")
        );
    }

    #[test]
    fn test_v080_proof_attestation_batch_and_audit_receipt() {
        let path = fixture_path("ledger.vyltrace");
        let bytes = std::fs::read(&path).unwrap();
        let trace = VylTrace::from_file(&path).unwrap();
        let tl_id = trace.timelines[0].id;

        let mut att = create_proof_attestation(&trace, Some(&bytes), tl_id, 1, "Balance").unwrap();
        let ok_res = verify_proof_attestation(&att, Some(&trace));
        assert!(ok_res.valid);

        // Tamper value -> must fail
        att.value = StateValue::Int(999_999);
        let bad_res = verify_proof_attestation(&att, Some(&trace));
        assert!(!bad_res.valid);

        // Batch directory verification
        let dir = std::env::temp_dir().join("veyl_trace_v080_proofs_test");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let valid_att =
            create_proof_attestation(&trace, Some(&bytes), tl_id, 0, "Balance").unwrap();
        std::fs::write(
            dir.join("01_valid.vylproof"),
            serde_json::to_string_pretty(&valid_att).unwrap(),
        )
        .unwrap();
        let batch_ok = verify_proof_directory(&dir, Some(&trace)).unwrap();
        assert!(batch_ok.valid);
        assert_eq!(batch_ok.verified, 1);

        // Audit receipt
        let mut receipt = create_audit_receipt(&path).unwrap();
        assert!(receipt.valid);
        assert!(verify_audit_receipt(&receipt, Some(&path)).unwrap());
        receipt.verified_ticks = 999;
        assert!(!verify_audit_receipt(&receipt, Some(&path)).unwrap());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_v081_watch_string_helpers_and_changed_any() {
        let trace = VylTrace::from_file(&fixture_path("ledger.vyltrace")).unwrap();
        let tl = &trace.timelines[0];
        assert_eq!(
            eval_watch_expr(tl, 0, "starts_with(to_str(Balance), \"10\")").unwrap(),
            StateValue::Bool(true)
        );
        assert_eq!(
            eval_watch_expr(tl, 0, "ends_with(to_str(Balance), \"00\")").unwrap(),
            StateValue::Bool(true)
        );
        assert_eq!(
            eval_watch_expr(tl, 0, "contains(to_str(Balance), \"00\")").unwrap(),
            StateValue::Bool(true)
        );

        let q = execute_query(&trace, "where changed_any").unwrap();
        assert!(q.count > 0);
    }

    #[test]
    fn test_v082_audit_and_batch_summary_lines() {
        let path = fixture_path("ledger.vyltrace");
        let mut receipt = create_audit_receipt(&path).unwrap();
        assert!(receipt.summary_line().starts_with("● AUDIT VALID"));
        receipt.valid = false;
        assert!(receipt.summary_line().starts_with("✕ AUDIT INVALID"));

        let batch_ok = BatchProofReport {
            directory: "proofs".to_string(),
            total: 2,
            verified: 2,
            failed: 0,
            valid: true,
            results: Vec::new(),
        };
        assert_eq!(batch_ok.summary_line(), "● BATCH VERIFIED (2/2)");
        let batch_bad = BatchProofReport {
            directory: "proofs".to_string(),
            total: 2,
            verified: 1,
            failed: 1,
            valid: false,
            results: Vec::new(),
        };
        assert_eq!(batch_bad.summary_line(), "✕ BATCH FAILED (1/2)");
    }

    #[test]
    fn test_audit_receipt_crlf_lf_cross_platform_invariant() {
        let src = fixture_path("ledger.vyltrace");
        let raw = std::fs::read_to_string(&src).unwrap();
        let lf = raw.replace("\r\n", "\n");
        let crlf = lf.replace('\n', "\r\n");

        let dir = std::env::temp_dir().join("trace_audit_eol_test");
        let _ = std::fs::create_dir_all(&dir);
        let lf_path = dir.join("ledger_lf.vyltrace");
        let crlf_path = dir.join("ledger_crlf.vyltrace");
        std::fs::write(&lf_path, lf.as_bytes()).unwrap();
        std::fs::write(&crlf_path, crlf.as_bytes()).unwrap();

        let r_lf = create_audit_receipt(&lf_path).unwrap();
        let r_crlf = create_audit_receipt(&crlf_path).unwrap();

        assert_eq!(r_lf.trace_blake3, r_crlf.trace_blake3);
        assert_eq!(r_lf.receipt_hash, r_crlf.receipt_hash);
        assert!(verify_audit_receipt(&r_lf, Some(&crlf_path)).unwrap());
        assert!(verify_audit_receipt(&r_crlf, Some(&lf_path)).unwrap());

        let _ = std::fs::remove_dir_all(&dir);
    }
}
