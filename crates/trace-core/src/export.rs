use crate::cursor::compute_deltas;
use crate::model::VylTrace;
use crate::ndjson::TraceStreamEvent;
use std::collections::BTreeSet;
use std::fmt::Write;

/// Supported export formats for `veyl-trace export`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportFormat {
    Dot,
    Mermaid,
    Ndjson,
    Csv,
    Markdown,
    JsonDiff,
}

/// Export a `VylTrace` deterministically in the requested format.
pub fn export_trace(trace: &VylTrace, format: ExportFormat) -> String {
    match format {
        ExportFormat::Dot => export_dot(trace),
        ExportFormat::Mermaid => export_mermaid(trace),
        ExportFormat::Ndjson => export_ndjson(trace),
        ExportFormat::Csv => export_csv(trace),
        ExportFormat::Markdown => export_markdown(trace),
        ExportFormat::JsonDiff => export_json_diff(trace),
    }
}

fn export_dot(trace: &VylTrace) -> String {
    let mut out = String::from(
        "digraph veyl_trace {\n  rankdir=LR;\n  node [shape=box, fontname=\"JetBrains Mono\"];\n",
    );
    for tl in &trace.timelines {
        for (idx, tk) in tl.ticks.iter().enumerate() {
            let short = short_hash(&tk.root_hash);
            let _ = writeln!(
                out,
                "  \"tl{}_t{}\" [label=\"#{:02} t={}\\n● {short}\"];",
                tl.id, tk.tick, tl.id, tk.tick
            );
            if idx > 0 {
                let prev = &tl.ticks[idx - 1];
                let _ = writeln!(
                    out,
                    "  \"tl{}_t{}\" -> \"tl{}_t{}\";",
                    tl.id, prev.tick, tl.id, tk.tick
                );
            }
        }
    }
    for c in &trace.converged {
        let _ = writeln!(
            out,
            "  \"tl{}_t{}\" -> \"tl{}_t{}\" [style=dashed, label=\"▲ converge\"];",
            c.from, c.at_tick, c.into, c.at_tick
        );
    }
    for p in &trace.pruned {
        let _ = writeln!(
            out,
            "  \"pruned_{}_t{}\" [label=\"✕ #{:02} t={}\\n{}: {}\", color=\"#F45B69\"];",
            p.timeline_id,
            p.violation_tick,
            p.timeline_id,
            p.violation_tick,
            p.constraint_name,
            p.violation_value
        );
    }
    out.push_str("}\n");
    out
}

fn export_mermaid(trace: &VylTrace) -> String {
    let mut out = String::from("flowchart LR\n");
    for tl in &trace.timelines {
        for (idx, tk) in tl.ticks.iter().enumerate() {
            let short = short_hash(&tk.root_hash);
            let _ = writeln!(
                out,
                "    tl{}_t{}[\"● #{:02} t={} ({short})\"]",
                tl.id, tk.tick, tl.id, tk.tick
            );
            if idx > 0 {
                let prev = &tl.ticks[idx - 1];
                let _ = writeln!(
                    out,
                    "    tl{}_t{} --> tl{}_t{}",
                    tl.id, prev.tick, tl.id, tk.tick
                );
            }
        }
    }
    for c in &trace.converged {
        let _ = writeln!(
            out,
            "    tl{}_t{} -. \"▲ converge\" .-> tl{}_t{}",
            c.from, c.at_tick, c.into, c.at_tick
        );
    }
    for p in &trace.pruned {
        let _ = writeln!(
            out,
            "    pruned_{}_t{}[\"✕ #{:02} t={} ({}: {})\"]",
            p.timeline_id,
            p.violation_tick,
            p.timeline_id,
            p.violation_tick,
            p.constraint_name,
            p.violation_value
        );
    }
    out
}

fn export_ndjson(trace: &VylTrace) -> String {
    let mut lines = Vec::new();
    if let Some(first) = trace.timelines.first() {
        let start = TraceStreamEvent::SessionStarted {
            timeline_id: first.id,
            max_tick: first.max_tick,
            valid_timelines: trace.timelines.len(),
            pruned_timelines: trace.pruned.len(),
        };
        if let Ok(s) = serde_json::to_string(&start) {
            lines.push(s);
        }
    }
    for tl in &trace.timelines {
        for (idx, tk) in tl.ticks.iter().enumerate() {
            let entered = TraceStreamEvent::TickEntered {
                timeline_id: tl.id,
                tick: tk.tick,
                state_hash: tk.root_hash.clone(),
                states: tk.values.clone(),
            };
            if let Ok(s) = serde_json::to_string(&entered) {
                lines.push(s);
            }
            if idx > 0 {
                let prev = &tl.ticks[idx - 1];
                let diff = TraceStreamEvent::StepDiff {
                    timeline_id: tl.id,
                    from_tick: prev.tick,
                    to_tick: tk.tick,
                    direction: "forward".to_string(),
                    changes: compute_deltas(&prev.values, &tk.values),
                };
                if let Ok(s) = serde_json::to_string(&diff) {
                    lines.push(s);
                }
            }
        }
    }
    for p in &trace.pruned {
        let evt = TraceStreamEvent::ConstraintPruned {
            timeline_id: p.timeline_id,
            tick: p.violation_tick,
            constraint_name: p.constraint_name.clone(),
            value: p.violation_value.clone(),
        };
        if let Ok(s) = serde_json::to_string(&evt) {
            lines.push(s);
        }
    }
    for c in &trace.converged {
        let evt = TraceStreamEvent::TimelineConverged {
            from_timeline: c.from,
            into_timeline: c.into,
            at_tick: c.at_tick,
            state_hash: c.state_hash.clone(),
        };
        if let Ok(s) = serde_json::to_string(&evt) {
            lines.push(s);
        }
    }
    let ended = TraceStreamEvent::SessionEnded {
        valid_timelines: trace.timelines.len(),
        pruned_timelines: trace.pruned.len(),
    };
    if let Ok(s) = serde_json::to_string(&ended) {
        lines.push(s);
    }
    lines.join("\n")
}

fn export_csv(trace: &VylTrace) -> String {
    let mut keys = BTreeSet::new();
    for tl in &trace.timelines {
        for tk in &tl.ticks {
            for k in tk.values.keys() {
                keys.insert(k.clone());
            }
        }
    }
    let ordered_keys: Vec<String> = keys.into_iter().collect();
    let mut out = String::from("timeline_id,tick,root_hash");
    for k in &ordered_keys {
        out.push(',');
        out.push_str(&csv_escape(k));
    }
    out.push('\n');

    for tl in &trace.timelines {
        for tk in &tl.ticks {
            let _ = write!(out, "{},{},{}", tl.id, tk.tick, csv_escape(&tk.root_hash));
            for k in &ordered_keys {
                out.push(',');
                if let Some(v) = tk.values.get(k) {
                    out.push_str(&csv_escape(&v.display_string()));
                }
            }
            out.push('\n');
        }
    }
    out
}

fn csv_escape(s: &str) -> String {
    if s.contains(',') || s.contains('"') || s.contains('\n') {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

fn short_hash(hash: &str) -> String {
    if hash.len() > 12 {
        format!("{}..{}", &hash[..6], &hash[hash.len() - 4..])
    } else {
        hash.to_string()
    }
}

fn export_markdown(trace: &VylTrace) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "# Veyll Trace Summary — `{}`\n", trace.source_file);
    let _ = writeln!(
        out,
        "- **Schema:** `{}` (`{}`)\n- **Timelines:** {} surviving, {} pruned, {} converged\n",
        trace.schema_version,
        trace.canonical_float_mode,
        trace.timelines.len(),
        trace.pruned.len(),
        trace.converged.len()
    );
    out.push_str("| Timeline | Tick | Status | State Hash | Values |\n| :--- | :---: | :--- | :--- | :--- |\n");
    for tl in &trace.timelines {
        for tk in &tl.ticks {
            let vals = tk
                .values
                .iter()
                .map(|(k, v)| format!("`{k}={v}`"))
                .collect::<Vec<_>>()
                .join(", ");
            let _ = writeln!(
                out,
                "| `#{:02}` | `{}` | ● Active | `{}` | {} |",
                tl.id,
                tk.tick,
                short_hash(&tk.root_hash),
                vals
            );
        }
    }
    for p in &trace.pruned {
        let _ = writeln!(
            out,
            "| `#{:02}` | `{}` | ✕ Pruned (`{}`) | `—` | `{}` |",
            p.timeline_id, p.violation_tick, p.constraint_name, p.violation_value
        );
    }
    for c in &trace.converged {
        let _ = writeln!(
            out,
            "| `#{:02}` | `{}` | ▲ Converged → `#{:02}` | `{}` | — |",
            c.from,
            c.at_tick,
            c.into,
            short_hash(&c.state_hash)
        );
    }
    out
}

fn export_json_diff(trace: &VylTrace) -> String {
    let mut lines = Vec::new();
    for tl in &trace.timelines {
        for idx in 1..tl.ticks.len() {
            let prev = &tl.ticks[idx - 1];
            let curr = &tl.ticks[idx];
            let deltas = compute_deltas(&prev.values, &curr.values);
            if let Ok(line) = serde_json::to_string(&serde_json::json!({
                "timeline_id": tl.id,
                "from_tick": prev.tick,
                "to_tick": curr.tick,
                "root_hash": curr.root_hash,
                "deltas": deltas,
            })) {
                lines.push(line);
            }
        }
    }
    lines.join("\n")
}
