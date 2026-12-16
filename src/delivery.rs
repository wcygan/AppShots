//! Deliver to a recognized desktop composer. Never send Return or retry a paste.
use crate::{
    ax::{self, Element},
    focus::Client,
};
use appshots::destination::Destination;
use objc2::rc::autoreleasepool;
use objc2_app_kit::{NSPasteboard, NSRunningApplication, NSWorkspace};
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

/// Start binding the recipient at shortcut-down, independently of the source.
/// AX objects stay on one worker. Dropping the ticket cancels any pending paste.
pub struct Ticket {
    pub destination: Destination,
    version: mpsc::Sender<isize>,
    result: Receiver<Outcome>,
}

impl Ticket {
    pub fn prepare(client: Client) -> Self {
        let destination = client.destination;
        let (version, approval) = mpsc::channel();
        let (done, result) = mpsc::channel();
        thread::spawn(move || {
            autoreleasepool(|_| {
                let recipient = Recipient::resolve(&client);
                if let Ok(version) = approval.recv() {
                    let outcome = recipient.and_then(|r| r.deliver(&client, version));
                    client.finished();
                    let _ = done.send(outcome);
                }
            })
        });
        Self {
            destination,
            version,
            result,
        }
    }

    pub fn paste(self, version: isize) -> Receiver<Outcome> {
        let _ = self.version.send(version);
        self.result
    }
}

const UNAVAILABLE: &str = "Copied · Last assistant unavailable or ambiguous · Paste manually";
const MOVED: &str = "Copied · Chat changed · Paste manually";

fn unique_instance(client: &Client) -> bool {
    let Some(bundle) = client.destination.bundle() else {
        return false;
    };
    let instances =
        NSRunningApplication::runningApplicationsWithBundleIdentifier(&NSString::from_str(bundle));
    !client.app.isTerminated()
        && instances.len() == 1
        && instances.firstObject().as_deref() == Some(&*client.app)
}

struct Recipient {
    app: Element,
    window: Element,
    editor: Element,
    title: Option<String>,
    document: Option<String>,
    page: Option<String>,
}

fn current_window(app: &Element) -> Option<Element> {
    app.element("AXFocusedWindow")
        .or_else(|| app.element("AXMainWindow"))
}

impl Recipient {
    fn resolve(client: &Client) -> Result<Self, &'static str> {
        if !ax::trusted(false) {
            return Err(ACCESS);
        }
        if !unique_instance(client) {
            return Err(UNAVAILABLE);
        }
        let app = Element::application(client.pid()).ok_or(NO_EDITOR)?;
        app.enable("AXManualAccessibility");
        let window = current_window(&app).ok_or(UNAVAILABLE)?;
        let title = window.string("AXTitle");
        let document = window.document("AXDocument");
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            if let Some(editor) = find_editor(client.destination, &app, &window, deadline) {
                let page = page_url(&editor);
                return Ok(Self {
                    page,
                    app,
                    window,
                    editor,
                    title,
                    document,
                });
            }
            if Instant::now() >= deadline {
                return Err(NO_EDITOR);
            }
            thread::sleep(Duration::from_millis(80));
        }
    }

    fn unchanged(&self, destination: Destination) -> bool {
        self.window.string("AXTitle") == self.title
            && self.window.document("AXDocument") == self.document
            && self.editor.element("AXWindow").as_ref() == Some(&self.window)
            && is_editor(destination, &self.editor)
            && page_url(&self.editor) == self.page
    }

    fn deliver(self, client: &Client, version: isize) -> Outcome {
        let destination = client.destination;
        let pid = client.pid();
        if !unique_instance(client) {
            return Err(UNAVAILABLE);
        }
        if current_window(&self.app).as_ref() != Some(&self.window) || !self.unchanged(destination)
        {
            return Err(MOVED);
        }
        if NSPasteboard::generalPasteboard().changeCount() != version {
            return Err(CHANGED);
        }
        client.activate();
        let deadline = Instant::now() + Duration::from_secs(4);
        while frontmost(destination) != Some(pid) {
            if Instant::now() >= deadline || client.app.isTerminated() {
                return Err("Copied · Couldn’t activate client");
            }
            thread::sleep(Duration::from_millis(35));
        }
        let Self {
            ref app,
            ref window,
            ref editor,
            ..
        } = self;
        if app.element("AXFocusedWindow").as_ref() != Some(window) || !self.unchanged(destination) {
            return Err(MOVED);
        }
        if app.element("AXFocusedUIElement").as_ref() != Some(editor) {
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
                || app.element("AXFocusedWindow").as_ref() != Some(window)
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
            if app.element("AXFocusedUIElement").as_ref() == Some(editor) {
                break;
            }
        }
        let paste_item = paste_menu_item(app);
        if Instant::now() >= deadline
            || frontmost(destination) != Some(pid)
            || app.element("AXFocusedWindow").as_ref() != Some(window)
            || app.element("AXFocusedUIElement").as_ref() != Some(editor)
            || editor.flag("AXFocused") != Some(true)
            || !unique_instance(client)
            || !self.unchanged(destination)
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
}

fn frontmost(destination: Destination) -> Option<i32> {
    let app = NSWorkspace::sharedWorkspace().frontmostApplication()?;
    (app.bundleIdentifier()?.to_string() == destination.bundle()?).then(|| app.processIdentifier())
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
    let mut candidate = None;
    for _ in 0..1500 {
        if Instant::now() >= deadline {
            break;
        }
        let Some(node) = stack.pop() else {
            return candidate;
        };
        match node.string("AXRole").as_deref() {
            Some("AXTextArea" | "AXTextField" | "AXComboBox") => {
                if is_editor(destination, &node) {
                    if candidate.is_some() {
                        return None;
                    }
                    candidate = Some(node);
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
        Destination::OtherApps | Destination::Terminal => false,
    }
}

// Electron may reuse one native window and editor across conversations.
fn page_url(editor: &Element) -> Option<String> {
    let mut parent = editor.element("AXParent");
    for _ in 0..40 {
        let node = parent?;
        if node.string("AXRole").as_deref() == Some("AXWebArea") {
            return node.document("AXURL");
        }
        parent = node.element("AXParent");
    }
    None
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
    let focus = crate::focus::Focus::new();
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
            } else if let Some(client) = focus.client(app) {
                match Recipient::resolve(&client) {
                    Ok(recipient) if recipient.unchanged(dest) => "composer found",
                    Ok(_) => "composer changed",
                    Err(UNAVAILABLE) => "no unique window",
                    Err(_) => "open a chat or check selector",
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
