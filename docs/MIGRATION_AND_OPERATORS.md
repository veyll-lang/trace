# Veyll Trace Migration (`0.x -> 1.0`) & Operator Guide

## 1. Upgrading from `0.x` to `1.0.0`

- **Legacy `.vyltrace` (`0.3` / `0.3.0`) files:** `veyl-trace verify`, `inspect`, `diff`, `query`, `tui`, and `serve` continue to accept `0.3` / `0.3.0` bundles with an upgrade hint. Use `veyl-trace verify --strict <file>` in CI to enforce `schema_version = "1.0.0"` only.
- **Zstd & Checkpoint Indexes:** `.vyltrace.zst` bundles and `.vyltrace.idx` sidecars produced in `0.3.0+` remain 100% compatible with `1.0.0`.
- **HTML & Diff Outputs:** `veyl-trace export --format html` embeds all trace data offline with zero external CDNs; `veyl-trace diff` uses `TraceDiffReport` (`diverging_ticks`, `changed_ticks`, `unchanged_ticks`).

---

## 2. CI/CD Operator Playbook

### Strict Integrity, SARIF & Audit Receipts
```bash
# Enforce v1.0.0 schema + BLAKE3 Merkle integrity and emit SARIF v2.1.0
veyl-trace verify --strict --format sarif bundle.vyltrace > verify.sarif

# Generate and verify a tamper-evident audit receipt
veyl-trace audit -o bundle.audit.json bundle.vyltrace
veyl-trace audit --verify bundle.audit.json bundle.vyltrace
```

### Portable Proofs & Batch Verification
```bash
# Attest a critical state variable at tick t
veyl-trace prove --timeline 9 --tick 1 --key Balance -o proofs/balance_t1.vylproof bundle.vyltrace

# Batch-verify all proofs in CI (exits non-zero on any mismatch)
veyl-trace verify-proof --trace bundle.vyltrace --dir proofs/
```

### Root-Cause Explanation & What-If Comments
```bash
# Emit Markdown violation report for PR comments
veyl-trace explain --timeline 8 --what-if Balance=1500@0 --constraint "Balance >= 0" --format markdown bundle.vyltrace
```

---

## 3. Editor DAP Integration (VS Code, Neovim, Prism)

- Point your editor's DAP client to `veyl-trace-dap` (or `veyl-trace dap --stdio`).
- Ready-to-use launch/attach presets are documented in [editors/README.md](../editors/README.md).
- Reverse stepping (`stepBack`, `reverseContinue`) and live watch expressions (`X(t - 1)`, `delta(X)`, `explain`, `audit`) work out of the box on both `.vyltrace` bundles and `.vyl` programs.
