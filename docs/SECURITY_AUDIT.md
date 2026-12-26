# Veyll Trace Security Audit (`v0.9.0`)

**Scope:** `trace-core`, `trace-engine`, `trace-dap`, `trace-web`, `trace-tui`, `veyl-trace`

## 1. Memory Safety & Determinism Boundaries
- `#![forbid(unsafe_code)]` is enforced at the crate root in both `crates/trace-core/src/lib.rs` and `crates/trace-dap/src/lib.rs` and verified in CI (`safety-and-offline-audit`).
- `BTreeMap` and `BTreeSet` are used exclusively across `trace-core` (no `HashMap` or `HashSet`), eliminating hash-flooding DoS vectors and ensuring deterministic iteration/serialization.

## 2. `trace-dap` Protocol Framing Hardening
- `read_dap_message` in `crates/trace-dap/src/transport.rs` enforces:
  - `MAX_DAP_CONTENT_LENGTH = 16 * 1024 * 1024` (16 MiB) before allocating the payload buffer, preventing OOM from forged `Content-Length` headers.
  - `MAX_DAP_HEADER_LINES = 64` before `\r\n\r\n`, preventing unbounded header-line loops.
  - Strict UTF-8 payload validation and structured `Err` returns on malformed framing or unexpected EOF.

## 3. `trace-web` Local HTTP Server Hardening
- `serve_web` binds exclusively to loopback `127.0.0.1:<port>` (never `0.0.0.0`) and permits HTTP `GET` only (`405 Method Not Allowed` for all other methods).
- `route_request` rejects:
  - URLs exceeding `8192` bytes (`414 URI Too Long`).
  - Path-traversal sequences (`..`, `400 Bad Request`).
- All responses attach strict security headers:
  - `Content-Security-Policy: default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; img-src 'self' data:; connect-src 'self'`
  - `X-Content-Type-Options: nosniff`
  - `X-Frame-Options: DENY`
  - `Referrer-Policy: no-referrer`
- `index.html` and `render_standalone_html` contain zero external network requests or CDNs, verified by `test_offline_html_has_zero_cdns` and CI.

## 4. Untrusted `.vyltrace`, Zstd, Index & NDJSON Parsing
- Corrupted `.vyltrace.idx` headers and invalid `.vyltrace.zst` frames return structured `TraceError` values without panicking (`test_v034_corrupted_index_and_zstd_return_err`).
- Embedded JSON in `render_standalone_html` escapes `</` as `<\/` to prevent premature `</script>` tag injection.
- Four `cargo-fuzz` targets (`fuzz_vyltrace_json`, `fuzz_query_parser`, `fuzz_ndjson_ingestor`, `fuzz_dap_framing`) exercise parser entrypoints against arbitrary byte streams.
