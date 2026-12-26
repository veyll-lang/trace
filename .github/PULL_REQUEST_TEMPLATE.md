## Summary

<!-- Describe what this PR changes and why. -->

## Type of Change

- [ ] Bug fix (`fix`)
- [ ] Feature (`feat`)
- [ ] Performance (`perf`)
- [ ] Documentation / Spec (`docs`)
- [ ] Refactor / Chore (`refactor`, `chore`, `ci`, `test`)

## Invariant & Quality Checklist

- [ ] **Determinism:** No `HashMap` or `HashSet` in `trace-core` or any serialized/hashed path (`BTreeMap`/`BTreeSet` only).
- [ ] **Memory Safety:** `#![forbid(unsafe_code)]` remains intact in `trace-core` and `trace-dap`.
- [ ] **Offline Web Inspector:** Zero external CDN URLs or network fetches in `crates/trace-web/src/index.html`.
- [ ] **WCAG 2.1 AA:** Status states pair colour with geometric markers (`●` Verified/Active, `▲` Branched/Converged, `✕` Violated/Pruned).
- [ ] **Tests & Formatting:** `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, and `cargo test --workspace` pass locally.
- [ ] **Commit Hygiene:** Commit messages follow `.gitmessage` (`<type>(<scope>): <subject>`).
- [ ] **Changelog:** Updated `CHANGELOG.md` under `[Unreleased]` if user-facing behaviour changed.
