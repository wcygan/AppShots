//! Deliver to a recognized desktop composer. Never send Return or retry a paste.
use crate::ax::{self, Element};
use appshots::destination::Destination;
use objc2::rc::autoreleasepool;
use objc2_app_kit::{
    NSApplicationActivationOptions, NSPasteboard, NSRunningApplication, NSWorkspace,
};
use objc2_core_graphics::{CGEvent, CGEventFlags, CGEventSource, CGEventSourceStateID};
use objc2_foundation::NSString;
use std::{
    sync::mpsc::{self, Receiver},
    thread,
    time::{Duration, Instant},
};

pub type Outcome = Result<(), &'static str>;
const NO_EDITOR: &str = "Copied · Open a chat and press ⌘V";
const LOST_FOCUS: &str = "Copied · Focus changed, paste skipped";
const CHANGED: &str = "Clipboard changed · Paste skipped";
const ACCESS: &str = "Copied · Allow AppShots in Accessibility, then retry";

pub fn start(destination: Destination, version: isize) -> Result<Receiver<Outcome>, &'static str> {
    if !ax::trusted(false) {
        return Err(ACCESS);
    }
    let bundle = &NSString::from_str(destination.bundle().ok_or(NO_EDITOR)?);
    let workspace = NSWorkspace::sharedWorkspace();
    let running = NSRunningApplication::runningApplicationsWithBundleIdentifier(bundle);
    if running.len() > 1 {
        return Err("Copied · Multiple client instances, paste manually");
    }
    let pid = running.firstObject().map(|app| app.processIdentifier());
    let timeout = if let Some(app) = running.firstObject() {
        if app.isHidden() {
            app.unhide();
        }
        if !app.isActive() {
            app.activateWithOptions(NSApplicationActivationOptions::empty());
        }
        Duration::from_secs(4)
    } else {
        let url = workspace
            .URLForApplicationWithBundleIdentifier(bundle)
            .ok_or("Copied · Client isn’t installed")?;
        if !workspace.openURL(&url) {
            return Err("Copied · Couldn’t open client");
        }
        Duration::from_secs(10)
    };
    let (sender, receiver) = mpsc::channel();
    // AX calls are synchronous IPC. Keep AppKit's main run loop responsive.
    thread::spawn(move || {
        autoreleasepool(|_| {
            let _ = sender.send(deliver(destination, pid, version, Instant::now() + timeout));
        })
    });
    Ok(receiver)
}

fn frontmost(destination: Destination) -> Option<i32> {
    let app = NSWorkspace::sharedWorkspace().frontmostApplication()?;
    (app.bundleIdentifier()?.to_string() == destination.bundle()?).then(|| app.processIdentifier())
}

fn deliver(
    destination: Destination,
    expected: Option<i32>,
    version: isize,
    deadline: Instant,
) -> Outcome {
    let pid = loop {
        if let Some(pid) = frontmost(destination) {
            if expected.is_some_and(|p| p != pid) {
                return Err(LOST_FOCUS);
            }
            break pid;
        }
        if Instant::now() >= deadline {
            return Err("Copied · Couldn’t activate client");
        }
        thread::sleep(Duration::from_millis(35));
    };
    let app = Element::application(pid).ok_or(NO_EDITOR)?;
    // Electron may defer building its web accessibility tree until requested.
    app.enable("AXManualAccessibility");
    let (window, editor) = loop {
        if Instant::now() >= deadline {
            return Err(NO_EDITOR);
        }
        if frontmost(destination) != Some(pid) {
            return Err(LOST_FOCUS);
        }
        if let Some(window) = app.element("AXFocusedWindow")
            && let Some(editor) = find_editor(destination, &app, &window, deadline)
        {
            break (window, editor);
        }
        thread::sleep(Duration::from_millis(90));
    };
    if Instant::now() >= deadline
        || frontmost(destination) != Some(pid)
        || app.element("AXFocusedWindow").as_ref() != Some(&window)
    {
        return Err(LOST_FOCUS);
    }
    if app.element("AXFocusedUIElement").as_ref() != Some(&editor) {
        editor.enable("AXFocused");
    }
    // Let Chromium finish the focus transition and the user release the chord.
    // If the field never gains focus, leave the clipboard available for manual paste.
    let until = deadline.min(Instant::now() + Duration::from_secs(2));
    loop {
        thread::sleep(Duration::from_millis(35));
        if Instant::now() >= until {
            return Err(NO_EDITOR);
        }
        if frontmost(destination) != Some(pid)
            || app.element("AXFocusedWindow").as_ref() != Some(&window)
        {
            return Err(LOST_FOCUS);
        }
        if NSPasteboard::generalPasteboard().changeCount() != version {
            return Err(CHANGED);
        }
        let flags = CGEventSource::flags_state(CGEventSourceStateID::CombinedSessionState);
        if !modifiers_clear(flags) {
            continue;
        }
        if app.element("AXFocusedUIElement").as_ref() == Some(&editor) {
            break;
        }
    }
    let paste_item = paste_menu_item(&app);
    if Instant::now() >= deadline
        || frontmost(destination) != Some(pid)
        || app.element("AXFocusedWindow").as_ref() != Some(&window)
        || app.element("AXFocusedUIElement").as_ref() != Some(&editor)
        || editor.flag("AXFocused") != Some(true)
        || !is_editor(destination, &editor)
    {
        return Err(LOST_FOCUS);
    }
    if NSPasteboard::generalPasteboard().changeCount() != version {
        return Err(CHANGED);
    }
    if let Some(item) = paste_item {
        return item
            .press()
            .then_some(())
            .ok_or("Copied · Paste request failed");
    }
    paste(pid)
}

// Prefer Electron's native Paste action. Use the process-directed shortcut
// only if the standard menu isn't exposed, never after attempting AXPress.
fn paste_menu_item(app: &Element) -> Option<Element> {
    let edit = app
        .element("AXMenuBar")?
        .children()
        .find(|node| node.string("AXTitle").as_deref() == Some("Edit"))?;
    let menu = edit.children().next()?;
    menu.children().find(|node| {
        node.string("AXTitle").as_deref() == Some("Paste")
            && node.string("AXRole").as_deref() == Some("AXMenuItem")
            && node.flag("AXEnabled") != Some(false)
    })
}

fn modifiers_clear(flags: CGEventFlags) -> bool {
    !flags.intersects(
        CGEventFlags::MaskCommand
            | CGEventFlags::MaskShift
            | CGEventFlags::MaskAlternate
            | CGEventFlags::MaskControl,
    )
}

fn find_editor(
    destination: Destination,
    app: &Element,
    window: &Element,
    deadline: Instant,
) -> Option<Element> {
    if let Some(focused) = app.element("AXFocusedUIElement")
        && is_editor(destination, &focused)
        && focused.element("AXWindow").as_ref() == Some(window)
    {
        return Some(focused);
    }
    // Most composers follow the transcript in the DOM. Search from the end
    // and avoid walking text, terminal content, and other unrelated leaves.
    let mut stack: Vec<_> = window.children().collect();
    for _ in 0..1500 {
        if Instant::now() >= deadline {
            break;
        }
        let node = stack.pop()?;
        match node.string("AXRole").as_deref() {
            Some("AXTextArea" | "AXTextField" | "AXComboBox") => {
                if is_editor(destination, &node) {
                    return Some(node);
                }
            }
            Some("AXStaticText" | "AXButton" | "AXImage" | "AXLink" | "AXMenuBar") => {}
            _ => stack.extend(node.children()),
        }
    }
    None
}

fn is_editor(destination: Destination, node: &Element) -> bool {
    if node.flag("AXEnabled") == Some(false)
        || node.flag("AXProtectedContent") == Some(true)
        || node.string("AXSubrole").as_deref() == Some("AXSecureTextField")
    {
        return false;
    }
    let role = node.string("AXRole");
    if !matches!(
        role.as_deref(),
        Some("AXTextArea" | "AXTextField" | "AXComboBox")
    ) {
        return false;
    }
    let placeholder = || node.string("AXPlaceholderValue").unwrap_or_default();
    match destination {
        Destination::T3Code => {
            node.has_class("composer-tiptap")
                || placeholder() == "Ask anything. @ files, $ skills, / commands"
        }
        Destination::Codex => {
            node.has_class("ProseMirror")
                && node.element("AXParent").is_some_and(|parent| {
                    parent.matches_class(|class| {
                        class.starts_with("ComposerLayoutBody-") || class == "composer-parent"
                    })
                })
        }
        Destination::Claude => {
            node.has_class("ProseMirror")
                && node.has_class("tiptap")
                && (matches!(
                    placeholder().as_str(),
                    "Describe a task or ask a question"
                        | "Type / for commands"
                        | "Reply to Claude..."
                        | "How can I help you today?"
                ) || has_ancestor(node, |class| class.contains("--cmp-leading")))
        }
        Destination::Antigravity => {
            role.as_deref() == Some("AXTextArea")
                && has_ancestor(node, |class| class == "surface-composer-card")
        }
        _ => false,
    }
}

fn has_ancestor(node: &Element, predicate: impl Fn(&str) -> bool) -> bool {
    let mut parent = node.element("AXParent");
    for _ in 0..5 {
        let Some(p) = parent else { return false };
        if p.matches_class(&predicate) {
            return true;
        }
        parent = p.element("AXParent");
    }
    false
}

fn paste(pid: i32) -> Outcome {
    // kVK_ANSI_V. Create both events before posting either one. Target the
    // verified process directly so the keystroke cannot spill into another app.
    let key = |down| {
        CGEvent::new_keyboard_event(None, 0x09, down)
            .ok_or("Copied · Couldn’t generate paste shortcut")
    };
    let events = [key(true)?, key(false)?];
    for event in events {
        CGEvent::set_flags(Some(&event), CGEventFlags::MaskCommand);
        CGEvent::post_to_pid(pid, Some(&event));
    }
    Ok(())
}

#[test]
fn waits_for_command_and_other_shortcut_modifiers() {
    for flag in [
        CGEventFlags::MaskCommand,
        CGEventFlags::MaskShift,
        CGEventFlags::MaskAlternate,
        CGEventFlags::MaskControl,
    ] {
        assert!(!modifiers_clear(flag));
    }
    assert!(modifiers_clear(CGEventFlags::empty()));
}

/// Explicit local diagnostic. Never activate a client, inspect draft values,
/// modify focus, or touch the pasteboard. Reuse the real delivery selectors.
pub fn check_clients() {
    use objc2_foundation::{NSBundle, ns_string};
    for dest in Destination::ALL {
        let Some(bundle) = dest.bundle() else {
            continue;
        };
        let id = NSString::from_str(bundle);
        let running = NSRunningApplication::runningApplicationsWithBundleIdentifier(&id);
        let app = running.firstObject();
        let url = app
            .as_ref()
            .and_then(|a| a.bundleURL())
            .or_else(|| NSWorkspace::sharedWorkspace().URLForApplicationWithBundleIdentifier(&id));
        let version = url
            .as_deref()
            .and_then(NSBundle::bundleWithURL)
            .and_then(|b| b.objectForInfoDictionaryKey(ns_string!("CFBundleShortVersionString")))
            .and_then(|v| v.downcast::<NSString>().ok())
            .map(|v| v.to_string())
            .unwrap_or_else(|| "-".into());
        let status = if running.len() > 1 {
            "multiple instances"
        } else if let Some(app) = app {
            if !ax::trusted(false) {
                "Accessibility missing"
            } else if let Some(root) = Element::application(app.processIdentifier()) {
                root.enable("AXManualAccessibility");
                let deadline = Instant::now() + Duration::from_secs(2);
                loop {
                    if let Some(window) = root
                        .element("AXFocusedWindow")
                        .or_else(|| root.element("AXMainWindow"))
                        && find_editor(dest, &root, &window, deadline).is_some()
                    {
                        break "composer found";
                    }
                    if Instant::now() >= deadline {
                        break "open a chat or check selector";
                    }
                    thread::sleep(Duration::from_millis(100));
                }
            } else {
                "client unavailable"
            }
        } else if url.is_some() {
            "not running"
        } else {
            "not installed"
        };
        let format = if dest.uses_paths(true) {
            "local paths"
        } else {
            "file URLs"
        };
        println!("{} | {} | {} | {}", dest.name(), version, format, status);
    }
}
