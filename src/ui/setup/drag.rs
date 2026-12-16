//! Offer the running application as one file URL on AppKit's drag pasteboard.
use super::{label, rect};
use objc2::{
    AnyThread, DefinedClass, MainThreadOnly, Message, define_class, msg_send,
    rc::Retained,
    runtime::{AnyObject, ProtocolObject},
};
use objc2_app_kit::*;
use objc2_foundation::{
    NSArray, NSBundle, NSObjectProtocol, NSPoint, NSRect, NSString, NSURL, ns_string,
};
use std::cell::Cell;

pub(super) struct Source {
    url: Retained<NSURL>,
    icon: Retained<NSImage>,
    hovered: Cell<bool>,
}

// A bare cargo binary has a bundle directory, but it isn't an app.
fn app_path(url: &NSURL) -> Option<Retained<NSString>> {
    if !url.isFileURL() || url.pathExtension().as_deref() != Some(ns_string!("app")) {
        return None;
    }
    url.path()
}

fn drag_item(url: &NSURL) -> Retained<NSDraggingItem> {
    NSDraggingItem::initWithPasteboardWriter(NSDraggingItem::alloc(), ProtocolObject::from_ref(url))
}

define_class!(
    // SAFETY: NSView and all its event handlers stay on AppKit's main thread.
    #[unsafe(super = NSView)]
    #[thread_kind = MainThreadOnly]
    #[ivars = Source]
    pub(super) struct AppTile;

    unsafe impl NSObjectProtocol for AppTile {}

    // SAFETY: AppKit calls this source for the session started by mouseDragged:.
    unsafe impl NSDraggingSource for AppTile {
        #[unsafe(method(draggingSession:sourceOperationMaskForDraggingContext:))]
        fn operations(&self, _: &NSDraggingSession, context: NSDraggingContext) -> NSDragOperation {
            if context == NSDraggingContext::OutsideApplication {
                NSDragOperation::Copy
            } else {
                NSDragOperation::None
            }
        }
    }

    impl AppTile {
        #[unsafe(method(drawRect:))]
        fn draw(&self, _: NSRect) {
            let hovered = self.ivars().hovered.get();
            let path = NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(
                rect(1., 1., self.bounds().size.width - 2., self.bounds().size.height - 2.), 12., 12.,
            );
            let accent = NSColor::controlAccentColor();
            accent.colorWithAlphaComponent(if hovered { 0.16 } else { 0.06 }).setFill();
            path.fill();
            accent.colorWithAlphaComponent(if hovered { 0.85 } else { 0.32 }).setStroke();
            path.stroke();
            self.ivars().icon.drawInRect(rect(10., 10., 52., 52.));
        }

        // The labels and icon are one continuous grab area.
        #[unsafe(method_id(hitTest:))]
        fn hit(&self, point: NSPoint) -> Option<Retained<NSView>> {
            // SAFETY: Preserve NSView's visibility and clipping checks.
            let hit: Option<Retained<NSView>> = unsafe { msg_send![super(self), hitTest: point] };
            hit.map(|_| self.retain().into_super())
        }

        #[unsafe(method(acceptsFirstMouse:))]
        fn accepts_first_mouse(&self, _: Option<&NSEvent>) -> bool { true }

        #[unsafe(method(shouldDelayWindowOrderingForEvent:))]
        fn delay_ordering(&self, _: &NSEvent) -> bool { true }

        #[unsafe(method(mouseEntered:))]
        fn entered(&self, _: &NSEvent) { self.hover(true); }

        #[unsafe(method(mouseExited:))]
        fn exited(&self, _: &NSEvent) { self.hover(false); }

        #[unsafe(method(cursorUpdate:))]
        fn cursor(&self, _: &NSEvent) { NSCursor::openHandCursor().set(); }

        #[unsafe(method(mouseDown:))]
        fn down(&self, _: &NSEvent) {
            // Leave Settings in front when dragging from the inactive window.
            NSApplication::sharedApplication(self.mtm()).preventWindowOrdering();
        }

        #[unsafe(method(mouseDragged:))]
        fn drag(&self, event: &NSEvent) {
            let source = self.ivars();
            self.hover(false);
            let item = drag_item(&source.url);
            let p = self.convertPoint_fromView(event.locationInWindow(), None);
            // SAFETY: NSImage is a supported dragging frame contents object.
            unsafe { item.setDraggingFrame_contents(rect(p.x - 24., p.y - 24., 48., 48.), Some(&source.icon)) };
            self.beginDraggingSessionWithItems_event_source(
                &NSArray::from_slice(&[&*item]), event, ProtocolObject::from_ref(self),
            );
        }

        #[unsafe(method(revealApp:))]
        fn reveal(&self, _: &AnyObject) {
            NSWorkspace::sharedWorkspace().activateFileViewerSelectingURLs(
                &NSArray::from_slice(&[&*self.ivars().url]),
            );
        }
    }
);

impl AppTile {
    pub(super) fn new(view: &NSView, frame: NSRect) -> Option<Retained<Self>> {
        let url = NSBundle::mainBundle().bundleURL();
        let path = app_path(&url)?;
        let this = Self::alloc(view.mtm()).set_ivars(Source {
            url,
            icon: NSWorkspace::sharedWorkspace().iconForFile(&path),
            hovered: Cell::new(false),
        });
        // SAFETY: Initialize NSView with its designated initializer.
        let tile: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: frame] };
        let options = NSTrackingAreaOptions::ActiveAlways
            | NSTrackingAreaOptions::InVisibleRect
            | NSTrackingAreaOptions::MouseEnteredAndExited
            | NSTrackingAreaOptions::CursorUpdate;
        // SAFETY: The view owns this tracking area and implements its callbacks.
        let area = unsafe {
            NSTrackingArea::initWithRect_options_owner_userInfo(
                NSTrackingArea::alloc(),
                NSRect::default(),
                options,
                Some(&tile),
                None,
            )
        };
        tile.addTrackingArea(&area);
        tile.setToolTip(Some(&path));
        label(
            &tile,
            "AppShots missing from the list?",
            72.,
            38.,
            14.,
            true,
        );
        label(
            &tile,
            "Drag this card into the list, then turn on AppShots.",
            72.,
            18.,
            12.,
            false,
        );
        if let Some(grip) = NSImage::imageWithSystemSymbolName_accessibilityDescription(
            ns_string!("hand.draw"),
            None,
        ) {
            let image = NSImageView::imageViewWithImage(&grip, view.mtm());
            image.setFrame(rect(frame.size.width - 44., 21., 30., 30.));
            image.setContentTintColor(Some(&NSColor::controlAccentColor()));
            tile.addSubview(&image);
        }
        view.addSubview(&tile);
        Some(tile)
    }

    fn hover(&self, hovered: bool) {
        self.ivars().hovered.set(hovered);
        self.setNeedsDisplay(true);
    }
}

#[test]
fn drag_offers_one_local_app_url_and_preserves_its_path() {
    let url = NSURL::fileURLWithPath_isDirectory(
        ns_string!("/Applications/Test Build/AppShots.app"),
        true,
    );
    assert!(app_path(&url).is_some());
    assert!(app_path(&NSURL::fileURLWithPath(ns_string!("/tmp/target/debug"))).is_none());
    assert!(
        app_path(&NSURL::URLWithString(ns_string!("https://example.org/AppShots.app")).unwrap())
            .is_none()
    );

    let item = drag_item(&url);
    let writer = item.item().downcast::<NSURL>().unwrap();
    let board = NSPasteboard::pasteboardWithUniqueName();
    let writer = ProtocolObject::<dyn NSPasteboardWriting>::from_ref(&*writer);
    assert!(board.writeObjects(&NSArray::from_slice(&[writer])));
    let items = board.pasteboardItems().unwrap();
    assert_eq!(items.len(), 1);
    // SAFETY: AppKit exports this immutable type identifier on supported macOS.
    let value = items
        .firstObject()
        .unwrap()
        .stringForType(unsafe { NSPasteboardTypeFileURL })
        .unwrap();
    assert_eq!(NSURL::URLWithString(&value).unwrap().path(), url.path());
    board.clearContents();
}
