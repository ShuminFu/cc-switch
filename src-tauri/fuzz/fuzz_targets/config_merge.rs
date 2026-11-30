#![no_main]
//! JSON deep merge/remove and the TOML common-config snippet merge.
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    cc_switch_lib::fuzz_api::config_merge(data);
});
