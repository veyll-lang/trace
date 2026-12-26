# Contributing to Veyll Trace

*Rewind the timeline.*

Thank you for contributing to **Veyll Trace** (`veyll-lang/trace`). All changes must uphold Veyll's determinism, memory safety, offline-first, and accessibility invariants.

## Local Verification

Run these checks before opening a pull request:

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

## Core Engineering Invariants

1. **Strict Determinism:** Never use `HashMap` or `HashSet` in `trace-core` or any serialized/hashed path. Always use `BTreeMap` / `BTreeSet` and canonical IEEE-754 float normalization (`-0.0 → +0.0`, canonical quiet NaN).
2. **Zero `unsafe` in Core & DAP:** `crates/trace-core/src/lib.rs` and `crates/trace-dap/src/lib.rs` enforce `#![forbid(unsafe_code)]`.
3. **Offline Web Inspector:** `crates/trace-web/src/index.html` must contain zero external CDN URLs or remote fetches.
4. **WCAG 2.1 AA Markers:** Never encode timeline/constraint state by colour alone. Pair colour with geometric markers:
   - `●` Verified / Satisfied / Active
   - `▲` Branched / Converged / Fork Point
   - `✕` Violated / Pruned / Tampered
5. **Real Fixtures Only:** Tests must run against real `.vyltrace` bundles and real BLAKE3 Merkle proofs.

## Commit Convention

Configure the repository commit template:

```sh
git config commit.template .gitmessage
```

Use `<type>(<scope>): <subject>` (e.g., `fix(audit): hash canonical VylTrace JSON for LF/CRLF determinism`). Do not include version numbers, phases, or tiers in commit titles.
