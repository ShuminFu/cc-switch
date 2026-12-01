#![no_main]
//! QA-03: Team bundles, policy section included (`parse_bundle`), with a round trip.
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    cc_switch_lib::fuzz_api::team_bundle(data);
});
