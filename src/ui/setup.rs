//! A single setup window shared by startup, the camera menu and failed captures.
mod drag;
use super::Actions;
use crate::permissions::{self, Grants, Permission};
use appshots::capture::Target;
use block2::RcBlock;
use drag::AppTile;
use objc2::{
    MainThreadMarker, MainThreadOnly,
    rc::Retained,
    runtime::{AnyObject, ProtocolObject, Sel},
    sel,
};
use objc2_app_kit::*;
use objc2_foundation::{NSBundle, NSError, NSPoint, NSRect, NSSize, NSString, ns_string};
use std::{
    cell::Cell,
    time::{Duration, Instant},
};

pub(super) fn request(permission: Permission) {
    if permission.granted() || permission.request() {
        return;
    }
    // A prior denial can make the native request return without showing a prompt.
    permissions::open_settings(permission.settings_pane());
}

pub(super) fn repair(mtm: MainThreadMarker, permission: Permission) {
    if permission.granted() {
        return;
    }
    let command = permission.reset_command_text();
    let alert = NSAlert::new(mtm);
    alert.setMessageText(&NSString::from_str(&format!(
        "Repair {} for AppShots",
        permission.name()
    )));
    alert.setInformativeText(&NSString::from_str(&format!(
        "AppShots runs offline with subprocess execution disabled. To clear a stale entry, remove AppShots with the minus button in System Settings and drag it back in from the Setup window — or run:\n\n{command}"
    )));
    alert.addButtonWithTitle(ns_string!("Open Settings"));
    alert.addButtonWithTitle(ns_string!("Copy Reset Command"));
    alert
        .addButtonWithTitle(ns_string!("Cancel"))
        .setKeyEquivalent(ns_string!("\u{1b}"));
    let choice = alert.runModal();
    if choice == NSAlertThirdButtonReturn {
        return;
    }
    if choice == NSAlertSecondButtonReturn {
        let board = NSPasteboard::generalPasteboard();
        board.clearContents();
        // SAFETY: AppKit exports this immutable type identifier on supported macOS.
        let _ = board.setString_forType(&NSString::from_str(command), unsafe {
            NSPasteboardTypeString
        });
    }
    request(permission);
}

pub(super) fn relaunch(mtm: MainThreadMarker) {
    let url = NSBundle::mainBundle().bundleURL();
    let config = NSWorkspaceOpenConfiguration::configuration();
    config.setCreatesNewApplicationInstance(true);
    config.setActivates(false);
    let done = RcBlock::new(move |app: *mut NSRunningApplication, _err: *mut NSError| {
        if !app.is_null() {
            // SAFETY: AppKit delivers this completion handler on the main queue.
            if let Some(mtm) = MainThreadMarker::new() {
                NSApplication::sharedApplication(mtm).terminate(None);
            }
        } else if let Some(mtm) = MainThreadMarker::new() {
            let alert = NSAlert::new(mtm);
            alert.setMessageText(ns_string!("Please quit and reopen AppShots manually."));
            alert.runModal();
        }
    });
    let _ = mtm;
    NSWorkspace::sharedWorkspace().openApplicationAtURL_configuration_completionHandler(
        &url,
        &config,
        Some(&done),
    );
}

const WIDTH: f64 = 460.;
const HEIGHT: f64 = 296.;
const EXTRA: f64 = 88.;

fn desktop_behavior() -> NSWindowCollectionBehavior {
    NSWindowCollectionBehavior::Managed
        | NSWindowCollectionBehavior::FullScreenPrimary
        | NSWindowCollectionBehavior::FullScreenDisallowsTiling
}

pub(super) struct Setup {
    window: Retained<NSWindow>,
    heading: Retained<NSTextField>,
    hint: Retained<NSTextField>,
    screen: Row,
    accessibility: Row,
    relaunch: Retained<NSButton>,
    helper: Option<(Retained<AppTile>, Retained<NSButton>)>,
    last_check: Cell<Instant>,
    last_state: Cell<Option<Grants>>,
}

impl Setup {
    pub(super) fn new(actions: &Actions) -> Self {
        let mtm = actions.mtm();
        // SAFETY: AppShots retains the window for reuse even after the user closes it.
        let window = unsafe {
            let window = NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(mtm),
                rect(0., 0., WIDTH, HEIGHT),
                NSWindowStyleMask::Titled | NSWindowStyleMask::Closable,
                NSBackingStoreType::Buffered,
                false,
            );
            window.setReleasedWhenClosed(false);
            window
        };
        window.setTitle(ns_string!("AppShots"));
        window.setDelegate(Some(ProtocolObject::from_ref(actions)));
        // Remain a desktop window even when floating beside System Settings.
        window.setCollectionBehavior(desktop_behavior());
        window.center();
        let view = window.contentView().unwrap();
        let rows = NSView::initWithFrame(NSView::alloc(mtm), view.bounds());
        rows.setAutoresizingMask(NSAutoresizingMaskOptions::ViewMinYMargin);
        view.addSubview(&rows);
        let heading = label(&rows, "", 24., 240., 22., true);
        let hint = label(&rows, "", 24., 216., 13., false);
        for y in [198., 130., 62.] {
            let rule = NSBox::initWithFrame(NSBox::alloc(mtm), rect(24., y, WIDTH - 48., 1.));
            rule.setBoxType(NSBoxType::Separator);
            rows.addSubview(&rule);
        }
        let screen = Row::new(&rows, actions, Permission::Screen, 164.);
        let accessibility = Row::new(&rows, actions, Permission::Accessibility, 96.);
        let relaunch = button(
            &view,
            "Relaunch AppShots",
            actions,
            sel!(relaunchApp:),
            rect(18., 14., 154., 32.),
        );
        let helper = AppTile::new(&view, rect(24., 62., WIDTH - 48., 72.)).map(|tile| {
            let reveal = button(
                &view,
                "Show in Finder",
                &tile,
                sel!(revealApp:),
                rect(181., 14., 128., 32.),
            );
            (tile, reveal)
        });
        let done = button(
            &view,
            "Done",
            &window,
            sel!(performClose:),
            rect(WIDTH - 115., 14., 97., 32.),
        );
        done.setKeyEquivalent(ns_string!("\r"));
        Self {
            window,
            heading,
            hint,
            screen,
            accessibility,
            relaunch,
            helper,
            last_check: Cell::new(Instant::now()),
            last_state: Cell::new(None),
        }
    }

    pub(super) fn show(&self) {
        self.stop_following();
        self.refresh(Grants::current());
        self.window.makeKeyAndOrderFront(None);
        NSApplication::sharedApplication(self.window.mtm()).activate();
    }

    pub(super) fn poll(&self) {
        if self.last_check.get().elapsed() < Duration::from_millis(850) {
            return;
        }
        self.last_check.set(Instant::now());
        if self.window.isVisible() {
            let grants = Grants::current();
            self.refresh(grants);
            self.follow_settings(!grants.ready() && self.helper.is_some());
        }
    }

    pub(super) fn stop_following(&self) {
        if self.window.level() == NSFloatingWindowLevel {
            self.window.setLevel(NSNormalWindowLevel);
            self.window.setCollectionBehavior(desktop_behavior());
        }
    }

    fn follow_settings(&self, needed: bool) {
        // Float only while the user is working in Settings. Position once on
        // entry so the user can still move either window freely.
        let settings = NSWorkspace::sharedWorkspace()
            .frontmostApplication()
            .filter(|app| {
                needed
                    && app.bundleIdentifier().as_deref()
                        == Some(ns_string!("com.apple.systempreferences"))
            });
        let Some(settings) = settings else {
            self.stop_following();
            return;
        };
        if self.window.level() == NSFloatingWindowLevel && self.window.isOnActiveSpace() {
            return;
        }
        let Some(target) = Target::for_pid(settings.processIdentifier()) else {
            return;
        };
        let bounds = target.current_bounds();
        let screens = NSScreen::screens(self.window.mtm());
        let frames: Vec<_> = screens.iter().map(|s| s.frame()).collect();
        let Some(primary) = frames.first() else {
            return;
        };
        let frame = appshots::indicator::display(&frames, bounds);
        if let Some(screen) = screens.iter().find(|s| s.frame() == frame) {
            let [x, y, w, h] = bounds;
            let pane = rect(x, primary.size.height - y - h, w, h);
            self.window.setFrameOrigin(beside(
                pane,
                screen.visibleFrame(),
                self.window.frame().size,
            ));
            // Settings may already live on another desktop. Make setup visible
            // there only while Settings is frontmost, without taking focus.
            if !self.window.isOnActiveSpace() {
                self.window.setCollectionBehavior(
                    desktop_behavior() | NSWindowCollectionBehavior::CanJoinAllSpaces,
                );
            }
            self.window.setLevel(NSFloatingWindowLevel);
        }
    }

    fn refresh(&self, grants: Grants) {
        let state = Some(grants);
        if self.last_state.replace(state) == state {
            return;
        }
        let ready = grants.ready();
        let (title, hint) = if ready {
            (
                "AppShots is ready",
                "Focus an assistant, then capture a window to paste into its draft.",
            )
        } else if !grants.screen {
            (
                "Set up window capture",
                "Start with Screen Recording. Click Allow, then turn on AppShots.",
            )
        } else {
            (
                "Set up auto-paste",
                "You can copy images now. Allow Accessibility for text and paste.",
            )
        };
        set_text(&self.heading, title);
        set_text(&self.hint, hint);
        self.screen.update(grants.screen);
        self.accessibility.update(grants.accessibility);
        self.relaunch.setHidden(ready);
        if let Some((tile, reveal)) = &self.helper {
            tile.setHidden(ready);
            reveal.setHidden(ready);
            // Keep the title and rows in place while collapsing the helper.
            let mut frame = self.window.frame();
            let height = HEIGHT + if ready { 0. } else { EXTRA };
            let delta = height - self.window.contentView().unwrap().frame().size.height;
            frame.origin.y -= delta;
            frame.size.height += delta;
            self.window.setFrame_display(frame, true);
        }
    }
}

fn beside(pane: NSRect, visible: NSRect, size: NSSize) -> NSPoint {
    let left = pane.origin.x - size.width - 12.;
    let right = pane.origin.x + pane.size.width + 12.;
    let max_x = visible.origin.x + (visible.size.width - size.width).max(0.);
    let max_y = visible.origin.y + (visible.size.height - size.height).max(0.);
    // On small displays overlap the sidebar, keeping the switches exposed.
    let x = if left >= visible.origin.x || right > max_x {
        left
    } else {
        right
    };
    let y = pane.origin.y + (pane.size.height - size.height) / 2.;
    NSPoint::new(
        x.clamp(visible.origin.x, max_x),
        y.round().clamp(visible.origin.y, max_y),
    )
}

#[test]
fn setup_fits_beside_settings_or_over_its_sidebar() {
    let display = rect(-1440., 24., 1440., 850.);
    let size = NSSize::new(WIDTH, 416.);
    let origin = |x, y| beside(rect(x, y, 720., 600.), display, size);
    assert_eq!(origin(-800., 50.), NSPoint::new(-1272., 142.));
    assert_eq!(origin(-1400., 50.), NSPoint::new(-668., 142.));
    assert_eq!(origin(-1080., 50.), NSPoint::new(-1440., 142.));
    assert_eq!(origin(-1080., -200.).y, 24.);
    assert_eq!(origin(-1080., 600.).y, 458.);
}

struct Row {
    state: Retained<NSTextField>,
    allow: Retained<NSButton>,
    repair: Retained<NSButton>,
}

impl Row {
    fn new(view: &NSView, actions: &Actions, permission: Permission, y: f64) -> Self {
        let (icon, detail, allow, repair) = match permission {
            Permission::Screen => (
                "macwindow",
                "Capture just the frontmost window.",
                sel!(enableScreen:),
                sel!(repairScreen:),
            ),
            Permission::Accessibility => (
                "keyboard",
                "Read text and paste into a chat.",
                sel!(enableAccessibility:),
                sel!(repairAccessibility:),
            ),
        };
        if let Some(symbol) = NSImage::imageWithSystemSymbolName_accessibilityDescription(
            &NSString::from_str(icon),
            None,
        ) {
            let image = NSImageView::imageViewWithImage(&symbol, actions.mtm());
            image.setSymbolConfiguration(Some(
                &NSImageSymbolConfiguration::configurationWithPointSize_weight(20., 0.),
            ));
            image.setFrame(rect(24., y - 15., 30., 30.));
            view.addSubview(&image);
        }
        label(view, permission.name(), 66., y + 1., 14., true);
        label(view, detail, 66., y - 18., 12., false);
        let state = label(view, "", 0., y - 9., 13., true);
        let allow = button(
            view,
            "Allow…",
            actions,
            allow,
            rect(WIDTH - 109., y - 16., 91., 32.),
        );
        let repair = button(
            view,
            "Repair…",
            actions,
            repair,
            rect(WIDTH - 191., y - 16., 82., 32.),
        );
        allow.setAccessibilityLabel(Some(&NSString::from_str(&format!(
            "Allow {}",
            permission.name()
        ))));
        repair.setAccessibilityLabel(Some(&NSString::from_str(&format!(
            "Repair {}",
            permission.name()
        ))));
        repair.setBordered(false);
        repair.setToolTip(Some(ns_string!(
            "Reset a stale entry and reopen System Settings"
        )));
        Self {
            state,
            allow,
            repair,
        }
    }

    fn update(&self, granted: bool) {
        self.allow.setHidden(granted);
        self.repair.setHidden(granted);
        self.state.setHidden(!granted);
        set_text(&self.state, "✓  Allowed");
        self.state.setTextColor(Some(&NSColor::systemGreenColor()));
        self.state.setFrameOrigin(NSPoint::new(
            WIDTH - 24. - self.state.frame().size.width,
            self.state.frame().origin.y,
        ));
    }
}

pub(super) fn rect(x: f64, y: f64, w: f64, h: f64) -> NSRect {
    NSRect::new(NSPoint::new(x, y), NSSize::new(w, h))
}

fn set_text(label: &NSTextField, text: &str) {
    label.setStringValue(&NSString::from_str(text));
    label.sizeToFit();
}

fn label(
    view: &NSView,
    text: &str,
    x: f64,
    y: f64,
    size: f64,
    bold: bool,
) -> Retained<NSTextField> {
    let label = NSTextField::labelWithString(ns_string!(""), view.mtm());
    let font = if bold {
        NSFont::boldSystemFontOfSize(size)
    } else {
        label.setTextColor(Some(&NSColor::secondaryLabelColor()));
        NSFont::systemFontOfSize(size)
    };
    label.setFont(Some(&font));
    set_text(&label, text);
    label.setFrameOrigin(NSPoint::new(x, y));
    view.addSubview(&label);
    label
}

fn button(
    view: &NSView,
    title: &str,
    target: &AnyObject,
    action: Sel,
    frame: NSRect,
) -> Retained<NSButton> {
    // SAFETY: Each private call pairs an action with its implementing Actions
    // object, app tile or NSWindow. All outlive the view's buttons.
    let button = unsafe {
        NSButton::buttonWithTitle_target_action(
            &NSString::from_str(title),
            Some(target),
            Some(action),
            view.mtm(),
        )
    };
    button.setFrame(frame);
    view.addSubview(&button);
    button
}
