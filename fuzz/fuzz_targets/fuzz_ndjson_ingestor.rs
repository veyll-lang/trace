#![no_main]
use libfuzzer_sys::fuzz_target;
use trace_core::NdjsonIngestor;

fuzz_target!(|data: &[u8]| {
    if let Ok(text) = std::str::from_utf8(data) {
        let mut ingestor = NdjsonIngestor::new("fuzz.vyl");
        for line in text.lines() {
            let _ = ingestor.push_line(line);
        }
    }
});
