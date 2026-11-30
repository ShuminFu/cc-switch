//! Platform transports: Unix domain socket (0600 in a 0700 directory) or a
//! Windows named pipe whose DACL only admits the current user.

use std::path::Path;

use sha2::{Digest, Sha256};

/// Short stable id for a data dir, so two portable installs (or a portable
/// and an installed copy) get separate endpoints.
fn dir_digest(data_dir: &Path) -> String {
    let digest = Sha256::digest(data_dir.to_string_lossy().as_bytes());
    digest.iter().take(6).map(|b| format!("{b:02x}")).collect()
}

#[cfg(unix)]
mod imp {
    use super::*;
    use std::io;
    use std::os::unix::fs::PermissionsExt;
    use tokio::net::{UnixListener, UnixStream};

    pub type Stream = UnixStream;

    /// `sun_path` holds ~104 bytes on macOS; long data dirs use a short
    /// per-user directory in the temp dir instead.
    const MAX_SOCKET_PATH: usize = 100;

    pub fn endpoint_for(data_dir: &Path) -> String {
        let preferred = data_dir.join("run").join("api.sock");
        let s = preferred.to_string_lossy().into_owned();
        if s.len() <= MAX_SOCKET_PATH {
            return s;
        }
        std::env::temp_dir()
            .join(format!("cc-switch-{}", dir_digest(data_dir)))
            .join("api.sock")
            .to_string_lossy()
            .into_owned()
    }

    pub struct Listener(UnixListener);

    impl Listener {
        pub async fn bind(endpoint: &str) -> io::Result<Self> {
            let path = Path::new(endpoint);
            let dir = path
                .parent()
                .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "bad socket path"))?;
            std::fs::create_dir_all(dir)?;
            // chmod only succeeds for the directory's owner, which also
            // rejects a directory pre-created by another user in /tmp.
            std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
            if path.exists() {
                if UnixStream::connect(path).await.is_ok() {
                    return Err(io::Error::new(
                        io::ErrorKind::AddrInUse,
                        "another CC Switch instance is serving the local API",
                    ));
                }
                std::fs::remove_file(path)?;
            }
            let listener = UnixListener::bind(path)?;
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
            Ok(Self(listener))
        }

        pub async fn accept(&mut self) -> io::Result<Stream> {
            self.0.accept().await.map(|(s, _)| s)
        }
    }

    pub async fn connect(endpoint: &str) -> io::Result<Stream> {
        UnixStream::connect(endpoint).await
    }

    pub fn cleanup_endpoint(endpoint: &str) {
        let _ = std::fs::remove_file(endpoint);
    }
}

#[cfg(windows)]
mod imp {
    use super::*;
    use std::io;
    use std::time::Duration;
    use tokio::net::windows::named_pipe::{
        ClientOptions, NamedPipeClient, NamedPipeServer, ServerOptions,
    };

    pub enum Stream {
        Server(NamedPipeServer),
        Client(NamedPipeClient),
    }

    impl tokio::io::AsyncRead for Stream {
        fn poll_read(
            self: std::pin::Pin<&mut Self>,
            cx: &mut std::task::Context<'_>,
            buf: &mut tokio::io::ReadBuf<'_>,
        ) -> std::task::Poll<io::Result<()>> {
            match self.get_mut() {
                Stream::Server(s) => std::pin::Pin::new(s).poll_read(cx, buf),
                Stream::Client(s) => std::pin::Pin::new(s).poll_read(cx, buf),
            }
        }
    }

    impl tokio::io::AsyncWrite for Stream {
        fn poll_write(
            self: std::pin::Pin<&mut Self>,
            cx: &mut std::task::Context<'_>,
            buf: &[u8],
        ) -> std::task::Poll<io::Result<usize>> {
            match self.get_mut() {
                Stream::Server(s) => std::pin::Pin::new(s).poll_write(cx, buf),
                Stream::Client(s) => std::pin::Pin::new(s).poll_write(cx, buf),
            }
        }
        fn poll_flush(
            self: std::pin::Pin<&mut Self>,
            cx: &mut std::task::Context<'_>,
        ) -> std::task::Poll<io::Result<()>> {
            match self.get_mut() {
                Stream::Server(s) => std::pin::Pin::new(s).poll_flush(cx),
                Stream::Client(s) => std::pin::Pin::new(s).poll_flush(cx),
            }
        }
        fn poll_shutdown(
            self: std::pin::Pin<&mut Self>,
            cx: &mut std::task::Context<'_>,
        ) -> std::task::Poll<io::Result<()>> {
            match self.get_mut() {
                Stream::Server(s) => std::pin::Pin::new(s).poll_shutdown(cx),
                Stream::Client(s) => std::pin::Pin::new(s).poll_shutdown(cx),
            }
        }
    }

    pub fn endpoint_for(data_dir: &Path) -> String {
        format!(r"\\.\pipe\cc-switch-api-{}", dir_digest(data_dir))
    }

    /// Owned security descriptor: `D:P(A;;GA;;;<user SID>)` — a protected
    /// DACL with a single entry for the current user.
    struct UserOnlyDescriptor(*mut core::ffi::c_void);

    // The descriptor is immutable after creation and freed once.
    unsafe impl Send for UserOnlyDescriptor {}
    unsafe impl Sync for UserOnlyDescriptor {}

    impl Drop for UserOnlyDescriptor {
        fn drop(&mut self) {
            unsafe {
                windows_sys::Win32::Foundation::LocalFree(self.0);
            }
        }
    }

    fn current_user_sid() -> io::Result<String> {
        use windows_sys::Win32::Foundation::{CloseHandle, LocalFree, HANDLE};
        use windows_sys::Win32::Security::Authorization::ConvertSidToStringSidW;
        use windows_sys::Win32::Security::{
            GetTokenInformation, TokenUser, TOKEN_QUERY, TOKEN_USER,
        };
        use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
        unsafe {
            let mut token: HANDLE = std::ptr::null_mut();
            if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
                return Err(io::Error::last_os_error());
            }
            let mut len = 0u32;
            GetTokenInformation(token, TokenUser, std::ptr::null_mut(), 0, &mut len);
            // u64 buffer keeps TOKEN_USER suitably aligned.
            let mut buf = vec![0u64; (len as usize).div_ceil(8).max(1)];
            let ok = GetTokenInformation(token, TokenUser, buf.as_mut_ptr().cast(), len, &mut len);
            CloseHandle(token);
            if ok == 0 {
                return Err(io::Error::last_os_error());
            }
            let user = &*(buf.as_ptr() as *const TOKEN_USER);
            let mut wide: *mut u16 = std::ptr::null_mut();
            if ConvertSidToStringSidW(user.User.Sid, &mut wide) == 0 {
                return Err(io::Error::last_os_error());
            }
            let mut n = 0;
            while *wide.add(n) != 0 {
                n += 1;
            }
            let sid = String::from_utf16_lossy(std::slice::from_raw_parts(wide, n));
            LocalFree(wide.cast());
            Ok(sid)
        }
    }

    fn user_only_descriptor() -> io::Result<UserOnlyDescriptor> {
        use windows_sys::Win32::Security::Authorization::{
            ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
        };
        let sddl = format!("D:P(A;;GA;;;{})", current_user_sid()?);
        let wide: Vec<u16> = sddl.encode_utf16().chain(std::iter::once(0)).collect();
        let mut sd: *mut core::ffi::c_void = std::ptr::null_mut();
        let ok = unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                wide.as_ptr(),
                SDDL_REVISION_1,
                &mut sd,
                std::ptr::null_mut(),
            )
        };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(UserOnlyDescriptor(sd))
    }

    pub struct Listener {
        name: String,
        descriptor: UserOnlyDescriptor,
        next: NamedPipeServer,
    }

    impl Listener {
        fn create(
            name: &str,
            descriptor: &UserOnlyDescriptor,
            first: bool,
        ) -> io::Result<NamedPipeServer> {
            use windows_sys::Win32::Security::SECURITY_ATTRIBUTES;
            let mut attrs = SECURITY_ATTRIBUTES {
                nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
                lpSecurityDescriptor: descriptor.0,
                bInheritHandle: 0,
            };
            let mut opts = ServerOptions::new();
            opts.first_pipe_instance(first).reject_remote_clients(true);
            unsafe {
                opts.create_with_security_attributes_raw(
                    name,
                    (&mut attrs as *mut SECURITY_ATTRIBUTES).cast(),
                )
            }
        }

        pub async fn bind(endpoint: &str) -> io::Result<Self> {
            let descriptor = user_only_descriptor()?;
            // first_pipe_instance fails when someone else already owns the
            // name, so a squatter cannot impersonate the app.
            let next = Self::create(endpoint, &descriptor, true)?;
            Ok(Self {
                name: endpoint.to_string(),
                descriptor,
                next,
            })
        }

        pub async fn accept(&mut self) -> io::Result<Stream> {
            self.next.connect().await?;
            let fresh = Self::create(&self.name, &self.descriptor, false)?;
            let connected = std::mem::replace(&mut self.next, fresh);
            Ok(Stream::Server(connected))
        }
    }

    pub async fn connect(endpoint: &str) -> io::Result<Stream> {
        const ERROR_PIPE_BUSY: i32 = 231;
        for _ in 0..20 {
            match ClientOptions::new().open(endpoint) {
                Ok(c) => return Ok(Stream::Client(c)),
                Err(e) if e.raw_os_error() == Some(ERROR_PIPE_BUSY) => {
                    tokio::time::sleep(Duration::from_millis(50)).await;
                }
                Err(e) => return Err(e),
            }
        }
        Err(io::Error::new(
            io::ErrorKind::TimedOut,
            "local API pipe busy",
        ))
    }

    pub fn cleanup_endpoint(_endpoint: &str) {}
}

pub use imp::{cleanup_endpoint, connect, endpoint_for, Listener, Stream};
