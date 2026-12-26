use crate::error::TraceError;
use crate::merkle::{hash_state_value, prove_tick_key, verify_trace, MerkleProof};
use crate::model::{StateHash, StateValue, VylTrace};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Portable cryptographic attestation for a single `(timeline_id, tick, key)` cell.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProofAttestation {
    pub schema_version: String,
    pub source_file: String,
    pub trace_blake3: String,
    pub timeline_id: u64,
    pub tick: i64,
    pub key: String,
    pub value: StateValue,
    pub root_hash: String,
    pub proof: MerkleProof,
    pub attestation_hash: String,
}

/// Outcome of verifying a single `ProofAttestation`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProofVerificationResult {
    pub file: Option<String>,
    pub timeline_id: u64,
    pub tick: i64,
    pub key: String,
    pub valid: bool,
    pub reason: String,
}

/// Summary report of batch-verifying all proof files in a directory.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BatchProofReport {
    pub directory: String,
    pub total: usize,
    pub verified: usize,
    pub failed: usize,
    pub valid: bool,
    pub results: Vec<ProofVerificationResult>,
}

/// Tamper-evident audit receipt summarizing `.vyltrace` verification and timeline final hashes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuditReceipt {
    pub schema_version: String,
    pub source_file: String,
    pub trace_blake3: String,
    pub valid: bool,
    pub verified_ticks: usize,
    pub total_ticks: usize,
    pub timeline_final_hashes: BTreeMap<u64, String>,
    pub pruned_count: usize,
    pub converged_count: usize,
    pub receipt_hash: String,
}

fn compute_attestation_hash(
    trace_blake3: &str,
    timeline_id: u64,
    tick: i64,
    key: &str,
    value: &StateValue,
    root_hash: &str,
) -> String {
    let mut hasher = blake3::Hasher::new();
    hasher.update(b"VYL_ATTEST_V1:");
    hasher.update(trace_blake3.as_bytes());
    hasher.update(&timeline_id.to_le_bytes());
    hasher.update(&tick.to_le_bytes());
    hasher.update(&(key.len() as u64).to_le_bytes());
    hasher.update(key.as_bytes());
    hasher.update(&hash_state_value(value));
    hasher.update(root_hash.as_bytes());
    format!("0x{}", hex::encode(hasher.finalize().as_bytes()))
}

fn compute_receipt_hash(
    schema_version: &str,
    trace_blake3: &str,
    valid: bool,
    verified_ticks: usize,
    total_ticks: usize,
    timeline_final_hashes: &BTreeMap<u64, String>,
    pruned_count: usize,
    converged_count: usize,
) -> String {
    let mut hasher = blake3::Hasher::new();
    hasher.update(b"VYL_AUDIT_V1:");
    hasher.update(schema_version.as_bytes());
    hasher.update(trace_blake3.as_bytes());
    hasher.update(&[u8::from(valid)]);
    hasher.update(&(verified_ticks as u64).to_le_bytes());
    hasher.update(&(total_ticks as u64).to_le_bytes());
    for (tl_id, final_hash) in timeline_final_hashes {
        hasher.update(&tl_id.to_le_bytes());
        hasher.update(final_hash.as_bytes());
    }
    hasher.update(&(pruned_count as u64).to_le_bytes());
    hasher.update(&(converged_count as u64).to_le_bytes());
    format!("0x{}", hex::encode(hasher.finalize().as_bytes()))
}

fn parse_state_hash_hex(raw: &str) -> Option<StateHash> {
    let hex_str = raw.strip_prefix("0x").unwrap_or(raw);
    let bytes = hex::decode(hex_str).ok()?;
    if bytes.len() != 32 {
        return None;
    }
    let mut arr = [0u8; 32];
    arr.copy_from_slice(&bytes);
    Some(StateHash::new(arr))
}

/// Generate a portable `ProofAttestation` for `(timeline_id, tick, key)` in `trace`.
pub fn create_proof_attestation(
    trace: &VylTrace,
    trace_bytes: Option<&[u8]>,
    timeline_id: u64,
    tick: i64,
    key: &str,
) -> Result<ProofAttestation, TraceError> {
    let tl = trace
        .timelines
        .iter()
        .find(|t| t.id == timeline_id)
        .ok_or(TraceError::TimelineNotFound(timeline_id))?;
    let tk = tl
        .ticks
        .iter()
        .find(|t| t.tick == tick)
        .ok_or(TraceError::TickNotFound { timeline_id, tick })?;
    let value = tk
        .values
        .get(key)
        .ok_or_else(|| {
            TraceError::InvalidQuery(key.to_string(), "state key not found at tick".to_string())
        })?
        .clone();

    let proof = prove_tick_key(trace, timeline_id, tick, key)?;
    let trace_blake3 = match trace_bytes {
        Some(bytes) => format!("0x{}", hex::encode(blake3::hash(bytes).as_bytes())),
        None => {
            let canonical = serde_json::to_vec(trace)?;
            format!("0x{}", hex::encode(blake3::hash(&canonical).as_bytes()))
        }
    };
    let attestation_hash =
        compute_attestation_hash(&trace_blake3, timeline_id, tick, key, &value, &tk.root_hash);

    Ok(ProofAttestation {
        schema_version: trace.schema_version.clone(),
        source_file: trace.source_file.clone(),
        trace_blake3,
        timeline_id,
        tick,
        key: key.to_string(),
        value,
        root_hash: tk.root_hash.clone(),
        proof,
        attestation_hash,
    })
}

/// Verify a `ProofAttestation` against its embedded Merkle proof and optional `.vyltrace` bundle.
pub fn verify_proof_attestation(
    att: &ProofAttestation,
    trace: Option<&VylTrace>,
) -> ProofVerificationResult {
    let expected_att = compute_attestation_hash(
        &att.trace_blake3,
        att.timeline_id,
        att.tick,
        &att.key,
        &att.value,
        &att.root_hash,
    );
    if expected_att != att.attestation_hash {
        return ProofVerificationResult {
            file: None,
            timeline_id: att.timeline_id,
            tick: att.tick,
            key: att.key.clone(),
            valid: false,
            reason: "✕ attestation_hash mismatch (tampered attestation)".to_string(),
        };
    }

    let Some(root) = parse_state_hash_hex(&att.root_hash) else {
        return ProofVerificationResult {
            file: None,
            timeline_id: att.timeline_id,
            tick: att.tick,
            key: att.key.clone(),
            valid: false,
            reason: "✕ malformed root_hash hex".to_string(),
        };
    };

    if !att.proof.verify(root, &att.key, &att.value) {
        return ProofVerificationResult {
            file: None,
            timeline_id: att.timeline_id,
            tick: att.tick,
            key: att.key.clone(),
            valid: false,
            reason: "✕ Merkle inclusion proof failed".to_string(),
        };
    }

    if let Some(tr) = trace {
        let Some(tl) = tr.timelines.iter().find(|t| t.id == att.timeline_id) else {
            return ProofVerificationResult {
                file: None,
                timeline_id: att.timeline_id,
                tick: att.tick,
                key: att.key.clone(),
                valid: false,
                reason: format!("✕ timeline #{} not found in trace", att.timeline_id),
            };
        };
        let Some(tk) = tl.ticks.iter().find(|t| t.tick == att.tick) else {
            return ProofVerificationResult {
                file: None,
                timeline_id: att.timeline_id,
                tick: att.tick,
                key: att.key.clone(),
                valid: false,
                reason: format!("✕ tick t={} not found in trace", att.tick),
            };
        };
        if tk.root_hash != att.root_hash || tk.values.get(&att.key) != Some(&att.value) {
            return ProofVerificationResult {
                file: None,
                timeline_id: att.timeline_id,
                tick: att.tick,
                key: att.key.clone(),
                valid: false,
                reason: "✕ proof does not match trace snapshot".to_string(),
            };
        }
    }

    ProofVerificationResult {
        file: None,
        timeline_id: att.timeline_id,
        tick: att.tick,
        key: att.key.clone(),
        valid: true,
        reason: format!(
            "● VERIFIED {}={} at #{:02} t={}",
            att.key, att.value, att.timeline_id, att.tick
        ),
    }
}

/// Batch-verify all `.json` and `.vylproof` attestation files in `dir` in sorted filename order.
pub fn verify_proof_directory(
    dir: &Path,
    trace: Option<&VylTrace>,
) -> Result<BatchProofReport, TraceError> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)?
        .filter_map(|e| e.ok().map(|entry| entry.path()))
        .filter(|p| {
            p.is_file()
                && matches!(
                    p.extension().and_then(|s| s.to_str()),
                    Some("json" | "vylproof")
                )
        })
        .collect();
    files.sort();

    let mut results = Vec::with_capacity(files.len());
    let mut verified = 0usize;
    let mut failed = 0usize;

    for path in files {
        let name = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_string();
        let raw = std::fs::read_to_string(&path)?;
        match serde_json::from_str::<ProofAttestation>(&raw) {
            Ok(att) => {
                let mut res = verify_proof_attestation(&att, trace);
                res.file = Some(name);
                if res.valid {
                    verified += 1;
                } else {
                    failed += 1;
                }
                results.push(res);
            }
            Err(e) => {
                failed += 1;
                results.push(ProofVerificationResult {
                    file: Some(name),
                    timeline_id: 0,
                    tick: 0,
                    key: String::new(),
                    valid: false,
                    reason: format!("✕ invalid proof JSON: {e}"),
                });
            }
        }
    }

    Ok(BatchProofReport {
        directory: dir.display().to_string(),
        total: results.len(),
        verified,
        failed,
        valid: failed == 0 && !results.is_empty(),
        results,
    })
}

/// Create a deterministic, tamper-evident `AuditReceipt` for a `.vyltrace` file.
pub fn create_audit_receipt(path: &Path) -> Result<AuditReceipt, TraceError> {
    let bytes = std::fs::read(path)?;
    let trace_blake3 = format!("0x{}", hex::encode(blake3::hash(&bytes).as_bytes()));
    let trace = VylTrace::from_file(path)?;
    let report = verify_trace(&trace);

    let mut timeline_final_hashes = BTreeMap::new();
    for tl in &trace.timelines {
        timeline_final_hashes.insert(tl.id, tl.final_hash.clone());
    }

    let pruned_count = trace.pruned.len();
    let converged_count = trace.converged.len();
    let receipt_hash = compute_receipt_hash(
        &trace.schema_version,
        &trace_blake3,
        report.valid,
        report.verified_ticks,
        report.total_ticks,
        &timeline_final_hashes,
        pruned_count,
        converged_count,
    );

    Ok(AuditReceipt {
        schema_version: trace.schema_version,
        source_file: trace.source_file,
        trace_blake3,
        valid: report.valid,
        verified_ticks: report.verified_ticks,
        total_ticks: report.total_ticks,
        timeline_final_hashes,
        pruned_count,
        converged_count,
        receipt_hash,
    })
}

/// Verify an `AuditReceipt`'s internal `receipt_hash` and optionally cross-check against `trace_path`.
pub fn verify_audit_receipt(
    receipt: &AuditReceipt,
    trace_path: Option<&Path>,
) -> Result<bool, TraceError> {
    let expected = compute_receipt_hash(
        &receipt.schema_version,
        &receipt.trace_blake3,
        receipt.valid,
        receipt.verified_ticks,
        receipt.total_ticks,
        &receipt.timeline_final_hashes,
        receipt.pruned_count,
        receipt.converged_count,
    );
    if expected != receipt.receipt_hash {
        return Ok(false);
    }
    if let Some(path) = trace_path {
        let bytes = std::fs::read(path)?;
        let actual_blake3 = format!("0x{}", hex::encode(blake3::hash(&bytes).as_bytes()));
        if actual_blake3 != receipt.trace_blake3 {
            return Ok(false);
        }
    }
    Ok(true)
}
