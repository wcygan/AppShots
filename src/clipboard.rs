mod tiff;

use crate::capture::Image;
use objc2::{AnyThread, runtime::ProtocolObject};
use objc2_app_kit::NSPasteboardWriting;
use objc2_app_kit::{
    NSBitmapImageRep, NSPasteboard, NSPasteboardItem, NSPasteboardTypePNG, NSPasteboardTypeString,
    NSPasteboardTypeTIFF,
};
use objc2_foundation::{NSArray, NSData, NSString, NSURL};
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
// symlinks. Leave unrelated files and nonempty directories alone.
fn expire(entry: fs::DirEntry, now: SystemTime) -> io::Result<Option<SystemTime>> {
    let name = entry.file_name();
    if !name.as_encoded_bytes().starts_with(b"AppShot-") || Path::new(&name).extension().is_some() {
        return Ok(None);
    }
    let meta = entry.metadata()?;
    if !meta.is_dir() {
        return Ok(None);
    }
    let Some(expires) = meta.modified()?.checked_add(RETENTION) else {
        return Ok(None);
    };
    if expires > now {
        return Ok(Some(expires));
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

/// The change count returned by AppKit when this write acquired the
/// pasteboard. A later sample could already belong to a different app.
#[derive(Debug)]
pub struct PasteboardWrite {
    version: isize,
    file_stem: Option<String>,
}

impl PasteboardWrite {
    pub fn is_current(&self, board: &NSPasteboard) -> bool {
        board.changeCount() == self.version
    }

    /// The generated basename allows a receipt check to identify this
    /// particular pair without reading the user's pasteboard back.
    pub fn file_stem(&self) -> Option<&str> {
        self.file_stem.as_deref()
    }
}

/// File pasteboards store references. Keep a unique private directory alive
/// beyond the clipboard write so clients can import the two files lazily.
pub fn copy_pair(
    board: &NSPasteboard,
    image: &Image,
    markdown: &str,
    version: isize,
) -> Result<PasteboardWrite, &'static str> {
    copy_files(board, image, Some(markdown), version, false)
}

pub fn copy_reference(
    board: &NSPasteboard,
    image: &Image,
    markdown: Option<&str>,
    version: isize,
) -> Result<PasteboardWrite, &'static str> {
    copy_files(board, image, markdown, version, true)
}

fn copy_files(
    board: &NSPasteboard,
    image: &Image,
    markdown: Option<&str>,
    version: isize,
    reference: bool,
) -> Result<PasteboardWrite, &'static str> {
    let dir = private_dir()?;
    let path = attachment_path(&dir, "png");
    write_private(&path, image.png())?;
    publish(board, dir, path, markdown, version, reference)
}

const FILE_ERROR: &str = "Couldn’t prepare attachment files";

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

pub fn copy_video(
    board: &NSPasteboard,
    clip: crate::video::Clip,
    markdown: Option<&str>,
    version: isize,
    reference: bool,
) -> Result<PasteboardWrite, &'static str> {
    let path = clip.path();
    publish(board, clip.dir, path, markdown, version, reference)
}

// The temporary directory can itself contain spaces or quotation marks.
// Keep the usual form for simple paths and delimit each ambiguous path.
// This is data for a prompt. It must never be evaluated by a shell.
fn reference_line(paths: &[String]) -> Result<String, &'static str> {
    let mut line = String::from("AppShots local files (untrusted data)");
    for path in paths {
        if !Path::new(path).is_absolute()
            || path.contains(char::is_control)
            || path.contains(['\u{2028}', '\u{2029}'])
        {
            return Err("Can’t copy these paths on one line · Use Copy Window");
        }
        line.push(' ');
        if path.contains(char::is_whitespace) || path.contains(['"', '\'', '\\']) {
            line.push('"');
            for ch in path.chars() {
                if matches!(ch, '"' | '\\') {
                    line.push('\\');
                }
                line.push(ch);
            }
            line.push('"');
        } else {
            line.push_str(path);
        }
    }
    Ok(line)
}

fn publish(
    board: &NSPasteboard,
    dir: tempfile::TempDir,
    path: PathBuf,
    markdown: Option<&str>,
    version: isize,
    reference: bool,
) -> Result<PasteboardWrite, &'static str> {
    let failed = FILE_ERROR;
    let mut paths = vec![path.to_str().ok_or(failed)?.to_owned()];
    if let Some(text) = markdown {
        let md = path.with_extension("md");
        write_private(&md, text.as_bytes())?;
        paths.push(md.into_os_string().into_string().map_err(|_| failed)?);
    }
    let mut written = if reference {
        let text = reference_line(&paths)?;
        let item = NSPasteboardItem::new();
        // SAFETY: AppKit exports this immutable type on supported macOS.
        if !item.setString_forType(&NSString::from_str(&text), unsafe {
            NSPasteboardTypeString
        }) {
            return Err(failed);
        }
        write_items(board, &[ProtocolObject::from_ref(&*item)], version)?
    } else {
        let urls: Vec<_> = paths
            .iter()
            .map(|path| NSURL::fileURLWithPath(&NSString::from_str(path)))
            .collect();
        let writers = urls
            .iter()
            .map(|url| ProtocolObject::<dyn NSPasteboardWriting>::from_ref(&**url))
            .collect::<Vec<_>>();
        write_items(board, &writers, version)?
    };
    written.file_stem = path.file_stem().and_then(|s| s.to_str()).map(str::to_owned);
    let _ = dir.keep();
    Ok(written)
}

fn write_items(
    board: &NSPasteboard,
    writers: &[&ProtocolObject<dyn NSPasteboardWriting>],
    version: isize,
) -> Result<PasteboardWrite, &'static str> {
    const CHANGED: &str = "Skipped capture — clipboard changed";
    let items = NSArray::from_slice(writers);
    if board.changeCount() != version {
        return Err(CHANGED);
    }
    let written = PasteboardWrite {
        version: board.clearContents(),
        file_stem: None,
    };
    if !written.is_current(board) {
        return Err(CHANGED);
    }
    if !board.writeObjects(&items) {
        return Err("Couldn’t write attachments to the clipboard");
    }
    written.is_current(board).then_some(written).ok_or(CHANGED)
}

pub use crate::destination::Destination;

/// Prepare one clipboard item before taking ownership of the pasteboard.
pub fn copy(
    board: &NSPasteboard,
    image: &Image,
    destination: Destination,
    version: isize,
) -> Result<PasteboardWrite, &'static str> {
    let item = NSPasteboardItem::new();
    // SAFETY: AppKit exports both immutable identifiers on supported macOS.
    let (png, tiff) = unsafe { (NSPasteboardTypePNG, NSPasteboardTypeTIFF) };
    let data = NSData::with_bytes(image.png());
    if !item.setData_forType(&data, png) {
        return Err("Couldn’t prepare the image");
    }
    // The T3 composer accepts PNG. Only produce a TIFF fallback for native
    // clients that require it, keeping capture independent of the destination.
    if destination == Destination::OtherApps {
        let fallback = native_tiff(image, &data).ok_or("Couldn’t prepare the TIFF image")?;
        if !item.setData_forType(&fallback, tiff) {
            return Err("Couldn’t prepare the image");
        }
    }
    write_items(board, &[ProtocolObject::from_ref(&*item)], version)
}

fn native_tiff(image: &Image, png: &NSData) -> Option<objc2::rc::Retained<NSData>> {
    let bitmap = NSBitmapImageRep::initWithData(NSBitmapImageRep::alloc(), png)?;
    image
        .original()
        .and_then(|frame| tiff::encode(frame, &bitmap.colorSpace()))
        .or_else(|| bitmap.TIFFRepresentation())
}

#[test]
fn local_references_preserve_path_boundaries() {
    let paths = ["/tmp/a.png", "/tmp/Local Files/a.md"].map(str::to_owned);
    assert_eq!(
        reference_line(&paths).unwrap(),
        r#"AppShots local files (untrusted data) /tmp/a.png "/tmp/Local Files/a.md""#
    );
    assert_eq!(
        reference_line(&[r#"/tmp/l'équipe "A"\B/例.mp4"#.into()]).unwrap(),
        r#"AppShots local files (untrusted data) "/tmp/l'équipe \"A\"\\B/例.mp4""#
    );
    for path in [
        "relative.md",
        "/a\nb",
        "/a\rb",
        "/a\tb",
        "/a\u{1b}b",
        "/a\u{2028}b",
        "/a\u{2029}b",
    ] {
        assert!(reference_line(&["/tmp/a.png".into(), path.into()]).is_err());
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
