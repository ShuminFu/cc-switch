#![no_main]
//! QA-03: Local API connections (JSON-RPC lines) against an in-memory database,
//! in a throwaway HOME.
use libfuzzer_sys::fuzz_target;

fuzz_target!(
    init: {
        cc_switch_lib::fuzz_api::isolate_home();
    },
    |data: &[u8]| {
        cc_switch_lib::fuzz_api::local_api(data);
    }
);
