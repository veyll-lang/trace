# Veyll Trace Roadmap (`v0.1.0` → `v1.0.0`)

**Last updated:** 2026-12-26  
**Repository:** `veyll-lang/trace`  
**Tagline:** *Inspect every timeline. Reverse every tick.*  
**Accent Colour:** `#E5A93C` *(Constraint Amber)* / Light: `#B57812` *(Ochre)*

This roadmap defines the release progression for **Veyll Trace** (`veyl-trace`, `veyl-trace-dap`, `trace-core`, `trace-engine`, `trace-dap`, `trace-tui`, `trace-web`) from `0.1.0` to `1.0.0`. Trace consumes the frozen `.vyltrace` v1.0.0 wire format and `veyl debug --stream-json` NDJSON streams produced by [`veyll-lang/veyll`](https://github.com/veyll-lang/veyll) without duplicating the compiler.

---

## Phase Overview

| Phase | Status | Focus |
| :--- | :--- | :--- |
| **0.1.0** | Completed | Core 6-crate workspace, `.vyltrace` v1.0.0 + `0.3`/`0.3.0` loader, BLAKE3 Merkle verifier, $O(1)$ bidirectional cursor, CLI, DAP, TUI, offline Web inspector |
| **0.2.0** | Completed | Rich temporal query language, composite watch expressions, multi-timeline diffing, CI SARIF/JUnit exports |
| **0.3.0** | Completed | Live non-blocking NDJSON streaming, ring-buffer retention, binary `.vyltrace.idx` checkpoint index, `.vyltrace.zst` bundles |
| **0.4.0** | Completed | Full DAP parity (`dataBreakpoints`, `exceptionInfo`, `.vyl` source-span mapping, logpoints) & VS Code / Neovim / Prism integration |
| **0.5.0** | Completed | Advanced Ratatui TUI workbench (side-by-side timeline diff, composite value tree, constraint-plane matrix, bookmarks) |
| **0.6.0** | Completed | Interactive Web Inspector upgrade (zoom/pan 1:2-slope DAG for 1,000+ timelines, mutation heatmap, `MerkleProof` explorer, HTML export) |
| **0.7.0** | Completed | Backward temporal slicing, constraint causality analysis, minimal divergence root-cause, SMT counterexample witness viewer |
| **0.8.0** | Completed | Standalone `MerkleProof` CLI (`prove`/`verify-proof`), tamper-evident audit bundles, `criterion` $O(1)$ benchmarks, `cargo-fuzz` targets |
| **0.9.0** | Completed | Release candidate, parser/DAP/HTTP security audit, WCAG 2.1 AA audit, signed Tier-1 binaries, shell completions & man pages |
| **1.0.0** | Completed | Production GA, frozen CLI/JSON/DAP contracts, `.vyltrace` v1.0.0 stability guarantee, SemVer commitment, 18-month LTS |

---

## Releases (`0.1.0` → `1.0.0`)

### 0.1.0 — Core Temporal Engine & CLI Foundation (Completed)

- [x] 6-crate Rust workspace (`trace-core`, `trace-engine`, `trace-dap`, `trace-tui`, `trace-web`, `veyl-trace`) with strict `BTreeMap`/`BTreeSet` determinism and `#![forbid(unsafe_code)]` in `trace-core` and `trace-dap`
- [x] `.vyltrace` v1.0.0 loader & validator with backward compatibility for `0.3` / `0.3.0` and `migrate_to_v1`
- [x] Bit-for-bit BLAKE3 Merkle state tree & IEEE-754 canonical float normalization (`canonical_f64_bits`) matching `veyl-runtime`
- [x] $O(1)$ bidirectional `TraceCursor` (`step_forward`, `step_back`, `goto_tick`, `goto_hash`, `continue_forward`, `reverse_continue`, `switch_timeline`)
- [x] Conditional temporal breakpoints (`Balance(t) < 200`, `on prune`, `on converge`, `on branch <name>`, `on change <var>`, `at tick <t>`)
- [x] Structural & cryptographic `diff_traces`, temporal `execute_query`, incremental `NdjsonIngestor`, and deterministic DOT / Mermaid / NDJSON / CSV exporters
- [x] `TraceSession` bridging `.vyltrace` bundles and live `veyl debug --stream-json` invocations
- [x] `veyl-trace-dap` JSON-RPC server (`supportsStepBack: true`, `reverseContinue`, timelines as threads, Merkle/constraint scopes)
- [x] `trace-tui` Ratatui debugger and `trace-web` offline zero-CDN local inspector (`veyl-trace serve`)
- [x] Real `.vyltrace` fixtures (`ledger`, `consensus`, `pendulum`) and end-to-end unit + integration tests

### 0.2.0 — Rich Query Language, Watch Expressions & Multi-Timeline Diffing (Completed)

- [x] **Composable Temporal Queries:** Boolean combinators (`AND`/`&&`, `OR`/`||`, `NOT`/`!`), parenthesized grouping, regex predicates (`=~`, `!~`), temporal window predicates (`between t=<start>..<end>`), `changed(<path>)`, and `select` column projection
- [x] **Composite Watch Expressions:** Nested field/index path resolution (`Account.Balance`, `Queue[0]`, `Map["key"]`), temporal indexing (`X(t - 1)`), `delta(Path)`, and arithmetic (`+`, `-`, `*`, `/`) in `trace-core`, `trace-engine`, `trace-dap`, and `trace-tui` (`w` / `W`)
- [x] **Cross-Timeline & Multi-Run Diffing:** `veyl-trace diff --timelines <ID1,ID2>` for comparing two timelines inside the same `.vyltrace`, plus `--structural`, `--ignore-metadata`, and `--all-ticks` modes
- [x] **CI & Compliance Exporters:** Deterministic SARIF v2.1.0 and JUnit XML outputs (`--format sarif|junit`) for `verify` and `query`
- [x] **Quick Browser Launch:** Added `--open` to `veyl-trace serve` to open the offline web inspector automatically

### 0.3.0 — Live Streaming Engine & Large-Trace Scalability (Completed)

- [x] **Incremental Live Attachment:** Non-blocking `LiveStreamHandle` streaming reader over `veyl debug --stream-json` allowing inspection and snapshot queries while `.vyl` executions are in progress
- [x] **Ring-Buffer & Retention Policy:** `RetentionPolicy` (`--max-ticks`) and bounded eviction mode for long-running `--stream-json` and large-trace sessions
- [x] **Million-Tick Scalability:** Single-pass `TraceIndex` and lazy `IndexedTraceReader` with $O(\log T)$ binary-search checkpoint seeking and direct single-tick byte-offset reads (`veyl-trace inspect --indexed`)
- [x] **Checkpoint Index Format Spec:** Documented the frozen `VYLIDX01` `.vyltrace.idx` binary sidecar layout in [spec/VylTraceIndexSpec.md](spec/VylTraceIndexSpec.md)
- [x] **Compressed Replay Bundles:** Transparent Zstandard-compressed `.vyltrace.zst` support (`veyl-trace compress`, `VylTrace::from_file`/`save_file`) preserving identical BLAKE3 Merkle roots

### 0.4.0 — Full DAP Parity & Editor Ecosystem Integration (Completed)

- [x] **Complete DAP Request Surface:** `attach`, `restart`, `pause`, `setDataBreakpoints` / `dataBreakpointInfo` (break on state variable mutation), `completions`, `loadedSources`, and `exceptionInfo` returning full constraint witness details
- [x] **Reverse Stepping Conformance:** Advertised and conformance-tested `supportsStepBack` (`reverseContinue`, `stepBack`) end-to-end
- [x] **Temporal Watch Expressions in DAP:** Wired the `0.2.0` `eval_watch_expr` evaluator (`X(t - 1)`, `delta(Path)`) directly into DAP `evaluate` and logpoint `{expr}` interpolation
- [x] **Source-Span Mapping:** `VylSourceIndex` maps `(timeline_id, tick, branch_event)` frames directly to `.vyl` source file line and column spans when source files are present
- [x] **Logpoints & Hit Counts:** Non-stopping trace logpoints (`output` console events) and hit-count conditions (`hitCondition >= N`) in `trace-dap`
- [x] **Editor Presets:** Launch/attach presets and capability manifest in [editors/](editors/README.md) for VS Code (`veyll-lang/vscode`), Neovim (`nvim-dap`), and Prism (`veyll-lang/prism`)

### 0.5.0 — Advanced TUI Workbench (`trace-tui`) (Completed)

- [x] **Side-by-Side Timeline Diff Pane:** Synchronized dual-timeline diff table (`Tab`/`2`/`d`, `D` to cycle comparison timeline) highlighting state divergence and Merkle root mismatches inline
- [x] **Collapsible Composite Value Tree:** `flatten_state_tree` (`[`/`]` + `Space`/`Enter`) expanding/collapsing `Struct`, `Enum`, `Map`, `List`, and `Tuple` values at `(timeline_id, t)`
- [x] **Constraint-Plane Matrix:** Dedicated matrix view (`3`/`M`) displaying timeline/constraint status across ticks `0..T` with `●`/`▲`/`✕` markers
- [x] **Command Palette & Keybinding Help (`?`):** Interactive `:` command palette (`:diff`, `:matrix`, `:state`, `:theme`, `:copy json`, `:copy md`, `:clear-watches`, `:help`, `:quit`) and `?` help overlay
- [x] **Clipboard & Snapshot Export:** `y` / `Y` copies the active `(timeline_id, t)` snapshot as JSON or Markdown
- [x] **Navigation Polish:** Persistent tick bookmarks (`m`/`'`), query-hit jumping (`n`/`N`), and Dark/Light/`NO_COLOR` palette profiles (`t`)

### 0.6.0 — Interactive Web Inspector (`trace-web`) & Visual Bifurcation Graph (Completed)

- [x] **Scalable 1:2-Slope DAG Renderer:** Interactive pan/zoom SVG/Canvas bifurcation graph supporting 1,000+ timelines with branch-group collapsing and convergence edge highlighting
- [x] **State-Mutation Heatmap:** Timeline/tick matrix showing mutation density and constraint pressure across the execution space
- [x] **Interactive `MerkleProof` Explorer:** Click any `(timeline_id, t, key)` cell to inspect its BLAKE3 inclusion path and verify it client-side
- [x] **Shareable Deep Links (URL Hash State):** Encode `timeline_id`, `t`, and selected key in the URL fragment so engineers can share exact failure frames in PRs and issues
- [x] **Keyboard Scrubbing & Reduced-Motion Toggle:** `←`/`→` tick stepping, `↑`/`↓` branch switching, and a quick toggle honouring `prefers-reduced-motion`
- [x] **Side-by-Side Diff View & Offline HTML Export:** Visual diff mode in `veyl-trace serve` plus `veyl-trace export --format html` producing a self-contained zero-CDN report

### 0.7.0 — Constraint Causality, Temporal Slicing & Counterexample Diagnostics (Completed)

- [x] **Backward Temporal Slicing:** Given a pruned tick `(timeline_id, t)` or failed predicate, compute the minimal set of prior ticks and state transitions that contributed to the violation
- [x] **Minimal Divergence Analysis:** Automated explanation of the exact branch decision (`~>`) where a pruned timeline diverged from the nearest surviving (`●`) timeline
- [x] **What-If / Counterfactual Re-evaluation:** Mutate a single input or parameter at tick $t_k$ and re-run the local constraint slice to test whether a pruned branch survives
- [x] **Exportable Violation Report:** `veyl-trace explain <file.vyltrace> --timeline <id> --tick <t>` outputting a concise Markdown/JSON root-cause summary suitable for CI comments
- [x] **SMT Counterexample Witness Integration:** Surface solver counterexample witnesses and parameter bounds alongside concrete tick snapshots

### 0.8.0 — Cryptographic Proofs, Fuzzing & Performance Benchmarks (Completed)

- [x] **Standalone Proof CLI:** `veyl-trace prove <file.vyltrace> --timeline <id> --tick <t> --key <var>` and `veyl-trace verify-proof` for portable cryptographic state attestations
- [x] **Batch Proof Verification:** `veyl-trace verify-proof --dir ./proofs/` for CI pipelines auditing multiple attestations at once
- [x] **Tamper-Evident Audit Bundles:** Signed/checksummed verification summary receipts for regulated/financial `.vyltrace` archives
- [x] **Cross-Platform Determinism Test Matrix:** CI job verifying identical BLAKE3 Merkle roots and `.vyltrace` hashes across `x86_64` Linux, `aarch64` macOS, and Windows
- [x] **Performance & Fuzzing Gates:** `criterion` benchmarks enforcing $O(1)$ cursor step latency and `cargo-fuzz` targets for `.vyltrace` JSON, temporal query parser, NDJSON ingestor, and DAP framing

### 0.9.0 — Release Candidate, Security & WCAG 2.1 AA Audits (Completed)

- [x] **Security Audit:** External/internal audit of `trace-dap` framing, `trace-web` HTTP request handling, and untrusted `.vyltrace` / NDJSON input parsing
- [x] **WCAG 2.1 AA & No-Color Audit:** Verify all CLI, TUI, and Web views pair colour with geometric markers (`●`, `▲`, `✕`), support full keyboard navigation, honour `prefers-reduced-motion: reduce`, and pass `NO_COLOR=1` / screen-reader-friendly plain output checks
- [x] **SBOM & Checksum Manifest:** Publish `SHA256SUMS` and a CycloneDX/SPDX SBOM alongside all signed Tier-1 release artifacts
- [x] **Release Engineering:** Signed Tier-1 binaries (`x86_64`/`aarch64` Linux, macOS, Windows) for `veyl-trace` and `veyl-trace-dap`, shell completions (`bash`, `zsh`, `fish`, `powershell`), and generated man pages

### 1.0.0 — General Availability & Stability Guarantee (Completed)

- [x] **Frozen Public Contracts:** Stability guarantee for `veyl-trace` CLI flags, `--json` output schemas, `veyl-trace-dap` capabilities, and `.vyltrace` v1.0.0 verification semantics
- [x] **Standalone Conformance Test Suite:** Ship a standalone `.vyltrace` v1.0.0 conformance corpus so third-party tools (IDEs, CI plugins) can verify compatibility without reading `trace` internals
- [x] **SemVer & LTS:** Strict Semantic Versioning across all 6 crates and an 18-month Long-Term Support window aligned with `veyll-lang/veyll` 1.0.0
- [x] **Migration & Operator Guide:** Complete `0.x -> 1.0` upgrade guide and CI/IDE deployment playbook

### 2.0.0 — Distributed Causal Traces & Multi-Platform Scale

- [ ] **macOS CI & Tier-1 Runner Matrix:** Re-enable `macos-latest` (`aarch64` / `x86_64`) in `.github/workflows/ci.yml` for unit, integration, and determinism verification
- [ ] **Distributed Causal Timelines:** Inspect multi-node `state X(node, t)` and Hybrid Logical Clock (HLC) causal graphs aligned with `veyll-lang/veyll` 2.0.0

---

## Cross-Cutting Standards

- **Strict Determinism:** All state maps, diff outputs, query hits, and exports use `BTreeMap` / `BTreeSet`—never `HashMap` / `HashSet` in any hashed or serialized path.
- **Memory Safety:** `#![forbid(unsafe_code)]` enforced in `trace-core` and `trace-dap`.
- **WCAG 2.1 AA Accessibility:** Never encode timeline or constraint state by colour alone; always pair colour with `●` (Verified/Active), `▲` (Branched/Converged), and `✕` (Violated/Pruned/Tampered).
- **Offline-First Web UI:** `trace-web` must never perform external network requests or rely on external CDNs.

---

*Roadmap is a living document aligned with [`veyll-lang/.github/ROADMAP.md`](https://github.com/veyll-lang/.github/blob/main/ROADMAP.md).*
