use criterion::{criterion_group, criterion_main, BenchmarkId, Criterion};
use std::collections::BTreeMap;
use std::hint::black_box;
use trace_core::{
    MerkleTree, StateValue, TraceCursor, TraceTick, TraceTimeline, VylTrace, CANONICAL_FLOAT_MODE,
    VYLTRACE_SCHEMA_VERSION,
};

fn build_synthetic_trace(num_ticks: i64) -> VylTrace {
    let mut ticks = Vec::with_capacity(num_ticks as usize);
    for t in 0..num_ticks {
        let mut values = BTreeMap::new();
        values.insert("Balance".to_string(), StateValue::Int(10_000 - t));
        values.insert("Nonce".to_string(), StateValue::Int(t));
        let root_hash = MerkleTree::from_values(&values).root_hash().to_string();
        ticks.push(TraceTick {
            tick: t,
            root_hash,
            values,
            branch_event: None,
        });
    }
    let final_hash = ticks
        .last()
        .map(|t| t.root_hash.clone())
        .unwrap_or_default();
    VylTrace {
        schema_version: VYLTRACE_SCHEMA_VERSION.to_string(),
        source_file: "bench.vyl".to_string(),
        canonical_float_mode: CANONICAL_FLOAT_MODE.to_string(),
        timelines: vec![TraceTimeline {
            id: 1,
            max_tick: num_ticks - 1,
            final_hash,
            ticks,
        }],
        pruned: Vec::new(),
        converged: Vec::new(),
    }
}

fn bench_cursor_and_merkle(c: &mut Criterion) {
    let mut group = c.benchmark_group("trace_core_cursor");
    for size in [200i64, 2_000i64] {
        let trace = build_synthetic_trace(size);
        let mut cur = TraceCursor::new(trace).unwrap();

        group.bench_with_input(BenchmarkId::new("step_forward", size), &size, |b, _| {
            b.iter(|| {
                if cur.step_forward().is_none() {
                    let _ = cur.goto_tick(0);
                }
                black_box(cur.current_tick());
            });
        });

        group.bench_with_input(BenchmarkId::new("step_back", size), &size, |b, _| {
            b.iter(|| {
                if cur.step_back().is_none() {
                    let _ = cur.goto_tick(size - 1);
                }
                black_box(cur.current_tick());
            });
        });

        group.bench_with_input(BenchmarkId::new("goto_tick", size), &size, |b, &n| {
            let mut t = 0i64;
            b.iter(|| {
                t = (t + 97) % n;
                let _ = cur.goto_tick(t);
                black_box(cur.current_tick());
            });
        });
    }
    group.finish();

    let mut values = BTreeMap::new();
    for i in 0..32 {
        values.insert(format!("var_{i:02}"), StateValue::Int(i * 17));
    }
    c.bench_function("merkle_tree_32_keys", |b| {
        b.iter(|| {
            let tree = MerkleTree::from_values(black_box(&values));
            black_box(tree.root_hash());
        });
    });
}

criterion_group!(benches, bench_cursor_and_merkle);
criterion_main!(benches);
