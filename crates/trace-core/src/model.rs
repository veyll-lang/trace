use crate::error::TraceError;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

/// Frozen `.vyltrace` v1.0 wire format schema version.
pub const VYLTRACE_SCHEMA_VERSION: &str = "1.0.0";

/// Canonical IEEE-754 float normalization mode.
pub const CANONICAL_FLOAT_MODE: &str = "ieee754-canonical";

/// Zstandard frame magic bytes (`0xFD2FB528` little-endian).
const ZSTD_MAGIC: [u8; 4] = [0x28, 0xB5, 0x2F, 0xFD];

/// Deterministic 32-byte BLAKE3 hash of a timeline state snapshot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct StateHash(pub [u8; 32]);

impl StateHash {
    pub fn new(hash: [u8; 32]) -> Self {
        Self(hash)
    }

    pub fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }

    pub fn short(&self) -> String {
        format!(
            "0x{}..{}",
            hex::encode(&self.0[..2]),
            hex::encode(&self.0[30..])
        )
    }

    /// Match a user-supplied hash query (full hex, `0x`-prefixed, prefix >= 4 chars, or `0xaaaa..bbbb`).
    pub fn matches_query(&self, query: &str) -> bool {
        let q = query.trim().to_ascii_lowercase();
        let q = q.strip_prefix("0x").unwrap_or(&q);
        if q.is_empty() {
            return false;
        }
        let full = hex::encode(self.0);
        if let Some((prefix, suffix)) = q.split_once("..") {
            return !prefix.is_empty()
                && !suffix.is_empty()
                && full.starts_with(prefix)
                && full.ends_with(suffix);
        }
        if q.len() == 64 {
            full == q
        } else if q.len() >= 4 {
            full.starts_with(q)
        } else {
            false
        }
    }
}

impl std::fmt::Display for StateHash {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "0x{}", hex::encode(self.0))
    }
}

/// Match a hex hash string against a user query.
pub fn hash_str_matches(hash_hex: &str, query: &str) -> bool {
    let h = hash_hex.trim().to_ascii_lowercase();
    let h = h.strip_prefix("0x").unwrap_or(&h);
    let q = query.trim().to_ascii_lowercase();
    let q = q.strip_prefix("0x").unwrap_or(&q);
    if q.is_empty() {
        return false;
    }
    if let Some((prefix, suffix)) = q.split_once("..") {
        return !prefix.is_empty()
            && !suffix.is_empty()
            && h.starts_with(prefix)
            && h.ends_with(suffix);
    }
    if q.len() == 64 {
        h == q
    } else if q.len() >= 4 {
        h.starts_with(q)
    } else {
        false
    }
}

/// Values stored in the Veyll state store.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum StateValue {
    Int(i64),
    Float(f64),
    Bool(bool),
    String(String),
    Unit,
    List(Vec<StateValue>),
    Tuple(Vec<StateValue>),
    Map(BTreeMap<String, StateValue>),
    Struct {
        name: String,
        fields: BTreeMap<String, StateValue>,
    },
    Enum {
        enum_name: String,
        variant: String,
        payload: Vec<StateValue>,
    },
    Closure {
        id: u64,
        arity: usize,
    },
}

impl StateValue {
    pub fn is_truthy(&self) -> bool {
        match self {
            StateValue::Bool(b) => *b,
            StateValue::Int(i) => *i != 0,
            StateValue::Float(fl) => *fl != 0.0,
            StateValue::String(s) => !s.is_empty(),
            StateValue::Unit => false,
            StateValue::List(v) | StateValue::Tuple(v) => !v.is_empty(),
            StateValue::Map(m) => !m.is_empty(),
            StateValue::Struct { .. } | StateValue::Enum { .. } | StateValue::Closure { .. } => {
                true
            }
        }
    }

    pub fn display_string(&self) -> String {
        match self {
            StateValue::Int(i) => i.to_string(),
            StateValue::Float(f) => f.to_string(),
            StateValue::Bool(b) => b.to_string(),
            StateValue::String(s) => s.clone(),
            StateValue::Unit => "()".to_string(),
            StateValue::List(elems) => {
                let s: Vec<String> = elems.iter().map(StateValue::display_string).collect();
                format!("[{}]", s.join(", "))
            }
            StateValue::Tuple(elems) => {
                let s: Vec<String> = elems.iter().map(StateValue::display_string).collect();
                format!("({})", s.join(", "))
            }
            StateValue::Map(m) => {
                let s: Vec<String> = m
                    .iter()
                    .map(|(k, v)| format!("{}: {}", k, v.display_string()))
                    .collect();
                format!("Map{{{}}}", s.join(", "))
            }
            StateValue::Struct { name, fields } => {
                let s: Vec<String> = fields
                    .iter()
                    .map(|(k, v)| format!("{}: {}", k, v.display_string()))
                    .collect();
                format!("{} {{ {} }}", name, s.join(", "))
            }
            StateValue::Enum {
                enum_name,
                variant,
                payload,
            } => {
                if payload.is_empty() {
                    format!("{}::{}", enum_name, variant)
                } else {
                    let s: Vec<String> = payload.iter().map(StateValue::display_string).collect();
                    format!("{}::{}({})", enum_name, variant, s.join(", "))
                }
            }
            StateValue::Closure { id, arity } => format!("<closure#{}/{}>", id, arity),
        }
    }
}

impl std::fmt::Display for StateValue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.display_string())
    }
}

/// Portable deterministic trace bundle (`.vyltrace`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VylTrace {
    pub schema_version: String,
    pub source_file: String,
    pub canonical_float_mode: String,
    pub timelines: Vec<TraceTimeline>,
    pub pruned: Vec<TracePruned>,
    pub converged: Vec<TraceConverged>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TraceTimeline {
    pub id: u64,
    pub max_tick: i64,
    pub final_hash: String,
    pub ticks: Vec<TraceTick>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TraceTick {
    pub tick: i64,
    pub root_hash: String,
    pub values: BTreeMap<String, StateValue>,
    pub branch_event: Option<TraceBranchEvent>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TraceBranchEvent {
    pub branch_name: String,
    pub arm_kind: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TracePruned {
    pub timeline_id: u64,
    pub constraint_name: String,
    pub violation_tick: i64,
    pub violation_value: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TraceConverged {
    pub from: u64,
    pub into: u64,
    pub at_tick: i64,
    pub state_hash: String,
}

impl VylTrace {
    pub fn from_json(s: &str) -> Result<Self, TraceError> {
        Ok(serde_json::from_str(s)?)
    }

    pub fn to_json(&self) -> Result<String, TraceError> {
        Ok(serde_json::to_string_pretty(self)?)
    }

    pub fn from_file(path: &Path) -> Result<Self, TraceError> {
        let raw = std::fs::read(path)?;
        let is_zst = path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("zst"))
            || raw.starts_with(&ZSTD_MAGIC);

        let trace = if is_zst {
            Self::from_zstd_bytes(&raw)?
        } else {
            let content = std::str::from_utf8(&raw).map_err(|e| {
                TraceError::Io(std::io::Error::new(std::io::ErrorKind::InvalidData, e))
            })?;
            Self::from_json(content)?
        };
        trace.validate_schema()?;
        Ok(trace)
    }

    /// Encode this trace bundle as Zstandard-compressed JSON bytes.
    pub fn to_zstd_bytes(&self, level: i32) -> Result<Vec<u8>, TraceError> {
        let json = self.to_json()?;
        Ok(zstd::stream::encode_all(json.as_bytes(), level)?)
    }

    /// Decode a Zstandard-compressed `.vyltrace.zst` byte slice.
    pub fn from_zstd_bytes(bytes: &[u8]) -> Result<Self, TraceError> {
        let decompressed = zstd::stream::decode_all(bytes)?;
        let content = std::str::from_utf8(&decompressed)
            .map_err(|e| TraceError::Io(std::io::Error::new(std::io::ErrorKind::InvalidData, e)))?;
        let trace = Self::from_json(content)?;
        trace.validate_schema()?;
        Ok(trace)
    }

    /// Save this trace to `path`, compressing with Zstandard automatically if the extension is `.zst`.
    pub fn save_file(&self, path: &Path, zstd_level: i32) -> Result<(), TraceError> {
        let is_zst = path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("zst"));
        if is_zst {
            let bytes = self.to_zstd_bytes(zstd_level)?;
            std::fs::write(path, bytes)?;
        } else {
            let json = self.to_json()?;
            std::fs::write(path, json)?;
        }
        Ok(())
    }

    pub fn validate_schema(&self) -> Result<(), TraceError> {
        match self.schema_version.as_str() {
            VYLTRACE_SCHEMA_VERSION | "0.3.0" | "0.3" => Ok(()),
            other => Err(TraceError::UnsupportedSchema(other.to_string())),
        }
    }

    pub fn is_legacy_schema(&self) -> bool {
        matches!(self.schema_version.as_str(), "0.3.0" | "0.3")
    }

    pub fn migrate_to_v1(&mut self) -> bool {
        if self.is_legacy_schema() {
            self.schema_version = VYLTRACE_SCHEMA_VERSION.to_string();
            true
        } else {
            false
        }
    }
}
