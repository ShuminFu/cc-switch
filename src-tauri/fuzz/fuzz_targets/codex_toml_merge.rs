#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| cc_switch_lib::fuzz_api::codex_toml_merge(data));
