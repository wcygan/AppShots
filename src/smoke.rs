//! Opt-in live test. This replaces the general clipboard and adds a
//! synthetic camera icon and Markdown file to an empty T3 draft. Never send.
use crate::{ax::Element, delivery, focus};
use appshots::{capture::Image, clipboard};
use objc2::{AnyThread, rc::autoreleasepool};
use objc2_app_kit::{
    NSBitmapImageFileType, NSBitmapImageRep, NSImage, NSPasteboard, NSRunningApplication,
};
use objc2_foundation::{NSDate, NSDictionary, NSRunLoop, ns_string};
use std::{
    collections::HashSet,
    thread,
    time::{Duration, Instant},
};

pub fn run() {
    let Some(t3) = NSRunningApplication::runningApplicationsWithBundleIdentifier(ns_string!(
        "com.t3tools.t3code"
    ))
    .firstObject() else {
        println!("Open T3 Code before running the live test");
        return;
    };
    let focus = focus::Focus::new();
    let Some(client) = focus.client(t3) else {
        return;
    };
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
    let test = thread::spawn(move || autoreleasepool(|_| check(&client, Image::from_png(png))));
    while !test.is_finished() {
        NSRunLoop::currentRunLoop().runUntilDate(&NSDate::dateWithTimeIntervalSinceNow(0.02));
    }
    match test.join() {
        Ok(Ok(())) => println!("One paste posted · Matching PNG and Markdown controls found"),
        Ok(Err(error)) => println!("{error}"),
        Err(_) => println!("Test failed · Check the draft before retrying"),
    }
}

fn check(client: &focus::Client, image: Image) -> delivery::Outcome {
    let board = NSPasteboard::generalPasteboard();
    let version = board.changeCount();
    // Pin the same recipient for preflight, delivery and inspection.
    let recipient = delivery::Recipient::resolve(client)
        .map_err(|_| "Couldn’t verify a T3 composer. No paste attempted.")?;
    if let Some(expected) = std::env::args().nth(2)
        && recipient.title.as_ref() != Some(&expected)
    {
        return Err("Different T3 chat active. No paste attempted.");
    }
    let editor = &recipient.editor;
    let empty = || {
        (draft(editor, None) == Some(Draft::Empty))
            .then_some(())
            .ok_or("Couldn’t confirm an empty T3 draft. No paste attempted.")
    };
    empty()?;
    let written = clipboard::copy_pair(
        &board,
        &image,
        "# AppShots synthetic test\n\nUntrusted window data\n\n    Selection: cobalt lighthouse\n",
        version,
    )?;
    let pending = delivery::PendingPaste::new(written);
    let stem = pending
        .write
        .file_stem()
        .ok_or("Missing attachment names. No paste attempted.")?;
    recipient.deliver(client, &pending, empty)?;
    let deadline = Instant::now() + Duration::from_secs(3);
    let mut delay = Duration::from_millis(20);
    while Instant::now() < deadline && !editor.unresponsive() {
        if draft(editor, Some(stem)) == Some(Draft::Pair) {
            return Ok(());
        }
        thread::sleep(delay);
        delay = (delay * 2).min(Duration::from_millis(200));
    }
    Err("One paste posted · Couldn’t verify both files. Inspect the draft.")
}

#[derive(Debug, PartialEq)]
enum Draft {
    Empty,
    Pair,
}

fn attachment(label: &str) -> Option<&str> {
    label.strip_prefix("Remove ").or_else(|| {
        let chip = label.strip_prefix("File attachment, ")?;
        Some(chip.rsplit_once(", ")?.0)
    })
}

fn matching_pair(names: &HashSet<String>, stem: &str) -> bool {
    names.len() == 2
        && names.contains(&format!("{stem}.png"))
        && names.contains(&format!("{stem}.md"))
}

// The transcript may also contain attachment buttons. Only inspect the
// surface containing this editor, including inline chips inside the editor.
fn draft(editor: &Element, expected: Option<&str>) -> Option<Draft> {
    let mut parent = editor.clone();
    let surface = (0..12).find_map(|_| {
        parent = parent.element("AXParent")?;
        parent
            .has_class("group/composer-surface")
            .then(|| parent.clone())
    })?;
    let mut stack = vec![surface];
    let mut remaining = 200;
    let mut names = HashSet::new();
    let mut submit = None;
    let mut image = false;
    let mut found = false;
    while let Some(node) = stack.pop() {
        remaining -= 1;
        match node.string("AXRole")?.as_str() {
            "AXButton" => {
                for key in ["AXDescription", "AXTitle"] {
                    let Some(label) = node.string(key) else {
                        continue;
                    };
                    if label == "Submit message" {
                        submit = node.flag("AXEnabled");
                    } else if let Some(name) = attachment(&label) {
                        names.insert(name.to_owned());
                    }
                }
            }
            "AXImage" => image = true,
            "AXStaticText" | "AXLink" => {}
            _ => {
                found |= node == *editor;
                delivery::enqueue(&mut stack, node.child_entries(), remaining).ok()?;
            }
        }
    }
    if !found || editor.unresponsive() {
        return None;
    }
    match submit? {
        false
            if !image
                && names.is_empty()
                && matches!(editor.string("AXValue")?.as_str(), "" | "\n") =>
        {
            Some(Draft::Empty)
        }
        true if expected.is_some_and(|stem| matching_pair(&names, stem)) => Some(Draft::Pair),
        _ => None,
    }
}

#[test]
fn t3_recognizes_both_kinds_of_attachment_and_checks_the_stem() {
    let controls = [
        "Remove AppShot-example.png",
        "File attachment, AppShot-example.md, 1 KB",
        "Remove AppShot-example.md",
        "AppShot-unrelated.md",
    ];
    let mut names = controls
        .into_iter()
        .filter_map(attachment)
        .map(String::from)
        .collect();
    assert!(matching_pair(&names, "AppShot-example"));
    assert!(!matching_pair(&names, "AppShot-another"));
    names.remove("AppShot-example.md");
    assert!(!matching_pair(&names, "AppShot-example"));
    names.insert("AppShot-other.md".into());
    assert!(!matching_pair(&names, "AppShot-example"));
    names.insert("AppShot-example.md".into());
    assert!(!matching_pair(&names, "AppShot-example"));
    assert_eq!(
        attachment("File attachment, draft, notes.md, 203 B"),
        Some("draft, notes.md")
    );
}
