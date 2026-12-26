#![no_main]
use libfuzzer_sys::fuzz_target;
use trace_core::{verify_trace, VylTrace};

fuzz_target!(|data: &[u8]| {
    if let Ok(text) = std::str::from_utf8(data) {
        if let Ok(trace) = VylTrace::from_json(text) {
            let _ = verify_trace(&trace);
        }
    }
});
