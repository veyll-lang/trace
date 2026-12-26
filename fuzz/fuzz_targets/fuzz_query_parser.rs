#![no_main]
use libfuzzer_sys::fuzz_target;
use std::collections::BTreeMap;
use trace_core::{
    execute_query, MerkleTree, StateValue, TraceTick, TraceTimeline, VylTrace,
    CANONICAL_FLOAT_MODE, VYLTRACE_SCHEMA_VERSION,
};

fuzz_target!(|data: &[u8]| {
    if let Ok(expr) = std::str::from_utf8(data) {
        let mut values = BTreeMap::new();
        values.insert("Balance".to_string(), StateValue::Int(100));
        let root_hash = MerkleTree::from_values(&values).root_hash().to_string();
        let trace = VylTrace {
            schema_version: VYLTRACE_SCHEMA_VERSION.to_string(),
            source_file: "fuzz.vyl".to_string(),
            canonical_float_mode: CANONICAL_FLOAT_MODE.to_string(),
            timelines: vec![TraceTimeline {
                id: 1,
                max_tick: 0,
                final_hash: root_hash.clone(),
                ticks: vec![TraceTick {
                    tick: 0,
                    root_hash,
                    values,
                    branch_event: None,
                }],
            }],
            pruned: Vec::new(),
            converged: Vec::new(),
        };
        let _ = execute_query(&trace, expr);
    }
});
