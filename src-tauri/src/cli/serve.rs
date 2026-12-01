//! `cc-switch-cli proxy serve` (MO-01): the proxy without the desktop app.
//!
//! Opens the database of the data dir (creating it on first run), starts the
//! same `ProxyServer` the app runs (no `AppHandle`), takes the per-database
//! lock so the app shows "proxy running elsewhere", and logs to stderr until
//! SIGINT / SIGTERM. Nothing on this machine is rewritten: no live-config
//! takeover, the desktop's proxy switch is left alone.

use std::io::Write;
use std::path::PathBuf;
use std::sync::Arc;

use serde_json::{json, Value};

use super::{exit, Command, Options};
use crate::local_api::{ApiContext, EventSink};

pub(super) const USAGE: &str = "\
usage: cc-switch-cli proxy serve [--listen ADDR[:PORT]] [--data-dir DIR] [--require-key]
                                 [--log-level error|warn|info|debug]

  --listen ADDR[:PORT]   listen address (default: the proxy settings; e.g. 0.0.0.0:15721)
  --data-dir DIR         database folder (default: ~/.cc-switch)
  --require-key          require a client key from loopback clients too
                         (e.g. behind a reverse proxy on the same host)
  --log-level LEVEL      default: info (or CC_SWITCH_LOG)";

pub(super) fn parse_serve(args: &[String]) -> Result<Command, String> {
    let mut listen = None;
    let mut data_dir = None;
    let mut require_key = false;
    let mut log_level = None;
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        let mut value = |name: &str| {
            it.next()
                .cloned()
                .ok_or_else(|| format!("{name} needs a value\n{USAGE}"))
        };
        match arg.as_str() {
            "--listen" => listen = Some(value("--listen")?),
            "--data-dir" => data_dir = Some(value("--data-dir")?),
            "--log-level" => log_level = Some(value("--log-level")?),
            "--require-key" => require_key = true,
            s if s.starts_with("--listen=") => listen = Some(s["--listen=".len()..].into()),
            s if s.starts_with("--data-dir=") => data_dir = Some(s["--data-dir=".len()..].into()),
            s if s.starts_with("--log-level=") => {
                log_level = Some(s["--log-level=".len()..].into())
            }
            other => return Err(format!("unknown argument: {other}\n{USAGE}")),
        }
    }
    if let Some(l) = &listen {
        parse_listen(l)?;
    }
    Ok(Command::ProxyServe {
        listen,
        data_dir,
        require_key,
        log_level,
    })
}

/// `ADDR`, `ADDR:PORT`, `:PORT`, `[V6]:PORT` → (address, port); a missing
/// part is `None` (taken from the stored proxy settings).
pub(super) fn parse_listen(value: &str) -> Result<(Option<String>, Option<u16>), String> {
    let bad = || format!("invalid --listen value: {value}");
    let v = value.trim();
    if let Some(rest) = v.strip_prefix('[') {
        let (addr, tail) = rest.split_once(']').ok_or_else(bad)?;
        addr.parse::<std::net::Ipv6Addr>().map_err(|_| bad())?;
        let port = match tail.strip_prefix(':') {
            Some(p) => Some(p.parse::<u16>().map_err(|_| bad())?),
            None if tail.is_empty() => None,
            None => return Err(bad()),
        };
        return Ok((Some(addr.to_string()), port));
    }
    if v.parse::<std::net::Ipv6Addr>().is_ok() {
        return Ok((Some(v.to_string()), None));
    }
    let (addr, port) = match v.rsplit_once(':') {
        Some((a, p)) => (a, Some(p.parse::<u16>().map_err(|_| bad())?)),
        None => (v, None),
    };
    if addr.is_empty() {
        return Ok((None, port));
    }
    if addr != "localhost" && addr.parse::<std::net::IpAddr>().is_err() {
        return Err(bad());
    }
    Ok((Some(addr.to_string()), port))
}

/// Events of remote actions go to the log (no window to update).
struct LogEvents;

impl EventSink for LogEvents {
    fn emit(&self, event: &str, payload: Value) {
        log::info!("[event] {event} {payload}");
    }
    fn refresh_tray(&self) {}
}

/// Minimal stderr logger (the app uses tauri-plugin-log).
struct StderrLogger;

impl log::Log for StderrLogger {
    fn enabled(&self, metadata: &log::Metadata<'_>) -> bool {
        metadata.level() <= log::max_level()
    }
    fn log(&self, record: &log::Record<'_>) {
        if self.enabled(record.metadata()) {
            let _ = writeln!(
                std::io::stderr(),
                "{} {:<5} {}",
                chrono::Local::now().format("%Y-%m-%dT%H:%M:%S%.3f"),
                record.level(),
                record.args()
            );
        }
    }
    fn flush(&self) {}
}

fn init_logging(level: Option<&str>) {
    let level = level
        .map(str::to_string)
        .or_else(|| std::env::var("CC_SWITCH_LOG").ok())
        .and_then(|l| l.parse::<log::LevelFilter>().ok())
        .unwrap_or(log::LevelFilter::Info);
    if log::set_boxed_logger(Box::new(StderrLogger)).is_ok() {
        log::set_max_level(level);
    }
}

async fn shutdown_signal() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{signal, SignalKind};
        if let Ok(mut term) = signal(SignalKind::terminate()) {
            tokio::select! {
                _ = tokio::signal::ctrl_c() => {}
                _ = term.recv() => {}
            }
            return;
        }
    }
    let _ = tokio::signal::ctrl_c().await;
}

pub(super) fn execute(
    cmd: &Command,
    opts: &Options,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> i32 {
    let Command::ProxyServe {
        listen,
        data_dir,
        require_key,
        log_level,
    } = cmd
    else {
        return exit::USAGE;
    };
    init_logging(log_level.as_deref());
    if let Some(dir) = data_dir {
        let dir = PathBuf::from(dir);
        if let Err(e) = std::fs::create_dir_all(&dir) {
            let _ = writeln!(err, "error: cannot create {}: {e}", dir.display());
            return exit::FAILED;
        }
        crate::app_store::set_app_config_dir_override(Some(dir));
    }
    super::init_secrets();
    crate::proxy::instance_lock::set_headless(true);
    let listen = match listen.as_deref().map(parse_listen).transpose() {
        Ok(v) => v,
        Err(e) => {
            let _ = writeln!(err, "error: {e}");
            return exit::USAGE;
        }
    };
    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
    {
        Ok(rt) => rt,
        Err(e) => {
            let _ = writeln!(err, "error: {e}");
            return exit::FAILED;
        }
    };
    runtime.block_on(async {
        let db = match crate::database::Database::init() {
            Ok(db) => Arc::new(db),
            Err(e) => {
                let _ = writeln!(err, "error: cannot open the database: {e}");
                return exit::FAILED;
            }
        };
        let state = crate::store::AppState::new(db.clone());
        let listen = match listen {
            Some((addr, port)) => {
                let stored = match db.get_proxy_config().await {
                    Ok(c) => c,
                    Err(e) => {
                        let _ = writeln!(err, "error: {e}");
                        return exit::FAILED;
                    }
                };
                Some((
                    addr.unwrap_or(stored.listen_address),
                    port.unwrap_or(stored.listen_port),
                ))
            }
            None => None,
        };
        crate::proxy::remote::set_action_context(ApiContext {
            state: state.clone(),
            events: Arc::new(LogEvents),
        });
        let info = match state
            .proxy_service
            .start_headless(listen, *require_key)
            .await
        {
            Ok(info) => info,
            Err(e) => {
                let _ = writeln!(err, "error: {e}");
                return exit::FAILED;
            }
        };
        if opts.json {
            let _ = writeln!(
                out,
                "{}",
                json!({"address": info.address, "port": info.port, "pid": std::process::id()})
            );
        } else if !opts.quiet {
            let _ = writeln!(
                out,
                "cc-switch-cli: proxy listening on {}:{} (pid {})",
                info.address,
                info.port,
                std::process::id()
            );
        }
        let _ = out.flush();
        shutdown_signal().await;
        log::info!("shutting down");
        let code = match state.proxy_service.stop_headless().await {
            Ok(()) => exit::OK,
            Err(e) => {
                let _ = writeln!(err, "error: {e}");
                exit::FAILED
            }
        };
        crate::proxy::remote::clear_action_context();
        code
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn listen_values() {
        assert_eq!(
            parse_listen("0.0.0.0:15721").unwrap(),
            (Some("0.0.0.0".into()), Some(15721))
        );
        assert_eq!(parse_listen(":8080").unwrap(), (None, Some(8080)));
        assert_eq!(
            parse_listen("192.168.1.2").unwrap(),
            (Some("192.168.1.2".into()), None)
        );
        assert_eq!(
            parse_listen("[::]:15721").unwrap(),
            (Some("::".into()), Some(15721))
        );
        assert_eq!(parse_listen("::1").unwrap(), (Some("::1".into()), None));
        assert!(parse_listen("example.com:80").is_err());
        assert!(parse_listen("0.0.0.0:99999").is_err());
    }

    #[test]
    fn serve_arguments() {
        let args: Vec<String> = ["proxy", "serve", "--listen", "0.0.0.0:1", "--require-key"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let (cmd, _) = super::super::parse(&args).unwrap();
        assert_eq!(
            cmd,
            Command::ProxyServe {
                listen: Some("0.0.0.0:1".into()),
                data_dir: None,
                require_key: true,
                log_level: None,
            }
        );
        let bad: Vec<String> = ["proxy", "serve", "--bogus"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        assert!(super::super::parse(&bad).is_err());
    }
}
