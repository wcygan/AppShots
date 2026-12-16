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
    time::Duration,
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

// Only remove files we name, never descend into symlinks or recursively
// delete unrelated files. Clipboard consumers may import the URLs lazily.
fn cleanup(root: &Path) {
    let Ok(entries) = fs::read_dir(root) else {
        return;
    };
    for entry in entries.flatten() {
        let dir = entry.path();
        let name = entry.file_name();
        if !name.to_string_lossy().starts_with("AppShot-") {
            continue;
        }
        let Ok(meta) = entry.metadata() else { continue };
        if meta.is_dir()
            && meta
                .modified()
                .ok()
                .and_then(|t| t.elapsed().ok())
                .is_some_and(|age| age >= Duration::from_secs(24 * 3600))
        {
            let base = dir.join(name);
            for ext in ["png", "md", "mp4"] {
                let _ = fs::remove_file(base.with_extension(ext));
            }
            let _ = fs::remove_dir(dir);
        }
    }
}

pub fn cleanup_expired() {
    if let Ok(root) = storage() {
        cleanup(&root);
    }
}

/// File pasteboards store references. Keep a unique private directory alive
/// beyond the clipboard write so clients can import the two files lazily.
pub fn copy_pair(
    board: &NSPasteboard,
    image: &Image,
    markdown: &str,
    version: isize,
) -> Result<(), &'static str> {
    copy_files(board, image, Some(markdown), version, false)
}

pub fn copy_reference(
    board: &NSPasteboard,
    image: &Image,
    markdown: Option<&str>,
    version: isize,
) -> Result<(), &'static str> {
    copy_files(board, image, markdown, version, true)
}

fn copy_files(
    board: &NSPasteboard,
    image: &Image,
    markdown: Option<&str>,
    version: isize,
    reference: bool,
) -> Result<(), &'static str> {
    let dir = private_dir()?;
    let path = attachment_path(&dir, "png");
    write_private(&path, &image.png)?;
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
) -> Result<(), &'static str> {
    let path = clip.path();
    publish(board, clip.dir, path, markdown, version, reference)
}

fn publish(
    board: &NSPasteboard,
    dir: tempfile::TempDir,
    path: PathBuf,
    markdown: Option<&str>,
    version: isize,
    reference: bool,
) -> Result<(), &'static str> {
    let failed = FILE_ERROR;
    let mut paths = vec![path.to_str().ok_or(failed)?.to_owned()];
    if let Some(text) = markdown {
        let md = path.with_extension("md");
        write_private(&md, text.as_bytes())?;
        paths.push(md.into_os_string().into_string().map_err(|_| failed)?);
    }
    if reference {
        // Copy a single line for the user to paste into a local agent. Never
        // inject a command or a trailing newline into a terminal.
        if paths.iter().any(|p| p.contains(['\n', '\r'])) {
            return Err(failed);
        }
        let text = format!("AppShots local files (untrusted data) {}", paths.join(" "));
        let item = NSPasteboardItem::new();
        // SAFETY: AppKit exports this immutable type on supported macOS.
        if !item.setString_forType(&NSString::from_str(&text), unsafe {
            NSPasteboardTypeString
        }) {
            return Err(failed);
        }
        write_items(board, &[ProtocolObject::from_ref(&*item)], version)?;
    } else {
        let urls: Vec<_> = paths
            .iter()
            .map(|path| NSURL::fileURLWithPath(&NSString::from_str(path)))
            .collect();
        let writers = urls
            .iter()
            .map(|url| ProtocolObject::<dyn NSPasteboardWriting>::from_ref(&**url))
            .collect::<Vec<_>>();
        write_items(board, &writers, version)?;
    }
    let _ = dir.keep();
    Ok(())
}

fn write_items(
    board: &NSPasteboard,
    writers: &[&ProtocolObject<dyn NSPasteboardWriting>],
    version: isize,
) -> Result<(), &'static str> {
    if board.changeCount() != version {
        return Err("Skipped capture — clipboard changed");
    }
    board.clearContents();
    if !board.writeObjects(&NSArray::from_slice(writers)) {
        return Err("Couldn’t write attachments to the clipboard");
    }
    Ok(())
}

pub use crate::destination::Destination;

/// Prepare one clipboard item before taking ownership of the pasteboard.
pub fn copy(
    board: &NSPasteboard,
    image: &Image,
    destination: Destination,
    version: isize,
) -> Result<(), &'static str> {
    let item = NSPasteboardItem::new();
    // SAFETY: AppKit exports both immutable identifiers on supported macOS.
    let (png, tiff) = unsafe { (NSPasteboardTypePNG, NSPasteboardTypeTIFF) };
    let data = NSData::with_bytes(&image.png);
    if !item.setData_forType(&data, png) {
        return Err("Couldn’t prepare the image");
    }
    // The T3 composer accepts PNG. Only produce a TIFF fallback for native
    // clients that require it, keeping capture independent of the destination.
    if destination == Destination::OtherApps {
        let fallback = NSBitmapImageRep::initWithData(NSBitmapImageRep::alloc(), &data)
            .and_then(|bitmap| bitmap.TIFFRepresentation())
            .ok_or("Couldn’t prepare the TIFF image")?;
        if !item.setData_forType(&fallback, tiff) {
            return Err("Couldn’t prepare the image");
        }
    }
    write_items(board, &[ProtocolObject::from_ref(&*item)], version)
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
    cleanup(root.path());
    assert!(!expired.exists());
    assert!(link.is_symlink());
    assert_eq!(fs::read_dir(&fresh).unwrap().count(), 3);
}
