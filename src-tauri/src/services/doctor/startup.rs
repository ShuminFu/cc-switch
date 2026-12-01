//! Startup self-check (PLAT-F6): auto-launch registration, the single-instance
//! channel, a writable log directory, and a main window that is actually on a
//! connected monitor.

use std::path::Path;

use super::{DoctorCategory, DoctorCheck, DoctorFix, DoctorSeverity};

/// Physical-pixel rectangle (window or monitor).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

impl Rect {
    /// Width and height of the overlap with `other` (0 when disjoint).
    fn overlap(&self, other: &Rect) -> (i64, i64) {
        let left = self.x.max(other.x) as i64;
        let top = self.y.max(other.y) as i64;
        let right = (self.x as i64 + self.width as i64).min(other.x as i64 + other.width as i64);
        let bottom = (self.y as i64 + self.height as i64).min(other.y as i64 + other.height as i64);
        ((right - left).max(0), (bottom - top).max(0))
    }
}

/// A window counts as reachable when a piece at least 100 px wide and 50 px
/// tall (or all of it, if smaller) lies on one monitor: enough to grab it.
pub fn window_is_visible(window: &Rect, monitors: &[Rect]) -> bool {
    if monitors.is_empty() {
        // Nothing to compare against (headless / API failure): don't cry wolf.
        return true;
    }
    let need_w = (window.width.min(100) as i64).max(1);
    let need_h = (window.height.min(50) as i64).max(1);
    monitors.iter().any(|m| {
        let (w, h) = m.overlap(window);
        w >= need_w && h >= need_h
    })
}

/// Try to create and remove a file in `dir`.
pub fn dir_is_writable(dir: &Path) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let probe = dir.join(format!(".doctor-write-test-{}", std::process::id()));
    std::fs::write(&probe, b"ok").map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(&probe);
    Ok(())
}

/// Whether the single-instance plugin has a channel to work with. On Linux it
/// uses the D-Bus session bus; without one a second launch starts a second
/// copy instead of focusing the first. Other platforms use OS primitives.
pub fn single_instance_channel_available(
    dbus_address: Option<&str>,
    runtime_bus_exists: bool,
) -> bool {
    if cfg!(target_os = "linux") {
        dbus_address.is_some_and(|a| !a.trim().is_empty()) || runtime_bus_exists
    } else {
        true
    }
}

fn linux_runtime_bus_exists() -> bool {
    std::env::var_os("XDG_RUNTIME_DIR")
        .map(|dir| Path::new(&dir).join("bus").exists())
        .unwrap_or(false)
}

/// Inputs the command layer gathers from the running app.
pub struct StartupInputs {
    pub log_dir: std::path::PathBuf,
    /// `launch_on_startup` from settings.
    pub auto_launch_wanted: bool,
    /// What the OS reports; `Err` when it could not be queried.
    pub auto_launch_registered: Result<bool, String>,
    pub window: Option<Rect>,
    pub window_visible: bool,
    pub monitors: Vec<Rect>,
}

/// Run the startup checks; only problems produce checks.
pub fn startup_checks(inputs: &StartupInputs) -> Vec<DoctorCheck> {
    use DoctorCategory::Startup as C;
    use DoctorSeverity as S;
    let mut checks = Vec::new();

    if let Err(e) = dir_is_writable(&inputs.log_dir) {
        checks.push(
            DoctorCheck::new("startup.logDir", C, S::Error, "logDirNotWritable")
                .target(inputs.log_dir.to_string_lossy().to_string())
                .detail(e)
                .fixes(&[DoctorFix::OpenFolder]),
        );
    }

    if inputs.auto_launch_wanted {
        match &inputs.auto_launch_registered {
            Ok(true) => {}
            Ok(false) => checks.push(
                DoctorCheck::new("startup.autoLaunch", C, S::Warning, "autoLaunchMissing")
                    .fixes(&[DoctorFix::RepairAutoLaunch]),
            ),
            Err(e) => checks.push(
                DoctorCheck::new("startup.autoLaunch", C, S::Warning, "autoLaunchUnknown")
                    .detail(e)
                    .fixes(&[DoctorFix::RepairAutoLaunch]),
            ),
        }
    }

    let dbus = std::env::var("DBUS_SESSION_BUS_ADDRESS").ok();
    if !single_instance_channel_available(dbus.as_deref(), linux_runtime_bus_exists()) {
        checks.push(DoctorCheck::new(
            "startup.singleInstance",
            C,
            S::Warning,
            "singleInstanceNoBus",
        ));
    }

    if let Some(window) = &inputs.window {
        if inputs.window_visible && !window_is_visible(window, &inputs.monitors) {
            checks.push(
                DoctorCheck::new("startup.window", C, S::Warning, "windowOffscreen")
                    .detail(format!(
                        "{}x{} @ ({}, {})",
                        window.width, window.height, window.x, window.y
                    ))
                    .fixes(&[DoctorFix::CenterWindow]),
            );
        }
    }

    checks
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x: i32, y: i32, width: u32, height: u32) -> Rect {
        Rect {
            x,
            y,
            width,
            height,
        }
    }

    #[test]
    fn window_on_a_monitor_is_visible() {
        let monitors = [rect(0, 0, 1920, 1080), rect(1920, 0, 2560, 1440)];
        assert!(window_is_visible(&rect(100, 100, 1000, 700), &monitors));
        // Spanning both monitors.
        assert!(window_is_visible(&rect(1500, 100, 1000, 700), &monitors));
        // On the second monitor only.
        assert!(window_is_visible(&rect(3000, 200, 800, 600), &monitors));
    }

    #[test]
    fn window_left_on_a_disconnected_monitor_is_not_visible() {
        let monitors = [rect(0, 0, 1920, 1080)];
        assert!(!window_is_visible(&rect(2500, 100, 1000, 700), &monitors));
        assert!(!window_is_visible(
            &rect(-3000, -2000, 1000, 700),
            &monitors
        ));
        // Only a 10 px sliver on screen: can't be grabbed.
        assert!(!window_is_visible(&rect(1910, 100, 1000, 700), &monitors));
        // No monitor information: assume fine.
        assert!(window_is_visible(&rect(5000, 5000, 10, 10), &[]));
    }

    #[test]
    fn writable_dir_passes_and_a_file_path_fails() {
        let dir = tempfile::tempdir().unwrap();
        assert!(dir_is_writable(&dir.path().join("logs")).is_ok());
        let file = dir.path().join("not-a-dir");
        std::fs::write(&file, "x").unwrap();
        assert!(dir_is_writable(&file).is_err());
    }

    #[test]
    fn single_instance_bus_rules() {
        if cfg!(target_os = "linux") {
            assert!(!single_instance_channel_available(None, false));
            assert!(!single_instance_channel_available(Some("  "), false));
            assert!(single_instance_channel_available(
                Some("unix:path=/run/user/1000/bus"),
                false
            ));
            assert!(single_instance_channel_available(None, true));
        } else {
            assert!(single_instance_channel_available(None, false));
        }
    }

    #[test]
    fn startup_checks_report_only_problems() {
        let dir = tempfile::tempdir().unwrap();
        let mut inputs = StartupInputs {
            log_dir: dir.path().join("logs"),
            auto_launch_wanted: true,
            auto_launch_registered: Ok(true),
            window: Some(rect(0, 0, 800, 600)),
            window_visible: true,
            monitors: vec![rect(0, 0, 1920, 1080)],
        };
        let codes = |inputs: &StartupInputs| {
            startup_checks(inputs)
                .into_iter()
                .map(|c| c.code)
                .filter(|c| c != "singleInstanceNoBus") // depends on the test host
                .collect::<Vec<_>>()
        };
        assert!(codes(&inputs).is_empty());

        inputs.auto_launch_registered = Ok(false);
        inputs.window = Some(rect(4000, 0, 800, 600));
        let file = dir.path().join("file");
        std::fs::write(&file, "x").unwrap();
        inputs.log_dir = file;
        assert_eq!(
            codes(&inputs),
            vec!["logDirNotWritable", "autoLaunchMissing", "windowOffscreen"]
        );

        // Auto-launch not wanted, hidden window: neither is checked.
        inputs.auto_launch_wanted = false;
        inputs.window_visible = false;
        assert_eq!(codes(&inputs), vec!["logDirNotWritable"]);
    }
}
