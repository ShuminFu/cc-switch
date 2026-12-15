//! `ccs` command-line companion (PRODUCT-11) and the headless proxy mode of the
//! desktop binary (PRODUCT-10).
//!
//! The CLI links the same library as the GUI and drives the same services, so
//! a `ccs switch` writes live files, backups and takeover state exactly like a
//! click in the app. See `docs/cli.md`.

pub mod args;
pub mod config_dir;
pub mod headless;
pub mod lock;
pub mod ops;

use std::ffi::OsString;
use std::io::Write;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use clap::Parser;
use serde_json::{json, Value};

use args::{Cli, Command, ProfileAction, ProxyAction, ProxyStartArgs, UsageAction};
use lock::{LockHeld, LockOwner, WriterLock};
use ops::Context;

/// Exit codes (documented in docs/cli.md).
pub const EXIT_OK: i32 = 0;
pub const EXIT_FAILED: i32 = 1;
pub const EXIT_USAGE: i32 = 2;
pub const EXIT_LOCKED: i32 = 3;

/// Result of a command: human text and the `--json` payload.
#[derive(Debug, Clone)]
pub struct Output {
    pub text: String,
    pub json: Value,
}

#[derive(Debug, Clone)]
pub enum CliError {
    /// Another process holds the writer lock.
    Locked {
        held: LockHeld,
        hint: String,
    },
    Failed(String),
}

impl CliError {
    pub fn exit_code(&self) -> i32 {
        match self {
            CliError::Locked { .. } => EXIT_LOCKED,
            CliError::Failed(_) => EXIT_FAILED,
        }
    }

    pub fn message(&self) -> String {
        match self {
            CliError::Locked { held, hint } => format!("{} {hint}", held.message()),
            CliError::Failed(msg) => msg.clone(),
        }
    }

    fn json(&self) -> Value {
        match self {
            CliError::Locked { held, .. } => json!({
                "error": self.message(),
                "code": "locked",
                "lockedBy": held.holder,
            }),
            CliError::Failed(_) => json!({ "error": self.message(), "code": "failed" }),
        }
    }
}

// ─── logging ────────────────────────────────────────────────

struct StderrLogger;

impl log::Log for StderrLogger {
    fn enabled(&self, metadata: &log::Metadata) -> bool {
        metadata.level() <= log::max_level()
    }

    fn log(&self, record: &log::Record) {
        if self.enabled(record.metadata()) {
            eprintln!(
                "[{} {}] {}",
                record.level().as_str().to_lowercase(),
                record.target(),
                record.args()
            );
        }
    }

    fn flush(&self) {}
}

static LOGGER: StderrLogger = StderrLogger;

fn init_logging(verbose: u8, long_running: bool) {
    let level = match (verbose, long_running) {
        (0, false) => log::LevelFilter::Error,
        (0, true) | (1, _) => log::LevelFilter::Info,
        (2, _) => log::LevelFilter::Debug,
        _ => log::LevelFilter::Trace,
    };
    // Ignore "already set" (tests call `run` repeatedly in one process).
    let _ = log::set_logger(&LOGGER);
    log::set_max_level(level);
}

fn install_crypto_provider() {
    // Same process-wide TLS provider the GUI installs in setup (ring only).
    let _ = rustls::crypto::ring::default_provider().install_default();
}

// ─── entry points ───────────────────────────────────────────

/// `ccs` entry point. Returns the process exit code.
pub fn main() -> i32 {
    let stdout = std::io::stdout();
    let stderr = std::io::stderr();
    run(std::env::args_os(), &mut stdout.lock(), &mut stderr.lock())
}

/// Parse `args` (including argv\[0]) and run the command, writing to `out` /
/// `err`. Used by the binary and by the integration tests.
pub fn run<I, T>(args: I, out: &mut dyn Write, err: &mut dyn Write) -> i32
where
    I: IntoIterator<Item = T>,
    T: Into<OsString> + Clone,
{
    let cli = match Cli::try_parse_from(args) {
        Ok(cli) => cli,
        Err(e) => {
            let code = if e.use_stderr() { EXIT_USAGE } else { EXIT_OK };
            let rendered = e.render().to_string();
            if e.use_stderr() {
                let _ = write!(err, "{rendered}");
            } else {
                let _ = write!(out, "{rendered}");
            }
            return code;
        }
    };
    let long_running = matches!(
        cli.command,
        Command::Proxy {
            action: ProxyAction::Start(_)
        }
    );
    init_logging(cli.verbose, long_running);
    install_crypto_provider();

    let (config_dir, _source) = config_dir::apply(cli.config_dir.as_deref());
    let ctx = Context { config_dir };
    let result = dispatch(&ctx, &cli, out);
    finish(result, cli.json, out, err)
}

fn dispatch(ctx: &Context, cli: &Cli, out: &mut dyn Write) -> Result<Output, CliError> {
    match &cli.command {
        Command::List { app } => ops::list(ctx, app.clone()),
        Command::Current { app } => ops::current(ctx, app.clone()),
        Command::Switch { app, provider } => ops::switch(ctx, app.clone(), provider),
        Command::Proxy { action } => match action {
            ProxyAction::Status => ops::proxy_status(ctx),
            ProxyAction::Start(args) => headless::run_foreground(ctx, args, cli.json, out),
            ProxyAction::Stop { timeout } => ops::proxy_stop(ctx, Duration::from_secs(*timeout)),
        },
        Command::Usage {
            action: UsageAction::Summary { days, app },
        } => ops::usage_summary(ctx, *days, app.clone()),
        Command::Profile { action } => match action {
            ProfileAction::List => ops::profile_list(ctx),
            ProfileAction::Apply { app, profile } => ops::profile_apply(ctx, app.clone(), profile),
        },
        Command::Doctor => ops::doctor(ctx),
        Command::Export { file } => ops::export(ctx, file),
        Command::Import { file } => ops::import(ctx, file),
        Command::Policy => Ok(policy_output()),
    }
}

/// `ccs policy`: report the managed policy state (PRODUCT-24).
fn policy_output() -> Output {
    use crate::features::policy::{current_status, PolicyState};
    let status = current_status();
    let text = match (status.state, status.policy.as_ref()) {
        (PolicyState::None, _) => "No managed policy\n".to_string(),
        (PolicyState::Active, Some(p)) => {
            let mut t = format!(
                "Managed policy: {}{}\nSource: {}\n",
                p.name.as_deref().unwrap_or("(unnamed)"),
                if status.signed { " (signed)" } else { "" },
                status.source.as_deref().unwrap_or("-"),
            );
            if !p.endpoints.allow.is_empty() {
                t.push_str(&format!(
                    "Allowed endpoints: {}\n",
                    p.endpoints.allow.join(", ")
                ));
            }
            if !p.endpoints.deny.is_empty() {
                t.push_str(&format!(
                    "Denied endpoints: {}\n",
                    p.endpoints.deny.join(", ")
                ));
            }
            if !p.disabled_features.is_empty() {
                t.push_str(&format!(
                    "Disabled features: {}\n",
                    p.disabled_features.join(", ")
                ));
            }
            if !status.unknown_features.is_empty() {
                t.push_str(&format!(
                    "Not enforced by this version: {}\n",
                    status.unknown_features.join(", ")
                ));
            }
            t
        }
        (state, _) => format!(
            "Policy file ignored ({state:?}): {}\n{}\n",
            status.source.as_deref().unwrap_or("-"),
            status.error.as_deref().unwrap_or(""),
        ),
    };
    Output {
        text,
        json: serde_json::to_value(&status).unwrap_or(Value::Null),
    }
}

fn finish(
    result: Result<Output, CliError>,
    json_mode: bool,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> i32 {
    match result {
        Ok(output) => {
            if json_mode {
                let _ = writeln!(
                    out,
                    "{}",
                    serde_json::to_string_pretty(&output.json).unwrap_or_default()
                );
            } else {
                let _ = write!(out, "{}", output.text);
            }
            let _ = out.flush();
            EXIT_OK
        }
        Err(e) => {
            if json_mode {
                let _ = writeln!(
                    out,
                    "{}",
                    serde_json::to_string_pretty(&e.json()).unwrap_or_default()
                );
            }
            let _ = writeln!(err, "ccs: {}", e.message());
            e.exit_code()
        }
    }
}

// ─── desktop binary hooks (main.rs) ─────────────────────────

/// Arguments of `cc-switch --headless`.
#[derive(Debug, Parser)]
#[command(
    name = "cc-switch",
    about = "Run the CC Switch proxy without a window or tray"
)]
pub struct HeadlessCli {
    /// Run headless (required)
    #[arg(long)]
    pub headless: bool,
    #[command(flatten)]
    pub start: ProxyStartArgs,
    /// Use this CC Switch data directory instead of the configured one
    #[arg(long, value_name = "DIR")]
    pub config_dir: Option<std::path::PathBuf>,
    /// Print JSON events instead of text
    #[arg(long)]
    pub json: bool,
    /// Log more (-v info, -vv debug)
    #[arg(short, long, action = clap::ArgAction::Count)]
    pub verbose: u8,
}

/// True when the desktop binary was started with `--headless`.
pub fn is_headless_invocation<I, T>(args: I) -> bool
where
    I: IntoIterator<Item = T>,
    T: AsRef<std::ffi::OsStr>,
{
    args.into_iter().skip(1).any(|a| a.as_ref() == "--headless")
}

/// `cc-switch --headless`: start the proxy without creating a window or tray.
pub fn run_headless<I, T>(args: I) -> i32
where
    I: IntoIterator<Item = T>,
    T: Into<OsString> + Clone,
{
    let stdout = std::io::stdout();
    let stderr = std::io::stderr();
    let (mut out, mut err) = (stdout.lock(), stderr.lock());
    let cli = match HeadlessCli::try_parse_from(args) {
        Ok(cli) => cli,
        Err(e) => {
            let _ = write!(err, "{}", e.render());
            return if e.use_stderr() { EXIT_USAGE } else { EXIT_OK };
        }
    };
    init_logging(cli.verbose, true);
    install_crypto_provider();
    let (config_dir, _) = config_dir::apply(cli.config_dir.as_deref());
    let ctx = Context { config_dir };
    let result = headless::run_foreground(&ctx, &cli.start, cli.json, &mut out);
    finish(result, cli.json, &mut out, &mut err)
}

/// Outcome of the desktop app's attempt to take the writer lock (CCS-066).
#[derive(Debug, Clone)]
pub enum GuiLockOutcome {
    /// The GUI holds the lock until it exits.
    Acquired,
    /// Another process holds it.
    Held(LockHeld),
    /// The lock file could not be created or locked.
    Io(String),
}

/// Whether this GUI process holds the writer lock. Startup recovery,
/// takeover restore and the exit-time live restore only run while it does
/// (CCS-066); otherwise another process (a headless proxy) owns the live
/// files.
static GUI_HOLDS_WRITER_LOCK: AtomicBool = AtomicBool::new(false);
/// Set while the short background retry (another GUI instance still
/// exiting) may still take the lock.
static GUI_LOCK_RETRY_PENDING: AtomicBool = AtomicBool::new(false);

/// Number of 500 ms retries while another GUI instance (or a short `ccs`
/// command) holds the lock: 20 s.
const GUI_LOCK_SHORT_RETRIES: u32 = 40;
/// Retry interval while a headless proxy holds the lock: the GUI takes the
/// lock as soon as the proxy stops.
const GUI_LOCK_HEADLESS_RETRY: Duration = Duration::from_secs(2);

/// True once this GUI process holds the writer lock.
pub fn gui_holds_writer_lock() -> bool {
    GUI_HOLDS_WRITER_LOCK.load(Ordering::SeqCst)
}

/// Mark the lock as held (also used by tests of the startup path).
pub fn set_gui_holds_writer_lock(held: bool) {
    GUI_HOLDS_WRITER_LOCK.store(held, Ordering::SeqCst);
}

/// Wait while the short retry may still take the lock (at most `timeout`).
/// Returns whether the GUI holds it.
pub fn wait_for_gui_writer_lock(timeout: Duration) -> bool {
    let deadline = std::time::Instant::now() + timeout;
    while GUI_LOCK_RETRY_PENDING.load(Ordering::SeqCst)
        && !gui_holds_writer_lock()
        && std::time::Instant::now() < deadline
    {
        std::thread::sleep(Duration::from_millis(100));
    }
    gui_holds_writer_lock()
}

/// The directory whose lock the GUI takes: its store override (if any) or
/// the default. Env/flag overrides are CLI-only and deliberately ignored.
pub fn gui_lock_dir() -> std::path::PathBuf {
    config_dir::gui_store_path()
        .as_deref()
        .and_then(config_dir::read_store_override)
        .unwrap_or_else(crate::config::get_app_config_dir)
}

/// One attempt to take the GUI's writer lock in `dir`; on success it is
/// held until the process exits.
pub fn try_acquire_gui_writer_lock(dir: &std::path::Path) -> GuiLockOutcome {
    match WriterLock::try_acquire(dir, LockOwner::Gui) {
        Ok(lock) => {
            lock.hold_until_exit();
            GuiLockOutcome::Acquired
        }
        Err(lock::AcquireError::Held(held)) => GuiLockOutcome::Held(held),
        Err(lock::AcquireError::Io(e)) => GuiLockOutcome::Io(e),
    }
}

/// Whether a process other than this GUI holds the writer lock in `dir`
/// (CCS-066). The GUI's own lock never counts, and a lock that cannot be
/// opened at all (the `Io` outcome) means no other owner: then the GUI is
/// the only writer and repairs live configs itself.
pub fn writer_lock_owned_elsewhere_in(dir: &std::path::Path) -> bool {
    if gui_holds_writer_lock() {
        return false;
    }
    match lock::current_holder(dir) {
        Some(held) => !held_by_this_process(&held),
        None => false,
    }
}

/// [`writer_lock_owned_elsewhere_in`] for the GUI's lock directory.
pub fn writer_lock_owned_elsewhere() -> bool {
    writer_lock_owned_elsewhere_in(&gui_lock_dir())
}

fn held_by_this_process(held: &LockHeld) -> bool {
    held.holder
        .as_ref()
        .is_some_and(|h| h.owner == LockOwner::Gui && h.pid == std::process::id())
}

/// What the startup check found about the writer lock (CCS-066).
#[derive(Debug)]
pub enum GuiLockState {
    /// This GUI process holds the lock.
    Held,
    /// Nobody holds it, but it could not be taken (I/O error): the GUI is
    /// the only writer and acts as the owner.
    NoOwner(String),
    /// Another process holds it.
    HeldElsewhere(LockHeld),
}

/// Startup's last attempt at the lock after the short retry. Treats a lock
/// taken by this process's own retry thread (it may win the race between
/// the holder check and the acquire) as held.
pub fn resolve_gui_writer_lock(dir: &std::path::Path) -> GuiLockState {
    if gui_holds_writer_lock() {
        return GuiLockState::Held;
    }
    if let Some(held) = lock::current_holder(dir) {
        if held_by_this_process(&held) {
            set_gui_holds_writer_lock(true);
            return GuiLockState::Held;
        }
        return GuiLockState::HeldElsewhere(held);
    }
    match try_acquire_gui_writer_lock(dir) {
        GuiLockOutcome::Acquired => {
            set_gui_holds_writer_lock(true);
            GuiLockState::Held
        }
        GuiLockOutcome::Held(held) => {
            if gui_holds_writer_lock() || held_by_this_process(&held) {
                set_gui_holds_writer_lock(true);
                GuiLockState::Held
            } else {
                GuiLockState::HeldElsewhere(held)
            }
        }
        GuiLockOutcome::Io(e) => GuiLockState::NoOwner(e),
    }
}

/// Called by the desktop app at launch: take the writer lock for the GUI's
/// lifetime so `ccs` write commands refuse to run while the app is open.
///
/// Never blocks the launch. When the lock is busy, a background thread keeps
/// trying: for 20 s when another GUI instance (an app restart whose old
/// process is still exiting) or a `ccs` command holds it, and for as long as
/// the app runs when a headless proxy holds it. Until the lock is held the
/// app runs attached: it does not recover or take over live configs, and
/// startup asks the user whether to continue that way (CCS-066).
pub fn acquire_gui_writer_lock() -> GuiLockOutcome {
    let dir = gui_lock_dir();
    let outcome = try_acquire_gui_writer_lock(&dir);
    match &outcome {
        GuiLockOutcome::Acquired => set_gui_holds_writer_lock(true),
        GuiLockOutcome::Held(held) => {
            let headless = held.owner() == Some(LockOwner::HeadlessProxy);
            if headless {
                eprintln!(
                    "cc-switch: {} Stop it with `ccs proxy stop` before using the desktop app's proxy.",
                    held.message()
                );
            }
            GUI_LOCK_RETRY_PENDING.store(!headless, Ordering::SeqCst);
            let spawned = std::thread::Builder::new()
                .name("gui-writer-lock".into())
                .spawn(move || {
                    let mut attempt = 0u32;
                    loop {
                        // Startup may have taken the lock itself (review B11).
                        if gui_holds_writer_lock() {
                            GUI_LOCK_RETRY_PENDING.store(false, Ordering::SeqCst);
                            return;
                        }
                        let wait = if headless {
                            GUI_LOCK_HEADLESS_RETRY
                        } else {
                            Duration::from_millis(500)
                        };
                        std::thread::sleep(wait);
                        if gui_holds_writer_lock() {
                            GUI_LOCK_RETRY_PENDING.store(false, Ordering::SeqCst);
                            return;
                        }
                        if let GuiLockOutcome::Acquired = try_acquire_gui_writer_lock(&dir) {
                            set_gui_holds_writer_lock(true);
                            GUI_LOCK_RETRY_PENDING.store(false, Ordering::SeqCst);
                            log::info!("Took the CC Switch writer lock");
                            return;
                        }
                        attempt += 1;
                        if !headless && attempt >= GUI_LOCK_SHORT_RETRIES {
                            GUI_LOCK_RETRY_PENDING.store(false, Ordering::SeqCst);
                            log::warn!(
                                "Gave up waiting for the CC Switch writer lock in {}; running without it",
                                dir.display()
                            );
                            return;
                        }
                    }
                });
            if spawned.is_err() {
                GUI_LOCK_RETRY_PENDING.store(false, Ordering::SeqCst);
            }
        }
        GuiLockOutcome::Io(e) => eprintln!("cc-switch: writer lock unavailable: {e}"),
    }
    outcome
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Review B11: a lock file that cannot be created (here the config dir
    /// is a regular file) means no other owner, so startup recovery and the
    /// exit restore are not disabled forever.
    #[test]
    #[serial_test::serial]
    fn unusable_lock_file_counts_as_no_other_owner() {
        set_gui_holds_writer_lock(false);
        let tmp = tempfile::tempdir().unwrap();
        let not_a_dir = tmp.path().join("file");
        std::fs::write(&not_a_dir, b"x").unwrap();
        assert!(!writer_lock_owned_elsewhere_in(&not_a_dir));
        match resolve_gui_writer_lock(&not_a_dir) {
            GuiLockState::NoOwner(_) => {}
            other => panic!("expected NoOwner, got {other:?}"),
        }
        assert!(!gui_holds_writer_lock());
    }

    /// Review B11: when this process's own retry thread took the lock but
    /// has not set the flag yet, startup sees the lock as held, not as held
    /// by "another CC Switch process".
    #[test]
    #[serial_test::serial]
    fn lock_taken_by_this_process_resolves_as_held() {
        set_gui_holds_writer_lock(false);
        let tmp = tempfile::tempdir().unwrap();
        // What the retry thread does before it sets the flag.
        assert!(matches!(
            try_acquire_gui_writer_lock(tmp.path()),
            GuiLockOutcome::Acquired
        ));
        assert!(!gui_holds_writer_lock());
        assert!(!writer_lock_owned_elsewhere_in(tmp.path()));
        assert!(matches!(
            resolve_gui_writer_lock(tmp.path()),
            GuiLockState::Held
        ));
        assert!(gui_holds_writer_lock());
        set_gui_holds_writer_lock(false);
    }

    /// Another owner (here a headless proxy) is reported as such.
    #[test]
    #[serial_test::serial]
    fn lock_held_by_headless_proxy_resolves_as_elsewhere() {
        set_gui_holds_writer_lock(false);
        let tmp = tempfile::tempdir().unwrap();
        let _headless = WriterLock::try_acquire(tmp.path(), LockOwner::HeadlessProxy).unwrap();
        assert!(writer_lock_owned_elsewhere_in(tmp.path()));
        match resolve_gui_writer_lock(tmp.path()) {
            GuiLockState::HeldElsewhere(held) => {
                assert_eq!(held.owner(), Some(LockOwner::HeadlessProxy))
            }
            other => panic!("expected HeldElsewhere, got {other:?}"),
        }
        assert!(!gui_holds_writer_lock());
    }

    #[test]
    fn headless_flag_detection_skips_argv0() {
        assert!(is_headless_invocation(["cc-switch", "--headless"]));
        assert!(is_headless_invocation([
            "cc-switch",
            "--config-dir",
            "/x",
            "--headless"
        ]));
        assert!(!is_headless_invocation(["--headless"]));
        assert!(!is_headless_invocation([
            "cc-switch",
            "ccswitch://v1/import"
        ]));
    }

    #[test]
    fn headless_cli_parses_options() {
        let cli = HeadlessCli::try_parse_from([
            "cc-switch",
            "--headless",
            "--no-takeover",
            "--json",
            "-v",
        ])
        .unwrap();
        assert!(cli.headless && cli.start.no_takeover && cli.json);
        assert_eq!(cli.verbose, 1);
        assert!(HeadlessCli::try_parse_from(["cc-switch", "--headless", "--bogus"]).is_err());
    }

    #[test]
    fn usage_errors_exit_with_code_2() {
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let code = run(["ccs", "frobnicate"], &mut out, &mut err);
        assert_eq!(code, EXIT_USAGE);
        assert!(String::from_utf8_lossy(&err).contains("frobnicate"));
        let (mut out, mut err) = (Vec::new(), Vec::new());
        assert_eq!(run(["ccs", "--help"], &mut out, &mut err), EXIT_OK);
        assert!(String::from_utf8_lossy(&out).contains("switch"));
    }
}
