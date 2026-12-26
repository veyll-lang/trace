#![no_main]
use libfuzzer_sys::fuzz_target;
use std::io::Cursor;
use trace_dap::read_dap_message;

fuzz_target!(|data: &[u8]| {
    let mut cur = Cursor::new(data);
    while let Ok(Some(_)) = read_dap_message(&mut cur) {}
});
