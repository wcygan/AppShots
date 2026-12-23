//! Deliver to a recognized desktop composer. Never send Return or retry a paste.
use crate::{
    ax::{self, Element, FieldSearch},
    focus::Client,
};
use appshots::{clipboard::PasteboardWrite, destination::Destination};
use objc2::rc::autoreleasepool;
use objc2_app_kit::{NSPasteboard, NSRunningApplication, NSWorkspace};
use objc2_core_graphics::{
    CGEvent, CGEventFlags, CGEventSource, CGEventSourceStateID, CGEventType,
};
use objc2_foundation::NSString;
use std::{
    sync::mpsc::{self, Receiver},
    thread,
    time::{Duration, Instant},
};

pub type Outcome = Result<(), &'static str>;
const NO_EDITOR: &str = "Copied · Open a chat and press ⌘V";
const LOADING: &str = "Copied · Assistant still loading · Press ⌘V there";
const LOST_FOCUS: &str = "Copied · Focus changed, paste skipped";
const CHANGED: &str = "Clipboard changed · Paste skipped";
const ACCESS: &str = "Copied · Allow AppShots in Accessibility, then retry";
const HELD: &str = "Copied · Release the shortcut, then press ⌘V";
const DISABLED: &str = "Copied · Paste unavailable in this chat";
const INTERRUPTED: &str = "Copied · New input, paste skipped";

/// Remember input at the clipboard write, even if the recipient worker
/// is still resolving the composer when the user starts typing.
pub(super) struct PendingPaste {
    pub(super) write: PasteboardWrite,
    activity: [u32; 4],
}

impl PendingPaste {
    pub(super) fn new(write: PasteboardWrite) -> Self {
        Self {
            write,
            activity: input_counts(),
        }
    }

    fn check(&self, board: &NSPasteboard) -> Outcome {
        if !self.write.is_current(board) {
            return Err(CHANGED);
        }
        if input_counts() != self.activity {
            return Err(INTERRUPTED);
        }
        Ok(())
    }
}

/// Start binding the recipient at shortcut-down, independently of the source.
/// AX objects stay on one worker. Dropping the ticket cancels any pending paste.
pub struct Ticket {
    pub destination: Destination,
    approval: mpsc::Sender<PendingPaste>,
    result: Receiver<Outcome>,
}

impl Ticket {
    pub fn prepare(client: Client) -> Self {
        let destination = client.destination;
        let (approval, pending) = mpsc::channel();
        let (done, result) = mpsc::channel();
        thread::spawn(move || {
            autoreleasepool(|_| {
                let recipient = Recipient::resolve(&client);
                if let Ok(paste) = pending.recv() {
                    let outcome = recipient.and_then(|r| r.deliver(&client, &paste, || Ok(())));
                    client.finished();
                    let _ = done.send(outcome);
                }
            })
        });
        Self {
            destination,
            approval,
            result,
        }
    }

    pub fn paste(self, write: PasteboardWrite) -> Receiver<Outcome> {
        let _ = self.approval.send(PendingPaste::new(write));
        self.result
    }
}

const UNAVAILABLE: &str = "Copied · Last assistant unavailable or ambiguous · Paste manually";
const MOVED: &str = "Copied · Chat changed · Paste manually";
const AMBIGUOUS: &str = "Copied · Multiple composers · Focus one and paste manually";
const INCOMPLETE: &str = "Copied · Couldn’t verify the composer · Paste manually";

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

pub(super) struct Recipient {
    app: Element,
    window: Element,
    pub(super) editor: Element,
    pub(super) title: Option<String>,
    document: Option<String>,
    identity: EditorIdentity,
}

// A web view can reuse an editor across conversations. Keep the actual web
// area as well as its URL, and require an unprotected path to this window.
#[derive(PartialEq)]
struct EditorIdentity {
    role: String,
    page: Option<Element>,
    url: Option<String>,
}

fn identity(
    destination: Destination,
    editor: &Element,
    window: &Element,
    deadline: Instant,
) -> Option<EditorIdentity> {
    if editor.element("AXWindow").as_ref() != Some(window) {
        return None;
    }
    let path = editor.path_to(window, deadline)?;
    if path.disabled {
        return None;
    }
    let url = path.page.as_ref().and_then(|p| p.document("AXURL"));
    if destination == Destination::GitHubCopilot && !copilot_page(path.in_main, url.as_deref()) {
        return None;
    }
    (!editor.unresponsive() && Instant::now() < deadline).then_some(EditorIdentity {
        role: path.role,
        page: path.page,
        url,
    })
}

// Copilot hosts its own UI in Tauri. Never target a repository preview,
// sign-in page or embedded browser just because it contains a message box.
fn copilot_page(in_main: bool, url: Option<&str>) -> bool {
    in_main && url.is_some_and(|url| url.starts_with("tauri://localhost/"))
}

fn current_window(app: &Element) -> Option<Element> {
    app.element("AXFocusedWindow")
        .or_else(|| app.element("AXMainWindow"))
}

// Every assistant draws its chat in a web view. While Electron is still
// building the Accessibility tree, the window has no web area, or just an
// empty helper frame.
fn page_loaded(window: &Element, deadline: Instant) -> bool {
    let mut stack = vec![window.clone()];
    for _ in 0..200 {
        let Some(node) = stack.pop() else { break };
        if Instant::now() >= deadline {
            break;
        }
        if node.string("AXRole").as_deref() == Some("AXWebArea") {
            if node.children().next().is_some() {
                return true;
            }
        } else {
            stack.extend(node.children().take(64));
        }
    }
    false
}

// Check immediately. Only back off while AppKit or the receiving app
// still has a transition in flight.
fn poll_delay(delay: &mut Duration, deadline: Instant, limit_ms: u64) {
    thread::sleep((*delay).min(deadline.saturating_duration_since(Instant::now())));
    *delay = (*delay * 2).min(Duration::from_millis(limit_ms));
}

impl Recipient {
    pub(super) fn resolve(client: &Client) -> Result<Self, &'static str> {
        if !ax::trusted(false) {
            return Err(ACCESS);
        }
        if !unique_instance(client) {
            return Err(UNAVAILABLE);
        }
        let deadline = Instant::now() + Duration::from_secs(4);
        let app = Element::application(client.pid()).ok_or(NO_EDITOR)?;
        app.enable("AXManualAccessibility");
        let window = current_window(&app).ok_or(UNAVAILABLE)?;
        let title = window.string("AXTitle");
        let document = window.document("AXDocument");
        // One search of a loaded page. A composer that appears after
        // a completed, empty search could belong to a newly opened chat.
        // Until the page itself is exposed, there was nothing to search.
        let mut delay = Duration::from_millis(16);
        let editor = loop {
            let loaded = page_loaded(&window, deadline);
            if let Some(editor) = find_editor(client.destination, &app, &window, deadline)? {
                break editor;
            }
            if loaded {
                return Err(NO_EDITOR);
            }
            poll_delay(&mut delay, deadline, 128);
            if Instant::now() >= deadline {
                return Err(LOADING);
            }
            if current_window(&app).as_ref() != Some(&window) {
                return Err(MOVED);
            }
        };
        let identity =
            identity(client.destination, &editor, &window, deadline).ok_or(INCOMPLETE)?;
        Ok(Self {
            identity,
            app,
            window,
            editor,
            title,
            document,
        })
    }

    fn unchanged(&self, destination: Destination, deadline: Instant) -> bool {
        self.window.string("AXTitle") == self.title
            && self.window.document("AXDocument") == self.document
            && is_editor(destination, &self.editor)
            && identity(destination, &self.editor, &self.window, deadline).as_ref()
                == Some(&self.identity)
    }

    pub(super) fn deliver(
        &self,
        client: &Client,
        pending: &PendingPaste,
        check_draft: impl FnOnce() -> Outcome,
    ) -> Outcome {
        let destination = client.destination;
        let pid = client.pid();
        let deadline = Instant::now() + Duration::from_secs(4);
        let board = NSPasteboard::generalPasteboard();
        pending.check(&board)?;
        if !unique_instance(client) {
            return Err(UNAVAILABLE);
        }
        // Discover changes during preview before bringing another app to
        // the front. Activation itself can change focus, so check again
        // before setting focus on a previously unfocused composer below.
        if current_window(&self.app).as_ref() != Some(&self.window)
            || !self.unchanged(destination, deadline)
            || find_editor(destination, &self.app, &self.window, deadline)?.as_ref()
                != Some(&self.editor)
        {
            return Err(MOVED);
        }
        pending.check(&board)?;
        client.activate();
        let mut delay = Duration::from_millis(4);
        while frontmost(destination) != Some(pid) {
            if Instant::now() >= deadline || client.app.isTerminated() {
                return Err("Copied · Couldn’t activate client");
            }
            pending.check(&board)?;
            poll_delay(&mut delay, deadline, 32);
        }
        let Self {
            app,
            window,
            editor,
            ..
        } = self;
        if app.element("AXFocusedWindow").as_ref() != Some(window)
            || !self.unchanged(destination, deadline)
        {
            return Err(MOVED);
        }
        if app.element("AXFocusedUIElement").as_ref() != Some(editor) {
            // A second composer may have appeared or gained focus during
            // preview. Never make our earlier choice win by forcing focus.
            if find_editor(destination, app, window, deadline)?.as_ref() != Some(editor)
                || app.unresponsive()
                || frontmost(destination) != Some(pid)
                || app.element("AXFocusedWindow").as_ref() != Some(window)
            {
                return Err(MOVED);
            }
            pending.check(&board)?;
            editor.enable("AXFocused");
        }
        // Let Chromium finish the focus transition and the user release the chord.
        // If the field never gains focus, leave the clipboard available for manual paste.
        let until = deadline.min(Instant::now() + Duration::from_secs(2));
        let mut delay = Duration::from_millis(4);
        let mut had_focus = false;
        loop {
            if Instant::now() >= until {
                return Err(if released() { LOST_FOCUS } else { HELD });
            }
            if frontmost(destination) != Some(pid)
                || app.element("AXFocusedWindow").as_ref() != Some(window)
            {
                return Err(LOST_FOCUS);
            }
            pending.check(&board)?;
            if app.element("AXFocusedUIElement").as_ref() == Some(editor)
                && editor.flag("AXFocused") == Some(true)
            {
                if released() {
                    break;
                }
                had_focus = true;
            } else if had_focus {
                return Err(LOST_FOCUS);
            }
            poll_delay(&mut delay, until, 32);
        }
        let paste_item = paste_menu_item(app, deadline);
        if let Some(item) = &paste_item {
            // AppKit can take a second to validate Paste after activation.
            // Wait only on a disabled command, without changing focus.
            let until = deadline.min(Instant::now() + Duration::from_millis(1150));
            let mut delay = Duration::from_millis(4);
            loop {
                let enabled = item.flag("AXEnabled").ok_or(DISABLED)?;
                if item.unresponsive() || Instant::now() >= until {
                    return Err(DISABLED);
                }
                if enabled {
                    break;
                }
                pending.check(&board)?;
                if frontmost(destination) != Some(pid)
                    || app.element("AXFocusedWindow").as_ref() != Some(window)
                    || app.element("AXFocusedUIElement").as_ref() != Some(editor)
                    || !released()
                {
                    return Err(LOST_FOCUS);
                }
                poll_delay(&mut delay, until, 32);
            }
        }
        if !self.unchanged(destination, deadline) {
            return Err(LOST_FOCUS);
        }
        // Only an opt-in diagnostic needs to inspect an empty draft.
        // Always check focus and clipboard ownership again after this.
        check_draft()?;
        if Instant::now() >= deadline {
            return Err(LOST_FOCUS);
        }
        let snapshot = appshots_core::delivery::DeliverySnapshot {
            destination,
            target_pid: pid,
            expected_clipboard_version: pending.write.version(),
            current_clipboard_version: board.changeCount(),
            initial_input_counts: pending.activity,
            current_input_counts: input_counts(),
            unique_instance: unique_instance(client),
            frontmost_matches: frontmost(destination) == Some(pid),
            window_matches: app.element("AXFocusedWindow").as_ref() == Some(window),
            editor_focused: app.element("AXFocusedUIElement").as_ref() == Some(editor)
                && editor.flag("AXFocused") == Some(true),
            identity_unchanged: self.unchanged(destination, deadline),
            composer_matches: 1,
            has_protected_ancestor: false,
            modifiers_released: released(),
            paste_menu_enabled: paste_item
                .as_ref()
                .map(|item| item.flag("AXEnabled") == Some(true)),
            preview_required: false,
            preview_approved: true,
        };
        let (_next_state, decision) = appshots_core::delivery::decide_paste(
            appshots_core::delivery::DeliveryState::ReadyToPaste,
            &snapshot,
        );
        match decision {
            Ok(appshots_core::effect::Effect::RequestPaste {
                target_pid,
                use_menu_press,
            }) => {
                if use_menu_press && let Some(item) = paste_item {
                    item.press()
                        .then_some(())
                        .ok_or("Copied · Paste request failed")
                } else {
                    paste(target_pid)
                }
            }
            Ok(_) => Err(LOST_FOCUS),
            Err(appshots_core::delivery::DeliveryError::ClipboardChanged) => Err(CHANGED),
            Err(appshots_core::delivery::DeliveryError::UserInputDetected) => Err(INTERRUPTED),
            Err(appshots_core::delivery::DeliveryError::PasteMenuDisabled) => Err(DISABLED),
            Err(appshots_core::delivery::DeliveryError::ModifiersHeld) => Err(HELD),
            Err(_) => Err(LOST_FOCUS),
        }
    }
}

fn frontmost(destination: Destination) -> Option<i32> {
    let app = NSWorkspace::sharedWorkspace().frontmostApplication()?;
    (app.bundleIdentifier()?.to_string() == destination.bundle()?).then(|| app.processIdentifier())
}

// Prefer Electron's native Paste action. Use the process-directed shortcut
// only if the standard menu isn't exposed, never after attempting AXPress.
fn paste_menu_item(app: &Element, deadline: Instant) -> Option<Element> {
    let bar = app.element("AXMenuBar")?;
    let menus = || {
        bar.children()
            .take(64)
            .take_while(|_| Instant::now() < deadline)
    };
    if let Some(edit) = menus().find(|node| node.string("AXTitle").as_deref() == Some("Edit"))
        && let Some(menu) = edit.children().next()
        && let Some(item) = menu
            .children()
            .take(256)
            .take_while(|_| Instant::now() < deadline)
            .find(|node| {
                node.string("AXTitle").as_deref() == Some("Paste")
                    && node.string("AXRole").as_deref() == Some("AXMenuItem")
            })
    {
        return Some(item);
    }
    // The standard AppKit selector is also exposed in translated menus.
    // Inspect only top-level command identifiers, never recent documents
    // or submenus. A key equivalent alone cannot identify an action.
    menus()
        .filter_map(|node| node.children().next())
        .flat_map(|menu| menu.children())
        .take(256)
        .take_while(|_| Instant::now() < deadline)
        .find(|node| {
            node.string("AXIdentifier").as_deref() == Some("paste:")
                && node.string("AXRole").as_deref() == Some("AXMenuItem")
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

fn released() -> bool {
    modifiers_clear(CGEventSource::flags_state(
        CGEventSourceStateID::CombinedSessionState,
    ))
}

// A user may type or paste manually while the menu is validating. Compare
// session counters only. Modifier releases and pointer motion are expected.
fn input_counts() -> [u32; 4] {
    [
        CGEventType::KeyDown,
        CGEventType::LeftMouseDown,
        CGEventType::RightMouseDown,
        CGEventType::OtherMouseDown,
    ]
    .map(|kind| {
        CGEventSource::counter_for_event_type(CGEventSourceStateID::CombinedSessionState, kind)
    })
}

// Keeping a partial candidate on overflow would mistake "only one seen"
// for "only one in the window". Bound pending children as well as visits.
pub(crate) fn enqueue<T>(
    stack: &mut Vec<T>,
    children: Option<impl ExactSizeIterator<Item = Option<T>>>,
    remaining: usize,
) -> Outcome {
    let entries = children.ok_or(INCOMPLETE)?;
    if entries.len() > remaining.saturating_sub(stack.len()) {
        return Err(INCOMPLETE);
    }
    for entry in entries {
        stack.push(entry.ok_or(INCOMPLETE)?);
    }
    Ok(())
}

fn record_composer<T: PartialEq>(candidate: &mut Option<T>, node: T) -> Outcome {
    match candidate {
        None => {
            *candidate = Some(node);
            Ok(())
        }
        Some(existing) if existing == &node => Ok(()),
        Some(_) => Err(AMBIGUOUS),
    }
}

fn find_editor(
    destination: Destination,
    app: &Element,
    window: &Element,
    deadline: Instant,
) -> Result<Option<Element>, &'static str> {
    if let Some(focused) = app.element("AXFocusedUIElement")
        && is_editor(destination, &focused)
        && focused.element("AXWindow").as_ref() == Some(window)
    {
        return Ok(Some(focused));
    }
    // Query each AXWebArea directly for text controls instead of walking long
    // read-only transcripts. Fall back to the bounded tree walk only when the
    // web view does not implement AXUIElementsForSearchPredicate.
    let mut remaining = 1500;
    let mut stack = Vec::new();
    enqueue(&mut stack, window.child_entries(), remaining)?;
    let mut candidate = None;
    while let Some(node) = stack.pop() {
        if Instant::now() >= deadline {
            return Err(INCOMPLETE);
        }
        remaining -= 1;
        let role = node.string("AXRole").ok_or(INCOMPLETE)?;
        match role.as_str() {
            "AXTextArea" | "AXTextField" | "AXComboBox" => {
                if matches_composer(destination, &node, &role) {
                    record_composer(&mut candidate, node)?;
                }
            }
            "AXWebArea" => match node.web_text_fields(256) {
                FieldSearch::Complete(fields) => {
                    for field in fields {
                        if Instant::now() >= deadline {
                            return Err(INCOMPLETE);
                        }
                        let role = field.string("AXRole").ok_or(INCOMPLETE)?;
                        if matches!(role.as_str(), "AXTextArea" | "AXTextField" | "AXComboBox")
                            && matches_composer(destination, &field, &role)
                        {
                            record_composer(&mut candidate, field)?;
                        }
                    }
                }
                FieldSearch::Unsupported => enqueue(&mut stack, node.child_entries(), remaining)?,
                FieldSearch::Incomplete => return Err(INCOMPLETE),
            },
            "AXStaticText" | "AXButton" | "AXImage" | "AXLink" | "AXMenuBar" => {}
            _ => enqueue(&mut stack, node.child_entries(), remaining)?,
        }
    }
    if app.unresponsive() {
        return Err(INCOMPLETE);
    }
    Ok(candidate)
}

fn is_editor(destination: Destination, node: &Element) -> bool {
    node.string("AXRole").is_some_and(|role| {
        matches!(role.as_str(), "AXTextArea" | "AXTextField" | "AXComboBox")
            && matches_composer(destination, node, &role)
    })
}

fn matches_composer(destination: Destination, node: &Element, role: &str) -> bool {
    if node.flag("AXEnabled") == Some(false) {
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
            role == "AXTextArea" && has_ancestor(node, |class| class == "surface-composer-card")
        }
        Destination::GitHubCopilot => {
            // The Send button changes to Stop during a turn. Both new and
            // existing chats keep the context picker beside the message box.
            role == "AXTextArea"
                && node.string("AXTitle").as_deref() == Some("Message")
                && node.element("AXParent").is_some_and(|parent| {
                    parent.children().take(32).any(|item| {
                        item.string("AXRole").as_deref() == Some("AXPopUpButton")
                            && item
                                .string("AXTitle")
                                .is_some_and(|s| s.starts_with("Add context"))
                    })
                })
        }
        Destination::OtherApps | Destination::Terminal => false,
    }
}

#[test]
fn copilot_requires_its_own_main_web_view() {
    assert!(copilot_page(true, Some("tauri://localhost/")));
    assert!(copilot_page(true, Some("tauri://localhost/session/one")));
    assert!(!copilot_page(false, Some("tauri://localhost/")));
    for url in [
        None,
        Some("https://localhost/"),
        Some("tauri://localhost.example/"),
    ] {
        assert!(!copilot_page(true, url));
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

#[test]
fn an_incomplete_search_never_counts_as_unique() {
    let mut stack = vec![1, 2];
    let mut append = |entries: Option<&[Option<u8>]>, limit| {
        enqueue(
            &mut stack,
            entries.map(|items| items.iter().copied()),
            limit,
        )
    };
    assert_eq!(append(Some(&[Some(3), Some(4)]), 4), Ok(()));
    assert_eq!(append(Some(&[Some(5)]), 4), Err(INCOMPLETE));
    assert_eq!(append(Some(&[]), 4), Ok(()));
    assert_eq!(append(Some(&[None]), 5), Err(INCOMPLETE));
    assert_eq!(append(None, 5), Err(INCOMPLETE));
    assert_eq!(stack, [1, 2, 3, 4]);
}

#[test]
fn composer_matching_deduplicates_identical_elements_and_rejects_ambiguity() {
    let mut candidate = None;
    assert_eq!(record_composer(&mut candidate, 10u8), Ok(()));
    assert_eq!(candidate, Some(10));
    assert_eq!(record_composer(&mut candidate, 10u8), Ok(()));
    assert_eq!(candidate, Some(10));
    assert_eq!(record_composer(&mut candidate, 20u8), Err(AMBIGUOUS));
    assert_eq!(candidate, Some(10));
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
                    Ok(recipient)
                        if recipient.unchanged(dest, Instant::now() + Duration::from_secs(1)) =>
                    {
                        "composer found"
                    }
                    Ok(_) => "composer changed",
                    Err(UNAVAILABLE) => "no unique window",
                    Err(AMBIGUOUS) => "multiple composers",
                    Err(INCOMPLETE) => "composer unverified",
                    Err(LOADING) => "page not loaded, focus the app once",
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
