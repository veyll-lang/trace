<div align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/logo-horizontal-dark.svg" />
    <source media="(prefers-color-scheme: light)" srcset="assets/logo-horizontal-light.svg" />
    <img src="assets/logo-horizontal-dark.svg" alt="Veyll Trace" height="44" />
  </picture>

  <h1>Veyll Trace</h1>
  <p><strong>Inspect every timeline. Reverse every tick.</strong></p>
</div>

Official temporal debugger, time-travel inspector, and deterministic replay engine for the [Veyll](https://github.com/veyll-lang/veyll) programming language.

---

## Core Capabilities

- **Zero-Cost Bidirectional Time-Travel (`t → t + 1` and `t → t - 1`):** $O(1)$ projection over immutable `(timeline_id, t)` snapshots, with `stepBack`, `reverseContinue`, `goto_tick`, and `goto_hash`.
- **Branching Timeline Navigation:** Inspect surviving (`●`), converged (`▲`), and pruned (`✕`) timelines side by side without restarting execution.
- **Constraint Planes & Temporal Breakpoints:** Evaluate `Balance(t) < 200`, `on prune`, `on converge`, `on branch <name>`, `on change <var>`, and `at tick <t>`.
- **Cryptographic Integrity & Diffing:** Verify BLAKE3 Merkle roots and IEEE-754 canonical floats (`schema_version = "1.0.0"`, backward-compatible with `0.3` / `0.3.0`) and pinpoint exact diverging ticks across traces.
- **Multi-Frontend Engine:** Headless CLI (`veyl-trace`), interactive Ratatui TUI, full Debug Adapter Protocol server (`veyl-trace-dap` with `supportsStepBack: true`), and offline local web inspector (`veyl-trace serve`).

---

## Workspace Architecture

| Crate | Purpose |
| :--- | :--- |
| `trace-core` | `.vyltrace` v1.0 loader, BLAKE3 Merkle verifier, $O(1)$ cursor, breakpoints, diffing, query engine, NDJSON ingestion, exporters |
| `trace-engine` | Live `veyl debug --stream-json` bridge and watch expression manager |
| `trace-dap` | Full `Content-Length` JSON-RPC DAP server (`veyl-trace-dap`) |
| `trace-tui` | Keyboard-driven Ratatui terminal debugger |
| `trace-web` | Offline zero-CDN local HTTP inspector (`127.0.0.1:7410`) |
| `veyl-trace` | Unified CLI binary (`inspect`, `verify`, `diff`, `query`, `tui`, `serve`, `dap`, `export`, `index`, `compress`) |

---

## CLI Quickstart

```sh
# Verify BLAKE3 Merkle integrity of every tick
veyl-trace verify fixtures/ledger.vyltrace

# Inspect timeline states and (t - 1 -> t) deltas
veyl-trace inspect --tick 1 fixtures/ledger.vyltrace

# Query pruned branches or state predicates
veyl-trace query "pruned where constraint == NonNeg" fixtures/ledger.vyltrace
veyl-trace query "where Balance < 1000" fixtures/ledger.vyltrace

# Deterministic trace diffing
veyl-trace diff left.vyltrace right.vyltrace

# Launch interactive TUI or offline web inspector
veyl-trace tui fixtures/ledger.vyltrace
veyl-trace serve --port 7410 --open fixtures/ledger.vyltrace

# Export Graphviz DOT, Mermaid, NDJSON, CSV, Markdown, JSON diff, or offline HTML
veyl-trace export --format mermaid fixtures/ledger.vyltrace
veyl-trace export --format html -o report.html fixtures/ledger.vyltrace

# Explain a pruned timeline with backward slicing, witnesses, and counterfactual what-if
veyl-trace explain --timeline 8 --what-if Balance=1500@0 --constraint "Balance >= 0" --format markdown fixtures/ledger.vyltrace

# Generate & batch-verify portable MerkleProof attestations and tamper-evident audit receipts
veyl-trace prove --timeline 9 --tick 1 --key Balance -o balance.vylproof fixtures/ledger.vyltrace
veyl-trace verify-proof --trace fixtures/ledger.vyltrace balance.vylproof
veyl-trace verify-proof --dir ./proofs/
veyl-trace audit -o ledger.audit.json fixtures/ledger.vyltrace
veyl-trace audit --verify ledger.audit.json fixtures/ledger.vyltrace

# Build O(log T) binary checkpoint index and compress to .vyltrace.zst
veyl-trace index fixtures/ledger.vyltrace
veyl-trace inspect --indexed --timeline 9 --tick 1 fixtures/ledger.vyltrace
veyl-trace compress fixtures/ledger.vyltrace
veyl-trace verify fixtures/ledger.vyltrace.zst

# Generate shell completions and Troff man page
veyl-trace completions bash > veyl-trace.bash
veyl-trace manpage -o veyl-trace.1
```

See [docs/SECURITY_AUDIT.md](docs/SECURITY_AUDIT.md), [docs/WCAG_AUDIT.md](docs/WCAG_AUDIT.md), [docs/CONTRACTS_V1.md](docs/CONTRACTS_V1.md), [docs/MIGRATION_AND_OPERATORS.md](docs/MIGRATION_AND_OPERATORS.md), and [conformance/README.md](conformance/README.md) for v1.0.0 contracts, operator playbooks, audits, and conformance testing.

---

## License

Dual-licensed under [MIT OR Apache-2.0](https://github.com/veyll-lang/veyll).
