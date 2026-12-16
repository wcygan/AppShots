//! Synthetic source for the CLI checks. No personal windows or pasteboards.
//! Two lines on stdin set independent image and Accessibility markers.
use objc2::{
    DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send,
    rc::{Retained, autoreleasepool},
};
use objc2_app_kit::*;
use objc2_foundation::{NSAttributedString, NSDate, NSPoint, NSRect, NSRunLoop, NSSize, NSString};
use serde_json::json;
use std::{
    io::{self, BufRead},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

define_class!(
    // SAFETY: AppKit calls drawRect on the main thread with a valid context.
    #[unsafe(super = NSView)]
    #[thread_kind = MainThreadOnly]
    #[ivars = Retained<NSAttributedString>]
    struct Painted;
    impl Painted {
        #[unsafe(method(drawRect:))]
        fn draw(&self, _: NSRect) {
            self.ivars().drawAtPoint(NSPoint::new(0.,0.));
        }
    }
);

fn card(mtm: MainThreadMarker, image: &str, text: &str, color: &NSColor) -> Retained<NSWindow> {
    // SAFETY: The fixture keeps ownership until both windows are closed.
    let w = unsafe {
        let w = NSWindow::initWithContentRect_styleMask_backing_defer(
            NSWindow::alloc(mtm),
            NSRect::new(NSPoint::new(110., 110.), NSSize::new(520., 220.)),
            NSWindowStyleMask::Titled,
            NSBackingStoreType::Buffered,
            false,
        );
        w.setReleasedWhenClosed(false);
        w
    };
    w.setIgnoresMouseEvents(true);
    w.setCollectionBehavior(
        NSWindowCollectionBehavior::CanJoinAllSpaces
            | NSWindowCollectionBehavior::Stationary
            | NSWindowCollectionBehavior::IgnoresCycle,
    );
    w.setTitle(&NSString::from_str("AppShots synthetic fixture"));
    w.setBackgroundColor(Some(color));
    let panel = w.contentView().unwrap();
    let painted = NSTextField::labelWithString(&NSString::from_str(image), mtm);
    painted.setFrame(NSRect::new(NSPoint::new(38., 75.), NSSize::new(465., 80.)));
    painted.setTextColor(Some(&NSColor::whiteColor()));
    painted.setFont(Some(&NSFont::boldSystemFontOfSize(64.)));
    let view = Painted::alloc(mtm).set_ivars(painted.attributedStringValue());
    // SAFETY: Only the drawing view joins the hierarchy. The label used
    // to style the marker must never appear in the Accessibility tree.
    let canvas: Retained<Painted> =
        unsafe { msg_send![super(view), initWithFrame: painted.frame()] };
    panel.addSubview(&canvas);
    let caption = NSTextField::labelWithString(&NSString::from_str("AppShots test"), mtm);
    caption.setFrame(NSRect::new(NSPoint::new(42., 26.), NSSize::new(400., 30.)));
    caption.setTextColor(Some(&NSColor::whiteColor()));
    caption.setAccessibilityLabel(Some(&NSString::from_str(&format!("Selection: {text}"))));
    panel.addSubview(&caption);
    w.orderFrontRegardless();
    w.display();
    w
}

fn main() {
    let mtm = MainThreadMarker::new().unwrap();
    let app = NSApplication::sharedApplication(mtm);
    app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
    app.finishLaunching();
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        for line in io::stdin().lock().lines().map_while(Result::ok) {
            if tx.send(line).is_err() {
                break;
            }
        }
    });
    let pixel = rx.recv().unwrap();
    let label = rx.recv().unwrap();
    let blue = NSColor::colorWithSRGBRed_green_blue_alpha(0.05, 0.29, 0.72, 1.);
    let back = card(mtm, &pixel, &label, &blue);
    let front = card(mtm, "COVER", "SIBLING", &NSColor::greenColor());
    front.makeKeyAndOrderFront(None);
    let tick =
        || NSRunLoop::currentRunLoop().runUntilDate(&NSDate::dateWithTimeIntervalSinceNow(0.025));
    for _ in 0..8 {
        tick();
    }
    front.orderBack(None);
    back.orderBack(None);
    for _ in 0..4 {
        tick();
    }
    println!(
        "{}",
        json!({"pid":std::process::id(),"window":back.windowNumber(),"cover":front.windowNumber()})
    );
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(600) {
        autoreleasepool(|_| tick());
        match rx.try_recv() {
            Ok(command) if command == "red" => {
                back.setBackgroundColor(Some(&NSColor::redColor()));
                back.display();
            }
            Ok(command) if command == "hide" => back.orderOut(None),
            Err(mpsc::TryRecvError::Empty) => continue,
            _ => break,
        }
    }
}
