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
