//! Native receiver checks run on the macOS main thread with a private pasteboard.
use appshots::{
    capture::{Image, Target},
    clipboard::{self, Destination},
};
use objc2::runtime::ProtocolObject;
use objc2::{AnyThread, MainThreadMarker};
use objc2::{MainThreadOnly, rc::Retained};
use objc2_app_kit::{
    NSApplication, NSPasteboard, NSPasteboardTypeFileURL, NSPasteboardTypeString,
    NSPasteboardWriting,
};
use objc2_app_kit::{
    NSBackingStoreType, NSBitmapImageRep, NSColor, NSColorSpace, NSPasteboardTypePNG, NSTextView,
    NSWindow, NSWindowStyleMask,
};
use objc2_foundation::{NSArray, NSString, NSURL};
use objc2_foundation::{NSDate, NSPoint, NSRect, NSRunLoop, NSSize};
use std::time::{Duration, Instant};
use std::{fs, os::unix::fs::PermissionsExt, path::PathBuf};

fn fixture() -> Vec<u8> {
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, 16, 16);
    encoder.set_color(png::ColorType::Rgb);
    let mut writer = encoder.write_header().unwrap();
    writer
        .write_image_data(&[0x16, 0x80, 0xff].repeat(256))
        .unwrap();
    writer.finish().unwrap();
    bytes
}

fn main() {
    let mtm = MainThreadMarker::new().unwrap();
    NSApplication::sharedApplication(mtm).finishLaunching();
    let board = NSPasteboard::pasteboardWithUniqueName();
    let dir = tempfile::tempdir().unwrap();
    let png = fixture();
    let files = [
        ("Example 01.png", png.as_slice()),
        ("Example 01.md", b"# Example\n\nSelection: cobalt\n"),
    ];
    let urls = files.map(|(name, bytes)| {
        let path = dir.path().join(name);
        fs::write(&path, bytes).unwrap();
        NSURL::fileURLWithPath(&NSString::from_str(path.to_str().unwrap()))
    });
    let writers = urls
        .each_ref()
        .map(|url| ProtocolObject::<dyn NSPasteboardWriting>::from_ref(&**url));
    assert!(board.writeObjects(&NSArray::from_slice(&writers)));
    let items = board.pasteboardItems().unwrap();
    assert_eq!(items.len(), 2);
    for (item, (_, expected)) in items.iter().zip(files) {
        // SAFETY: AppKit exports this immutable type identifier on supported macOS.
        let value = item
            .stringForType(unsafe { NSPasteboardTypeFileURL })
            .unwrap();
        let path = NSURL::URLWithString(&value).unwrap().path().unwrap();
        assert_eq!(fs::read(path.to_string()).unwrap(), expected);
    }
    board.clearContents();
    println!("Read both synthetic attachments from a single private pasteboard write");
    let image = Image { png };
    reference_paste(&board, &image);
    pair_paste(&board, image);
    window_paste(mtm, &board);
    video_paste(mtm, &board);
    board.clearContents();
}

fn solid(mtm: MainThreadMarker, color: &NSColor) -> Retained<NSWindow> {
    // SAFETY: Keep Rust ownership of the synthetic window until the test ends.
    let window = unsafe {
        let window = NSWindow::initWithContentRect_styleMask_backing_defer(
            NSWindow::alloc(mtm),
            NSRect::new(NSPoint::new(120., 120.), NSSize::new(160., 100.)),
            NSWindowStyleMask::Borderless,
            NSBackingStoreType::Buffered,
            false,
        );
        window.setReleasedWhenClosed(false);
        window
    };
    window.setBackgroundColor(Some(color));
    window.orderFrontRegardless();
    window.display();
    window
}

fn window_paste(mtm: MainThreadMarker, board: &NSPasteboard) {
    let pid = std::process::id() as i32;
    let red = solid(mtm, &NSColor::redColor());
    let blue = solid(mtm, &NSColor::blueColor());
    let badge = solid(mtm, &NSColor::greenColor());
    badge.setContentSize(NSSize::new(66., 20.));
    let strip = solid(mtm, &NSColor::blackColor());
    strip.setContentSize(NSSize::new(2000., 63.));
    let tick =
        || NSRunLoop::currentRunLoop().runUntilDate(&NSDate::dateWithTimeIntervalSinceNow(0.02));
    tick();
    for (cover, expect_blue) in [(&red, true), (&blue, false)] {
        let target = Target::for_pid(pid).expect("test window");
        cover.orderFrontRegardless();
        badge.orderFrontRegardless();
        strip.orderFrontRegardless();
        tick();
        assert!(Some(&target) != Target::for_pid(pid).as_ref());
        let rx = target.capture();
        let start = Instant::now();
        let image = loop {
            if let Ok(result) = rx.try_recv() {
                break result.unwrap();
            }
            assert!(start.elapsed() < Duration::from_secs(5));
            tick();
        };
        let destination = if expect_blue {
            Destination::T3Code
        } else {
            Destination::OtherApps
        };
        clipboard::copy(board, &image, destination, board.changeCount()).unwrap();
        assert_eq!(board.pasteboardItems().unwrap().len(), 1);
        let item = board.pasteboardItems().unwrap().objectAtIndex(0);
        assert_eq!(item.types().len(), if expect_blue { 1 } else { 2 });
        // SAFETY: The immutable PNG identifier is supplied by AppKit.
        let data = board.dataForType(unsafe { NSPasteboardTypePNG }).unwrap();
        let bitmap = NSBitmapImageRep::initWithData(NSBitmapImageRep::alloc(), &data).unwrap();
        let (w, h) = (bitmap.pixelsWide(), bitmap.pixelsHigh());
        assert_eq!(w * 5, h * 8);
        let color = bitmap
            .colorAtX_y(w / 2, h / 2)
            .unwrap()
            .colorUsingColorSpace(&NSColorSpace::sRGBColorSpace())
            .unwrap();
        assert_eq!(color.blueComponent() > 0.8, expect_blue);
        assert_eq!(color.redComponent() > 0.8, !expect_blue);
        let view = NSTextView::new(mtm);
        view.setRichText(true);
        view.setImportsGraphics(true);
        assert!(view.readSelectionFromPasteboard(board));
        assert_eq!(view.string().to_string(), "\u{fffc}");
    }
    println!(
        "Verified both window colors after switching order, and one image attachment per AppKit paste"
    );
}

fn pair_paste(board: &NSPasteboard, image: Image) {
    let write = |markdown: &str| {
        clipboard::copy_pair(board, &image, markdown, board.changeCount()).unwrap();
        let items = board.pasteboardItems().unwrap();
        assert_eq!(items.len(), 2);
        let paths: Vec<_> = items
            .iter()
            .map(|item| {
                // SAFETY: AppKit provides this immutable file URL type.
                let url = item
                    .stringForType(unsafe { NSPasteboardTypeFileURL })
                    .unwrap();
                let path = NSURL::URLWithString(&url).unwrap().path().unwrap();
                PathBuf::from(path.to_string())
            })
            .collect();
        assert_eq!(paths[0].with_extension("md"), paths[1]);
        assert_eq!(paths[0].extension().unwrap(), "png");
        assert_eq!(fs::read(&paths[0]).unwrap(), image.png);
        assert_eq!(fs::read_to_string(&paths[1]).unwrap(), markdown);
        for path in &paths {
            assert_eq!(path.metadata().unwrap().permissions().mode() & 0o777, 0o600);
        }
        let dir = paths[0].parent().unwrap();
        assert_eq!(dir.metadata().unwrap().permissions().mode() & 0o777, 0o700);
        dir.to_owned()
    };
    let first = write("first document");
    let old = board.changeCount();
    let second = write("second document");
    assert_ne!(first, second);
    let current = board.changeCount();
    assert!(clipboard::copy_pair(board, &image, "stale", old).is_err());
    assert!(clipboard::copy(board, &image, Destination::T3Code, old).is_err());
    assert_eq!(board.changeCount(), current);
    let read = |dir: &PathBuf| {
        fs::read_to_string(dir.join(dir.file_name().unwrap()).with_extension("md")).unwrap()
    };
    assert_eq!(read(&first), "first document");
    fs::remove_dir_all(first).unwrap();
    assert_eq!(read(&second), "second document");
    board.clearContents();
    fs::remove_dir_all(second).unwrap();
    println!("Verified paired file contents, isolation, permissions and stale write rejection");
}

fn reference_paste(board: &NSPasteboard, image: &Image) {
    for markdown in [Some("synthetic\nselection"), None] {
        let old = board.changeCount();
        clipboard::copy_reference(board, image, markdown, old).unwrap();
        let current = board.changeCount();
        assert!(clipboard::copy_reference(board, image, markdown, old).is_err());
        assert_eq!(current, board.changeCount());
        let items = board.pasteboardItems().unwrap();
        assert_eq!(items.len(), 1);
        let item = items.objectAtIndex(0);
        assert_eq!(item.types().len(), 1);
        // SAFETY: AppKit supplies the immutable plain-text identifier.
        let line = item
            .stringForType(unsafe { NSPasteboardTypeString })
            .unwrap()
            .to_string();
        assert!(!line.contains(['\r', '\n']));
        let files = line
            .strip_prefix("AppShots local files (untrusted data) ")
            .unwrap();
        let (png, _) = files.split_once(".png").unwrap();
        let png = PathBuf::from(format!("{png}.png"));
        assert!(png.is_absolute());
        assert_eq!(fs::read(&png).unwrap(), image.png);
        let md = png.with_extension("md");
        if let Some(text) = markdown {
            assert_eq!(files, format!("{} {}", png.display(), md.display()));
            assert_eq!(fs::read_to_string(&md).unwrap(), text);
        } else {
            assert_eq!(files, png.to_str().unwrap());
            assert!(!md.exists());
        }
        board.clearContents();
        fs::remove_dir_all(png.parent().unwrap()).unwrap();
    }
    println!("Verified single-line local references for pairs and PNG-only fallback");
}

fn video_paste(mtm: MainThreadMarker, board: &NSPasteboard) {
    use appshots::video::{Command, record};
    use std::sync::mpsc;
    let cover = solid(mtm, &NSColor::greenColor());
    let window = solid(mtm, &NSColor::redColor());
    let tick =
        || NSRunLoop::currentRunLoop().runUntilDate(&NSDate::dateWithTimeIntervalSinceNow(0.02));
    tick();
    let target = Target::for_pid(std::process::id() as i32).unwrap();
    let (tx, rx) = mpsc::channel();
    let worker = std::thread::spawn(move || {
        objc2::rc::autoreleasepool(|_| record(target, &rx, appshots::video::AudioSources::NONE))
    });
    let start = Instant::now();
    while start.elapsed() < Duration::from_millis(900) && !worker.is_finished() {
        tick()
    }
    window.setBackgroundColor(Some(&NSColor::blueColor()));
    window.display();
    cover.orderFrontRegardless();
    while start.elapsed() < Duration::from_millis(1800) && !worker.is_finished() {
        tick()
    }
    let _ = tx.send(Command::Stop);
    while !worker.is_finished() {
        assert!(start.elapsed() < Duration::from_secs(16));
        tick()
    }
    let clip = worker.join().unwrap().unwrap();
    let path = clip.path();
    assert_eq!(path.metadata().unwrap().permissions().mode() & 0o777, 0o600);
    assert!(clip.bytes > 0);
    let url = NSURL::fileURLWithPath(&NSString::from_str(path.to_str().unwrap()));
    check_frames(&url, clip.duration.as_secs_f64());
    clipboard::copy_video(
        board,
        clip,
        Some("fixture context"),
        board.changeCount(),
        false,
    )
    .unwrap();
    let items = board.pasteboardItems().unwrap();
    assert_eq!(items.len(), 2);
    for (item, expected) in items.iter().zip([path.clone(), path.with_extension("md")]) {
        // SAFETY: AppKit provides the immutable file URL identifier.
        let value = item
            .stringForType(unsafe { NSPasteboardTypeFileURL })
            .unwrap();
        assert_eq!(
            NSURL::URLWithString(&value)
                .unwrap()
                .path()
                .unwrap()
                .to_string(),
            expected.to_str().unwrap()
        );
    }
    assert_eq!(
        fs::read_to_string(path.with_extension("md")).unwrap(),
        "fixture context"
    );
    board.clearContents();
    fs::remove_dir_all(path.parent().unwrap()).unwrap();
    println!(
        "Decoded red and blue frames across a window switch, verified MP4 duration and paired paste"
    );
}

#[allow(deprecated)] // Synchronous local decoding is confined to this test.
fn check_frames(url: &NSURL, expected: f64) {
    use objc2_av_foundation::{AVAssetImageGenerator, AVURLAsset};
    use objc2_core_media::{CMTime, kCMTimeZero};
    // SAFETY: Only read a completed test movie, with a null optional time output.
    unsafe {
        let asset = AVURLAsset::URLAssetWithURL_options(url, None);
        let duration = asset.duration().seconds();
        assert!(
            duration > 1. && (duration - expected).abs() < 0.15,
            "{duration} vs {expected}"
        );
        let reader = AVAssetImageGenerator::assetImageGeneratorWithAsset(&asset);
        reader.setRequestedTimeToleranceBefore(kCMTimeZero);
        reader.setRequestedTimeToleranceAfter(kCMTimeZero);
        for (t, red) in [(0.1, true), (duration - 0.15, false)] {
            let frame = reader
                .copyCGImageAtTime_actualTime_error(
                    CMTime::with_seconds(t, 600),
                    std::ptr::null_mut(),
                )
                .unwrap();
            let bitmap = NSBitmapImageRep::initWithCGImage(NSBitmapImageRep::alloc(), &frame);
            let color = bitmap
                .colorAtX_y(bitmap.pixelsWide() / 2, bitmap.pixelsHigh() / 2)
                .unwrap()
                .colorUsingColorSpace(&NSColorSpace::sRGBColorSpace())
                .unwrap();
            assert_eq!(color.redComponent() > 0.8, red);
            assert_eq!(color.blueComponent() > 0.8, !red);
        }
    }
}
