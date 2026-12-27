# Changelog

All notable changes to `veyll-lang/trace` are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [1.0.1] - 2026-12-28

### Changed
- `trace-web`: Cleaned up header badges, improved Timelines rail, scrubber, and DAG container spacing, and added explicit error handling to `runExplain()`.
- Updated repository licensing to dual `MIT` / `Apache-2.0` (`LICENSE-MIT`, `LICENSE-APACHE`), standardized `.gitignore`, and synced README file-type icons.

## [1.0.0] - 2026-12-26

### Added
- **General Availability:** Frozen `veyl-trace` CLI flags, `--json` schemas, `veyl-trace-dap` capabilities, and `.vyltrace` v1.0.0 verification semantics with an 18-month LTS commitment ([docs/CONTRACTS_V1.md](docs/CONTRACTS_V1.md)).
- **Standalone Conformance Corpus:** Added [conformance/manifest.json](conformance/manifest.json), 6 `.vyltrace` conformance vectors, and `cargo test -p veyl-trace --test conformance` wired into CI.
- **Migration & Operator Guide:** Added [docs/MIGRATION_AND_OPERATORS.md](docs/MIGRATION_AND_OPERATORS.md) covering `0.x -> 1.0` upgrades, CI/CD SARIF/proof/audit pipelines, and IDE DAP setup.

## [0.9.0] - 2026-12-26

### Added
- `trace-dap` & `trace-web`: Enforced `MAX_DAP_CONTENT_LENGTH` (16 MiB) / `MAX_DAP_HEADER_LINES` (64), HTTP URL/path-traversal guards (`414`/`400`), and strict CSP/security headers (`Content-Security-Policy`, `X-Content-Type-Options`, `X-Frame-Options`, `Referrer-Policy`).
- `trace-web` & Docs: Added ARIA landmarks/labels (`role="tablist"`, `role="tab"`, `aria-live="polite"`) and published [docs/SECURITY_AUDIT.md](docs/SECURITY_AUDIT.md) and [docs/WCAG_AUDIT.md](docs/WCAG_AUDIT.md).
- `veyl-trace`: Added `completions <bash|zsh|fish|powershell|elvish>` and `manpage` subcommands, plus `NO_COLOR=1` WCAG verification tests.
- CI/Release: Added `.github/workflows/release.yml` generating release binaries, shell completions, `veyl-trace.1`, `sbom.cdx.json`, and `SHA256SUMS`.

## [0.8.4] - 2026-12-26

### Added
- Generated `fixtures/parallel_consensus.vyltrace` from `veyll/examples/parallel_consensus.vyl` and added end-to-end integration tests for strict verification, `where changed_any`, and audit receipt roundtrips.

## [0.8.3] - 2026-12-26

### Added
- `trace-web`: Added `GET /api/audit` endpoint returning a tamper-evident `AuditReceipt` JSON payload.
- `trace-tui`: Added `:audit` command palette action reporting Merkle verification summary and timeline count.
- `trace-dap`: Added `audit` expression evaluation returning the trace's `VerificationReport::summary_line()`.

## [0.8.2] - 2026-12-26

### Added
- `trace-core::audit`: Added `AuditReceipt::summary_line()` and `BatchProofReport::summary_line()`, and wired `BatchProofReport::summary_line()` into `veyl-trace verify-proof`.

## [0.8.1] - 2026-12-26

### Added
- `trace-core::watch`: Added `contains()`, `starts_with()`, and `ends_with()` built-in functions.
- `trace-core::query`: Added `changed_any` predicate matching any tick with at least one state delta.

## [0.8.0] - 2026-12-26

### Added
- `trace-core::audit`: Added `ProofAttestation`, `verify_proof_attestation`, `verify_proof_directory`, `AuditReceipt`, and `verify_audit_receipt` for portable cryptographic proofs and tamper-evident audit receipts.
- `veyl-trace`: Added `prove`, `verify-proof` (single & `--dir` batch), and `audit` (generate & `--verify`) subcommands.
- `trace-core` & `fuzz`: Added `criterion` cursor/Merkle benchmarks (`cursor_bench.rs`) and 4 `cargo-fuzz` targets (`fuzz_vyltrace_json`, `fuzz_query_parser`, `fuzz_ndjson_ingestor`, `fuzz_dap_framing`).
- CI: Added `benchmarks-build`, `cross-platform-determinism`, and `compare-determinism` jobs in `.github/workflows/ci.yml`.

## [0.7.4] - 2026-12-26

### Added
- Generated `fixtures/distributed_commit.vyltrace` from `veyll/examples/distributed_commit.vyl` and added end-to-end integration tests for `verify --strict`, `explain --format sarif`, and deterministic HTML export.

## [0.7.3] - 2026-12-26

### Added
- `trace-tui`: Added `:explain` command palette action surfacing the active tick's causality & divergence summary.
- `trace-web`: Added `GET /api/explain/all` returning sorted violation reports for all pruned trajectories.
- `trace-dap`: Added `explain` expression evaluation returning the active timeline/tick causality summary.

## [0.7.2] - 2026-12-26

### Added
- `trace-core::ci_report`: Added `violation_to_sarif` emitting SARIF v2.1.0 (`VYL-CAUSAL-001`) for violation reports.
- `veyl-trace`: Added `--format sarif` to `veyl-trace explain`.

## [0.7.1] - 2026-12-26

### Added
- `trace-core::watch`: Added `avg(a, b)` and `neg(x)` built-in functions.
- `trace-core::causality`: Added `explain_all_pruned` returning sorted violation reports for all pruned trajectories.

## [0.7.0] - 2026-12-26

### Added
- `trace-core::causality`: Added `backward_temporal_slice`, `minimal_divergence_analysis`, `extract_counterexample_witness` (with surviving parameter bounds), `evaluate_what_if` / `parse_what_if_spec`, and `explain_violation` / `ViolationReport::to_markdown`.
- `veyl-trace`: Added `veyl-trace explain` subcommand with `--timeline`, `--tick`, `--predicate`, `--what-if <KEY=VAL@TICK>`, `--constraint`, and `--format text|markdown|json`.
- `trace-web`: Added `GET /api/explain` endpoint and `[4] Causality & Explain` interactive tab in the offline web inspector.

## [0.6.4] - 2026-12-26

### Added
- Generated `fixtures/decimal_ledger.vyltrace` from `veyll/examples/decimal_ledger.vyl` and added end-to-end integration tests for strict verification, `is_initial`/`has_branch` queries, and deterministic HTML export.

## [0.6.3] - 2026-12-26

### Added
- `trace-tui`: Added `Home` / `End` keys to jump to the first/last tick of the active timeline and `:bookmarks` command palette listing.
- `trace-web`: Added `GET /api/stats` endpoint returning timeline/tick/pruned/converged counts and Merkle validity.
- `trace-dap`: Added `modules` DAP request handler returning the loaded `.vyltrace` module descriptor.

## [0.6.2] - 2026-12-26

### Changed
- `trace-core::diff`: Added `TraceDiffReport::summary_line()` and wired it into `veyl-trace diff` text output.
- `trace-web`: Aligned `runDiff()` in `index.html` with `TraceDiffReport` JSON fields (`identical`, `first_diverging_timeline`, `first_diverging_tick`, `diverging_ticks`, `state`, `before`, `after`).

## [0.6.1] - 2026-12-26

### Added
- `trace-core::watch`: Added `sign()`, `mod()`, and `to_str()` built-in functions.
- `trace-core::query`: Added `is_initial` and `has_branch` temporal predicates.

## [0.6.0] - 2026-12-26

### Added
- `trace-web`: Added `GET /api/diff?left=<id1>&right=<id2>`, `GET /api/heatmap` (`build_heatmap`), and `render_standalone_html` for zero-CDN self-contained offline HTML reports.
- `trace-web` UI: Added pan/zoom 1:2-slope DAG viewport with timeline limit/filter, interactive state-mutation heatmap, clickable `MerkleProof` explorer, side-by-side cross-timeline diff view, `#tl=<id>&t=<tick>&key=<var>` deep links, and offline embedded bundle support.
- `veyl-trace`: Added `--format html` to `veyl-trace export` generating deterministic, zero-CDN standalone HTML inspector reports.

## [0.5.4] - 2026-12-26

### Added
- Generated `fixtures/verified_escrow.vyltrace` and added integration tests for `--format json-diff` and `verified_escrow.vyltrace` verification.

## [0.5.3] - 2026-12-26

### Added
- `trace-tui`: Added `:goto <t>` and `:tl <id>` command palette navigation plus `X` to clear bookmarks.
- `trace-dap`: Added `stepOut` request jumping to the next branch event or final tick.
- `trace-web`: Added `GET /api/proof?timeline=<id>&tick=<t>&key=<var>` endpoint returning verified `MerkleProof` payloads.

## [0.5.2] - 2026-12-26

### Added
- `trace-core::merkle`: Added `VerificationReport::summary_line()` formatting `● VERIFIED` / `✕ TAMPERED` summaries.
- `trace-core::export` & `veyl-trace`: Added deterministic `ExportFormat::JsonDiff` (`--format json-diff`) transition delta streams.

## [0.5.1] - 2026-12-26

### Added
- `trace-core::watch`: Added `sqrt()` and `pow()` built-in math functions.
- `trace-core::query`: Added `not_empty(<path>)` and `is_final` predicates.

## [0.5.0] - 2026-12-26

### Added
- `trace-tui::theme`: Added `ThemeMode` (`Dark`, `Light`, `NoColor`) aligned with `assets/veyll-tokens.css` and `t` toggle.
- `trace-tui::app` & `trace-tui::ui`: Added 3-view workbench (`1:State` collapsible composite tree, `2:Diff` side-by-side timeline comparison, `3:Matrix` constraint-plane matrix), `:` command palette, `m`/`'` tick bookmarks, `n`/`N` query-hit jumping, and `y`/`Y` JSON/Markdown snapshot copy.

## [0.4.4] - 2026-12-26

### Added
- Generated `fixtures/protocol_fsm.vyltrace` and added integration tests for `diff --unified` and SARIF `runs[0].properties`.

## [0.4.3] - 2026-12-26

### Added
- `trace-dap`: Added `supportsFunctionBreakpoints` and `setFunctionBreakpoints` (mapping branch names to `Breakpoint::OnBranch`).
- `trace-tui`: Added live cursor progress percentage in the header bar.
- `trace-web`: Added dashed convergence edges (`▲`, `#2CC7D0`) and pruned node markers (`✕`, `#F45B69`) to the SVG bifurcation graph.

## [0.4.2] - 2026-12-26

### Added
- `trace-core::merkle`: Added `verify_key_proof()` for verifying per-key `MerkleProof` attestations against a `.vyltrace` bundle.
- `trace-core::ci_report`: Added `runs[0].properties` to SARIF v2.1.0 and `<properties>` metadata blocks to JUnit XML outputs.
- `veyl-trace`: Added `--unified` flag to `diff` using `format_unified_diff`.

## [0.4.1] - 2026-12-26

### Added
- `trace-core::watch`: Added `floor()`, `ceil()`, `to_int()`, and `to_float()` built-in functions.
- `trace-core::query`: Added `has_key(<path>)` predicate.
- `trace-core::breakpoint`: Added `parse_labeled_breakpoint()` supporting `[label] <expr>` syntax.

## [0.4.0] - 2026-12-26

### Added
- `trace-dap::source_map`: `VylSourceIndex` mapping `state`, `constraint`/`invariant`, and `branch`/`~>` declarations in `.vyl` files to exact `(line, column)` stack frame spans.
- `trace-dap::server`: Full DAP request parity (`attach`, `restart`, `pause`, `dataBreakpointInfo`, `setDataBreakpoints`, `completions`, logpoints with `{expr}` watch interpolation, `hitCondition` breakpoints, and `supportsStepBack` reverse-stepping conformance).
- `editors/`: Added launch/attach presets and capability manifests for VS Code, Neovim (`nvim-dap`), and `veyll-lang/prism`.

## [0.3.4] - 2026-12-26

### Added
- Generated `fixtures/orderbook.vyltrace` and added adversarial no-panic regression tests for truncated/corrupted `.vyltrace.idx` and `.vyltrace.zst` inputs.

## [0.3.3] - 2026-12-26

### Added
- `trace-dap`: Added `loadedSources` request and strict condition validation in `setBreakpoints` (returning `verified: false` with diagnostic message on invalid expressions).
- `trace-tui`: Added `n` / `p` keybindings to jump to next/previous state variable changes and updated `?` help overlay.
- `trace-web`: Added `Copy JSON` button in the State Snapshot panel.

## [0.3.2] - 2026-12-26

### Added
- `trace-core::indexed`: Added `IndexedTraceReader::verify_source_blake3()` to validate the `.vyltrace` file's BLAKE3 digest against the `.idx` header.
- `trace-core::diff`: Added `format_unified_diff()` for deterministic unified text diff output.
- `veyl-trace`: Added `decompress` subcommand and `inspect --indexed --verify-hash`.

## [0.3.1] - 2026-12-26

### Added
- `trace-core::query`: Added `is_empty(<path>)` predicate and `order by timeline [asc|desc]`.
- `trace-core::watch`: Added `clamp(val, lo, hi)` and `round(val)` built-in functions.
- `trace-core::cursor`: Added `tick_count()` and `progress_pct()` helpers.

## [0.3.0] - 2026-12-26

### Added
- `trace-core::model`: Transparent Zstandard `.vyltrace.zst` compression/decompression (`to_zstd_bytes`, `from_zstd_bytes`, `save_file`, `from_file` magic-byte detection).
- `trace-core::indexed` & `spec/VylTraceIndexSpec.md`: Frozen `VYLIDX01` binary checkpoint sidecar format (`.vyltrace.idx`), single-pass `TraceIndex::build_from_file`, and $O(\log T)$ lazy `IndexedTraceReader`.
- `trace-core::ndjson` & `trace-engine`: `RetentionPolicy` (`--max-ticks`) bounded ring-buffer eviction and non-blocking `LiveStreamHandle` over `veyl debug --stream-json`.
- `veyl-trace`: Added `index`, `compress`, `inspect --indexed`, and `--max-ticks` on `inspect` and `tui`.

## [0.2.4] - 2026-12-26

### Added
- Generated additional real `.vyltrace` fixtures (`escrow.vyltrace`, `vault.vyltrace`) and added adversarial no-panic parser tests across `parse_breakpoint`, `eval_watch_expr`, `execute_query`, `NdjsonIngestor`, and malformed DAP `Content-Length` framing.

## [0.2.3] - 2026-12-26

### Added
- `trace-dap`: Expandable nested `variablesReference` trees for `Struct`, `Map`, `List`, `Tuple`, and `Enum` values, plus `exceptionInfo` returning constraint violation witnesses.
- `trace-tui`: Added `?` keybinding help overlay and `NO_COLOR` high-contrast terminal support preserving `●`/`▲`/`✕` markers.
- `trace-web`: Added keyboard scrubbing (`ArrowLeft`/`ArrowRight`/`ArrowUp`/`ArrowDown`), URL-fragment deep links (`#tl=<id>&t=<tick>`), and `Motion` reduced-motion toggle.

## [0.2.2] - 2026-12-26

### Added
- `trace-core::merkle`: Added `verify_trace_strict` (rejecting legacy `0.3`/`0.3.0` schemas) and `prove_tick_key` for per-key `MerkleProof` generation.
- `trace-core::diff`: Added `ignore_keys` and `only_keys` filters plus `changed_ticks` / `unchanged_ticks` summary counts.
- `trace-core::export`: Added deterministic `ExportFormat::Markdown` summary table export (`veyl-trace export --format markdown`).
- `veyl-trace`: Added `--strict` to `verify` and `--ignore-keys` / `--only-keys` to `diff`.

## [0.2.1] - 2026-12-26

### Added
- `trace-core::watch`: Added `Enum` path resolution (`.variant`, `.enum_name`, `[i]`), `abs()`, `min()`, `max()`, `len()`, and 2-argument `delta(Path, k)`.
- `trace-core::query`: Added `contains`, `starts_with`, `ends_with`, `in [...]`, `order by tick [asc|desc]`, and `limit <N>` clauses.
- `trace-core::cursor`: Added `goto_next_change` and `goto_prev_change` helpers.

## [0.2.0] - 2026-12-26

### Added
- `trace-core::watch`: Nested `Struct`/`Map`/`List`/`Tuple` path resolution (`Account.Balance`, `Queue[0]`, `Map["key"]`), temporal indexing (`Balance(t - 1)`), `delta(Path)`, and arithmetic watch evaluation.
- `trace-core::query`: Composable boolean query parser (`AND`/`OR`/`NOT`, parentheses), regex predicates (`=~`, `!~`), `between t=a..b`, `changed(<path>)`, and `select` projection.
- `trace-core::diff`: Cross-timeline diffing (`diff_timelines`), `DiffOptions` (`structural_only`, `ignore_metadata`, `all_ticks`), and `DivergingTick` reporting.
- `trace-core::ci_report`: SARIF v2.1.0 and JUnit XML exporters for `verify` and `query`.
- `trace-engine`, `trace-dap`, `trace-tui`, `trace-web`, `veyl-trace`: Integrated composite watch evaluation across engine/DAP/TUI (`w`/`W` keybindings), `--format sarif|junit`, `--timelines`/`--structural`/`--ignore-metadata`/`--all-ticks` on `diff`, and `--open` on `serve`.

## [0.1.0] - 2026-12-26

### Added
- `trace-core`: `.vyltrace` v1.0.0 loader (with `0.3`/`0.3.0` compatibility), exact BLAKE3 Merkle verifier matching `veyl-runtime`, $O(1)$ bidirectional `TraceCursor`, conditional temporal breakpoints, deterministic `diff_traces`, temporal `execute_query`, NDJSON stream ingestor, and DOT/Mermaid/NDJSON/CSV exporters.
- `trace-engine`: `TraceSession` bridging `.vyltrace` bundles and live `veyl debug --stream-json` invocations with watch expression evaluation.
- `trace-dap` (`veyl-trace-dap`): Full JSON-RPC DAP server supporting `supportsStepBack`, `reverseContinue`, timelines mapped to DAP threads, Merkle/constraint scopes, and conditional/prune breakpoints over stdio or TCP.
- `trace-tui`: Keyboard-driven Ratatui debugger using Veyll dark-first tokens and `●`/`▲`/`✕` accessibility markers.
- `trace-web`: Offline zero-CDN local HTTP inspector (`veyl-trace serve`) with interactive 1:2-slope SVG timeline graph, scrubber, state diff table, and query bar.
- `veyl-trace`: Unified CLI binary with `inspect`, `verify`, `diff`, `query`, `tui`, `serve`, `dap`, and `export` subcommands.
