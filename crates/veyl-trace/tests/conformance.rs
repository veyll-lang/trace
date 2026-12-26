use serde_json::{json, Value};
use std::path::PathBuf;
use std::process::Command;

fn bin_path() -> &'static str {
    env!("CARGO_BIN_EXE_veyl-trace")
}

fn conformance_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("conformance")
}

#[test]
fn test_v100_standalone_conformance_corpus() {
    let manifest_path = conformance_dir().join("manifest.json");
    let raw = std::fs::read_to_string(&manifest_path).expect("read conformance manifest");
    let manifest: Value = serde_json::from_str(&raw).expect("parse conformance manifest");
    assert_eq!(manifest["schema_version"], json!("1.0.0"));

    let cases = manifest["cases"]
        .as_array()
        .expect("conformance cases array");
    assert!(cases.len() >= 6);

    for case in cases {
        let rel = case["file"].as_str().unwrap();
        let expect_valid = case["expect_valid"].as_bool().unwrap();
        let expect_strict = case["expect_strict_valid"].as_bool().unwrap();
        let file_path = conformance_dir().join(rel);

        let out_a = Command::new(bin_path())
            .args(["verify", "--json"])
            .arg(&file_path)
            .output()
            .unwrap();
        let out_b = Command::new(bin_path())
            .args(["verify", "--json"])
            .arg(&file_path)
            .output()
            .unwrap();
        assert_eq!(
            out_a.stdout, out_b.stdout,
            "non-deterministic verify output on {rel}"
        );
        assert_eq!(
            out_a.status.success(),
            expect_valid,
            "unexpected exit status for {rel}"
        );
        if !out_a.stdout.is_empty() {
            let parsed: Value = serde_json::from_slice(&out_a.stdout).unwrap();
            assert_eq!(parsed["valid"], json!(expect_valid));
        }

        let strict = Command::new(bin_path())
            .args(["verify", "--strict", "--json"])
            .arg(&file_path)
            .output()
            .unwrap();
        assert_eq!(
            strict.status.success(),
            expect_strict,
            "unexpected --strict status for {rel}"
        );
        if !strict.stdout.is_empty() {
            let parsed_strict: Value = serde_json::from_slice(&strict.stdout).unwrap();
            assert_eq!(parsed_strict["valid"], json!(expect_strict));
        }
    }
}
