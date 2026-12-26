# Changelog

All notable changes to `veyll-lang/trace` are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.1.0] - 2026-12-26

### Added
- `trace-core`: `.vyltrace` v1.0.0 loader (with `0.3`/`0.3.0` compatibility), exact BLAKE3 Merkle verifier matching `veyl-runtime`, $O(1)$ bidirectional `TraceCursor`, conditional temporal breakpoints, deterministic `diff_traces`, temporal `execute_query`, NDJSON stream ingestor, and DOT/Mermaid/NDJSON/CSV exporters.
- `trace-engine`: `TraceSession` bridging `.vyltrace` bundles and live `veyl debug --stream-json` invocations with watch expression evaluation.
- `trace-dap` (`veyl-trace-dap`): Full JSON-RPC DAP server supporting `supportsStepBack`, `reverseContinue`, timelines mapped to DAP threads, Merkle/constraint scopes, and conditional/prune breakpoints over stdio or TCP.
- `trace-tui`: Keyboard-driven Ratatui debugger using Veyll dark-first tokens and `●`/`▲`/`✕` accessibility markers.
- `trace-web`: Offline zero-CDN local HTTP inspector (`veyl-trace serve`) with interactive 1:2-slope SVG timeline graph, scrubber, state diff table, and query bar.
- `veyl-trace`: Unified CLI binary with `inspect`, `verify`, `diff`, `query`, `tui`, `serve`, `dap`, and `export` subcommands.
