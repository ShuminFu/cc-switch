#![no_main]
//! QA-03: Proxy request bodies parsed frame by frame (ADR-0013): must agree
//! with `serde_json::from_slice`.
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    cc_switch_lib::fuzz_api::inbound_json(data);
});
