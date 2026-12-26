use crate::causality::ViolationReport;
use crate::merkle::VerificationReport;
use crate::query::QueryResult;
use serde_json::{json, Value};
use std::fmt::Write;

/// Output report format for CI/compliance commands (`verify`, `query`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReportFormat {
    Text,
    Json,
    Sarif,
    Junit,
}

/// Render a `VerificationReport` as SARIF v2.1.0 JSON.
pub fn verification_to_sarif(file: &str, report: &VerificationReport) -> Value {
    let results: Vec<Value> = report
        .mismatches
        .iter()
        .map(|m| {
            json!({
                "ruleId": "VYL-VERIFY-001",
                "level": "error",
                "message": {
                    "text": format!(
                        "Integrity mismatch ({:?}) in timeline #{:02} at t={}: expected {}, computed {}",
                        m.kind, m.timeline_id, m.tick, m.expected, m.computed
                    )
                },
                "locations": [{
                    "physicalLocation": {
                        "artifactLocation": { "uri": file },
                        "region": { "startLine": (m.tick.max(0) + 1) }
                    }
                }]
            })
        })
        .collect();

    json!({
        "$schema": "https://raw.githubusercontent.com/oasis-tcs/sarif-spec/master/Schemata/sarif-schema-2.1.0.json",
        "version": "2.1.0",
        "runs": [{
            "tool": {
                "driver": {
                    "name": "veyl-trace",
                    "version": env!("CARGO_PKG_VERSION"),
                    "rules": [{
                        "id": "VYL-VERIFY-001",
                        "name": "MerkleIntegrityCheck",
                        "shortDescription": { "text": "BLAKE3 Merkle root and schema integrity check" }
                    }]
                }
            },
            "properties": {
                "verifiedTicks": report.verified_ticks,
                "totalTicks": report.total_ticks,
                "schemaVersion": report.schema_version,
                "valid": report.valid
            },
            "results": results
        }]
    })
}

/// Render a `ViolationReport` as SARIF v2.1.0 JSON (`VYL-CAUSAL-001`).
pub fn violation_to_sarif(file: &str, report: &ViolationReport) -> Value {
    let level = if report.witness.is_some() {
        "error"
    } else {
        "note"
    };
    let constraint_name = report
        .witness
        .as_ref()
        .map(|w| w.constraint_name.as_str())
        .unwrap_or("none");

    json!({
        "$schema": "https://raw.githubusercontent.com/oasis-tcs/sarif-spec/master/Schemata/sarif-schema-2.1.0.json",
        "version": "2.1.0",
        "runs": [{
            "tool": {
                "driver": {
                    "name": "veyl-trace",
                    "version": env!("CARGO_PKG_VERSION"),
                    "rules": [{
                        "id": "VYL-CAUSAL-001",
                        "name": "ConstraintCausalityExplain",
                        "shortDescription": { "text": "Temporal causality and constraint violation analysis" }
                    }]
                }
            },
            "properties": {
                "timeline_id": report.timeline_id,
                "tick": report.tick,
                "slice_steps": report.slice.steps.len(),
                "constraint_name": constraint_name
            },
            "results": [{
                "ruleId": "VYL-CAUSAL-001",
                "level": level,
                "message": { "text": report.summary },
                "locations": [{
                    "physicalLocation": {
                        "artifactLocation": { "uri": file },
                        "region": { "startLine": (report.tick.max(0) + 1) }
                    }
                }]
            }]
        }]
    })
}

/// Render a `QueryResult` as SARIF v2.1.0 JSON.
pub fn query_to_sarif(file: &str, result: &QueryResult) -> Value {
    let results: Vec<Value> = result
        .hits
        .iter()
        .map(|h| {
            let level = if h.marker == "✕" { "warning" } else { "note" };
            json!({
                "ruleId": "VYL-QUERY-001",
                "level": level,
                "message": {
                    "text": format!(
                        "{} timeline #{:02} t={}: {}",
                        h.marker, h.timeline_id, h.tick, h.summary
                    )
                },
                "locations": [{
                    "physicalLocation": {
                        "artifactLocation": { "uri": file },
                        "region": { "startLine": (h.tick.max(0) + 1) }
                    }
                }]
            })
        })
        .collect();

    json!({
        "$schema": "https://raw.githubusercontent.com/oasis-tcs/sarif-spec/master/Schemata/sarif-schema-2.1.0.json",
        "version": "2.1.0",
        "runs": [{
            "tool": {
                "driver": {
                    "name": "veyl-trace",
                    "version": env!("CARGO_PKG_VERSION"),
                    "rules": [{
                        "id": "VYL-QUERY-001",
                        "name": "TemporalQueryHit",
                        "shortDescription": { "text": "Veyll Trace temporal query match" }
                    }]
                }
            },
            "properties": {
                "query": result.query,
                "hitCount": result.count
            },
            "results": results
        }]
    })
}

/// Render a `VerificationReport` as JUnit XML.
pub fn verification_to_junit(file: &str, report: &VerificationReport) -> String {
    let failures = report.mismatches.len();
    let tests = if failures == 0 { 1 } else { failures };
    let mut out = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    let _ = writeln!(
        out,
        "<testsuites>\n  <testsuite name=\"veyl-trace.verify\" tests=\"{tests}\" failures=\"{failures}\">\n    <properties>\n      <property name=\"verified_ticks\" value=\"{}\" />\n      <property name=\"total_ticks\" value=\"{}\" />\n      <property name=\"schema_version\" value=\"{}\" />\n    </properties>",
        report.verified_ticks,
        report.total_ticks,
        xml_escape(&report.schema_version)
    );
    if report.mismatches.is_empty() {
        let _ = writeln!(
            out,
            "    <testcase classname=\"veyl-trace.verify\" name=\"{}\" />",
            xml_escape(file)
        );
    } else {
        for m in &report.mismatches {
            let name = format!("{}#tl{:02}@t={}", xml_escape(file), m.timeline_id, m.tick);
            let msg = format!(
                "{:?}: expected {}, computed {}",
                m.kind, m.expected, m.computed
            );
            let _ = writeln!(
                out,
                "    <testcase classname=\"veyl-trace.verify\" name=\"{name}\">\n      <failure message=\"{}\">{}</failure>\n    </testcase>",
                xml_escape(&msg),
                xml_escape(&msg)
            );
        }
    }
    out.push_str("  </testsuite>\n</testsuites>\n");
    out
}

/// Render a `QueryResult` as JUnit XML.
pub fn query_to_junit(file: &str, result: &QueryResult) -> String {
    let tests = result.hits.len().max(1);
    let mut out = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    let _ = writeln!(
        out,
        "<testsuites>\n  <testsuite name=\"veyl-trace.query\" tests=\"{tests}\" failures=\"0\">\n    <properties>\n      <property name=\"query\" value=\"{}\" />\n      <property name=\"hit_count\" value=\"{}\" />\n    </properties>",
        xml_escape(&result.query),
        result.count
    );
    if result.hits.is_empty() {
        let _ = writeln!(
            out,
            "    <testcase classname=\"veyl-trace.query\" name=\"{}\" />",
            xml_escape(&format!("{}: {}", file, result.query))
        );
    } else {
        for h in &result.hits {
            let name = format!(
                "{}#tl{:02}@t={} ({})",
                xml_escape(file),
                h.timeline_id,
                h.tick,
                xml_escape(&h.summary)
            );
            let _ = writeln!(
                out,
                "    <testcase classname=\"veyl-trace.query\" name=\"{name}\" />"
            );
        }
    }
    out.push_str("  </testsuite>\n</testsuites>\n");
    out
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}
