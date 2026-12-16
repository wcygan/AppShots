//! Staged private attachments shared by clipboard and local clients.
use crate::{capture::Image, video::Clip};
use std::{
    fs,
    io::{self, Write},
    os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
    sync::Mutex,
    time::{Duration, SystemTime},
};

fn storage() -> io::Result<PathBuf> {
    let root = std::env::temp_dir().join("dev.wcygan.AppShots");
    if let Err(error) = fs::DirBuilder::new().mode(0o700).create(&root)
        && error.kind() != io::ErrorKind::AlreadyExists
    {
        return Err(error);
    }
    let meta = root.symlink_metadata()?;
    if !meta.is_dir() || meta.permissions().mode() & 0o077 != 0 {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    Ok(root)
}

const RETENTION: Duration = Duration::from_secs(24 * 3600);

fn cleanup(root: &Path) {
    // One startup scan covers every existing capture. New directories
    // cannot expire before now + RETENTION. Keep only the earliest time,
    // never a list of files. A concurrent scan already covers this write.
    static NEXT: Mutex<SystemTime> = Mutex::new(SystemTime::UNIX_EPOCH);
    if let Ok(mut next) = NEXT.try_lock() {
        let now = SystemTime::now();
        if now >= *next {
            *next = sweep(root, now);
        } else {
            // A clock adjustment can make a new capture expire sooner.
            *next = (*next).min(now + RETENTION);
        }
    }
}

fn sweep(root: &Path, now: SystemTime) -> SystemTime {
    let Ok(entries) = fs::read_dir(root) else {
        return now;
    };
    let mut next = now + RETENTION;
    for entry in entries {
        match entry.and_then(|entry| expire(entry, now)) {
            Ok(Some(time)) => next = next.min(time),
            Ok(None) => {}
            Err(_) => next = now, // Try an incomplete scan again on the next capture.
        }
    }
    next
}

// Only remove matching attachment files. DirEntry::metadata does not follow
// symlinks. Delegate the expiry decision to the formally verified core.
fn expire(entry: fs::DirEntry, now: SystemTime) -> io::Result<Option<SystemTime>> {
    let name = entry.file_name();
    let meta = entry.metadata()?;
    let modified = meta.modified()?;
    let modified_secs = modified
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let now_secs = now
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let info = appshots_core::artifact::DirEntryInfo {
        name: name.as_encoded_bytes().to_vec(),
        is_dir: meta.is_dir(),
        is_symlink: meta.file_type().is_symlink(),
        modified_secs,
    };
    match appshots_core::artifact::decide_entry_expiry(&info, now_secs, RETENTION.as_secs()) {
        appshots_core::artifact::ExpiryDecision::Ignore => return Ok(None),
        appshots_core::artifact::ExpiryDecision::KeepUntil(_) => {
            return Ok(modified.checked_add(RETENTION));
        }
        appshots_core::artifact::ExpiryDecision::Delete => {
            // Preserve sub-second boundary precision against `now`.
            if let Some(exact_expires) = modified.checked_add(RETENTION)
                && exact_expires > now
            {
                return Ok(Some(exact_expires));
            }
        }
    }
    let dir = entry.path();
    let base = dir.join(name);
    for ext in ["png", "md", "mp4"] {
        if let Err(error) = fs::remove_file(base.with_extension(ext))
            && error.kind() != io::ErrorKind::NotFound
        {
            return Err(error);
        }
    }
    let _ = fs::remove_dir(dir);
    Ok(None)
}

pub fn cleanup_expired() {
    if let Ok(root) = storage() {
        cleanup(&root);
    }
}

pub(crate) const FILE_ERROR: &str = "Couldn’t prepare attachment files";

pub(crate) fn private_dir() -> Result<tempfile::TempDir, &'static str> {
    let root = storage().map_err(|_| FILE_ERROR)?;
    cleanup(&root);
    tempfile::Builder::new()
        .prefix("AppShot-")
        .permissions(fs::Permissions::from_mode(0o700))
        .tempdir_in(root)
        .map_err(|_| FILE_ERROR)
}

pub(crate) fn attachment_path(dir: &tempfile::TempDir, extension: &str) -> PathBuf {
    dir.path()
        .join(dir.path().file_name().unwrap())
        .with_extension(extension)
}

fn write_private(path: &Path, bytes: &[u8]) -> Result<(), &'static str> {
    fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(path)
        .and_then(|mut file| file.write_all(bytes))
        .map_err(|_| FILE_ERROR)
}

/// Drops unpublished files on any error. A CLI session owns its results
/// until close. Clipboard clients need files to survive a lazy paste.
pub struct Files {
    dir: tempfile::TempDir,
    pub media: PathBuf,
    pub markdown: Option<PathBuf>,
}

impl Files {
    pub fn still(image: &Image, markdown: Option<&str>) -> Result<Self, &'static str> {
        let dir = private_dir()?;
        let media = attachment_path(&dir, "png");
        write_private(&media, image.png())?;
        Self::new(dir, media, markdown)
    }

    pub fn video(clip: Clip, markdown: Option<&str>) -> Result<Self, &'static str> {
        let path = clip.path();
        Self::new(clip.dir, path, markdown)
    }

    fn new(
        dir: tempfile::TempDir,
        media: PathBuf,
        text: Option<&str>,
    ) -> Result<Self, &'static str> {
        let markdown = if let Some(text) = text {
            let path = media.with_extension("md");
            write_private(&path, text.as_bytes())?;
            Some(path)
        } else {
            None
        };
        Ok(Self {
            dir,
            media,
            markdown,
        })
    }

    pub(crate) fn keep(self) {
        let _ = self.dir.keep();
    }
}

#[test]
fn cleanup_only_removes_expired_attachments() {
    let root = tempfile::tempdir().unwrap();
    let expired = root.path().join("AppShot-expired");
    let fresh = root.path().join("AppShot-fresh");
    for dir in [&expired, &fresh] {
        fs::create_dir(dir).unwrap();
        for ext in ["png", "md", "mp4"] {
            fs::write(
                dir.join(dir.file_name().unwrap()).with_extension(ext),
                b"fixture",
            )
            .unwrap();
        }
    }
    let old = std::time::SystemTime::now() - Duration::from_secs(25 * 3600);
    fs::File::open(&expired).unwrap().set_modified(old).unwrap();
    let link = root.path().join("AppShot-link");
    std::os::unix::fs::symlink(&fresh, &link).unwrap();
    sweep(root.path(), SystemTime::now());
    assert!(!expired.exists());
    assert!(link.is_symlink());
    assert_eq!(fs::read_dir(&fresh).unwrap().count(), 3);
}

#[test]
fn sweep_respects_the_expiry_boundary_and_retries_an_unreadable_root() {
    let root = tempfile::tempdir().unwrap();
    let now = SystemTime::UNIX_EPOCH + RETENTION * 100;
    let due = now + Duration::from_secs(45);
    let first = root.path().join("AppShot-earliest");
    let later = root.path().join("AppShot-later");
    for (dir, expiry) in [(&first, due), (&later, due + Duration::from_secs(3))] {
        fs::create_dir(dir).unwrap();
        fs::File::open(dir)
            .unwrap()
            .set_modified(expiry - RETENTION)
            .unwrap();
    }
    assert_eq!(sweep(root.path(), now), due);
    assert!(first.exists() && later.exists());
    assert_eq!(sweep(root.path(), due), due + Duration::from_secs(3));
    assert!(!first.exists() && later.exists());
    assert_eq!(sweep(&first, due), due);
}

#[test]
fn cleanup_does_not_replace_an_unrelated_basename_extension() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("AppShot-notes.backup");
    fs::create_dir(&dir).unwrap();
    let note = dir.join("AppShot-notes.md");
    fs::write(&note, "unrelated").unwrap();
    sweep(root.path(), SystemTime::now() + RETENTION * 2);
    assert!(note.exists());
}
