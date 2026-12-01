//! Integration tests, linked as one binary (CCS-1421).
//!
//! Each `tests/*.rs` file used to be its own binary linked against the whole
//! crate; one binary links once. Add new integration tests as a module here,
//! not as a new file directly under `tests/` (`layout` below fails if one
//! appears). Tests that touch the shared test home lock `support::test_mutex()`.

mod support;

mod app_config_load;
mod app_type_parse;
mod cli_socket;
mod deeplink_import;
mod hermes_roundtrip;
mod import_export_sync;
mod mcp_commands;
mod process_lock;
mod profile_roundtrip;
mod provider_commands;
mod provider_service;
mod proxy_commands;
mod seams;
mod skill_sync;
mod switch_history;
mod switch_preview;

mod layout {
    /// Every integration test lives in this binary.
    #[test]
    fn no_integration_test_outside_tests_it() {
        let tests = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests");
        let stray: Vec<String> = std::fs::read_dir(&tests)
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|e| e == "rs"))
            .map(|p| p.display().to_string())
            .collect();
        assert!(
            stray.is_empty(),
            "move these into tests/it/ and add a `mod` line to tests/it/main.rs: {stray:?}"
        );
    }
}
