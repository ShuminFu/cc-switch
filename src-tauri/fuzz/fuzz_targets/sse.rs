#![no_main]
//! SSE splitter / line normalizer, fed in arbitrary chunk sizes.
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    cc_switch_lib::fuzz_api::sse(data);
});
