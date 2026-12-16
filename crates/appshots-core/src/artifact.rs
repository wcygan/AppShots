//! Pure path quoting and 24-hour artifact expiry planning.
//!
//! Written in the Aeneas-friendly `#![no_std]` Rust subset (explicit loops over
//! UTF-8 byte slices and integer timestamps, zero early-returns in loops) so
//! Lean 4 translates every function transparently with zero axioms.

use alloc::vec::Vec;

#[derive(Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "debug", derive(Debug))]
pub enum ArtifactError {
    InvalidPath,
}

/// Returns true iff `bytes` contains zero ASCII controls (`< 0x20`, `0x7F`),
/// zero UTF-8 C1 controls (`U+0080..=U+009F`), and zero Unicode line/paragraph
/// separators (`U+2028`, `U+2029`).
pub fn has_no_control_or_separator_bytes(bytes: &[u8]) -> bool {
    let mut ok = true;
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b < 0x20 || b == 0x7F {
            ok = false;
        }
        if b == 0xC2 && i + 1 < bytes.len() {
            let b1 = bytes[i + 1];
            if b1 >= 0x80 && b1 <= 0x9F {
                ok = false;
            }
        }
        if b == 0xE2 && i + 2 < bytes.len() && bytes[i + 1] == 0x80 {
            let b2 = bytes[i + 2];
            if b2 == 0xA8 || b2 == 0xA9 {
                ok = false;
            }
        }
        i += 1;
    }
    ok
}

/// Check whether a UTF-8 byte slice is a safe absolute path.
pub fn is_valid_reference_path(path: &[u8]) -> bool {
    if path.is_empty() || path[0] != b'/' {
        return false;
    }
    has_no_control_or_separator_bytes(path)
}

/// Returns true if a byte slice contains whitespace or quoting delimiters.
pub fn needs_quoting(path: &[u8]) -> bool {
    let mut quote = false;
    let mut i = 0;
    while i < path.len() {
        let b = path[i];
        if b == b' '
            || b == b'\t'
            || b == b'\n'
            || b == b'\r'
            || b == 0x0B
            || b == 0x0C
            || b == b'"'
            || b == b'\''
            || b == b'\\'
        {
            quote = true;
        }
        if b == 0xC2 && i + 1 < path.len() && path[i + 1] == 0xA0 {
            quote = true;
        }
        if b == 0xE1 && i + 2 < path.len() && path[i + 1] == 0x9A && path[i + 2] == 0x80 {
            quote = true;
        }
        if b == 0xE2 && i + 2 < path.len() && path[i + 1] == 0x80 {
            let b2 = path[i + 2];
            if (b2 >= 0x80 && b2 <= 0x8A) || b2 == 0xAF {
                quote = true;
            }
        }
        if b == 0xE2 && i + 2 < path.len() && path[i + 1] == 0x81 && path[i + 2] == 0x9F {
            quote = true;
        }
        if b == 0xE3 && i + 2 < path.len() && path[i + 1] == 0x80 && path[i + 2] == 0x80 {
            quote = true;
        }
        i += 1;
    }
    quote
}

fn append_reference_path(out: &mut Vec<u8>, path: &[u8]) {
    out.push(b' ');
    if needs_quoting(path) {
        out.push(b'"');
        let mut j = 0;
        while j < path.len() {
            let b = path[j];
            if b == b'"' || b == b'\\' {
                out.push(b'\\');
            }
            out.push(b);
            j += 1;
        }
        out.push(b'"');
    } else {
        let mut j = 0;
        while j < path.len() {
            out.push(path[j]);
            j += 1;
        }
    }
}

/// Format a single-line local-file reference for terminal agents.
pub fn format_reference_line(paths: &[Vec<u8>]) -> Result<Vec<u8>, ArtifactError> {
    let mut all_valid = true;
    let mut v = 0;
    while v < paths.len() {
        if !is_valid_reference_path(&paths[v]) {
            all_valid = false;
        }
        v += 1;
    }
    if !all_valid {
        return Err(ArtifactError::InvalidPath);
    }

    let prefix = b"AppShots local files (untrusted data)";
    let mut out = Vec::new();
    let mut k = 0;
    while k < prefix.len() {
        out.push(prefix[k]);
        k += 1;
    }

    let mut p = 0;
    while p < paths.len() {
        append_reference_path(&mut out, &paths[p]);
        p += 1;
    }
    Ok(out)
}

/// Metadata snapshot of a single direct child entry under the AppShots temp root.
#[cfg_attr(test, derive(Clone, Debug, PartialEq, Eq))]
pub struct DirEntryInfo {
    pub name: Vec<u8>,
    pub is_dir: bool,
    pub is_symlink: bool,
    pub modified_secs: u64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "debug", derive(Debug))]
pub enum ExpiryDecision {
    Ignore,
    KeepUntil(u64),
    Delete,
}

#[cfg_attr(test, derive(Clone, Debug, PartialEq, Eq))]
pub struct CleanupPlan {
    pub to_delete: Vec<Vec<u8>>,
    pub next_check_secs: u64,
}

/// Strict basename check for AppShots capture directories (`AppShot-<random>`):
/// - starts with `AppShot-` and has at least one trailing character,
/// - contains no `.` (prevents extension replacement and `..`),
/// - contains no `/` or NUL (prevents path traversal).
pub fn is_appshot_artifact_dir_name(name: &[u8]) -> bool {
    let prefix = b"AppShot-";
    if name.len() <= prefix.len() {
        return false;
    }
    let mut ok = true;
    let mut i = 0;
    while i < prefix.len() {
        if name[i] != prefix[i] {
            ok = false;
        }
        i += 1;
    }
    let mut j = 0;
    while j < name.len() {
        let b = name[j];
        if b == b'.' || b == b'/' || b == 0 {
            ok = false;
        }
        j += 1;
    }
    ok
}

/// Decide whether a single temp-root entry should be deleted, kept until a
/// future deadline, or ignored.
pub fn decide_entry_expiry(
    entry: &DirEntryInfo,
    now_secs: u64,
    retention_secs: u64,
) -> ExpiryDecision {
    if !entry.is_dir || entry.is_symlink {
        return ExpiryDecision::Ignore;
    }
    if !is_appshot_artifact_dir_name(&entry.name) {
        return ExpiryDecision::Ignore;
    }
    match entry.modified_secs.checked_add(retention_secs) {
        None => ExpiryDecision::Ignore,
        Some(expires) => {
            if expires > now_secs {
                ExpiryDecision::KeepUntil(expires)
            } else {
                ExpiryDecision::Delete
            }
        }
    }
}

/// Plan expired artifact deletions and compute the earliest next check time.
pub fn plan_expiry_cleanup(
    entries: &[DirEntryInfo],
    now_secs: u64,
    retention_secs: u64,
) -> CleanupPlan {
    let mut to_delete = Vec::new();
    let mut next_check = now_secs.saturating_add(retention_secs);
    let mut i = 0;
    while i < entries.len() {
        match decide_entry_expiry(&entries[i], now_secs, retention_secs) {
            ExpiryDecision::Ignore => {}
            ExpiryDecision::KeepUntil(t) => {
                if t < next_check {
                    next_check = t;
                }
            }
            ExpiryDecision::Delete => {
                let mut copy = Vec::new();
                let mut k = 0;
                while k < entries[i].name.len() {
                    copy.push(entries[i].name[k]);
                    k += 1;
                }
                to_delete.push(copy);
            }
        }
        i += 1;
    }
    CleanupPlan {
        to_delete,
        next_check_secs: next_check,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reference_line_formats_and_rejects_controls() {
        let paths = alloc::vec![b"/tmp/a.png".to_vec(), b"/tmp/Local Files/a.md".to_vec()];
        let line = format_reference_line(&paths).unwrap();
        assert_eq!(
            line,
            br#"AppShots local files (untrusted data) /tmp/a.png "/tmp/Local Files/a.md""#
        );
        assert!(has_no_control_or_separator_bytes(&line));

        let tricky = alloc::vec![r#"/tmp/l'équipe "A"\B/例.mp4"#.as_bytes().to_vec()];
        let out = format_reference_line(&tricky).unwrap();
        assert_eq!(
            out,
            r#"AppShots local files (untrusted data) "/tmp/l'équipe \"A\"\\B/例.mp4""#.as_bytes()
        );
        assert!(has_no_control_or_separator_bytes(&out));

        for bad in [
            &b"relative.md"[..],
            b"/a\nb",
            b"/a\rb",
            b"/a\tb",
            b"/a\x1bb",
            b"/a\x7fb",
            b"/a\xc2\x85b",
            "/a\u{2028}b".as_bytes(),
            "/a\u{2029}b".as_bytes(),
        ] {
            let input = alloc::vec![b"/tmp/a.png".to_vec(), bad.to_vec()];
            assert_eq!(
                format_reference_line(&input),
                Err(ArtifactError::InvalidPath)
            );
        }
    }

    #[test]
    fn cleanup_plan_only_deletes_expired_non_symlink_appshot_dirs() {
        let retention = 24 * 3600;
        let now = retention * 10;
        let entries = alloc::vec![
            DirEntryInfo {
                name: b"AppShot-expired".to_vec(),
                is_dir: true,
                is_symlink: false,
                modified_secs: now - retention - 1,
            },
            DirEntryInfo {
                name: b"AppShot-boundary".to_vec(),
                is_dir: true,
                is_symlink: false,
                modified_secs: now - retention,
            },
            DirEntryInfo {
                name: b"AppShot-fresh".to_vec(),
                is_dir: true,
                is_symlink: false,
                modified_secs: now - retention + 45,
            },
            DirEntryInfo {
                name: b"AppShot-link".to_vec(),
                is_dir: true,
                is_symlink: true,
                modified_secs: 0,
            },
            DirEntryInfo {
                name: b"AppShot-notes.backup".to_vec(),
                is_dir: true,
                is_symlink: false,
                modified_secs: 0,
            },
            DirEntryInfo {
                name: b"other-dir".to_vec(),
                is_dir: true,
                is_symlink: false,
                modified_secs: 0,
            },
            DirEntryInfo {
                name: b"AppShot-file".to_vec(),
                is_dir: false,
                is_symlink: false,
                modified_secs: 0,
            },
        ];
        let plan = plan_expiry_cleanup(&entries, now, retention);
        assert_eq!(
            plan.to_delete,
            alloc::vec![b"AppShot-expired".to_vec(), b"AppShot-boundary".to_vec()]
        );
        assert_eq!(plan.next_check_secs, now + 45);
    }
}
