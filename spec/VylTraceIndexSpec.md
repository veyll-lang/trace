# `.vyltrace.idx` Binary Checkpoint Sidecar Format Specification

> **Status:** Frozen — `veyll-lang/trace`  
> **Magic:** `VYLIDX01` (`8` bytes)  
> **Version:** `1` (`u32` little-endian)

---

## 1. Purpose

`.vyltrace.idx` is a fixed-record binary sidecar index for `.vyltrace` JSON bundles. It enables $O(\log T)$ random-access seeking to any `(timeline_id, tick)` JSON object without parsing the entire `.vyltrace` file into memory.

---

## 2. Binary Layout

All multi-byte integers are encoded in **little-endian** byte order.

### 2.1 Header (`72` bytes)

| Offset | Size | Type | Field | Description |
| :--- | :--- | :--- | :--- | :--- |
| `0` | `8` | `[u8; 8]` | `magic` | ASCII `b"VYLIDX01"` |
| `8` | `4` | `u32` | `version` | Format version (`1`) |
| `12` | `4` | `u32` | `flags` | Reserved (`0`) |
| `16` | `8` | `u64` | `timeline_count` | Distinct surviving timelines indexed |
| `24` | `8` | `u64` | `tick_count` | Total `CheckpointRecord` entries following the header |
| `32` | `8` | `u64` | `source_size` | Exact byte length of the paired `.vyltrace` file |
| `40` | `32` | `[u8; 32]` | `source_blake3` | BLAKE3 digest of the paired `.vyltrace` file |

### 2.2 Checkpoint Records (`32` bytes each, `tick_count` entries)

Records are sorted canonically in ascending `(timeline_id, tick)` order so readers can perform $O(\log T)$ binary search directly over the record array.

| Offset | Size | Type | Field | Description |
| :--- | :--- | :--- | :--- | :--- |
| `0` | `8` | `u64` | `timeline_id` | Timeline identifier |
| `8` | `8` | `i64` | `tick` | Logical tick index `t` |
| `16` | `8` | `u64` | `byte_offset` | Byte offset of the `{` starting this `TraceTick` JSON object in `.vyltrace` |
| `24` | `4` | `u32` | `byte_len` | Byte length of the `TraceTick` JSON object (`{ ... }`) |
| `28` | `4` | `u32` | `reserved` | Reserved (`0`) |

---

## 3. Lookup Protocol

1. Validate `magic == b"VYLIDX01"`, `version == 1`, and `source_size == file_len`.
2. Binary search the sorted `CheckpointRecord` table by `(timeline_id, tick)`.
3. Seek the `.vyltrace` file handle to `byte_offset`, read `byte_len` bytes, and deserialize the single `TraceTick` JSON object.
