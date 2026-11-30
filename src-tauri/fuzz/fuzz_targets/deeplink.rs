#![no_main]
//! `ccswitch://` parser, including `sig` verification.
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    cc_switch_lib::fuzz_api::deeplink(data);
});
