#![no_main]
//! QA-03: JSON / TOML / YAML edits of the files a declarative app declares.
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    cc_switch_lib::fuzz_api::declarative_formats(data);
});
