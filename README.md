<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="./assets/readme/veyll-trace-animated-banner.gif" />
  <source media="(prefers-color-scheme: light)" srcset="./assets/readme/veyll-trace-animated-banner-light.gif" />
  <img alt="Veyll Trace — Rewind the timeline." src="./assets/readme/veyll-trace-animated-banner.gif" width="100%">
</picture>

<br><br>

[![CI](https://github.com/veyll-lang/trace/actions/workflows/ci.yml/badge.svg)](https://github.com/veyll-lang/trace/actions/workflows/ci.yml)
[![Security](https://github.com/veyll-lang/trace/actions/workflows/security.yml/badge.svg)](https://github.com/veyll-lang/trace/actions/workflows/security.yml)
<img alt="vyltrace v1.0.0" src="assets/readme/badges/badge-vyltrace.svg" height="20">
<img alt="DAP stepBack" src="assets/readme/badges/badge-dap.svg" height="20">
<img alt="determinism strict" src="assets/readme/badges/badge-determinism.svg" height="20">
<img alt="WCAG 2.1 AA" src="assets/readme/badges/badge-wcag.svg" height="20">
<img alt="MIT / Apache-2.0" src="assets/readme/badges/badge-license.svg" height="20">

<br><br>

[Contracts & LTS](docs/CONTRACTS_V1.md) · [Operators Guide](docs/MIGRATION_AND_OPERATORS.md) · [Index Spec](spec/VylTraceIndexSpec.md) · [Security Audit](docs/SECURITY_AUDIT.md) · [WCAG Audit](docs/WCAG_AUDIT.md) · [Changelog](CHANGELOG.md)

</div>

---

**Veyll Trace** (`veyl-trace`) is the official temporal debugger, time-travel inspector, and deterministic replay engine for the [Veyll](https://github.com/veyll-lang/veyll) programming language.

Conventional debuggers are built for linear, destructive execution—once you step past a bug, prior state is gone unless you pay for heavy record-replay memory dumps. **Trace** operates natively over Veyll's immutable `(timeline_id, t)` state coordinates, making backward stepping ($t \to t - 1$), multi-branch inspection, constraint causality slicing, and BLAKE3 Merkle verification zero-cost and deterministic across platforms.

---

## Core Capabilities

| Capability | Mechanism | Guarantee |
| :--- | :--- | :--- |
| **Bidirectional Time-Travel** | $O(1)$ projection over immutable `(timeline_id, t)` snapshots | Scrub `t → t + 1`, `t → t - 1`, `goto_tick`, `goto_hash`, `stepBack`, and `reverseContinue`. |
| **Branching Timeline DAG** | Full fork (`commit`/`revert`), convergence (`▲`), and prune (`✕`) graph | Switch focus across surviving and pruned trajectories without restarting execution. |
| **Causality & What-If Slicing** | Backward temporal slice + counterfactual parameter re-evaluation | Pinpoint exact contributing ticks, witness expressions, and minimal counterfactual fixes. |
| **Cryptographic Integrity** | BLAKE3 Merkle trees + canonical IEEE-754 float normalization | Verify `.vyltrace` v1.0.0 (and legacy `0.3`/`0.3.0`), `.vyltrace.zst`, portable `.vylproof`, and `AuditReceipt`s identically on Linux & Windows. |
| **Multi-Frontend Engine** | Single deterministic Rust core (`trace-core`) | Powers headless CLI (`veyl-trace`), Ratatui TUI, DAP (`veyl-trace-dap`), and offline Web Inspector (`veyl-trace serve`). |

---

## Supported File Formats

- <img src="./assets/icons/veyll-vyltrace-icon.svg" width="16" align="absmiddle"> **`.vyltrace` / `.vyltrace.zst`** — Portable BLAKE3-verified temporal execution & replay bundle.
- <img src="./assets/icons/veyll-vylidx-icon.svg" width="16" align="absmiddle"> **`.vyltrace.idx`** — Binary $O(\log T)$ checkpoint seek index (`VYLIDX01`).
- <img src="./assets/icons/veyll-vylproof-icon.svg" width="16" align="absmiddle"> **`.vylproof`** — Standalone `MerkleProof` inclusion attestation (`veyl-trace prove`).
- <img src="./assets/icons/veyll-vyl-icon.svg" width="16" align="absmiddle"> **`.vyl`** — Veyll temporal source module for live `veyl-trace tui` / DAP source-span mapping.

---

## Installation

### Prebuilt Binaries (GitHub Releases)

Download signed release archives for **Linux** (`x86_64`, `aarch64`) and **Windows** (`x86_64`) from [GitHub Releases](https://github.com/veyll-lang/trace/releases), along with `SHA256SUMS`, CycloneDX `sbom.cdx.json`, and Sigstore Cosign signatures (`SHA256SUMS.sig`, `SHA256SUMS.pem`):

```sh
# Verify release checksums & Sigstore Cosign signature
sha256sum -c SHA256SUMS --ignore-missing
cosign verify-blob \
  --signature SHA256SUMS.sig \
  --certificate SHA256SUMS.pem \
  --certificate-identity-regexp 'https://github.com/veyll-lang/trace/.*' \
  --certificate-oidc-issuer 'https://token.actions.githubusercontent.com' \
  SHA256SUMS
```

### Build from Source (Rust 1.75+)

```sh
cargo install --git https://github.com/veyll-lang/trace veyl-trace
```

---

## Quick Start

```sh
# Verify BLAKE3 Merkle integrity across every timeline and tick
veyl-trace verify --strict examples/treasury_settlement.vyltrace

# Inspect the branching DAG and state snapshot at tick t=4
veyl-trace inspect --tick 4 examples/treasury_settlement.vyltrace

# Explain why a pruned timeline failed with backward causality & counterfactual what-if
veyl-trace explain --timeline 4 --what-if Reserve=600@0 --constraint "Reserve >= 250" examples/treasury_settlement.vyltrace

# Launch the interactive Ratatui TUI or offline local Web Inspector
veyl-trace tui examples/treasury_settlement.vyltrace
veyl-trace serve --port 7410 --open examples/treasury_settlement.vyltrace
```

```text
$ veyl-trace inspect --tick 4 examples/treasury_settlement.vyltrace

VEYLL TRACE · examples\treasury_settlement.vyl (schema v1.0.0) · ● VERIFIED (30 ticks)
  ├─ ✕ timeline #04 [t=0..02]  PRUNED (MinimumReserve @ t=2: Reserve=200)
  ├─ ✕ timeline #12 [t=0..04]  PRUNED (RiskCeiling @ t=4: Risk=40)
  ├─ ● timeline #21 [t=0..05]  VERIFIED
  ├─ ● timeline #23 [t=0..05]  VERIFIED
  └─ ▲ timeline #25 [t=0..05]  CONVERGED -> #23 @ t=5

Snapshot #21 @ t=4  root=0x23b76f2bf7d1f72190a911293f98b779789712186a57216a3a82049e43036198
  Reserve  = 500  ▄▄▄▄▄▄
  Risk     = 10   ▄▄▄▄▄▄
  Treasury = 200  █▅▅▁▁▁
```

In compliance with **WCAG 2.1 AA**, Trace never encodes state by colour alone—every diagnostic, TUI row, and web view pairs colour with geometric markers: `●` Verified / Active, `▲` Branched / Converged, and `✕` Violated / Pruned / Tampered.

---

## Four Frontends, One Deterministic Core

1. **Headless CLI (`veyl-trace`):** Scriptable inspection, strict Merkle verification, cross-timeline/cross-run diffing, temporal queries, causality explanations, and deterministic SARIF v2.1.0, JUnit XML, Graphviz DOT, Mermaid, NDJSON, CSV, Markdown, and offline HTML exports.
2. **Interactive TUI (`veyl-trace tui`):** Zero-browser Ratatui workbench with Timeline DAG & minimap, State / Diff / Constraint Matrix tabs (`Tab`), temporal watch expressions (`w`), bookmarks (`m`/`'`), command palette (`:`), and keybinding overlay (`?`).
3. **Offline Web Inspector (`veyl-trace serve`):** Local HTTP server (`127.0.0.1:7410`) with zero external CDNs—interactive SVG bifurcation **Graph**, **Mutations** heatmap, side-by-side **Diff**, and **Explain** causality & counterfactual panel, plus URL deep-linking and reduced-motion support.
4. **Debug Adapter Protocol (`veyl-trace-dap`):** Full `Content-Length` JSON-RPC DAP server advertising `supportsStepBack: true`, mapping Veyll timelines 1:1 to DAP threads, and supporting `stepBack`, `reverseContinue`, `setDataBreakpoints`, `exceptionInfo` constraint witnesses, and temporal watch evaluation (`X(t - 1)`, `delta(Path)`). Ready-to-use editor presets live in [editors/](editors/).

### Visual Tour

<div align="center">
  <img alt="Veyll Trace — Time-Travel Scrubbing & Explain Demo" src="./assets/readme/demos/time-travel-scrub.gif" width="100%">
  <p><em>Scrubbing forward/backward across surviving (<code>●</code>), pruned (<code>✕</code>), and converged (<code>▲</code>) trajectories in <code>examples/treasury_settlement.vyltrace</code>.</em></p>
</div>

| Offline Web Inspector (`veyl-trace serve`) | Ratatui TUI Workbench (`veyl-trace tui`) |
| :---: | :---: |
| <img alt="Web Inspector Bifurcation Graph" src="./assets/readme/screenshots/web-inspector-graph.png" width="100%"> | <img alt="Ratatui TUI Workbench" src="./assets/readme/screenshots/tui-workbench.png" width="100%"> |

---

## CLI Reference

| Command | Purpose |
| :--- | :--- |
| `veyl-trace inspect [OPTIONS] <file>` | Inspect timelines, fork/prune/convergence events, `(t-1 → t)` state diffs, and sparklines; supports `--indexed`, `--timeline`, `--tick`, `--json`. |
| `veyl-trace verify [--strict] [--format text\|json\|sarif\|junit] <file>` | Validate schema (`1.0.0`, `0.3.0`, `0.3`), normalize IEEE-754 floats, and recompute every tick's BLAKE3 Merkle root. |
| `veyl-trace diff [OPTIONS] <left> [<right>]` | Deterministic structural & hash diff across two files or `--timelines <id1,id2>` inside one trace; supports `--structural`, `--ignore-metadata`, `--all-ticks`. |
| `veyl-trace query [--format text\|json\|sarif\|junit] <expr> <file>` | Composable temporal queries (`AND`/`OR`/`NOT`, `=~`/`!~`, `between t=..`, `changed(path)`, `select`). |
| `veyl-trace explain [OPTIONS] <file>` | Backward temporal causality slice, witness diagnostics, and `--what-if` counterfactual re-evaluation (`text`/`json`/`markdown`/`sarif`). |
| `veyl-trace prove --timeline <id> --tick <t> --key <k> <file>` | Generate a portable `ProofAttestation` (`.vylproof`) for a single `(timeline, tick, key)` coordinate. |
| `veyl-trace verify-proof [--trace <file>] (<proof> \| --dir <dir>)` | Verify a single `.vylproof` or batch-verify a directory of attestations in CI. |
| `veyl-trace audit [-o <out.json> \| --verify <receipt.json>] <file>` | Generate or verify a cross-platform, LF/CRLF-invariant `AuditReceipt` over canonical trace JSON. |
| `veyl-trace tui [--max-ticks <N>] <file.vyltrace \| file.vyl>` | Launch the interactive Ratatui temporal workbench. |
| `veyl-trace serve [--port=7410] [--open] <file.vyltrace>` | Start the offline zero-CDN local Web Inspector (`127.0.0.1`). |
| `veyl-trace dap [--stdio \| --port=<p>]` | Start the DAP server (also available as standalone `veyl-trace-dap`). |
| `veyl-trace export --format <fmt> [-o <out>] <file>` | Export `dot`, `mermaid`, `ndjson`, `csv`, `markdown`, `json-diff`, or self-contained offline `html`. |
| `veyl-trace index [-o <out.idx>] <file>` | Build an $O(\log T)$ binary checkpoint index (`.vyltrace.idx`). |
| `veyl-trace compress [-o <out.zst>] <file>` | Compress a `.vyltrace` bundle to `.vyltrace.zst` while preserving Merkle integrity. |
| `veyl-trace completions <bash\|zsh\|fish\|powershell>` | Generate shell completion scripts. |
| `veyl-trace manpage [-o <path>]` | Generate a Troff man page (`veyl-trace.1`). |

---

## Workspace Architecture

```text
trace/
├── crates/
│   ├── trace-core/      # .vyltrace v1.0 loader, BLAKE3 Merkle verifier, O(1) cursor, query engine, slicer, index, zstd
│   ├── trace-engine/    # Live `veyl debug --stream-json` bridge, ring-buffer retention, watch expressions
│   ├── trace-dap/       # Content-Length JSON-RPC DAP server (`veyl-trace-dap`) with stepBack & reverseContinue
│   ├── trace-tui/       # Keyboard-driven Ratatui temporal workbench
│   ├── trace-web/       # Offline zero-CDN local HTTP inspector (`veyl-trace serve`)
│   └── veyl-trace/      # Unified CLI binary + integration & standalone conformance test suites
├── spec/                # Binary checkpoint index specification (`VylTraceIndexSpec.md`)
├── docs/                # v1.0.0 contracts, operators/migration guide, security & WCAG 2.1 AA audits
├── conformance/         # Standalone `.vyltrace` v1.0.0 conformance corpus & manifest
├── editors/             # Ready-to-use DAP configurations for VS Code, Neovim, and Prism
├── examples/            # Multi-branch reference traces (e.g. `treasury_settlement.vyl` / `.vyltrace`)
├── fixtures/            # Real `.vyltrace` fixtures generated by `veyll-lang/veyll`
└── fuzz/                # `cargo-fuzz` targets for `.vyltrace`, `.idx`, queries, and DAP framing
```

---

## Determinism, Security & Accessibility

- **Zero `unsafe` in Core & DAP:** `trace-core` and `trace-dap` enforce `#![forbid(unsafe_code)]`.
- **Strict Determinism:** `trace-core` forbids `HashMap`/`HashSet` (using `BTreeMap`/`BTreeSet` exclusively) and normalizes IEEE-754 floats (`-0.0 → +0.0`, canonical quiet NaN), verified in CI across `ubuntu-latest` and `windows-latest`.
- **Audits & Contracts:** See [CONTRACTS_V1.md](docs/CONTRACTS_V1.md), [MIGRATION_AND_OPERATORS.md](docs/MIGRATION_AND_OPERATORS.md), [SECURITY_AUDIT.md](docs/SECURITY_AUDIT.md), [WCAG_AUDIT.md](docs/WCAG_AUDIT.md), and [conformance/README.md](conformance/README.md).

---

## License

Dual-licensed under [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your option.

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="./assets/readme/footer-dark.svg" />
    <source media="(prefers-color-scheme: light)" srcset="./assets/readme/footer-light.svg" />
    <img alt="Veyll Trace — Rewind the timeline." src="./assets/readme/footer-dark.svg" width="100%" />
  </picture>
</p>
