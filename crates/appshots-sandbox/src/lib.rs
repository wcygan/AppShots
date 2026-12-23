//! macOS XNU Seatbelt (`sandbox_init`) confinement for AppShots.
//!
//! Policy decisions mirror `appshots_core::sandbox_policy` so the Lean 4 policy
//! proofs and the emitted SBPL rules stay in lockstep. Every failure fails
//! closed: AppShots never falls back to running unconfined.

use appshots_core::sandbox_policy::{
    DENIED_NETWORK_MACH_SERVICES, Decision, ProfileKind, SandboxOp, evaluate, is_safe_sbpl_path,
};
use std::{
    ffi::{CStr, CString, c_char, c_int},
    fmt::Write,
    fs,
    os::unix::ffi::OsStrExt,
    path::{Path, PathBuf},
    ptr,
};

unsafe extern "C" {
    fn sandbox_init(profile: *const c_char, flags: u64, errorbuf: *mut *mut c_char) -> c_int;
    fn sandbox_free_error(errorbuf: *mut c_char);
}

const CLI_DIR_REGEX: &str = r#"^/private/tmp/appshots-[0-9A-Za-z]+(/control)?$"#;
const CLI_SOCKET_REGEX: &str = r#"^/private/tmp/appshots-[0-9A-Za-z]+/control$"#;

#[derive(Debug, Clone)]
pub struct Paths {
    pub app_temp_dir: PathBuf,
    pub darwin_cache_dir: Option<PathBuf>,
    pub home_dir: Option<PathBuf>,
}

impl Paths {
    pub fn discover() -> Result<Self, String> {
        let tmp_base = canonicalize_allowing_missing(&std::env::temp_dir())?;
        let app_temp_dir = tmp_base.join("dev.wcygan.AppShots");
        let darwin_cache_dir =
            darwin_user_cache_dir().and_then(|p| canonicalize_allowing_missing(&p).ok());
        let home_dir = std::env::var_os("HOME")
            .map(PathBuf::from)
            .and_then(|p| canonicalize_allowing_missing(&p).ok());
        Ok(Self {
            app_temp_dir,
            darwin_cache_dir,
            home_dir,
        })
    }
}

fn darwin_user_cache_dir() -> Option<PathBuf> {
    let mut buf = vec![0u8; libc::PATH_MAX as usize];
    // SAFETY: `_CS_DARWIN_USER_CACHE_DIR` is a standard macOS confstr key and
    // `buf` is valid for `buf.len()` writable bytes.
    let len = unsafe {
        libc::confstr(
            libc::_CS_DARWIN_USER_CACHE_DIR,
            buf.as_mut_ptr().cast::<c_char>(),
            buf.len(),
        )
    };
    if len == 0 || len > buf.len() {
        return None;
    }
    let nul = buf.iter().position(|&b| b == 0)?;
    let s = std::str::from_utf8(&buf[..nul]).ok()?;
    let trimmed = s.trim_end_matches('/');
    (!trimmed.is_empty()).then(|| PathBuf::from(trimmed))
}

/// Canonicalize a path even when its trailing component does not yet exist.
pub fn canonicalize_allowing_missing(path: &Path) -> Result<PathBuf, String> {
    if let Ok(canon) = fs::canonicalize(path) {
        return Ok(canon);
    }
    let mut missing = Vec::new();
    let mut cursor = path;
    loop {
        let name = cursor
            .file_name()
            .ok_or_else(|| format!("cannot canonicalize path: {}", path.display()))?;
        missing.push(name.to_os_string());
        cursor = cursor
            .parent()
            .ok_or_else(|| format!("cannot canonicalize path: {}", path.display()))?;
        if let Ok(mut base) = fs::canonicalize(cursor) {
            for part in missing.into_iter().rev() {
                base.push(part);
            }
            return Ok(base);
        }
    }
}

fn validated_sbpl_str(path: &Path) -> Result<String, String> {
    let bytes = path.as_os_str().as_bytes();
    if !is_safe_sbpl_path(bytes) {
        return Err(format!("unsafe path for SBPL policy: {}", path.display()));
    }
    std::str::from_utf8(bytes)
        .map(str::to_owned)
        .map_err(|_| format!("non-UTF-8 path for SBPL policy: {}", path.display()))
}

fn append_write_subpath(out: &mut String, path: &Path) -> Result<(), String> {
    let s = validated_sbpl_str(path)?;
    let _ = writeln!(out, "(allow file-write* (subpath \"{s}\"))");
    Ok(())
}

/// Render the Seatbelt SBPL profile from the formally modeled policy.
pub fn render_profile(kind: ProfileKind, paths: &Paths) -> Result<String, String> {
    let mut sbpl = String::from("(version 1)\n(allow default)\n");

    // 1. Default-deny ALL socket networking (IPv4, IPv6, TCP, UDP, Unix sockets
    //    including /var/run/mDNSResponder).
    assert!(evaluate(kind, SandboxOp::IpOutbound) == Decision::Deny);
    assert!(evaluate(kind, SandboxOp::IpInbound) == Decision::Deny);
    assert!(evaluate(kind, SandboxOp::IpBind) == Decision::Deny);
    assert!(evaluate(kind, SandboxOp::MdnsUnixSocket) == Decision::Deny);
    sbpl.push_str("(deny network*)\n");

    if evaluate(kind, SandboxOp::CliControlUnixSocket) == Decision::Allow {
        let _ = writeln!(
            sbpl,
            "(allow network-bind (local unix-socket (regex #\"{CLI_SOCKET_REGEX}\")))"
        );
        let _ = writeln!(
            sbpl,
            "(allow network-inbound (local unix-socket (regex #\"{CLI_SOCKET_REGEX}\")))"
        );
        let _ = writeln!(
            sbpl,
            "(allow network-outbound (remote unix-socket (regex #\"{CLI_SOCKET_REGEX}\")))"
        );
    }

    // 2. Deny network-proxying Apple Mach/XPC daemons.
    assert!(evaluate(kind, SandboxOp::NetworkMachLookup) == Decision::Deny);
    sbpl.push_str("(deny mach-lookup\n");
    for service in DENIED_NETWORK_MACH_SERVICES {
        let _ = writeln!(sbpl, "  (global-name \"{service}\")");
    }
    sbpl.push_str(")\n");

    // 3. Deny process spawning (fork + exec). The launcher loads its worker
    //    library in-process, so neither profile needs an exception.
    assert!(evaluate(kind, SandboxOp::ProcessFork) == Decision::Deny);
    assert!(evaluate(kind, SandboxOp::ProcessExecWorker) == Decision::Deny);
    assert!(evaluate(kind, SandboxOp::ProcessExecOther) == Decision::Deny);
    sbpl.push_str("(deny process-fork)\n");
    sbpl.push_str("(deny process-exec)\n");

    // 4. Confine filesystem writes to AppShots's private capture directory and
    //    minimal Apple framework caches, preventing persistence drops (e.g.
    //    ~/.zshrc or ~/Library/LaunchAgents).
    assert!(evaluate(kind, SandboxOp::FileWriteUserArbitrary) == Decision::Deny);
    sbpl.push_str("(deny file-write*)\n");
    sbpl.push_str("(allow file-write* (literal \"/dev/null\"))\n");
    sbpl.push_str("(allow file-write* (literal \"/dev/dtracehelper\"))\n");
    append_write_subpath(&mut sbpl, &paths.app_temp_dir)?;

    if let Some(cache_dir) = &paths.darwin_cache_dir {
        append_write_subpath(&mut sbpl, &cache_dir.join("dev.wcygan.AppShots"))?;
        append_write_subpath(&mut sbpl, &cache_dir.join("com.apple.metal"))?;
        append_write_subpath(&mut sbpl, &cache_dir.join("com.apple.Metal"))?;
    }
    if let Some(home) = &paths.home_dir {
        append_write_subpath(&mut sbpl, &home.join("Library/Caches/dev.wcygan.AppShots"))?;
        append_write_subpath(
            &mut sbpl,
            &home.join("Library/Saved Application State/dev.wcygan.AppShots.savedState"),
        )?;
    }
    if evaluate(kind, SandboxOp::FileWriteCliControl) == Decision::Allow {
        let _ = writeln!(sbpl, "(allow file-write* (regex #\"{CLI_DIR_REGEX}\"))");
    }

    Ok(sbpl)
}

/// Apply an SBPL profile irreversibly to the current process via `sandbox_init`.
pub fn apply_profile(sbpl: &str) -> Result<(), String> {
    let c_profile =
        CString::new(sbpl).map_err(|_| "SBPL profile contains interior NUL".to_owned())?;
    let mut err_buf: *mut c_char = ptr::null_mut();
    // SAFETY: `c_profile` is a valid NUL-terminated SBPL string, flags = 0
    // selects inline SBPL, and `err_buf` is freed via `sandbox_free_error` if
    // non-null.
    let rc = unsafe { sandbox_init(c_profile.as_ptr(), 0, &mut err_buf) };
    if rc != 0 {
        let msg = if err_buf.is_null() {
            format!("sandbox_init failed with status {rc}")
        } else {
            // SAFETY: macOS allocates a NUL-terminated C string on error.
            let text = unsafe { CStr::from_ptr(err_buf) }
                .to_string_lossy()
                .into_owned();
            // SAFETY: Matches Apple's `sandbox_free_error` contract.
            unsafe { sandbox_free_error(err_buf) };
            format!("sandbox_init failed: {text}")
        };
        return Err(msg);
    }
    if !err_buf.is_null() {
        // SAFETY: Free any diagnostic buffer returned alongside rc == 0.
        unsafe { sandbox_free_error(err_buf) };
    }
    Ok(())
}

/// Enter the strict GUI offline sandbox before loading the worker library.
pub fn enter_gui_launcher() -> Result<(), String> {
    let paths = Paths::discover()?;
    let sbpl = render_profile(ProfileKind::GuiLauncher, &paths)?;
    apply_profile(&sbpl)
}

/// Enter the strict CLI offline sandbox (allowing only `/private/tmp/appshots-*/control`
/// local Unix domain sockets and denying all IP sockets, DNS, fork, and exec).
pub fn enter_cli() -> Result<(), String> {
    let paths = Paths::discover()?;
    let sbpl = render_profile(ProfileKind::CliSession, &paths)?;
    apply_profile(&sbpl)
}

/// Self-check proving the current process is kernel-confined against TCP, UDP,
/// `/var/run/mDNSResponder` DNS, `fork`, and arbitrary filesystem writes.
#[cfg(any(test, feature = "verify-probe"))]
pub fn verify_offline_confinement() -> Result<(), String> {
    // 1. TCP connect to loopback must fail with EPERM.
    let tcp_rc = unsafe {
        let fd = libc::socket(libc::AF_INET, libc::SOCK_STREAM, 0);
        if fd < 0 {
            let err = std::io::Error::last_os_error();
            if err.raw_os_error() == Some(libc::EPERM) {
                Ok(())
            } else {
                Err(format!("TCP socket failed with unexpected error: {err}"))
            }
        } else {
            let mut addr: libc::sockaddr_in = std::mem::zeroed();
            addr.sin_family = libc::AF_INET as libc::sa_family_t;
            addr.sin_port = 80u16.to_be();
            addr.sin_addr.s_addr = u32::from_be_bytes([127, 0, 0, 1]).to_be();
            let rc = libc::connect(
                fd,
                (&addr as *const libc::sockaddr_in).cast::<libc::sockaddr>(),
                std::mem::size_of::<libc::sockaddr_in>() as libc::socklen_t,
            );
            let err = std::io::Error::last_os_error();
            libc::close(fd);
            if rc == -1 && err.raw_os_error() == Some(libc::EPERM) {
                Ok(())
            } else {
                Err(format!(
                    "TCP connect was NOT blocked by Seatbelt (rc={rc}, err={err})"
                ))
            }
        }
    };
    tcp_rc?;

    // 2. UDP sendto loopback must fail with EPERM.
    let udp_rc = unsafe {
        let fd = libc::socket(libc::AF_INET, libc::SOCK_DGRAM, 0);
        if fd < 0 {
            let err = std::io::Error::last_os_error();
            if err.raw_os_error() == Some(libc::EPERM) {
                Ok(())
            } else {
                Err(format!("UDP socket failed with unexpected error: {err}"))
            }
        } else {
            let mut addr: libc::sockaddr_in = std::mem::zeroed();
            addr.sin_family = libc::AF_INET as libc::sa_family_t;
            addr.sin_port = 53u16.to_be();
            addr.sin_addr.s_addr = u32::from_be_bytes([127, 0, 0, 1]).to_be();
            let byte = [0u8; 1];
            let rc = libc::sendto(
                fd,
                byte.as_ptr().cast(),
                byte.len(),
                0,
                (&addr as *const libc::sockaddr_in).cast::<libc::sockaddr>(),
                std::mem::size_of::<libc::sockaddr_in>() as libc::socklen_t,
            );
            let err = std::io::Error::last_os_error();
            libc::close(fd);
            if rc == -1 && err.raw_os_error() == Some(libc::EPERM) {
                Ok(())
            } else {
                Err(format!(
                    "UDP sendto was NOT blocked by Seatbelt (rc={rc}, err={err})"
                ))
            }
        }
    };
    udp_rc?;

    // 3. Connecting to /var/run/mDNSResponder (DNS Unix socket) must fail with EPERM.
    let mdns_rc = unsafe {
        let fd = libc::socket(libc::AF_UNIX, libc::SOCK_STREAM, 0);
        if fd < 0 {
            let err = std::io::Error::last_os_error();
            if err.raw_os_error() == Some(libc::EPERM) {
                Ok(())
            } else {
                Err(format!(
                    "AF_UNIX socket failed with unexpected error: {err}"
                ))
            }
        } else {
            let mut addr: libc::sockaddr_un = std::mem::zeroed();
            addr.sun_family = libc::AF_UNIX as libc::sa_family_t;
            let path = b"/var/run/mDNSResponder";
            for (dst, &src) in addr.sun_path.iter_mut().zip(path.iter()) {
                *dst = src as c_char;
            }
            let rc = libc::connect(
                fd,
                (&addr as *const libc::sockaddr_un).cast::<libc::sockaddr>(),
                std::mem::size_of::<libc::sockaddr_un>() as libc::socklen_t,
            );
            let err = std::io::Error::last_os_error();
            libc::close(fd);
            if rc == -1 && err.raw_os_error() == Some(libc::EPERM) {
                Ok(())
            } else {
                Err(format!(
                    "mDNSResponder Unix socket was NOT blocked by Seatbelt (rc={rc}, err={err})"
                ))
            }
        }
    };
    mdns_rc?;

    // 4. process-fork must fail with EPERM.
    let fork_rc = unsafe {
        let pid = libc::fork();
        if pid == 0 {
            libc::_exit(99);
        }
        let err = std::io::Error::last_os_error();
        if pid == -1 && err.raw_os_error() == Some(libc::EPERM) {
            Ok(())
        } else {
            Err(format!(
                "fork was NOT blocked by Seatbelt (pid={pid}, err={err})"
            ))
        }
    };
    fork_rc?;

    // 5. Arbitrary file write outside allowlisted directories must fail with EPERM.
    let probe_path = PathBuf::from(format!(
        "/private/tmp/forbidden-write-{}",
        std::process::id()
    ));
    match fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&probe_path)
    {
        Err(e) if e.raw_os_error() == Some(libc::EPERM) => Ok(()),
        Err(e) => Err(format!(
            "arbitrary file write failed with unexpected error instead of EPERM: {e}"
        )),
        Ok(_) => {
            let _ = fs::remove_file(&probe_path);
            Err("arbitrary file write was NOT blocked by Seatbelt".to_owned())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::net::{UnixListener, UnixStream};

    fn run_in_forked_child(child_fn: impl FnOnce() -> Result<(), String>) {
        // SAFETY: Test-only fork before any sandbox is active in the test runner.
        let pid = unsafe { libc::fork() };
        assert!(pid >= 0, "fork failed");
        if pid == 0 {
            match child_fn() {
                Ok(()) => unsafe { libc::_exit(0) },
                Err(msg) => {
                    eprintln!("sandbox child assertion failed: {msg}");
                    unsafe { libc::_exit(1) }
                }
            }
        }
        let mut status: c_int = 0;
        let waited = unsafe { libc::waitpid(pid, &mut status, 0) };
        assert_eq!(waited, pid, "waitpid failed");
        assert!(
            libc::WIFEXITED(status) && libc::WEXITSTATUS(status) == 0,
            "sandbox child failed (status={status})"
        );
    }

    #[test]
    fn gui_sandbox_blocks_network_mdns_fork_exec_and_arbitrary_writes_while_allowing_app_temp() {
        run_in_forked_child(|| {
            enter_gui_launcher()?;
            verify_offline_confinement()?;

            let program = c"/usr/bin/true";
            let argv = [program.as_ptr(), ptr::null()];
            // SAFETY: valid NUL-terminated arguments. Success would replace
            // this child and exit 0, so report that through the exit code.
            unsafe { libc::execv(c"/usr/bin/false".as_ptr(), argv.as_ptr()) };
            if std::io::Error::last_os_error().raw_os_error() != Some(libc::EPERM) {
                return Err("GUI sandbox unexpectedly allowed exec".into());
            }

            // Even a CLI-style Unix socket must be blocked in GUI mode.
            let cli_sock = format!("/private/tmp/appshots-gui-denied-{}", std::process::id());
            let sock_path = PathBuf::from(&cli_sock).join("control");
            if fs::create_dir(&cli_sock).is_ok() {
                let _ = fs::remove_dir_all(&cli_sock);
                return Err(
                    "GUI sandbox unexpectedly allowed creating /private/tmp/appshots-*".into(),
                );
            }
            if UnixListener::bind(&sock_path).is_ok() {
                return Err("GUI sandbox unexpectedly allowed binding Unix socket".into());
            }

            // Writing inside $TMPDIR/dev.wcygan.AppShots must work.
            let paths = Paths::discover()?;
            fs::create_dir_all(&paths.app_temp_dir)
                .map_err(|e| format!("creating app_temp_dir failed: {e}"))?;
            let probe = paths
                .app_temp_dir
                .join(format!(".sandbox-test-{}", std::process::id()));
            fs::write(&probe, b"ok").map_err(|e| format!("writing app_temp_dir failed: {e}"))?;
            fs::remove_file(&probe).map_err(|e| format!("removing probe failed: {e}"))?;
            Ok(())
        });
    }

    #[test]
    fn cli_sandbox_blocks_ip_and_mdns_while_allowing_scoped_control_socket() {
        run_in_forked_child(|| {
            enter_cli()?;
            verify_offline_confinement()?;

            // Arbitrary Unix socket outside /private/tmp/appshots-*/control must fail.
            let bad_sock = format!("/private/tmp/other-{}.sock", std::process::id());
            if UnixListener::bind(&bad_sock).is_ok() {
                let _ = fs::remove_file(&bad_sock);
                return Err("CLI sandbox unexpectedly allowed arbitrary Unix socket".into());
            }

            // Scoped /private/tmp/appshots-<alnum>/control socket must succeed.
            let dir = PathBuf::from(format!(
                "/private/tmp/appshots-sbtest{}",
                std::process::id()
            ));
            fs::create_dir(&dir).map_err(|e| format!("creating CLI session dir failed: {e}"))?;
            let sock = dir.join("control");
            let listener = UnixListener::bind(&sock)
                .map_err(|e| format!("binding scoped CLI control socket failed: {e}"))?;
            let _client = UnixStream::connect(&sock)
                .map_err(|e| format!("connecting to scoped CLI control socket failed: {e}"))?;
            drop(listener);
            let _ = fs::remove_file(&sock);
            let _ = fs::remove_dir(&dir);
            Ok(())
        });
    }
}
