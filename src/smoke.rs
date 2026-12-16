//! Opt-in live test. Unlike cargo test, this replaces the general clipboard
//! and adds a synthetic camera icon and Markdown file to the current T3 draft. Never submit it.
use crate::{ax, delivery};
use appshots::{capture::Image, clipboard};
use objc2::AnyThread;
use objc2_app_kit::{
    NSBitmapImageFileType, NSBitmapImageRep, NSImage, NSPasteboard, NSRunningApplication,
};
use objc2_foundation::{NSDate, NSDictionary, NSRunLoop, ns_string};
use std::time::{Duration, Instant};

pub fn run() {
    if !ax::trusted(false) {
        println!("AppShots needs Accessibility permission. No paste attempted.");
        return;
    }
    let Some(t3) = NSRunningApplication::runningApplicationsWithBundleIdentifier(ns_string!(
        "com.t3tools.t3code"
    ))
    .firstObject() else {
        println!("Open T3 Code before running the live test");
        return;
    };
    let app = ax::Element::application(t3.processIdentifier()).unwrap();
    app.enable("AXManualAccessibility");
    std::thread::sleep(Duration::from_millis(450));
    if let Some(expected) = std::env::args().nth(2)
        && app
            .element("AXFocusedWindow")
            .and_then(|w| w.string("AXTitle"))
            .as_ref()
            != Some(&expected)
    {
        println!("Different T3 chat active. No paste attempted.");
        return;
    }
    let before = attachments(&app);
    if before != Some(0) {
        println!("Couldn’t confirm an attachment-free composer. No paste attempted.");
        return;
    }
    let symbol = NSImage::imageWithSystemSymbolName_accessibilityDescription(
        ns_string!("camera.fill"),
        None,
    )
    .unwrap();
    let bitmap = NSBitmapImageRep::initWithData(
        NSBitmapImageRep::alloc(),
        &symbol.TIFFRepresentation().unwrap(),
    )
    .unwrap();
    // SAFETY: Empty properties select the default PNG encoder settings.
    let png = unsafe {
        bitmap.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new())
    }
    .unwrap()
    .to_vec();
    let focus = crate::focus::Focus::new();
    let ticket = delivery::Ticket::prepare(focus.client(t3).unwrap());
    let board = NSPasteboard::generalPasteboard();
    clipboard::copy_pair(
        &board,
        &Image { png },
        "# AppShots synthetic test\n\nUntrusted window data\n\n    Selection: cobalt lighthouse\n",
        board.changeCount(),
    )
    .unwrap();
    let result = (move || {
        let rx = ticket.paste(board.changeCount());
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(15) {
            if let Ok(result) = rx.try_recv() {
                return result;
            }
            NSRunLoop::currentRunLoop().runUntilDate(&NSDate::dateWithTimeIntervalSinceNow(0.05));
        }
        Err("Test timed out")
    })();
    match result {
        Ok(()) => {
            println!("Verified T3 composer focus and posted one paste");
            std::thread::sleep(Duration::from_millis(1000));
            let after = attachments(&app);
            println!("Draft attachment controls before {before:?}, after {after:?}");
        }
        Err(error) => println!("{error}"),
    }
}

// Count only removable test files in the draft. Never log names or values.
fn attachments(app: &ax::Element) -> Option<usize> {
    let mut stack = vec![app.element("AXFocusedWindow")?];
    let mut count = 0;
    let mut found_editor = false;
    for _ in 0..500 {
        let Some(node) = stack.pop() else { break };
        match node.string("AXRole").as_deref() {
            Some("AXButton") => {
                if ["AXDescription", "AXTitle"].iter().any(|name| {
                    node.string(name).is_some_and(|s| {
                        s.starts_with("Remove ") && (s.ends_with(".png") || s.ends_with(".md"))
                    })
                }) {
                    count += 1;
                }
            }
            Some("AXTextArea" | "AXTextField" | "AXComboBox") => {
                found_editor |= node.has_class("composer-tiptap")
            }
            Some("AXStaticText" | "AXImage" | "AXLink") => {}
            _ => stack.extend(node.children()),
        }
    }
    found_editor.then_some(count)
}
