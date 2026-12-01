#![no_main]
//! QA-03: Signed catalog index: signature / key decoding and the document parser.
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    cc_switch_lib::fuzz_api::catalog(data);
});
