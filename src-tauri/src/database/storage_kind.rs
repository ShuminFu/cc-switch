//! PERF-08: decide whether a database directory can safely use WAL.
//!
//! WAL needs shared memory (`-shm`) and byte-range locks that network
//! filesystems and file-sync clients do not provide reliably. Earlier builds
//! turned WAL off for every custom config directory, which also cost local
//! custom directories the FIX-04 reader pool and the PERF-03 writer. Now only
//! directories that are actually remote (or inside a sync client's folder)
//! keep the rollback journal.

use std::path::Path;

/// Why WAL is not used for a directory, or `None` when WAL is safe.
pub(crate) fn wal_unsafe_reason(dir: &Path) -> Option<String> {
    if let Some(name) = synced_folder_component(dir) {
        return Some(format!("inside a file-sync folder ({name})"));
    }
    network_filesystem(dir).map(|fs| format!("on a network filesystem ({fs})"))
}

/// Folder names used by file-sync clients; databases inside them are copied
/// around file by file and must not be split into `-wal` / `-shm` parts.
const SYNCED_FOLDER_NAMES: &[&str] = &[
    "dropbox",
    "onedrive",
    "icloud drive",
    "mobile documents",
    "google drive",
    "googledrive",
    "cloudstorage",
    "nutstore",
    "坚果云", // i18n-allow: a folder name, not UI text
    "box sync",
    "pcloud drive",
];

fn synced_folder_component(dir: &Path) -> Option<String> {
    dir.components().find_map(|c| {
        let raw = c.as_os_str().to_string_lossy();
        let lower = raw.to_lowercase();
        SYNCED_FOLDER_NAMES
            .iter()
            .any(|name| lower == *name || lower.starts_with(&format!("{name} ")))
            .then(|| raw.into_owned())
    })
}

#[cfg(target_os = "linux")]
fn network_filesystem(dir: &Path) -> Option<String> {
    use std::os::unix::ffi::OsStrExt;
    let path = std::ffi::CString::new(dir.as_os_str().as_bytes()).ok()?;
    // SAFETY: `statfs` writes into the zeroed struct we pass; the path is a
    // valid NUL-terminated string that outlives the call.
    let stat = unsafe {
        let mut stat: libc::statfs = std::mem::zeroed();
        if libc::statfs(path.as_ptr(), &mut stat) != 0 {
            return None;
        }
        stat
    };
    // `f_type` is signed on some targets; compare as the kernel's u32 magic.
    let magic = stat.f_type as u32;
    let name = match magic {
        0x6969 => "nfs",
        0x517B => "smb",
        0xFF53_4D42 => "cifs",
        0xFE53_4D42 => "smb2",
        0x7375_7245 => "coda",
        0x5346_414F => "afs",
        0x0102_1997 => "9p",
        0x6573_5546 => "fuse",
        0x00C3_6400 => "ceph",
        0x0BD0_0BD0 => "lustre",
        _ => return None,
    };
    Some(name.to_string())
}

#[cfg(target_os = "macos")]
fn network_filesystem(dir: &Path) -> Option<String> {
    use std::os::unix::ffi::OsStrExt;
    let path = std::ffi::CString::new(dir.as_os_str().as_bytes()).ok()?;
    // SAFETY: `statfs` writes into the zeroed struct we pass, and on success
    // `f_fstypename` holds a NUL-terminated C string.
    let name = unsafe {
        let mut stat: libc::statfs = std::mem::zeroed();
        if libc::statfs(path.as_ptr(), &mut stat) != 0 {
            return None;
        }
        std::ffi::CStr::from_ptr(stat.f_fstypename.as_ptr())
            .to_string_lossy()
            .to_ascii_lowercase()
    };
    const REMOTE: &[&str] = &[
        "nfs", "smbfs", "afpfs", "webdav", "cifs", "osxfuse", "macfuse",
    ];
    REMOTE.contains(&name.as_str()).then_some(name)
}

/// `DRIVE_REMOTE` (WindowsProgramming in windows-sys; not worth a feature).
#[cfg(target_os = "windows")]
const DRIVE_REMOTE: u32 = 4;

#[cfg(target_os = "windows")]
fn network_filesystem(dir: &Path) -> Option<String> {
    use std::os::windows::ffi::OsStrExt;
    let raw = dir.as_os_str().to_string_lossy();
    if raw.starts_with(r"\\") && !raw.starts_with(r"\\?\") {
        return Some("unc".to_string());
    }
    if let Some(rest) = raw.strip_prefix(r"\\?\UNC\") {
        return Some(format!(
            "unc ({})",
            rest.split('\\').next().unwrap_or_default()
        ));
    }
    // GetDriveTypeW wants the root, e.g. `C:\`.
    let root: Vec<u16> = dir
        .ancestors()
        .last()
        .unwrap_or(dir)
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    // SAFETY: `root` is a NUL-terminated UTF-16 string that outlives the call.
    let kind = unsafe { windows_sys::Win32::Storage::FileSystem::GetDriveTypeW(root.as_ptr()) };
    (kind == DRIVE_REMOTE).then(|| "network drive".to_string())
}

#[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
fn network_filesystem(_dir: &Path) -> Option<String> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_temp_dir_allows_wal() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(wal_unsafe_reason(dir.path()), None);
    }

    #[test]
    fn sync_client_folders_keep_rollback_journal() {
        for p in [
            "/Users/a/Dropbox/cc-switch",
            "/Users/a/Library/Mobile Documents/com~apple~CloudDocs/x",
            "/Users/a/Library/CloudStorage/OneDrive-Personal/cc",
            "C:/Users/a/OneDrive/cc-switch",
            "/home/a/Dropbox (Personal)/cc",
        ] {
            assert!(
                wal_unsafe_reason(Path::new(p)).is_some(),
                "{p} should be treated as synced"
            );
        }
        assert_eq!(
            synced_folder_component(Path::new("/home/a/dropboxes")),
            None
        );
    }
}
