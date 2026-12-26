//! BLAKE3 Merkle State Tree and `.vyltrace` integrity verifier.
//! Matches `veyl-runtime::merkle` and `veyl-runtime::hash` bit-for-bit.

use crate::error::TraceError;
use crate::model::{
    StateHash, StateValue, VylTrace, CANONICAL_FLOAT_MODE, VYLTRACE_SCHEMA_VERSION,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::Arc;

/// Normalize IEEE-754 floats deterministically:
/// - All NaN values map to canonical quiet NaN `0x7ff8_0000_0000_0000`
/// - `+0.0` and `-0.0` both map to `0.0f64.to_bits()`
pub fn canonical_f64_bits(f: f64) -> u64 {
    if f.is_nan() {
        0x7ff8_0000_0000_0000
    } else if f == 0.0 {
        0.0f64.to_bits()
    } else {
        f.to_bits()
    }
}

/// Hash a single `StateValue` deterministically using BLAKE3.
pub fn hash_state_value(value: &StateValue) -> [u8; 32] {
    let mut hasher = blake3::Hasher::new();
    hash_value(&mut hasher, value);
    *hasher.finalize().as_bytes()
}

fn hash_value(hasher: &mut blake3::Hasher, value: &StateValue) {
    match value {
        StateValue::Int(i) => {
            hasher.update(&[0u8]);
            hasher.update(&i.to_le_bytes());
        }
        StateValue::Float(f) => {
            hasher.update(&[1u8]);
            hasher.update(&canonical_f64_bits(*f).to_le_bytes());
        }
        StateValue::Bool(b) => {
            hasher.update(&[2u8, if *b { 1u8 } else { 0u8 }]);
        }
        StateValue::String(s) => {
            hasher.update(&[3u8]);
            hasher.update(&(s.len() as u64).to_le_bytes());
            hasher.update(s.as_bytes());
        }
        StateValue::Unit => {
            hasher.update(&[4u8]);
        }
        StateValue::List(elems) => {
            hasher.update(&[5u8]);
            hasher.update(&(elems.len() as u64).to_le_bytes());
            for e in elems {
                hash_value(hasher, e);
            }
        }
        StateValue::Tuple(elems) => {
            hasher.update(&[6u8]);
            hasher.update(&(elems.len() as u64).to_le_bytes());
            for e in elems {
                hash_value(hasher, e);
            }
        }
        StateValue::Map(map) => {
            hasher.update(&[7u8]);
            hasher.update(&(map.len() as u64).to_le_bytes());
            for (k, v) in map {
                hasher.update(&(k.len() as u64).to_le_bytes());
                hasher.update(k.as_bytes());
                hash_value(hasher, v);
            }
        }
        StateValue::Struct { name, fields } => {
            hasher.update(&[8u8]);
            hasher.update(&(name.len() as u64).to_le_bytes());
            hasher.update(name.as_bytes());
            hasher.update(&(fields.len() as u64).to_le_bytes());
            for (k, v) in fields {
                hasher.update(&(k.len() as u64).to_le_bytes());
                hasher.update(k.as_bytes());
                hash_value(hasher, v);
            }
        }
        StateValue::Enum {
            enum_name,
            variant,
            payload,
        } => {
            hasher.update(&[9u8]);
            hasher.update(&(enum_name.len() as u64).to_le_bytes());
            hasher.update(enum_name.as_bytes());
            hasher.update(&(variant.len() as u64).to_le_bytes());
            hasher.update(variant.as_bytes());
            hasher.update(&(payload.len() as u64).to_le_bytes());
            for p in payload {
                hash_value(hasher, p);
            }
        }
        StateValue::Closure { id, arity } => {
            hasher.update(&[10u8]);
            hasher.update(&id.to_le_bytes());
            hasher.update(&(*arity as u64).to_le_bytes());
        }
    }
}

/// Persistent binary radix/trie Merkle tree keyed by state name.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct MerkleTree {
    root: Option<Arc<MerkleNode>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
enum MerkleNode {
    Leaf {
        key_hash: [u8; 32],
        key: String,
        value: StateValue,
        hash: [u8; 32],
    },
    Branch {
        bit_pos: u16,
        left: Arc<MerkleNode>,
        right: Arc<MerkleNode>,
        hash: [u8; 32],
    },
}

/// Inclusion proof for a single state key against a Merkle root.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MerkleProof {
    pub key: String,
    pub siblings: Vec<(bool, u16, [u8; 32])>,
}

impl MerkleNode {
    fn hash(&self) -> [u8; 32] {
        match self {
            MerkleNode::Leaf { hash, .. } | MerkleNode::Branch { hash, .. } => *hash,
        }
    }
}

fn leaf_hash(key: &str, value: &StateValue) -> [u8; 32] {
    let val_hash = hash_state_value(value);
    let mut h = blake3::Hasher::new();
    h.update(b"VYL_LEAF:");
    h.update(&(key.len() as u64).to_le_bytes());
    h.update(key.as_bytes());
    h.update(&val_hash);
    *h.finalize().as_bytes()
}

fn branch_hash(bit_pos: u16, left: &[u8; 32], right: &[u8; 32]) -> [u8; 32] {
    let mut h = blake3::Hasher::new();
    h.update(b"VYL_NODE:");
    h.update(&bit_pos.to_le_bytes());
    h.update(left);
    h.update(right);
    *h.finalize().as_bytes()
}

fn key_digest(key: &str) -> [u8; 32] {
    *blake3::hash(key.as_bytes()).as_bytes()
}

fn bit_at(digest: &[u8; 32], bit_pos: u16) -> bool {
    let byte_idx = (bit_pos / 8) as usize;
    let bit_idx = 7 - (bit_pos % 8);
    if byte_idx >= 32 {
        false
    } else {
        (digest[byte_idx] >> bit_idx) & 1 == 1
    }
}

fn first_diff_bit(a: &[u8; 32], b: &[u8; 32]) -> Option<u16> {
    for i in 0..32 {
        let diff = a[i] ^ b[i];
        if diff != 0 {
            return Some((i as u16) * 8 + diff.leading_zeros() as u16);
        }
    }
    None
}

impl MerkleTree {
    pub fn new() -> Self {
        Self { root: None }
    }

    pub fn from_values(values: &BTreeMap<String, StateValue>) -> Self {
        let mut tree = Self::new();
        for (k, v) in values {
            tree = tree.insert(k, v.clone());
        }
        tree
    }

    pub fn is_empty(&self) -> bool {
        self.root.is_none()
    }

    pub fn root_hash(&self) -> StateHash {
        match &self.root {
            None => StateHash([0u8; 32]),
            Some(node) => StateHash(node.hash()),
        }
    }

    pub fn insert(&self, key: &str, value: StateValue) -> Self {
        let k_hash = key_digest(key);
        let new_root = match &self.root {
            None => Arc::new(MerkleNode::Leaf {
                key_hash: k_hash,
                key: key.to_string(),
                hash: leaf_hash(key, &value),
                value,
            }),
            Some(node) => insert_node(node, &k_hash, key, value),
        };
        Self {
            root: Some(new_root),
        }
    }

    pub fn prove(&self, key: &str) -> Option<MerkleProof> {
        let k_hash = key_digest(key);
        let mut siblings = Vec::new();
        let mut cur = self.root.as_ref()?;
        loop {
            match cur.as_ref() {
                MerkleNode::Leaf { key: k, .. } => {
                    if k == key {
                        siblings.reverse();
                        return Some(MerkleProof {
                            key: key.to_string(),
                            siblings,
                        });
                    }
                    return None;
                }
                MerkleNode::Branch {
                    bit_pos,
                    left,
                    right,
                    ..
                } => {
                    if bit_at(&k_hash, *bit_pos) {
                        siblings.push((true, *bit_pos, left.hash()));
                        cur = right;
                    } else {
                        siblings.push((false, *bit_pos, right.hash()));
                        cur = left;
                    }
                }
            }
        }
    }
}

impl MerkleProof {
    pub fn verify(&self, root: StateHash, key: &str, value: &StateValue) -> bool {
        if self.key != key {
            return false;
        }
        let mut cur_hash = leaf_hash(key, value);
        for &(went_right, bit_pos, sibling_hash) in &self.siblings {
            cur_hash = if went_right {
                branch_hash(bit_pos, &sibling_hash, &cur_hash)
            } else {
                branch_hash(bit_pos, &cur_hash, &sibling_hash)
            };
        }
        cur_hash == root.0
    }
}

fn insert_node(
    node: &Arc<MerkleNode>,
    k_hash: &[u8; 32],
    key: &str,
    value: StateValue,
) -> Arc<MerkleNode> {
    match node.as_ref() {
        MerkleNode::Leaf {
            key_hash: existing_hash,
            key: existing_key,
            ..
        } => {
            if existing_key == key {
                return Arc::new(MerkleNode::Leaf {
                    key_hash: *k_hash,
                    key: key.to_string(),
                    hash: leaf_hash(key, &value),
                    value,
                });
            }
            let bit_pos = first_diff_bit(existing_hash, k_hash).unwrap_or(0);
            let new_leaf = Arc::new(MerkleNode::Leaf {
                key_hash: *k_hash,
                key: key.to_string(),
                hash: leaf_hash(key, &value),
                value,
            });
            let (left, right) = if bit_at(k_hash, bit_pos) {
                (Arc::clone(node), new_leaf)
            } else {
                (new_leaf, Arc::clone(node))
            };
            let h = branch_hash(bit_pos, &left.hash(), &right.hash());
            Arc::new(MerkleNode::Branch {
                bit_pos,
                left,
                right,
                hash: h,
            })
        }
        MerkleNode::Branch {
            bit_pos,
            left,
            right,
            ..
        } => {
            let rep = rep_key_hash(node);
            if let Some(diff_bit) = first_diff_bit(&rep, k_hash) {
                if diff_bit < *bit_pos {
                    let new_leaf = Arc::new(MerkleNode::Leaf {
                        key_hash: *k_hash,
                        key: key.to_string(),
                        hash: leaf_hash(key, &value),
                        value,
                    });
                    let (l, r) = if bit_at(k_hash, diff_bit) {
                        (Arc::clone(node), new_leaf)
                    } else {
                        (new_leaf, Arc::clone(node))
                    };
                    let h = branch_hash(diff_bit, &l.hash(), &r.hash());
                    return Arc::new(MerkleNode::Branch {
                        bit_pos: diff_bit,
                        left: l,
                        right: r,
                        hash: h,
                    });
                }
            }

            if bit_at(k_hash, *bit_pos) {
                let new_right = insert_node(right, k_hash, key, value);
                let h = branch_hash(*bit_pos, &left.hash(), &new_right.hash());
                Arc::new(MerkleNode::Branch {
                    bit_pos: *bit_pos,
                    left: Arc::clone(left),
                    right: new_right,
                    hash: h,
                })
            } else {
                let new_left = insert_node(left, k_hash, key, value);
                let h = branch_hash(*bit_pos, &new_left.hash(), &right.hash());
                Arc::new(MerkleNode::Branch {
                    bit_pos: *bit_pos,
                    left: new_left,
                    right: Arc::clone(right),
                    hash: h,
                })
            }
        }
    }
}

fn rep_key_hash(node: &MerkleNode) -> [u8; 32] {
    match node {
        MerkleNode::Leaf { key_hash, .. } => *key_hash,
        MerkleNode::Branch { left, .. } => rep_key_hash(left),
    }
}

/// Kind of cryptographic or structural integrity mismatch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MismatchKind {
    SchemaVersion,
    FloatMode,
    TickRootHash,
    TimelineFinalHash,
}

/// Single integrity mismatch detected during trace verification.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IntegrityMismatch {
    pub timeline_id: u64,
    pub tick: i64,
    pub kind: MismatchKind,
    pub expected: String,
    pub computed: String,
}

/// Complete verification report for a `.vyltrace` bundle.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VerificationReport {
    pub valid: bool,
    pub schema_version: String,
    pub canonical_float_mode: String,
    pub legacy_upgrade_hint: Option<String>,
    pub verified_ticks: usize,
    pub total_ticks: usize,
    pub mismatches: Vec<IntegrityMismatch>,
}

impl VerificationReport {
    /// Format a concise single-line summary with WCAG geometric markers (`●` / `✕`).
    pub fn summary_line(&self) -> String {
        if self.valid {
            format!(
                "● VERIFIED ({}/{} ticks, schema v{}, {})",
                self.verified_ticks,
                self.total_ticks,
                self.schema_version,
                self.canonical_float_mode
            )
        } else {
            format!(
                "✕ TAMPERED ({} mismatch(es), {}/{} ticks verified)",
                self.mismatches.len(),
                self.verified_ticks,
                self.total_ticks
            )
        }
    }
}

/// Recompute every tick's BLAKE3 Merkle root and verify `final_hash` and metadata.
pub fn verify_trace(trace: &VylTrace) -> VerificationReport {
    verify_trace_inner(trace, false)
}

/// Strict verification that rejects legacy `0.3` / `0.3.0` schemas.
pub fn verify_trace_strict(trace: &VylTrace) -> VerificationReport {
    verify_trace_inner(trace, true)
}

/// Generate a `MerkleProof` inclusion proof for `key` at `(timeline_id, tick)`.
pub fn prove_tick_key(
    trace: &VylTrace,
    timeline_id: u64,
    tick: i64,
    key: &str,
) -> Result<MerkleProof, TraceError> {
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
    let tree = MerkleTree::from_values(&tk.values);
    tree.prove(key).ok_or_else(|| {
        TraceError::InvalidQuery(key.to_string(), "state key not found at tick".to_string())
    })
}

/// Verify a `MerkleProof` for `key` at `(timeline_id, tick)` against the tick's recorded `root_hash`.
pub fn verify_key_proof(
    trace: &VylTrace,
    timeline_id: u64,
    tick: i64,
    key: &str,
    proof: &MerkleProof,
) -> Result<bool, TraceError> {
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
    let val = tk.values.get(key).ok_or_else(|| {
        TraceError::InvalidQuery(key.to_string(), "state key not found at tick".to_string())
    })?;
    let root = MerkleTree::from_values(&tk.values).root_hash();
    Ok(root.to_string() == tk.root_hash && proof.verify(root, key, val))
}

fn verify_trace_inner(trace: &VylTrace, strict: bool) -> VerificationReport {
    let mut mismatches = Vec::new();
    let mut verified_ticks = 0usize;
    let mut total_ticks = 0usize;

    let schema_ok = if strict {
        trace.schema_version == VYLTRACE_SCHEMA_VERSION
    } else {
        trace.validate_schema().is_ok()
    };
    if !schema_ok {
        mismatches.push(IntegrityMismatch {
            timeline_id: 0,
            tick: 0,
            kind: MismatchKind::SchemaVersion,
            expected: VYLTRACE_SCHEMA_VERSION.to_string(),
            computed: trace.schema_version.clone(),
        });
    }

    if trace.canonical_float_mode != CANONICAL_FLOAT_MODE {
        mismatches.push(IntegrityMismatch {
            timeline_id: 0,
            tick: 0,
            kind: MismatchKind::FloatMode,
            expected: CANONICAL_FLOAT_MODE.to_string(),
            computed: trace.canonical_float_mode.clone(),
        });
    }

    let legacy_upgrade_hint = if trace.is_legacy_schema() {
        Some(format!(
            "Legacy schema '{}' detected; upgrade via `veyl migrate` to '{}'",
            trace.schema_version, VYLTRACE_SCHEMA_VERSION
        ))
    } else {
        None
    };

    for tl in &trace.timelines {
        for tick in &tl.ticks {
            total_ticks += 1;
            let recomputed = MerkleTree::from_values(&tick.values)
                .root_hash()
                .to_string();
            if recomputed == tick.root_hash {
                verified_ticks += 1;
            } else {
                mismatches.push(IntegrityMismatch {
                    timeline_id: tl.id,
                    tick: tick.tick,
                    kind: MismatchKind::TickRootHash,
                    expected: tick.root_hash.clone(),
                    computed: recomputed,
                });
            }
        }
        if let Some(last) = tl.ticks.last() {
            if last.root_hash != tl.final_hash {
                mismatches.push(IntegrityMismatch {
                    timeline_id: tl.id,
                    tick: last.tick,
                    kind: MismatchKind::TimelineFinalHash,
                    expected: tl.final_hash.clone(),
                    computed: last.root_hash.clone(),
                });
            }
        }
    }

    VerificationReport {
        valid: mismatches.is_empty(),
        schema_version: trace.schema_version.clone(),
        canonical_float_mode: trace.canonical_float_mode.clone(),
        legacy_upgrade_hint,
        verified_ticks,
        total_ticks,
        mismatches,
    }
}
