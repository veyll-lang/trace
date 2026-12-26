use serde_json::{json, Value};
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

fn bin_path() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_veyl-trace"))
}

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("fixtures")
        .join(name)
}

#[test]
fn test_cli_verify_all_fixtures_and_tamper_detection() {
    for name in ["ledger.vyltrace", "consensus.vyltrace", "pendulum.vyltrace"] {
        let out = Command::new(bin_path())
            .args(["verify", "--json"])
            .arg(fixture(name))
            .output()
            .unwrap();
        assert!(out.status.success(), "verify failed for {name}");
        let v: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(v["valid"], json!(true));
    }

    let raw = std::fs::read_to_string(fixture("ledger.vyltrace")).unwrap();
    let mut parsed: Value = serde_json::from_str(&raw).unwrap();
    parsed["timelines"][0]["ticks"][1]["values"]["Balance"]["Int"] = json!(777777);
    let tmp = std::env::temp_dir().join("veyl_trace_tampered_test.vyltrace");
    std::fs::write(&tmp, serde_json::to_string_pretty(&parsed).unwrap()).unwrap();

    let out = Command::new(bin_path())
        .args(["verify", "--json"])
        .arg(&tmp)
        .output()
        .unwrap();
    assert!(!out.status.success(), "tampered trace must exit non-zero");
    let v: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["valid"], json!(false));
    assert!(!v["mismatches"].as_array().unwrap().is_empty());
    let _ = std::fs::remove_file(tmp);
}

#[test]
fn test_cli_inspect_diff_query_and_export() {
    let inspect = Command::new(bin_path())
        .args(["inspect", "--json", "--tick", "1"])
        .arg(fixture("ledger.vyltrace"))
        .output()
        .unwrap();
    assert!(inspect.status.success());
    let iv: Value = serde_json::from_slice(&inspect.stdout).unwrap();
    assert_eq!(iv["active_tick"], json!(1));

    let diff_same = Command::new(bin_path())
        .args(["diff", "--json"])
        .arg(fixture("ledger.vyltrace"))
        .arg(fixture("ledger.vyltrace"))
        .output()
        .unwrap();
    assert!(diff_same.status.success());
    let dv: Value = serde_json::from_slice(&diff_same.stdout).unwrap();
    assert_eq!(dv["identical"], json!(true));

    let query = Command::new(bin_path())
        .args(["query", "--json", "pruned where constraint == NonNeg"])
        .arg(fixture("ledger.vyltrace"))
        .output()
        .unwrap();
    assert!(query.status.success());
    let qv: Value = serde_json::from_slice(&query.stdout).unwrap();
    assert!(qv["count"].as_u64().unwrap() > 0);

    for fmt in ["dot", "mermaid", "ndjson", "csv"] {
        let exp = Command::new(bin_path())
            .args(["export", "--format", fmt])
            .arg(fixture("ledger.vyltrace"))
            .output()
            .unwrap();
        assert!(exp.status.success(), "export {fmt} failed");
        assert!(!exp.stdout.is_empty());
    }
}

#[test]
fn test_cli_dap_stdio_session() {
    let mut child = Command::new(bin_path())
        .args(["dap", "--stdio"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();

    let frame = |v: &Value| -> String {
        let s = serde_json::to_string(&v).unwrap();
        format!("Content-Length: {}\r\n\r\n{}", s.len(), s)
    };

    {
        let stdin = child.stdin.as_mut().unwrap();
        stdin
            .write_all(
                frame(&json!({"seq":1,"type":"request","command":"initialize","arguments":{}}))
                    .as_bytes(),
            )
            .unwrap();
        stdin
            .write_all(
                frame(&json!({
                    "seq":2,
                    "type":"request",
                    "command":"launch",
                    "arguments":{"program": fixture("ledger.vyltrace").display().to_string()}
                }))
                .as_bytes(),
            )
            .unwrap();
        stdin
            .write_all(
                frame(&json!({"seq":3,"type":"request","command":"threads","arguments":{}}))
                    .as_bytes(),
            )
            .unwrap();
        stdin
            .write_all(
                frame(
                    &json!({"seq":4,"type":"request","command":"next","arguments":{"threadId":9}}),
                )
                .as_bytes(),
            )
            .unwrap();
        stdin
            .write_all(
                frame(&json!({"seq":5,"type":"request","command":"stepBack","arguments":{"threadId":9}}))
                    .as_bytes(),
            )
            .unwrap();
        stdin
            .write_all(
                frame(&json!({"seq":6,"type":"request","command":"disconnect","arguments":{}}))
                    .as_bytes(),
            )
            .unwrap();
    }

    let out = child.wait_with_output().unwrap();
    assert!(out.status.success());
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("\"supportsStepBack\":true"));
    assert!(stdout.contains("\"command\":\"stepBack\""));
}

#[test]
fn test_cli_v020_cross_timeline_diff_compound_query_and_ci_formats() {
    let diff_tl = Command::new(bin_path())
        .args([
            "diff",
            "--json",
            "--timelines",
            "9,12",
            "--structural",
            "--all-ticks",
        ])
        .arg(fixture("ledger.vyltrace"))
        .output()
        .unwrap();
    assert!(diff_tl.status.success());
    let dv: Value = serde_json::from_slice(&diff_tl.stdout).unwrap();
    assert_eq!(dv["identical"], json!(false));
    assert!(!dv["diverging_ticks"].as_array().unwrap().is_empty());

    let query = Command::new(bin_path())
        .args(["query", "--json", "where Balance < 1000 AND between t=1..3"])
        .arg(fixture("ledger.vyltrace"))
        .output()
        .unwrap();
    assert!(query.status.success());
    let qv: Value = serde_json::from_slice(&query.stdout).unwrap();
    assert!(qv["count"].as_u64().unwrap() > 0);

    let verify_sarif = Command::new(bin_path())
        .args(["verify", "--format", "sarif"])
        .arg(fixture("ledger.vyltrace"))
        .output()
        .unwrap();
    assert!(verify_sarif.status.success());
    let sv: Value = serde_json::from_slice(&verify_sarif.stdout).unwrap();
    assert_eq!(sv["version"], json!("2.1.0"));

    let verify_junit = Command::new(bin_path())
        .args(["verify", "--format", "junit"])
        .arg(fixture("ledger.vyltrace"))
        .output()
        .unwrap();
    assert!(verify_junit.status.success());
    let j_str = String::from_utf8_lossy(&verify_junit.stdout);
    assert!(j_str.contains("<testsuite name=\"veyl-trace.verify\""));

    let query_sarif = Command::new(bin_path())
        .args([
            "query",
            "--format",
            "sarif",
            "pruned where constraint == NonNeg",
        ])
        .arg(fixture("ledger.vyltrace"))
        .output()
        .unwrap();
    assert!(query_sarif.status.success());
    let qsv: Value = serde_json::from_slice(&query_sarif.stdout).unwrap();
    assert!(!qsv["runs"][0]["results"].as_array().unwrap().is_empty());
}

#[test]
fn test_cli_patch_batch_strict_diff_filters_and_markdown_determinism() {
    let strict_ok = Command::new(bin_path())
        .args(["verify", "--strict", "--json"])
        .arg(fixture("ledger.vyltrace"))
        .output()
        .unwrap();
    assert!(strict_ok.status.success());

    let diff_ignored = Command::new(bin_path())
        .args([
            "diff",
            "--json",
            "--timelines",
            "9,12",
            "--ignore-keys",
            "Balance",
        ])
        .arg(fixture("ledger.vyltrace"))
        .output()
        .unwrap();
    assert!(diff_ignored.status.success());
    let dv: Value = serde_json::from_slice(&diff_ignored.stdout).unwrap();
    assert_eq!(dv["identical"], json!(true));

    let md1 = Command::new(bin_path())
        .args(["export", "--format", "markdown"])
        .arg(fixture("ledger.vyltrace"))
        .output()
        .unwrap();
    let md2 = Command::new(bin_path())
        .args(["export", "--format", "markdown"])
        .arg(fixture("ledger.vyltrace"))
        .output()
        .unwrap();
    assert!(md1.status.success());
    assert_eq!(md1.stdout, md2.stdout);
    let md_str = String::from_utf8_lossy(&md1.stdout);
    assert!(md_str.contains("# Veyll Trace Summary"));
    assert!(md_str.contains("✕ Pruned"));
}

#[test]
fn test_cli_v040_dap_full_parity_and_editor_presets() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..");
    let vscode: Value = serde_json::from_str(
        &std::fs::read_to_string(root.join("editors/vscode/launch.json")).unwrap(),
    )
    .unwrap();
    assert!(!vscode["configurations"].as_array().unwrap().is_empty());

    let prism: Value = serde_json::from_str(
        &std::fs::read_to_string(root.join("editors/prism/trace-dap.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(prism["capabilities"]["supportsStepBack"], json!(true));

    let mut child = Command::new(bin_path())
        .args(["dap", "--stdio"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();

    let frame = |v: &Value| -> String {
        let s = serde_json::to_string(v).unwrap();
        format!("Content-Length: {}\r\n\r\n{}", s.len(), s)
    };

    {
        let stdin = child.stdin.as_mut().unwrap();
        for req in [
            json!({"seq":1,"type":"request","command":"initialize","arguments":{}}),
            json!({"seq":2,"type":"request","command":"attach","arguments":{"traceFile": fixture("ledger.vyltrace").display().to_string(),"timeline":9,"tick":1}}),
            json!({"seq":3,"type":"request","command":"dataBreakpointInfo","arguments":{"name":"Balance"}}),
            json!({"seq":4,"type":"request","command":"setDataBreakpoints","arguments":{"breakpoints":[{"dataId":"state:Balance"}]}}),
            json!({"seq":5,"type":"request","command":"completions","arguments":{"text":"del"}}),
            json!({"seq":6,"type":"request","command":"restart","arguments":{}}),
            json!({"seq":7,"type":"request","command":"continue","arguments":{"threadId":9}}),
            json!({"seq":8,"type":"request","command":"reverseContinue","arguments":{"threadId":9}}),
            json!({"seq":9,"type":"request","command":"disconnect","arguments":{}}),
        ] {
            stdin.write_all(frame(&req).as_bytes()).unwrap();
        }
    }

    let out = child.wait_with_output().unwrap();
    assert!(out.status.success());
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("\"supportsDataBreakpoints\":true"));
    assert!(stdout.contains("\"command\":\"attach\""));
    assert!(stdout.contains("\"command\":\"restart\""));
    assert!(stdout.contains("\"command\":\"reverseContinue\""));
}

#[test]
fn test_cli_v044_unified_diff_and_sarif_properties() {
    let unified = Command::new(bin_path())
        .args(["diff", "--timelines", "9,12", "--unified"])
        .arg(fixture("ledger.vyltrace"))
        .output()
        .unwrap();
    assert!(unified.status.success());
    let u_str = String::from_utf8_lossy(&unified.stdout);
    assert!(u_str.contains("--- left"));
    assert!(u_str.contains("+++ right"));

    let sarif = Command::new(bin_path())
        .args(["verify", "--format", "sarif"])
        .arg(fixture("protocol_fsm.vyltrace"))
        .output()
        .unwrap();
    assert!(sarif.status.success());
    let sv: Value = serde_json::from_slice(&sarif.stdout).unwrap();
    assert_eq!(sv["runs"][0]["properties"]["valid"], json!(true));
}

#[test]
fn test_cli_v054_json_diff_export_and_verified_escrow() {
    let ver = Command::new(bin_path())
        .args(["verify", "--strict", "--json"])
        .arg(fixture("verified_escrow.vyltrace"))
        .output()
        .unwrap();
    assert!(ver.status.success());
    let vv: Value = serde_json::from_slice(&ver.stdout).unwrap();
    assert_eq!(vv["valid"], json!(true));

    let jdiff = Command::new(bin_path())
        .args(["export", "--format", "json-diff"])
        .arg(fixture("ledger.vyltrace"))
        .output()
        .unwrap();
    assert!(jdiff.status.success());
    let out_str = String::from_utf8_lossy(&jdiff.stdout);
    assert!(out_str.contains("\"from_tick\":0"));
    assert!(out_str.contains("\"to_tick\":1"));
}

#[test]
fn test_cli_v030_compress_zst_and_indexed_seek() {
    let zst_path = std::env::temp_dir().join("veyl_trace_cli_test.vyltrace.zst");
    let comp = Command::new(bin_path())
        .args(["compress", "-o"])
        .arg(&zst_path)
        .arg(fixture("ledger.vyltrace"))
        .output()
        .unwrap();
    assert!(comp.status.success());

    let ver_zst = Command::new(bin_path())
        .args(["verify", "--strict", "--json"])
        .arg(&zst_path)
        .output()
        .unwrap();
    assert!(ver_zst.status.success());
    let vz: Value = serde_json::from_slice(&ver_zst.stdout).unwrap();
    assert_eq!(vz["valid"], json!(true));
    let _ = std::fs::remove_file(&zst_path);

    let idx_path = std::env::temp_dir().join("veyl_trace_cli_test.vyltrace.idx");
    let idx_out = Command::new(bin_path())
        .args(["index", "--json", "-o"])
        .arg(&idx_path)
        .arg(fixture("ledger.vyltrace"))
        .output()
        .unwrap();
    assert!(idx_out.status.success());
    let iv: Value = serde_json::from_slice(&idx_out.stdout).unwrap();
    assert!(iv["ticks"].as_u64().unwrap() > 0);

    let insp = Command::new(bin_path())
        .args([
            "inspect",
            "--indexed",
            "--timeline",
            "9",
            "--tick",
            "1",
            "--json",
        ])
        .arg(fixture("ledger.vyltrace"))
        .output()
        .unwrap();
    assert!(insp.status.success());
    let insp_v: Value = serde_json::from_slice(&insp.stdout).unwrap();
    assert_eq!(insp_v["indexed"], json!(true));
    assert_eq!(insp_v["active_tick"], json!(1));
    let _ = std::fs::remove_file(&idx_path);
}

#[test]
fn test_cli_v060_html_export_offline_and_deterministic() {
    let out_a = Command::new(bin_path())
        .args(["export", "--format", "html"])
        .arg(fixture("ledger.vyltrace"))
        .output()
        .unwrap();
    assert!(out_a.status.success());

    let out_b = Command::new(bin_path())
        .args(["export", "--format", "html"])
        .arg(fixture("ledger.vyltrace"))
        .output()
        .unwrap();
    assert!(out_b.status.success());
    assert_eq!(out_a.stdout, out_b.stdout);

    let html = String::from_utf8(out_a.stdout).unwrap();
    assert!(html.contains("window.__EMBEDDED_TRACE__"));
    assert!(html.contains("window.__EMBEDDED_HEATMAP__"));
    assert!(html.contains("MerkleProof Explorer"));
    let stripped = html.replace("http://www.w3.org/2000/svg", "");
    assert!(!stripped.contains("http://"));
    assert!(!stripped.contains("https://"));
}

#[test]
fn test_cli_v064_decimal_ledger_and_patch_features() {
    let ver = Command::new(bin_path())
        .args(["verify", "--strict", "--json"])
        .arg(fixture("decimal_ledger.vyltrace"))
        .output()
        .unwrap();
    assert!(ver.status.success());
    let vv: Value = serde_json::from_slice(&ver.stdout).unwrap();
    assert_eq!(vv["valid"], json!(true));

    let q_init = Command::new(bin_path())
        .args(["query", "--json", "where is_initial"])
        .arg(fixture("decimal_ledger.vyltrace"))
        .output()
        .unwrap();
    assert!(q_init.status.success());
    let qi: Value = serde_json::from_slice(&q_init.stdout).unwrap();
    assert_eq!(qi["count"], json!(2));

    let q_branch = Command::new(bin_path())
        .args(["query", "--json", "where has_branch"])
        .arg(fixture("decimal_ledger.vyltrace"))
        .output()
        .unwrap();
    assert!(q_branch.status.success());
    let qb: Value = serde_json::from_slice(&q_branch.stdout).unwrap();
    assert!(qb["count"].is_u64());

    let html_a = Command::new(bin_path())
        .args(["export", "--format", "html"])
        .arg(fixture("decimal_ledger.vyltrace"))
        .output()
        .unwrap();
    let html_b = Command::new(bin_path())
        .args(["export", "--format", "html"])
        .arg(fixture("decimal_ledger.vyltrace"))
        .output()
        .unwrap();
    assert!(html_a.status.success());
    assert_eq!(html_a.stdout, html_b.stdout);
}

#[test]
fn test_cli_v070_explain_slice_witness_and_what_if() {
    let json_out = Command::new(bin_path())
        .args([
            "explain",
            "--timeline",
            "8",
            "--what-if",
            "Balance=1500@0",
            "--constraint",
            "Balance >= 0",
            "--json",
        ])
        .arg(fixture("ledger.vyltrace"))
        .output()
        .unwrap();
    assert!(json_out.status.success());
    let ev: Value = serde_json::from_slice(&json_out.stdout).unwrap();
    assert_eq!(ev["timeline_id"], json!(8));
    assert_eq!(ev["witness"]["constraint_name"], json!("NonNeg"));
    assert_eq!(ev["what_if"]["survives"], json!(true));
    assert!(!ev["slice"]["steps"].as_array().unwrap().is_empty());

    let md_out = Command::new(bin_path())
        .args(["explain", "--format", "markdown"])
        .arg(fixture("ledger.vyltrace"))
        .output()
        .unwrap();
    assert!(md_out.status.success());
    let md_str = String::from_utf8(md_out.stdout).unwrap();
    assert!(md_str.contains("Counterexample Witness"));
    assert!(md_str.contains("Backward Temporal Slice"));
}

#[test]
fn test_cli_v074_distributed_commit_and_explain_sarif() {
    let ver = Command::new(bin_path())
        .args(["verify", "--strict", "--json"])
        .arg(fixture("distributed_commit.vyltrace"))
        .output()
        .unwrap();
    assert!(ver.status.success());
    let vv: Value = serde_json::from_slice(&ver.stdout).unwrap();
    assert_eq!(vv["valid"], json!(true));

    let sarif = Command::new(bin_path())
        .args(["explain", "--format", "sarif"])
        .arg(fixture("ledger.vyltrace"))
        .output()
        .unwrap();
    assert!(sarif.status.success());
    let sv: Value = serde_json::from_slice(&sarif.stdout).unwrap();
    assert_eq!(sv["version"], json!("2.1.0"));
    assert_eq!(
        sv["runs"][0]["results"][0]["ruleId"],
        json!("VYL-CAUSAL-001")
    );

    let html_a = Command::new(bin_path())
        .args(["export", "--format", "html"])
        .arg(fixture("distributed_commit.vyltrace"))
        .output()
        .unwrap();
    let html_b = Command::new(bin_path())
        .args(["export", "--format", "html"])
        .arg(fixture("distributed_commit.vyltrace"))
        .output()
        .unwrap();
    assert!(html_a.status.success());
    assert_eq!(html_a.stdout, html_b.stdout);
}

#[test]
fn test_cli_v080_prove_verify_proof_batch_and_audit() {
    let dir = std::env::temp_dir().join("veyl_trace_cli_v080_proofs");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let proof_path = dir.join("balance_t1.vylproof");
    let receipt_path = dir.join("ledger.audit.json");

    let prove = Command::new(bin_path())
        .args([
            "prove",
            "--timeline",
            "9",
            "--tick",
            "1",
            "--key",
            "Balance",
            "-o",
        ])
        .arg(&proof_path)
        .arg(fixture("ledger.vyltrace"))
        .output()
        .unwrap();
    assert!(prove.status.success());

    let vp = Command::new(bin_path())
        .args(["verify-proof", "--json", "--trace"])
        .arg(fixture("ledger.vyltrace"))
        .arg(&proof_path)
        .output()
        .unwrap();
    assert!(vp.status.success());
    let vpv: Value = serde_json::from_slice(&vp.stdout).unwrap();
    assert_eq!(vpv["valid"], json!(true));

    let batch = Command::new(bin_path())
        .args(["verify-proof", "--json", "--dir"])
        .arg(&dir)
        .output()
        .unwrap();
    assert!(batch.status.success());
    let bv: Value = serde_json::from_slice(&batch.stdout).unwrap();
    assert_eq!(bv["valid"], json!(true));
    assert_eq!(bv["verified"], json!(1));

    // Tamper proof -> non-zero exit
    let bad_proof = dir.join("tampered.vylproof");
    let raw = std::fs::read_to_string(&proof_path).unwrap();
    std::fs::write(&bad_proof, raw.replace("600", "999")).unwrap();
    let bad_vp = Command::new(bin_path())
        .args(["verify-proof"])
        .arg(&bad_proof)
        .output()
        .unwrap();
    assert!(!bad_vp.status.success());

    let audit = Command::new(bin_path())
        .args(["audit", "-o"])
        .arg(&receipt_path)
        .arg(fixture("ledger.vyltrace"))
        .output()
        .unwrap();
    assert!(audit.status.success());

    let audit_ver = Command::new(bin_path())
        .args(["audit", "--json", "--verify"])
        .arg(&receipt_path)
        .arg(fixture("ledger.vyltrace"))
        .output()
        .unwrap();
    assert!(audit_ver.status.success());
    let av: Value = serde_json::from_slice(&audit_ver.stdout).unwrap();
    assert_eq!(av["valid"], json!(true));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_cli_v084_parallel_consensus_and_audit_proof_flow() {
    let ver = Command::new(bin_path())
        .args(["verify", "--strict", "--json"])
        .arg(fixture("parallel_consensus.vyltrace"))
        .output()
        .unwrap();
    assert!(ver.status.success());
    let vv: Value = serde_json::from_slice(&ver.stdout).unwrap();
    assert_eq!(vv["valid"], json!(true));

    let q = Command::new(bin_path())
        .args(["query", "--json", "where changed_any"])
        .arg(fixture("parallel_consensus.vyltrace"))
        .output()
        .unwrap();
    assert!(q.status.success());
    let qv: Value = serde_json::from_slice(&q.stdout).unwrap();
    assert!(qv["count"].as_u64().unwrap() > 0);

    let receipt_path = std::env::temp_dir().join("veyl_trace_pc_v084.audit.json");
    let audit = Command::new(bin_path())
        .args(["audit", "-o"])
        .arg(&receipt_path)
        .arg(fixture("parallel_consensus.vyltrace"))
        .output()
        .unwrap();
    assert!(audit.status.success());

    let audit_ver = Command::new(bin_path())
        .args(["audit", "--json", "--verify"])
        .arg(&receipt_path)
        .arg(fixture("parallel_consensus.vyltrace"))
        .output()
        .unwrap();
    assert!(audit_ver.status.success());
    let av: Value = serde_json::from_slice(&audit_ver.stdout).unwrap();
    assert_eq!(av["valid"], json!(true));

    let _ = std::fs::remove_file(&receipt_path);
}

#[test]
fn test_cli_v090_completions_manpage_and_no_color_wcag() {
    for shell in ["bash", "zsh", "fish", "powershell"] {
        let comp = Command::new(bin_path())
            .args(["completions", shell])
            .output()
            .unwrap();
        assert!(comp.status.success(), "completions failed for {shell}");
        let script = String::from_utf8_lossy(&comp.stdout);
        assert!(script.contains("veyl-trace"));
    }

    let man = Command::new(bin_path()).args(["manpage"]).output().unwrap();
    assert!(man.status.success());
    let troff = String::from_utf8_lossy(&man.stdout);
    assert!(troff.contains(".TH veyl-trace"));

    let verify_nc = Command::new(bin_path())
        .env("NO_COLOR", "1")
        .args(["verify"])
        .arg(fixture("ledger.vyltrace"))
        .output()
        .unwrap();
    assert!(verify_nc.status.success());
    let out_str = String::from_utf8_lossy(&verify_nc.stdout);
    assert!(!out_str.contains("\x1b["));
    assert!(out_str.contains('●'));
}
