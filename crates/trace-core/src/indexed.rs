//! Binary checkpoint sidecar index (`.vyltrace.idx`) and $O(\log T)$ lazy reader.

use crate::error::TraceError;
use crate::model::TraceTick;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

pub const INDEX_MAGIC: [u8; 8] = *b"VYLIDX01";
pub const INDEX_VERSION: u32 = 1;
const HEADER_LEN: usize = 72;
const RECORD_LEN: usize = 32;

/// 72-byte header for `.vyltrace.idx` files.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TraceIndexHeader {
    pub version: u32,
    pub flags: u32,
    pub timeline_count: u64,
    pub tick_count: u64,
    pub source_size: u64,
    pub source_blake3: [u8; 32],
}

/// 32-byte fixed-size checkpoint record sorted by `(timeline_id, tick)`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckpointRecord {
    pub timeline_id: u64,
    pub tick: i64,
    pub byte_offset: u64,
    pub byte_len: u32,
}

/// In-memory representation of a `.vyltrace.idx` sidecar index.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TraceIndex {
    pub header: TraceIndexHeader,
    pub records: Vec<CheckpointRecord>,
}

impl TraceIndex {
    /// Build a checkpoint index in a single streaming pass over a `.vyltrace` JSON file.
    pub fn build_from_file(trace_path: &Path) -> Result<Self, TraceError> {
        let bytes = std::fs::read(trace_path)?;
        let source_size = bytes.len() as u64;
        let source_blake3 = *blake3::hash(&bytes).as_bytes();
        let records = scan_trace_tick_offsets(&bytes)?;

        let timeline_count = records
            .iter()
            .map(|r| r.timeline_id)
            .collect::<BTreeSet<_>>()
            .len() as u64;

        Ok(Self {
            header: TraceIndexHeader {
                version: INDEX_VERSION,
                flags: 0,
                timeline_count,
                tick_count: records.len() as u64,
                source_size,
                source_blake3,
            },
            records,
        })
    }

    /// Binary-search `(timeline_id, tick)` in $O(\log T)$ time.
    pub fn lookup(&self, timeline_id: u64, tick: i64) -> Option<&CheckpointRecord> {
        self.records
            .binary_search_by_key(&(timeline_id, tick), |r| (r.timeline_id, r.tick))
            .ok()
            .map(|idx| &self.records[idx])
    }

    pub fn timeline_ids(&self) -> Vec<u64> {
        self.records
            .iter()
            .map(|r| r.timeline_id)
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect()
    }

    pub fn tick_count_for(&self, timeline_id: u64) -> usize {
        self.records
            .iter()
            .filter(|r| r.timeline_id == timeline_id)
            .count()
    }

    pub fn encode_bytes(&self) -> Vec<u8> {
        let mut buf = Vec::with_capacity(HEADER_LEN + self.records.len() * RECORD_LEN);
        buf.extend_from_slice(&INDEX_MAGIC);
        buf.extend_from_slice(&self.header.version.to_le_bytes());
        buf.extend_from_slice(&self.header.flags.to_le_bytes());
        buf.extend_from_slice(&self.header.timeline_count.to_le_bytes());
        buf.extend_from_slice(&self.header.tick_count.to_le_bytes());
        buf.extend_from_slice(&self.header.source_size.to_le_bytes());
        buf.extend_from_slice(&self.header.source_blake3);

        for r in &self.records {
            buf.extend_from_slice(&r.timeline_id.to_le_bytes());
            buf.extend_from_slice(&r.tick.to_le_bytes());
            buf.extend_from_slice(&r.byte_offset.to_le_bytes());
            buf.extend_from_slice(&r.byte_len.to_le_bytes());
            buf.extend_from_slice(&0u32.to_le_bytes());
        }
        buf
    }

    pub fn decode_bytes(bytes: &[u8]) -> Result<Self, TraceError> {
        if bytes.len() < HEADER_LEN {
            return Err(TraceError::Io(std::io::Error::new(
                std::io::ErrorKind::UnexpectedEof,
                "truncated .vyltrace.idx header",
            )));
        }
        if bytes[..8] != INDEX_MAGIC {
            return Err(TraceError::Io(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "invalid .vyltrace.idx magic",
            )));
        }
        let version = u32::from_le_bytes(bytes[8..12].try_into().unwrap());
        if version != INDEX_VERSION {
            return Err(TraceError::Io(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("unsupported .vyltrace.idx version {version}"),
            )));
        }
        let flags = u32::from_le_bytes(bytes[12..16].try_into().unwrap());
        let timeline_count = u64::from_le_bytes(bytes[16..24].try_into().unwrap());
        let tick_count = u64::from_le_bytes(bytes[24..32].try_into().unwrap());
        let source_size = u64::from_le_bytes(bytes[32..40].try_into().unwrap());
        let mut source_blake3 = [0u8; 32];
        source_blake3.copy_from_slice(&bytes[40..72]);

        let expected_len = HEADER_LEN + (tick_count as usize) * RECORD_LEN;
        if bytes.len() < expected_len {
            return Err(TraceError::Io(std::io::Error::new(
                std::io::ErrorKind::UnexpectedEof,
                "truncated .vyltrace.idx record table",
            )));
        }

        let mut records = Vec::with_capacity(tick_count as usize);
        for i in 0..(tick_count as usize) {
            let off = HEADER_LEN + i * RECORD_LEN;
            let timeline_id = u64::from_le_bytes(bytes[off..off + 8].try_into().unwrap());
            let tick = i64::from_le_bytes(bytes[off + 8..off + 16].try_into().unwrap());
            let byte_offset = u64::from_le_bytes(bytes[off + 16..off + 24].try_into().unwrap());
            let byte_len = u32::from_le_bytes(bytes[off + 24..off + 28].try_into().unwrap());
            records.push(CheckpointRecord {
                timeline_id,
                tick,
                byte_offset,
                byte_len,
            });
        }

        Ok(Self {
            header: TraceIndexHeader {
                version,
                flags,
                timeline_count,
                tick_count,
                source_size,
                source_blake3,
            },
            records,
        })
    }

    pub fn write_to_file(&self, path: &Path) -> Result<(), TraceError> {
        std::fs::write(path, self.encode_bytes())?;
        Ok(())
    }

    pub fn read_from_file(path: &Path) -> Result<Self, TraceError> {
        let bytes = std::fs::read(path)?;
        Self::decode_bytes(&bytes)
    }
}

/// Lazy random-access `.vyltrace` reader backed by `.vyltrace.idx`.
pub struct IndexedTraceReader {
    file: File,
    index: TraceIndex,
}

impl IndexedTraceReader {
    pub fn open(trace_path: &Path, idx_path: &Path) -> Result<Self, TraceError> {
        let index = TraceIndex::read_from_file(idx_path)?;
        let file = File::open(trace_path)?;
        let meta = file.metadata()?;
        if meta.len() != index.header.source_size {
            return Err(TraceError::Io(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!(
                    ".vyltrace.idx size mismatch: index expects {} bytes, file has {} bytes",
                    index.header.source_size,
                    meta.len()
                ),
            )));
        }
        Ok(Self { file, index })
    }

    pub fn open_or_build(trace_path: &Path, idx_path: Option<&Path>) -> Result<Self, TraceError> {
        if let Some(p) = idx_path {
            if p.is_file() {
                if let Ok(reader) = Self::open(trace_path, p) {
                    return Ok(reader);
                }
            }
        }
        let index = TraceIndex::build_from_file(trace_path)?;
        let file = File::open(trace_path)?;
        Ok(Self { file, index })
    }

    pub fn header(&self) -> &TraceIndexHeader {
        &self.index.header
    }

    pub fn timeline_ids(&self) -> Vec<u64> {
        self.index.timeline_ids()
    }

    pub fn tick_count(&self, timeline_id: u64) -> usize {
        self.index.tick_count_for(timeline_id)
    }

    pub fn total_ticks(&self) -> usize {
        self.index.records.len()
    }

    /// Re-hash the `.vyltrace` source file and verify it matches `header.source_blake3`.
    pub fn verify_source_blake3(&mut self) -> Result<bool, TraceError> {
        self.file.seek(SeekFrom::Start(0))?;
        let mut hasher = blake3::Hasher::new();
        let mut buf = [0u8; 8192];
        loop {
            let n = self.file.read(&mut buf)?;
            if n == 0 {
                break;
            }
            hasher.update(&buf[..n]);
        }
        Ok(*hasher.finalize().as_bytes() == self.index.header.source_blake3)
    }

    /// Materialize a single `TraceTick` in $O(\log T)$ without loading the rest of the trace.
    pub fn get_tick(&mut self, timeline_id: u64, tick: i64) -> Result<TraceTick, TraceError> {
        let rec = self
            .index
            .lookup(timeline_id, tick)
            .ok_or(TraceError::TickNotFound { timeline_id, tick })?
            .clone();

        self.file.seek(SeekFrom::Start(rec.byte_offset))?;
        let mut buf = vec![0u8; rec.byte_len as usize];
        self.file.read_exact(&mut buf)?;
        Ok(serde_json::from_slice(&buf)?)
    }
}

/// Scan a `.vyltrace` JSON byte buffer in a single pass and record `(timeline_id, tick, byte_offset, byte_len)`
/// for every tick object inside `"timelines": [ ... ]`.
fn scan_trace_tick_offsets(bytes: &[u8]) -> Result<Vec<CheckpointRecord>, TraceError> {
    let mut records = Vec::new();
    let mut i = 0usize;

    // Locate `"timelines"` top-level array
    if !seek_to_key(bytes, &mut i, b"timelines") {
        return Ok(records);
    }
    skip_ws_and_colon(bytes, &mut i);
    if i >= bytes.len() || bytes[i] != b'[' {
        return Ok(records);
    }
    i += 1; // enter timelines array

    loop {
        skip_ws_and_commas(bytes, &mut i);
        if i >= bytes.len() || bytes[i] == b']' {
            break;
        }
        if bytes[i] != b'{' {
            break;
        }
        let tl_start = i;
        let tl_end = find_matching_brace(bytes, tl_start)?;
        let tl_slice = &bytes[tl_start..=tl_end];

        let tl_id = extract_u64_field(tl_slice, b"id").ok_or_else(|| {
            TraceError::Io(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "timeline missing `id` field",
            ))
        })?;

        let mut j = 0usize;
        if seek_to_key(tl_slice, &mut j, b"ticks") {
            skip_ws_and_colon(tl_slice, &mut j);
            if j < tl_slice.len() && tl_slice[j] == b'[' {
                j += 1;
                loop {
                    skip_ws_and_commas(tl_slice, &mut j);
                    if j >= tl_slice.len() || tl_slice[j] == b']' {
                        break;
                    }
                    if tl_slice[j] != b'{' {
                        break;
                    }
                    let tk_rel_start = j;
                    let tk_rel_end = find_matching_brace(tl_slice, tk_rel_start)?;
                    let tk_slice = &tl_slice[tk_rel_start..=tk_rel_end];
                    let tick_val = extract_i64_field(tk_slice, b"tick").ok_or_else(|| {
                        TraceError::Io(std::io::Error::new(
                            std::io::ErrorKind::InvalidData,
                            "tick object missing `tick` field",
                        ))
                    })?;

                    records.push(CheckpointRecord {
                        timeline_id: tl_id,
                        tick: tick_val,
                        byte_offset: (tl_start + tk_rel_start) as u64,
                        byte_len: (tk_rel_end - tk_rel_start + 1) as u32,
                    });
                    j = tk_rel_end + 1;
                }
            }
        }

        i = tl_end + 1;
    }

    records.sort_by_key(|r| (r.timeline_id, r.tick));
    Ok(records)
}

fn seek_to_key(bytes: &[u8], i: &mut usize, key: &[u8]) -> bool {
    let mut depth = 0usize;
    while *i < bytes.len() {
        match bytes[*i] {
            b'"' => {
                let start = *i + 1;
                *i += 1;
                while *i < bytes.len() {
                    if bytes[*i] == b'\\' {
                        *i += 2;
                        continue;
                    }
                    if bytes[*i] == b'"' {
                        break;
                    }
                    *i += 1;
                }
                let s = &bytes[start..(*i).min(bytes.len())];
                *i += 1;
                if depth <= 1 && s == key {
                    // Check if followed by whitespace and ':'
                    let mut k = *i;
                    while k < bytes.len() && bytes[k].is_ascii_whitespace() {
                        k += 1;
                    }
                    if k < bytes.len() && bytes[k] == b':' {
                        return true;
                    }
                }
            }
            b'{' | b'[' => {
                depth += 1;
                *i += 1;
            }
            b'}' | b']' => {
                depth = depth.saturating_sub(1);
                *i += 1;
            }
            _ => *i += 1,
        }
    }
    false
}

fn skip_ws_and_colon(bytes: &[u8], i: &mut usize) {
    while *i < bytes.len() && (bytes[*i].is_ascii_whitespace() || bytes[*i] == b':') {
        *i += 1;
    }
}

fn skip_ws_and_commas(bytes: &[u8], i: &mut usize) {
    while *i < bytes.len() && (bytes[*i].is_ascii_whitespace() || bytes[*i] == b',') {
        *i += 1;
    }
}

fn find_matching_brace(bytes: &[u8], start: usize) -> Result<usize, TraceError> {
    let mut depth = 0usize;
    let mut i = start;
    while i < bytes.len() {
        match bytes[i] {
            b'"' => {
                i += 1;
                while i < bytes.len() {
                    if bytes[i] == b'\\' {
                        i += 2;
                        continue;
                    }
                    if bytes[i] == b'"' {
                        break;
                    }
                    i += 1;
                }
            }
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    return Ok(i);
                }
            }
            _ => {}
        }
        i += 1;
    }
    Err(TraceError::Io(std::io::Error::new(
        std::io::ErrorKind::UnexpectedEof,
        "unmatched '{' in .vyltrace",
    )))
}

fn extract_u64_field(slice: &[u8], key: &[u8]) -> Option<u64> {
    let mut i = 0;
    if !seek_to_key(slice, &mut i, key) {
        return None;
    }
    skip_ws_and_colon(slice, &mut i);
    let start = i;
    while i < slice.len() && slice[i].is_ascii_digit() {
        i += 1;
    }
    std::str::from_utf8(&slice[start..i]).ok()?.parse().ok()
}

fn extract_i64_field(slice: &[u8], key: &[u8]) -> Option<i64> {
    let mut i = 0;
    if !seek_to_key(slice, &mut i, key) {
        return None;
    }
    skip_ws_and_colon(slice, &mut i);
    let start = i;
    if i < slice.len() && slice[i] == b'-' {
        i += 1;
    }
    while i < slice.len() && slice[i].is_ascii_digit() {
        i += 1;
    }
    std::str::from_utf8(&slice[start..i]).ok()?.parse().ok()
}
