# `.vyltrace` v1.0.0 Standalone Conformance Corpus

This directory provides a self-contained `.vyltrace` v1.0.0 conformance corpus so third-party tools (IDEs, CI plugins, alternative verifiers) can validate wire-format compatibility, canonical IEEE-754 float normalization, and BLAKE3 Merkle verification without reading `trace` internals.

## Running the Conformance Suite

```bash
cargo test -p veyl-trace --test conformance
```

## Corpus Cases (`manifest.json`)

| Case | Default `verify` | `--strict` `verify` | Purpose |
| :--- | :--- | :--- | :--- |
| `valid_minimal.vyltrace` | `● valid` | `● valid` | Minimal v1.0.0 bundle with canonicalized `-0.0` float |
| `valid_branching_pruned.vyltrace` | `● valid` | `● valid` | Branching timelines with `pruned` and `converged` metadata |
| `legacy_0_3_0.vyltrace` | `● valid` | `✕ invalid` | Legacy `0.3.0` schema accepted by default, rejected under `--strict` |
| `invalid_tampered_root.vyltrace` | `✕ invalid` | `✕ invalid` | Detects state tampering against BLAKE3 `root_hash` |
| `invalid_schema_version.vyltrace` | `✕ invalid` | `✕ invalid` | Rejects unsupported `schema_version` (`9.9.9`) |
| `invalid_float_mode.vyltrace` | `✕ invalid` | `✕ invalid` | Rejects non-canonical `canonical_float_mode` (`raw`) |
