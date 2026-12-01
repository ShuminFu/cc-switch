#![no_main]
//! QA-03: Declarative plugin documents (`parse_manifest`), with a round trip.
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    cc_switch_lib::fuzz_api::plugin_manifest(data);
});
