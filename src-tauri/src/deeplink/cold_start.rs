//! Replay guard for the cold-start deep link (Windows/Linux).
//!
//! On Windows/Linux the browser starts CC Switch with the deep link as its only
//! argument. The deep-link plugin stores it in `current`, and the end of `setup`
//! turns it into an import request (SHELL-01). Every in-app restart re-executes the
//! app with the *original* argv (`tauri::process::restart` after an in-app update,
//! `AppHandle::restart` for "Restart now" after changing the data dir), so without a
//! guard the new process would open the same import dialog again, and confirming it
//! would create a duplicate provider / MCP server / prompt / skill.
//!
//! A process-environment marker records "this process lineage already received this
//! link":
//! - [`init_cold_start_marker`] runs at the very start of `run()`, before any thread
//!   exists (it mutates the process environment). It remembers the marker it inherited
//!   and replaces it with the hash of its own argv deep link, or removes it when argv
//!   has none. Children spawned through `Command` (both restart paths) inherit it.
//! - The setup tail asks [`should_handle_cold_start`]. A fresh launch from the browser
//!   carries no marker, and a newer, different link has a different hash, so both are
//!   still handled; only the identical link replayed by a restart is skipped. The
//!   marker is kept (not cleared) on skip, so a second restart is covered as well.
//! - Only a SHA-256 hash is stored, never the URL itself: it can carry an API key
//!   (SHELL-02).
//!
//! `restart_process` additionally drops deep-link arguments from the argv it
//! re-executes ([`strip_deeplink_args`]), so the key does not reappear in the new
//! process's command line either.
//!
//! Known gaps:
//! - The Windows updater forwards the original argv to the installer (the shipped MSI
//!   gets it as `LAUNCHAPPARGS` for its `LaunchApplication` action, an NSIS build as
//!   `/ARGS`; the updater plugin has no public API to override it), and the installer
//!   may relaunch the app without this process's environment, so a cold-start link can
//!   still be offered once more after a Windows in-app update.
//! - The marker is inherited by every descendant of a process that was started with a
//!   deep link (terminals, a browser the app had to start). If the very same link is
//!   later launched from such a descendant after the app has quit, the import is not
//!   offered on that start; clicking the link again reaches the running instance
//!   through the single-instance path and is handled.

use std::ffi::{OsStr, OsString};
use std::sync::OnceLock;

use sha2::{Digest, Sha256};

/// Environment variable holding the hash of the cold-start deep link that the
/// current process lineage has already received.
pub(crate) const COLD_START_MARKER_ENV: &str = "CC_SWITCH_COLD_DEEPLINK_DONE";

/// Deep-link scheme registered in `tauri.conf.json` (`plugins.deep-link.desktop.schemes`).
const DEEPLINK_SCHEME: &str = "ccswitch";

/// Marker inherited from the parent process, captured by [`init_cold_start_marker`].
static INHERITED_MARKER: OnceLock<Option<String>> = OnceLock::new();

/// Parse one argument the way the deep-link plugin does (`arg.parse::<url::Url>()`
/// plus a scheme check), so the normalized string matches `get_current()`.
fn parse_deeplink_arg(arg: &OsStr) -> Option<url::Url> {
    let url = url::Url::parse(arg.to_str()?).ok()?;
    (url.scheme() == DEEPLINK_SCHEME).then_some(url)
}

/// The deep link the plugin will put into `current` for this argv, if any.
///
/// Mirrors `tauri-plugin-deep-link`'s `handle_cli_arguments` on Windows/Linux: the
/// argv must be exactly `[binary, url]` and the URL must use our scheme. Returns the
/// normalized URL string (`url::Url::as_str`), i.e. what the setup tail sees.
pub(crate) fn argv_cold_start_deeplink(args: &[OsString]) -> Option<String> {
    match args {
        [_binary, arg] => parse_deeplink_arg(arg).map(String::from),
        _ => None,
    }
}

/// Marker value for a cold-start deep link: the hex SHA-256 of the normalized URL.
pub(crate) fn cold_start_marker(url: &str) -> String {
    Sha256::digest(url.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Whether the setup tail should turn this cold-start URL into an import request.
///
/// `false` only when the inherited marker is the hash of this very URL, i.e. the
/// process was re-executed by an in-app restart of a process that already received it.
pub(crate) fn should_handle_cold_start(url: &str, inherited_marker: Option<&str>) -> bool {
    inherited_marker != Some(cold_start_marker(url).as_str())
}

/// Drop deep-link arguments from an argv that is about to be re-executed; the
/// binary path (`args[0]`) is always kept.
pub(crate) fn strip_deeplink_args(args: Vec<OsString>) -> Vec<OsString> {
    let mut args = args.into_iter();
    args.next()
        .into_iter()
        .chain(args.filter(|arg| parse_deeplink_arg(arg).is_none()))
        .collect()
}

/// Record the inherited marker and hand this process's own marker to its children.
///
/// Must run before any other thread is spawned: it mutates the process environment.
pub(crate) fn init_cold_start_marker() {
    let args: Vec<OsString> = std::env::args_os().collect();
    init_cold_start_marker_from(&args);
}

fn init_cold_start_marker_from(args: &[OsString]) {
    let _ = INHERITED_MARKER.set(std::env::var(COLD_START_MARKER_ENV).ok());
    match argv_cold_start_deeplink(args) {
        Some(url) => std::env::set_var(COLD_START_MARKER_ENV, cold_start_marker(&url)),
        None => std::env::remove_var(COLD_START_MARKER_ENV),
    }
}

/// The marker this process inherited (see [`init_cold_start_marker`]).
pub(crate) fn inherited_cold_start_marker() -> Option<&'static str> {
    INHERITED_MARKER.get().and_then(|marker| marker.as_deref())
}

#[cfg(test)]
mod tests {
    use super::*;

    const URL: &str = "ccswitch://v1/import?resource=provider&app=claude&name=Test%20Provider&homepage=https%3A%2F%2Fexample.com&endpoint=https%3A%2F%2Fapi.example.com&apiKey=sk-test-123&icon=claude";
    const OTHER_URL: &str =
        "ccswitch://v1/import?resource=provider&app=claude&name=Other&apiKey=sk-other-456";

    fn argv(args: &[&str]) -> Vec<OsString> {
        args.iter().map(OsString::from).collect()
    }

    #[test]
    fn argv_deeplink_follows_the_plugin_single_argument_rule() {
        assert_eq!(
            argv_cold_start_deeplink(&argv(&["cc-switch", URL])).as_deref(),
            Some(URL)
        );
        assert_eq!(argv_cold_start_deeplink(&argv(&["cc-switch"])), None);
        assert_eq!(
            argv_cold_start_deeplink(&argv(&["cc-switch", URL, "--extra"])),
            None
        );
        assert_eq!(
            argv_cold_start_deeplink(&argv(&["cc-switch", "https://example.com"])),
            None
        );
        assert_eq!(
            argv_cold_start_deeplink(&argv(&["cc-switch", "--minimized"])),
            None
        );
        // Same normalization as the plugin's `url::Url` (lower-cased scheme).
        assert_eq!(
            argv_cold_start_deeplink(&argv(&["cc-switch", "CCSWITCH://v1/import?resource=mcp"]))
                .as_deref(),
            Some("ccswitch://v1/import?resource=mcp")
        );
    }

    #[test]
    fn marker_is_a_stable_hash_without_the_url() {
        let marker = cold_start_marker(URL);
        assert_eq!(marker, cold_start_marker(URL));
        assert_eq!(marker.len(), 64);
        assert!(marker.chars().all(|c| c.is_ascii_hexdigit()));
        assert!(!marker.contains("sk-test-123"));
        assert_ne!(marker, cold_start_marker(OTHER_URL));
    }

    #[test]
    fn cold_start_is_skipped_only_for_the_link_the_parent_already_received() {
        // Fresh launch from the browser: no inherited marker.
        assert!(should_handle_cold_start(URL, None));
        // Re-executed by an in-app restart with the same argv.
        assert!(!should_handle_cold_start(
            URL,
            Some(&cold_start_marker(URL))
        ));
        // A different (newer) link is still handled.
        assert!(should_handle_cold_start(
            OTHER_URL,
            Some(&cold_start_marker(URL))
        ));
        // Presence alone is not enough.
        assert!(should_handle_cold_start(URL, Some("")));
    }

    #[test]
    fn strip_deeplink_args_keeps_binary_and_other_arguments() {
        assert_eq!(
            strip_deeplink_args(argv(&["cc-switch", URL])),
            argv(&["cc-switch"])
        );
        assert_eq!(
            strip_deeplink_args(argv(&["cc-switch", "--flag", URL, "value"])),
            argv(&["cc-switch", "--flag", "value"])
        );
        assert_eq!(
            strip_deeplink_args(argv(&["ccswitch://binary-path-is-kept"])),
            argv(&["ccswitch://binary-path-is-kept"])
        );
        assert_eq!(strip_deeplink_args(Vec::new()), Vec::<OsString>::new());
    }

    /// Regression: an in-app restart re-executes the app with the original argv. Run the
    /// real `tauri::process::restart` in a child test process (APPIMAGE pointing at a
    /// recorder script) after the real startup marker logic, then apply the new
    /// process's cold-start decision to the argv and environment it actually received.
    #[cfg(target_os = "linux")]
    #[test]
    fn restart_does_not_replay_the_consumed_cold_start_deeplink() {
        use std::os::unix::fs::PermissionsExt;

        const SCRIPT_ENV: &str = "CC_SWITCH_TEST_COLD_START_RECORDER";
        const MODE_ENV: &str = "CC_SWITCH_TEST_COLD_START_RESTART_MODE";
        const TEST_NAME: &str =
            "deeplink::cold_start::tests::restart_does_not_replay_the_consumed_cold_start_deeplink";

        if let (Ok(script), Ok(mode)) = (std::env::var(SCRIPT_ENV), std::env::var(MODE_ENV)) {
            // Child: behave like a process started by the browser with the deep link.
            let original_argv = argv(&["cc-switch", URL]);
            init_cold_start_marker_from(&original_argv);
            let mut env = tauri::Env::default();
            env.args_os = match mode.as_str() {
                // `AppHandle::restart`: Tauri's own Env, original argv.
                "app_restart" => original_argv,
                // `crate::restart_process`.
                "restart_process" => strip_deeplink_args(original_argv),
                other => panic!("unknown mode {other}"),
            };
            env.appimage = Some(OsString::from(script));
            tauri::process::restart(&env); // spawn + exit(0)
        }

        for mode in ["app_restart", "restart_process"] {
            let dir = tempfile::tempdir().expect("temp dir should be created");
            let out = dir.path().join("argv.txt");
            let script = dir.path().join("recorder.sh");
            let out_quoted = format!("'{}'", out.display());
            std::fs::write(
                &script,
                format!(
                    "#!/bin/sh\n{{ echo \"${{{COLD_START_MARKER_ENV}-<unset>}}\"; for a in \"$@\"; do echo \"$a\"; done; }} > {out_quoted}.tmp && mv {out_quoted}.tmp {out_quoted}\n"
                ),
            )
            .expect("recorder script should be written");
            std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755))
                .expect("recorder script should be executable");

            // Capture the child's output instead of mixing its libtest banner into ours.
            let child = std::process::Command::new(
                std::env::current_exe().expect("test binary path should be known"),
            )
            .args(["--exact", TEST_NAME, "--test-threads=1"])
            .env(SCRIPT_ENV, &script)
            .env(MODE_ENV, mode)
            .env_remove(COLD_START_MARKER_ENV)
            .env_remove("APPIMAGE")
            .env_remove("APPDIR")
            .output()
            .expect("child test process should run");
            assert!(
                child.status.success(),
                "{mode}: child exited with {:?}\nstdout:\n{}\nstderr:\n{}",
                child.status,
                String::from_utf8_lossy(&child.stdout),
                String::from_utf8_lossy(&child.stderr)
            );

            let start = std::time::Instant::now();
            while !out.exists() {
                assert!(
                    start.elapsed() < std::time::Duration::from_secs(10),
                    "{mode}: restarted process never ran"
                );
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            let recorded = std::fs::read_to_string(&out).expect("recorded argv should be read");
            let mut lines = recorded.lines();
            let marker = lines.next().expect("marker line should be recorded");
            let marker = (marker != "<unset>").then_some(marker);
            let mut new_argv = argv(&["cc-switch"]);
            new_argv.extend(lines.map(OsString::from));

            if mode == "restart_process" {
                assert!(
                    !recorded.contains("sk-test-123"),
                    "{mode}: the deep link (API key) must not be forwarded in argv: {recorded}"
                );
            } else {
                assert_eq!(
                    marker,
                    Some(cold_start_marker(URL).as_str()),
                    "{mode}: the restarted process must inherit the marker"
                );
            }
            if let Some(url) = argv_cold_start_deeplink(&new_argv) {
                assert!(
                    !should_handle_cold_start(&url, marker),
                    "{mode}: restart re-executed the app with the already-consumed cold-start \
                     deep link and no matching marker (marker={marker:?})"
                );
            }
        }
    }
}
