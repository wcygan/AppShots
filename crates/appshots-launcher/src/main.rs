//! Minimal `libSystem`-only launcher for `AppShots.app`.
//!
//! Installs the kernel Seatbelt offline confinement policy BEFORE `dyld` loads
//! any Apple framework (`AppKit`, `ScreenCaptureKit`, `AVFoundation`, etc.),
//! then loads the worker library into this same process.
//!
//! Never `execve()` the worker. Exec changes the process's pid version, and
//! macOS 26 then refuses to match it to the app it launched. Control Center
//! rejects the menu bar item with "process has mismatched pid version".

use std::{
    ffi::{CStr, CString, OsStr, c_char},
    fs,
    os::unix::ffi::OsStrExt,
    path::{Path, PathBuf},
};

unsafe extern "C" {
    fn _NSGetExecutablePath(buf: *mut c_char, bufsize: *mut u32) -> i32;
}

const WORKER_NAME: &str = "libappshots_worker.dylib";
const WORKER_ENTRY: &CStr = c"appshots_main";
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
        .and_then(Path::parent)
        .ok_or("launcher is outside an app bundle")?
        .join("Frameworks");
    let candidate = dir.join(WORKER_NAME);
    let meta = fs::symlink_metadata(&candidate)
        .map_err(|e| format!("missing {WORKER_NAME} in Contents/Frameworks: {e}"))?;
    if !meta.file_type().is_file() {
        return Err(format!(
            "{WORKER_NAME} must be a regular file, not a symlink"
        ));
    }
    let canonical = fs::canonicalize(&candidate)
        .map_err(|e| format!("cannot canonicalize {WORKER_NAME}: {e}"))?;
    if canonical.parent() != Some(dir.as_path()) {
        return Err(format!(
            "{WORKER_NAME} resolved outside Contents/Frameworks"
        ));
    }
    Ok(canonical)
}

fn load_error() -> String {
    // SAFETY: `dlerror` returns null or a NUL-terminated string that stays
    // valid until the next dl call on this thread.
    unsafe {
        let text = libc::dlerror();
        if text.is_null() {
            "unknown error".to_owned()
        } else {
            CStr::from_ptr(text).to_string_lossy().into_owned()
        }
    }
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

    let c_worker = match CString::new(worker.as_os_str().as_bytes()) {
        Ok(s) => s,
        Err(_) => fail("worker path contains interior NUL"),
    };

    // Enter the immutable kernel Seatbelt sandbox BEFORE loading the worker.
    // Fails closed if the kernel rejects the policy.
    if let Err(e) = appshots_sandbox::enter_gui_launcher() {
        fail(&e);
    }

    // SAFETY: `c_worker` is a validated absolute path inside this bundle. Its
    // frameworks initialize here, already confined. The library exports
    // `appshots_main` with this exact signature and is never unloaded.
    unsafe {
        let library = libc::dlopen(c_worker.as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL);
        if library.is_null() {
            fail(&format!("cannot load {WORKER_NAME}: {}", load_error()));
        }
        let entry = libc::dlsym(library, WORKER_ENTRY.as_ptr());
        if entry.is_null() {
            fail(&format!("cannot start {WORKER_NAME}: {}", load_error()));
        }
        std::mem::transmute::<*mut libc::c_void, extern "C" fn()>(entry)();
    }
}
