//! Generated TypeScript bindings (REF-02).
//!
//! Commands annotated with `#[specta::specta]` are exported to
//! `src/lib/api/bindings/*.ts` by the test below, which also fails when the
//! committed file is stale, so a renamed Rust field breaks CI instead of
//! drifting silently. The runtime handler is still `generate_handler!`; specta
//! is only used for export, which lets modules migrate one at a time.

#[cfg(test)]
mod tests {
    use specta_typescript::Typescript;
    use tauri_specta::{collect_commands, Builder};

    fn check(builder: Builder<tauri::Wry>, file: &str) {
        let path = std::path::Path::new("../src/lib/api/bindings").join(file);
        let before = std::fs::read_to_string(&path).ok();
        builder
            .export(
                Typescript::default()
                    .header("// @ts-nocheck\n/* eslint-disable */")
                    // usize/u64 字段在 JSON 中本来就是 number
                    .bigint(specta_typescript::BigIntExportBehavior::Number),
                &path,
            )
            .expect("export bindings");
        let after = std::fs::read_to_string(&path).unwrap();
        assert_eq!(
            before.as_deref(),
            Some(after.as_str()),
            "{file} was out of date and has been regenerated; commit the new version"
        );
    }

    #[test]
    fn profile_bindings_are_up_to_date() {
        check(
            Builder::<tauri::Wry>::new().commands(collect_commands![
                crate::commands::profile::list_profiles,
                crate::commands::profile::get_profile_status,
                crate::commands::profile::export_profile_bundle,
                crate::commands::profile::import_profile_bundle,
                crate::commands::profile::create_profile,
                crate::commands::profile::update_profile,
                crate::commands::profile::delete_profile,
                crate::commands::profile::clear_current_profile,
                crate::commands::profile::apply_profile,
            ]),
            "profiles.ts",
        );
    }

    #[test]
    fn session_manager_bindings_are_up_to_date() {
        check(
            Builder::<tauri::Wry>::new().commands(collect_commands![
                crate::commands::session_manager::list_sessions,
                crate::commands::session_manager::get_session_disk_usage,
                crate::commands::session_manager::get_session_messages,
                crate::commands::session_manager::get_session_messages_page,
                crate::commands::session_manager::export_session,
                crate::commands::session_manager::export_sessions,
                crate::commands::session_manager::get_session_message_full,
                crate::commands::session_manager::launch_session_terminal,
                crate::commands::session_manager::delete_session,
                crate::commands::session_manager::delete_sessions,
                crate::commands::session_manager::get_session_scan_issues,
                crate::commands::session_manager::list_session_annotations,
                crate::commands::session_manager::set_session_annotation,
            ]),
            "sessions.ts",
        );
    }
}
