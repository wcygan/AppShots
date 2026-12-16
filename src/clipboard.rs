mod tiff;

use crate::capture::Image;
pub use crate::files::cleanup_expired;
use crate::files::{FILE_ERROR, Files};
use objc2::{AnyThread, runtime::ProtocolObject};
use objc2_app_kit::NSPasteboardWriting;
use objc2_app_kit::{
    NSBitmapImageRep, NSPasteboard, NSPasteboardItem, NSPasteboardTypePNG, NSPasteboardTypeString,
    NSPasteboardTypeTIFF,
};
use objc2_foundation::{NSArray, NSData, NSString, NSURL};
use std::path::Path;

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
    publish(board, Files::still(image, markdown)?, version, reference)
}

pub fn copy_video(
    board: &NSPasteboard,
    clip: crate::video::Clip,
    markdown: Option<&str>,
    version: isize,
    reference: bool,
) -> Result<PasteboardWrite, &'static str> {
    publish(board, Files::video(clip, markdown)?, version, reference)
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
    files: Files,
    version: isize,
    reference: bool,
) -> Result<PasteboardWrite, &'static str> {
    let failed = FILE_ERROR;
    let paths = std::iter::once(&files.media)
        .chain(&files.markdown)
        .map(|p| p.to_str().map(str::to_owned).ok_or(failed))
        .collect::<Result<Vec<_>, _>>()?;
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
    written.file_stem = files
        .media
        .file_stem()
        .and_then(|s| s.to_str())
        .map(str::to_owned);
    files.keep();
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
