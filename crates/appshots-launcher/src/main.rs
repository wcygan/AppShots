//! Minimal `libSystem`-only launcher for `AppShots.app`.
//!
//! Installs the kernel Seatbelt offline confinement policy BEFORE `dyld` loads
//! any Apple framework (`AppKit`, `ScreenCaptureKit`, `AVFoundation`, etc.)
//! into `AppShotsWorker`, then replaces itself in-place via `execve()`.

use std::{
    ffi::{CString, OsStr, c_char},
    fs,
    os::unix::ffi::OsStrExt,
    path::{Path, PathBuf},
};

unsafe extern "C" {
    fn _NSGetExecutablePath(buf: *mut c_char, bufsize: *mut u32) -> i32;
    static environ: *const *const c_char;
}

const WORKER_NAME: &str = "AppShotsWorker";
const EX_CONFIG: i32 = 78;

fn self_executable_path() -> Result<PathBuf, String> {
    let mut size: u32 = libc::PATH_MAX as u32;
    let mut buf = vec![0u8; size as usize];
    // SAFETY: `_NSGetExecutablePath` writes at most `size` bytes into `buf`.
    let rc = unsafe { _NSGetExecutablePath(buf.as_mut_ptr().cast::<c_char>(), &mut size) };
    if rc != 0 {
        buf.resize(size as usize, 0);
        // SAFETY: `buf` now holds `size` bytes as requested by the first call.
        let rc2 = unsafe { _NSGetExecutablePath(buf.as_mut_ptr().cast::<c_char>(), &mut size) };
        if rc2 != 0 {
            return Err("cannot determine AppShots executable path".to_owned());
        }
    }
    let nul = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
    let raw = PathBuf::from(OsStr::from_bytes(&buf[..nul]).to_os_string());
    fs::canonicalize(&raw).map_err(|e| format!("cannot canonicalize launcher path: {e}"))
}

fn resolve_worker(launcher: &Path) -> Result<PathBuf, String> {
    let dir = launcher
        .parent()
        .ok_or("launcher has no parent directory")?;
    let candidate = dir.join(WORKER_NAME);
    let meta = fs::symlink_metadata(&candidate)
        .map_err(|e| format!("missing {WORKER_NAME} beside launcher: {e}"))?;
    if !meta.file_type().is_file() {
        return Err(format!(
            "{WORKER_NAME} must be a regular file, not a symlink"
        ));
    }
    let canonical = fs::canonicalize(&candidate)
        .map_err(|e| format!("cannot canonicalize {WORKER_NAME}: {e}"))?;
    if canonical.parent() != Some(dir) {
        return Err(format!("{WORKER_NAME} resolved outside Contents/MacOS"));
    }
    Ok(canonical)
}

fn fail(msg: &str) -> ! {
    eprintln!("AppShots offline launcher aborting: {msg}");
    // SAFETY: Terminate immediately without running further cleanup.
    unsafe { libc::_exit(EX_CONFIG) }
}

fn main() {
    let launcher = match self_executable_path() {
        Ok(p) => p,
        Err(e) => fail(&e),
    };
    let worker = match resolve_worker(&launcher) {
        Ok(p) => p,
        Err(e) => fail(&e),
    };

    // Enter the immutable kernel Seatbelt sandbox BEFORE exec'ing the worker.
    // Fails closed if the kernel rejects the policy.
    if let Err(e) = appshots_sandbox::enter_gui_launcher(&worker) {
        fail(&e);
    }

    let c_worker = match CString::new(worker.as_os_str().as_bytes()) {
        Ok(s) => s,
        Err(_) => fail("worker path contains interior NUL"),
    };

    let mut c_args: Vec<CString> = Vec::new();
    c_args.push(c_worker.clone());
    for arg in std::env::args_os().skip(1) {
        match CString::new(arg.as_bytes()) {
            Ok(s) => c_args.push(s),
            Err(_) => fail("argument contains interior NUL"),
        }
    }
    let mut argv: Vec<*const c_char> = c_args.iter().map(|s| s.as_ptr()).collect();
    argv.push(std::ptr::null());

    // SAFETY: `c_worker`, `argv`, and `environ` are valid NUL-terminated
    // pointer arrays. `execve` replaces this process image in-place while
    // preserving the active kernel Seatbelt sandbox.
    unsafe {
        libc::execve(c_worker.as_ptr(), argv.as_ptr(), environ);
    }
    let err = std::io::Error::last_os_error();
    fail(&format!("execve({WORKER_NAME}) failed: {err}"));
}
