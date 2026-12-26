# Veyll Trace Fuzzing Targets (`cargo-fuzz`)

Four libFuzzer targets are provided for parser and protocol hardening:

- `fuzz_vyltrace_json`: `.vyltrace` JSON deserialization and `verify_trace`
- `fuzz_query_parser`: Temporal query parser and `execute_query`
- `fuzz_ndjson_ingestor`: Live NDJSON stream line ingestion
- `fuzz_dap_framing`: DAP `Content-Length` framing (`read_dap_message`)

## Running Locally (Nightly + `cargo-fuzz`)

```bash
cargo install cargo-fuzz
cargo +nightly fuzz run fuzz_vyltrace_json
cargo +nightly fuzz run fuzz_query_parser
cargo +nightly fuzz run fuzz_ndjson_ingestor
cargo +nightly fuzz run fuzz_dap_framing
```
