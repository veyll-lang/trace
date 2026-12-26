# Veyll Trace Patch Batches Playbook (`PATCHES.md`)

> **Tagline:** Inspect every timeline. Reverse every tick.  
> **Scope:** Version-agnostic guide for designing, sequencing, and shipping incremental patch batches between any two minor releases of `veyll-lang/trace`.

---

## 1. Philosophy & Scope

Minor releases deliver major architectural milestones (new scalability layers, full DAP parity, TUI/Web workbenches, temporal slicing, cryptographic proof tooling). **Patch releases** bridge the gap between minor releases by steadily paying down technical debt, deepening the query/watch evaluator, hardening Merkle verification and determinism, and closing UX parity gaps across CLI, TUI, DAP, and Web frontends.

Every patch batch MUST follow four rules:

1. **Strictly Additive & Non-Breaking:** Patches never break existing `veyl-trace` CLI flags, `--json` output schemas, `.vyltrace` compatibility, or DAP capabilities.
2. **Version-Agnostic & Demand-Driven:** No workstream is pinned to a specific release number; any batch can be pulled in whenever a milestone leaves room for polish or real-world traces expose a gap.
3. **Zero Ambient Nondeterminism & Safe Rust Core:** Every patch preserves `BTreeMap`/`BTreeSet` ordering, canonical IEEE-754 float normalization (`canonical_f64_bits`), `#![forbid(unsafe_code)]` in `trace-core` and `trace-dap`, and zero external CDNs in `trace-web`.
4. **Atomic & Independently Verified:** Each patch ships one cohesive slice with its own unit/integration tests, `CHANGELOG.md` entry, and clean `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings`, and `cargo test --workspace` passes.

---

## 2. Evergreen Patch Workstreams

### Workstream A — Core Engine, Query Language & Watch Expressions (`trace-core`)
Deepen temporal querying, expression evaluation, and breakpoint ergonomics without breaking existing syntax:

- **Query Language Expansion:**
  - Add set/collection predicates (`in`, `contains`, `starts_with`, `ends_with`, `is_empty`).
  - Add built-in pure functions for queries and watches (`abs()`, `min()`, `max()`, `len()`).
  - Support result ordering and bounding (`order by tick desc`, `limit N`).
  - Improve query and breakpoint parse error messages with exact character offsets and syntax hints.
- **Watch & Path Evaluator Hardening:**
  - Handle edge cases in deeply nested `Struct`, `Enum`, `Map`, `List`, and `Tuple` paths (negative or out-of-bounds indices, escaped quotes in map keys).
  - Support `Enum` variant/payload inspection in path expressions.
  - Add `delta(Path, k)` for multi-tick differences (`Path(t) - Path(t - k)`).
- **Cursor & Breakpoint Polish:**
  - Add `goto_next_change(<path>)` and `goto_prev_change(<path>)` helpers on `TraceCursor`.
  - Support named/tagged breakpoints so `BreakpointHit` reports both the label and evaluated condition.

---

### Workstream B — Merkle Integrity, Diffing & Compliance Exporters (`trace-core`, `veyl-trace`)
Strengthen cryptographic verification, structural diffing, and machine-readable CI outputs:

- **Integrity Diagnostics:**
  - Pinpoint exact mutated or missing state keys alongside `TickRootHash` mismatches when `verify` fails.
  - Expose `MerkleProof` generation and verification helpers for individual `(timeline_id, tick, key)` cells.
  - Add `--strict` verification mode to fail on legacy schema versions or non-canonical metadata.
- **Diffing Refinements:**
  - Add key-level filters (`--ignore-keys <k1,k2>`, `--only-keys <k1,k2>`) to `diff`.
  - Add side-by-side / unified text formatting and summary statistics (`changed_ticks`, `unchanged_ticks`).
- **Exporter Parity & Formatting:**
  - Expand `export` formats (Markdown summary tables, JSON-Lines diff streams) with guaranteed byte-for-byte determinism.
  - Enrich SARIF (`VYL-VERIFY-001`, `VYL-QUERY-001`) and JUnit XML properties with timeline counts, tick ranges, and short state hashes.

---

### Workstream C — Live Streaming Bridge & Large-Trace Performance (`trace-engine`, `trace-core`)
Keep memory usage bounded and responsiveness instant as `.vyltrace` bundles grow:

- **NDJSON Stream Hardening:**
  - Handle partial/interleaved lines, graceful EOF without `SessionEnded`, and structured stderr diagnostics from `veyl debug --stream-json`.
  - Add bounded-buffer / eviction options for long-running live streams.
- **Memory & Latency Optimization:**
  - Reduce per-tick allocation overhead in `TraceCursor`, `NdjsonIngestor`, and `MerkleTree`.
  - Optimize JSON parsing and `BTreeMap` construction for traces with thousands of timelines or ticks.
- **Toolchain Discovery:**
  - Improve `find_veyl_binary()` diagnostics when `VEYL_BIN` is unset or incompatible, reporting searched paths clearly.

---

### Workstream D — DAP Protocol & Editor Ergonomics (`trace-dap`)
Polish `veyl-trace-dap` for VS Code, Neovim, and `veyll-lang/prism`:

- **Framing & Session Resilience:**
  - Harden `Content-Length` header parsing against malformed headers, unexpected EOF, and oversized payloads.
  - Return clear, structured DAP error responses when commands arrive before `launch` or after `disconnect`.
- **Variables, Scopes & Evaluation:**
  - Render nested `Struct`, `Enum`, `Map`, and `List` values as expandable DAP `variablesReference` trees instead of flat strings.
  - Support watch/query evaluation in `evaluate` across all contexts (`watch`, `hover`, `repl`).
  - Provide `exceptionInfo` payloads with constraint name, violation tick, and counterexample value on prune stops.
- **Editor Integration:**
  - Maintain verified launch/attach configuration snippets and capability tests for reverse stepping (`stepBack`, `reverseContinue`).

---

### Workstream E — TUI Workbench & Offline Web Inspector UX (`trace-tui`, `trace-web`)
Refine both interactive frontends while preserving Veyll's understated, scientific aesthetic:

- **TUI Workbench (`trace-tui`):**
  - Add a `?` keybinding help overlay and status-bar hints for all prompt modes.
  - Improve composite value rendering, horizontal scrolling for wide hashes/values, and watch management (edit/remove individual watches).
  - Respect `NO_COLOR=1` and high-contrast terminal palettes while keeping `●`/`▲`/`✕` markers intact.
  - Support copying the current `(timeline_id, t)` snapshot or diff summary.
- **Offline Web Inspector (`trace-web`):**
  - Enforce zero external network requests (`http://` / `https://` CDN checks in unit tests).
  - Improve 1:2-slope SVG bifurcation graph legibility on dense traces (tooltips, converged edge curves, pruned node callouts).
  - Add keyboard navigation (`←`/`→` tick step, `↑`/`↓` timeline switch), URL-fragment deep links (`#tl=9&t=2`), and a reduced-motion toggle honouring `prefers-reduced-motion: reduce`.
  - Keep dark/light `[data-theme]` tokens synchronized with `assets/veyll-tokens.css`.

---

### Workstream F — Fixtures, Regression Hardening & Accessibility
Continuously expand the verification safety net between minor releases:

- **Real `.vyltrace` Fixture Coverage:**
  - Generate and commit real `.vyltrace` fixtures from additional `veyll/examples/*.vyl` programs (including `Struct`, `Enum`, `Map`, `List`, `Float`, and `TimelineConverged` cases).
- **Snapshot & Determinism Gates:**
  - Lock CLI `--json`, SARIF, JUnit, DOT, Mermaid, CSV, and NDJSON outputs against unintended formatting drift.
  - Verify repeated runs of `verify`, `diff`, `query`, and `export` produce byte-for-byte identical outputs.
- **Parser & Protocol Fuzzing:**
  - Add property and fuzz tests for `.vyltrace` JSON, `parse_breakpoint`, `eval_watch_expr`, `execute_query`, `NdjsonIngestor`, and `read_dap_message` (never panic on malformed UTF-8 or adversarial input).
- **WCAG 2.1 AA Accessibility:**
  - Audit every new CLI, TUI, and Web view to ensure status is never encoded by colour alone—always pair colour with `●` (Verified/Active), `▲` (Branched/Converged), and `✕` (Violated/Pruned/Tampered).

---

## 3. Structuring Patch Batches Between Minor Releases

When planning a sequence of patches between two minor releases, interleave workstreams to keep momentum balanced and avoid accumulating single-area debt:

| Batch Role | Focus | Typical Cadence |
| :--- | :--- | :--- |
| **Query & Watch Ergonomics** | Close expression/predicate edge cases and improve parse diagnostics | Early in patch cycle |
| **Integrity, Diff & CI Hardening** | Enrich `verify`/`diff` diagnostics, `MerkleProof` helpers, and SARIF/JUnit/export parity | Mid-cycle (repeatable) |
| **Frontend Polish (TUI / Web / DAP)** | Expandable variables, TUI help/navigation, Web SVG/keyboard/theme polish | Mid-cycle |
| **Fixtures & Regression Gate** | Add real `.vyltrace` fixtures, parser fuzz/property tests, and WCAG/no-CDN checks | End of patch cycle |

---

## 4. Mandatory Per-Patch Quality Gate Checklist

Before committing and pushing any patch:

- [ ] **Scoped & Deterministic:** Changes are minimal, modular, free of `HashMap`/`HashSet` in hashed/serialized paths, and preserve `#![forbid(unsafe_code)]` in `trace-core` and `trace-dap`.
- [ ] **Offline & Accessible:** `trace-web` contains zero external CDN references, and all UI/CLI outputs pair semantic colours with `●`/`▲`/`✕` markers.
- [ ] **All Checks Pass:** `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, and `cargo test --workspace` pass with **0 compiler warnings**.
- [ ] **Docs & Metadata:** `Cargo.toml` workspace version is bumped and `CHANGELOG.md` has a dated entry.
- [ ] **Commit Hygiene:** Commit uses `.gitmessage` conventional format (`<type>(<scope>): <subject>`) without embedding version numbers, phases, or tiers in commit titles.
