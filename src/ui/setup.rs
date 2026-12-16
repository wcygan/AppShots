//! A single setup window shared by startup, the camera menu and failed captures.
use super::{Actions, Destination};
use crate::permissions::{Grants, Permission};
use objc2::{
    MainThreadMarker, MainThreadOnly,
    rc::Retained,
    runtime::{AnyObject, Sel},
    sel,
};
use objc2_app_kit::*;
use objc2_foundation::{NSBundle, NSPoint, NSRect, NSSize, NSString, NSURL, ns_string};
use std::{
    cell::Cell,
    process::Command,
    time::{Duration, Instant},
};

pub(super) fn request(permission: Permission) {
    if permission.granted() || permission.request() {
        return;
    }
    // A prior denial can make the native request return without showing a prompt.
    if let Some(url) = NSURL::URLWithString(&NSString::from_str(permission.settings_url())) {
        NSWorkspace::sharedWorkspace().openURL(&url);
    }
}

pub(super) fn repair(mtm: MainThreadMarker, permission: Permission) {
    if permission.granted() {
        return;
    }
    let alert = NSAlert::new(mtm);
    alert.setMessageText(&NSString::from_str(&format!(
        "Reset {} for AppShots?",
        permission.name()
    )));
    alert.setInformativeText(ns_string!("Use this if AppShots is already on in System Settings but still lacks access. This removes only the selected permission for AppShots. Turn it back on when macOS asks."));
    alert
        .addButtonWithTitle(ns_string!("Reset & Open Settings"))
        .setHasDestructiveAction(true);
    alert
        .addButtonWithTitle(ns_string!("Cancel"))
        .setKeyEquivalent(ns_string!("\u{1b}"));
    if alert.runModal() != NSAlertFirstButtonReturn {
        return;
    }
    if !permission.reset_if_missing() {
        let error = NSAlert::new(mtm);
        error.setMessageText(ns_string!("macOS couldn’t reset this permission"));
        error.setInformativeText(ns_string!("Remove the old AppShots entry with the minus button in System Settings, then add the current AppShots.app."));
        error.addButtonWithTitle(ns_string!("Open Settings"));
        error.runModal();
    }
    request(permission);
}

pub(super) fn relaunch(mtm: MainThreadMarker) {
    let bundle = NSBundle::mainBundle().bundlePath();
    if Command::new("/usr/bin/open")
        .args(["-n", "-g"])
        .arg(bundle.to_string())
        .status()
        .is_ok_and(|s| s.success())
    {
        NSApplication::sharedApplication(mtm).terminate(None);
    } else {
        let alert = NSAlert::new(mtm);
        alert.setMessageText(ns_string!("Please quit and reopen AppShots manually."));
        alert.runModal();
    }
}

pub(super) struct Setup {
    window: Retained<NSWindow>,
    heading: Retained<NSTextField>,
    hint: Retained<NSTextField>,
    screen: Row,
    accessibility: Row,
    relaunch: Retained<NSButton>,
    last_check: Cell<Instant>,
    last_state: Cell<Option<(Grants, Destination)>>,
}

impl Setup {
    pub(super) fn new(actions: &Actions) -> Self {
        let mtm = actions.mtm();
        // SAFETY: AppShots retains the window for reuse even after the user closes it.
        let window = unsafe {
            let window = NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(mtm),
                rect(0., 0., 510., 296.),
                NSWindowStyleMask::Titled | NSWindowStyleMask::Closable,
                NSBackingStoreType::Buffered,
                false,
            );
            window.setReleasedWhenClosed(false);
            window
        };
        window.setTitle(ns_string!("AppShots"));
        window.center();
        let view = window.contentView().unwrap();
        let heading = label(&view, "", 24., 240., 22., true);
        let hint = label(&view, "", 24., 216., 13., false);
        for y in [198., 130., 62.] {
            let rule = NSBox::initWithFrame(NSBox::alloc(mtm), rect(24., y, 462., 1.));
            rule.setBoxType(NSBoxType::Separator);
            view.addSubview(&rule);
        }
        let screen = Row::new(&view, actions, Permission::Screen, 164.);
        let accessibility = Row::new(&view, actions, Permission::Accessibility, 96.);
        let relaunch = button(
            &view,
            "Relaunch AppShots",
            actions,
            sel!(relaunchApp:),
            rect(18., 14., 154., 32.),
        );
        let done = button(
            &view,
            "Done",
            &window,
            sel!(performClose:),
            rect(395., 14., 97., 32.),
        );
        done.setKeyEquivalent(ns_string!("\r"));
        Self {
            window,
            heading,
            hint,
            screen,
            accessibility,
            relaunch,
            last_check: Cell::new(Instant::now()),
            last_state: Cell::new(None),
        }
    }

    pub(super) fn show(&self, destination: Destination) {
        self.refresh(Grants::current(), destination);
        NSApplication::sharedApplication(self.window.mtm()).activate();
        self.window.makeKeyAndOrderFront(None);
    }

    pub(super) fn poll(&self, destination: Destination) {
        if self.last_check.get().elapsed() < Duration::from_millis(850) {
            return;
        }
        self.last_check.set(Instant::now());
        if self.window.isVisible() {
            self.refresh(Grants::current(), destination);
        }
    }

    fn refresh(&self, grants: Grants, destination: Destination) {
        let state = Some((grants, destination));
        if self.last_state.replace(state) == state {
            return;
        }
        let auto = destination.bundle().is_some();
        let ready = grants.ready(destination);
        let (title, hint) = if ready {
            (
                "AppShots is ready",
                if auto {
                    "Use your shortcut to paste into the selected assistant."
                } else {
                    "Use your shortcut to copy a window to the clipboard."
                },
            )
        } else if !grants.screen {
            (
                "Set up window capture",
                "Turn on AppShots in Screen & System Audio Recording.",
            )
        } else {
            (
                "Set up auto-paste",
                "You can already copy images. Allow Accessibility to paste into a chat.",
            )
        };
        set_text(&self.heading, title);
        set_text(&self.hint, hint);
        self.screen.update(grants.screen, true);
        self.accessibility.update(grants.accessibility, auto);
        self.relaunch.setHidden(ready);
    }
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
            rect(401., y - 16., 91., 32.),
        );
        let repair = button(
            view,
            "Repair…",
            actions,
            repair,
            rect(319., y - 16., 82., 32.),
        );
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

    fn update(&self, granted: bool, required: bool) {
        self.allow.setHidden(granted || !required);
        self.repair.setHidden(granted || !required);
        self.state.setHidden(!granted && required);
        set_text(&self.state, if granted { "✓  Allowed" } else { "Optional" });
        let color = if granted {
            NSColor::systemGreenColor()
        } else {
            NSColor::secondaryLabelColor()
        };
        self.state.setTextColor(Some(&color));
        self.state.setFrameOrigin(NSPoint::new(
            486. - self.state.frame().size.width,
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
    // or NSWindow object. Both outlive the view's buttons.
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
