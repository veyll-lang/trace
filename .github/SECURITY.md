# Security Policy

## Supported Versions

| Version | Status | Support Window |
| :--- | :--- | :--- |
| `1.0.x` | ● Supported (LTS) | 18 months from 1.0.0 GA |
| `< 1.0.0` | ✕ End of Life | Upgrade to `1.0.x` |

## Reporting a Vulnerability

**Do not open a public GitHub issue for security vulnerabilities.**

Instead, report vulnerabilities privately via GitHub Security Advisories:

- [Open a Private Security Advisory](https://github.com/veyll-lang/trace/security/advisories/new)

Include:
1. Affected crate or binary (`trace-core`, `trace-dap`, `trace-web`, `veyl-trace`).
2. Minimal `.vyltrace`, `.vyltrace.zst`, `.vyltrace.idx`, or DAP JSON-RPC payload reproducing the issue.
3. Impact assessment (e.g., Merkle forgery, parser panic/OOM, DAP framing bypass, local web XSS).

## Security Scope & Guarantees

- **Memory Safety:** `trace-core` and `trace-dap` enforce `#![forbid(unsafe_code)]`.
- **Cryptographic Integrity:** BLAKE3 Merkle verification (`veyl-trace verify --strict`) and portable `ProofAttestation` / `AuditReceipt` digests.
- **Input Hardening:** Bounded Zstd decompression, bounded DAP `Content-Length` framing, and strict local HTTP origin/header guards in `trace-web` (`127.0.0.1` only, zero external CDNs).
- **Release Provenance:** Official release archives ship with `SHA256SUMS`, CycloneDX `sbom.cdx.json`, and Sigstore Cosign signatures (`SHA256SUMS.sig`, `SHA256SUMS.pem`).
