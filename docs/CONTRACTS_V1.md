# Veyll Trace v1.0.0 Frozen Public Contracts & LTS Policy

**Effective:** `v1.0.0` (2026-12-26)  
**Support Window:** 18-month Long-Term Support (LTS) aligned with `veyll-lang/veyll` `1.0.0`  
**Versioning:** Strict [Semantic Versioning 2.0.0](https://semver.org/spec/v2.0.0.html) across all 6 workspace crates (`trace-core`, `trace-engine`, `trace-dap`, `trace-tui`, `trace-web`, `veyl-trace`)

---

## 1. Frozen `.vyltrace` v1.0.0 Wire Format & Verification Semantics

- **`schema_version`:** `"1.0.0"` (backward-compatible reader support for `"0.3"` / `"0.3.0"` unless `--strict` is specified).
- **`canonical_float_mode`:** `"ieee754-canonical"` (`-0.0` normalizes to `+0.0`, all `NaN` bit-patterns normalize to `0x7ff8_0000_0000_0000`).
- **BLAKE3 Merkle Hashing:** `VYL_LEAF:` and `VYL_NODE:` binary radix/trie hashing matches `veyl-runtime::merkle` bit-for-bit.
- **Standalone Conformance:** Verified continuously by `conformance/manifest.json` (`cargo test -p veyl-trace --test conformance`).

---

## 2. Frozen `veyl-trace` CLI Surface & `--json` Schemas

All 17 subcommands are covered by SemVer stability guarantees throughout `1.x`:

1. `inspect [--timeline <ID>] [--tick <T>] [--indexed] [--verify-hash] [--max-ticks <N>] [--json] <file>`
2. `verify [--strict] [--format text|json|sarif|junit] [--json] <file>`
3. `diff [--timelines <A,B>] [--structural] [--ignore-metadata] [--all-ticks] [--unified] [--ignore-keys <K>] [--only-keys <K>] [--json] <left> [<right>]`
4. `query [--format text|json|sarif|junit] [--json] <expr> <file>`
5. `tui [--max-ticks <N>] <file>`
6. `serve [--port <P>] [--open] <file>`
7. `dap [--stdio | --port <P>]` (and standalone `veyl-trace-dap`)
8. `export --format <dot|mermaid|ndjson|csv|markdown|json-diff|html> [-o <out>] <file>`
9. `index [-o <out>] [--json] <file>`
10. `compress [-o <out>] [--level <L>] <file>`
11. `decompress [-o <out>] <file>`
12. `explain [--timeline <ID>] [--tick <T>] [--predicate <P>] [--what-if <K=V@T>] [--constraint <C>] [--format text|markdown|json|sarif] [--json] <file>`
13. `prove --timeline <ID> --tick <T> --key <K> [-o <out>] <file>`
14. `verify-proof [--trace <file>] [--dir <DIR>] [--json] [<proof>]`
15. `audit [-o <out>] [--verify <receipt>] [--json] <file>`
16. `completions <bash|zsh|fish|powershell|elvish>`
17. `manpage [-o <out>]`

All `--json`, SARIF v2.1.0, JUnit XML, and `AuditReceipt` outputs preserve deterministic key ordering (`BTreeMap`) and backward-compatible field names.

---

## 3. Frozen `veyl-trace-dap` Capabilities

`veyl-trace-dap` guarantees `Content-Length` JSON-RPC framing (capped at `16 MiB` payload / `64` header lines) and the following DAP capabilities:
- `supportsStepBack: true` (`stepBack`, `reverseContinue`)
- `supportsEvaluateForHovers: true` (`evaluate` supporting watches, queries, `explain`, and `audit`)
- `supportsDataBreakpoints: true` (`dataBreakpointInfo`, `setDataBreakpoints`)
- `supportsExceptionInfoRequest: true` (`exceptionInfo` returning constraint witnesses)
- `supportsLogPoints: true`, `supportsHitConditionalBreakpoints: true`, `supportsFunctionBreakpoints: true`, `supportsCompletionsRequest: true`, `supportsLoadedSourcesRequest: true`, `modules`

---

## 4. 18-Month LTS & Deprecation Policy

- **No breaking changes** to any frozen CLI flag, `--json` schema field, `.vyltrace` v1.0.0 rule, or DAP capability during `1.x`.
- Security fixes, parser hardening, and non-breaking patch improvements ship on `1.x` for 18 months following `1.0.0` GA.
