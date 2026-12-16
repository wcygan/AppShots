//! A transparent, nonactivating panel around the display showing the pinned
//! window. The recorder's single-window filter never includes this panel.
use crate::capture::Target;
use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send, rc::Retained};
use objc2_app_kit::*;
use objc2_foundation::{NSPoint, NSRect, NSSize};

define_class!(
    // SAFETY: The view has no extra state and draws only on the main thread.
    #[unsafe(super = NSView)]
    #[thread_kind = MainThreadOnly]
    struct Rim;

    impl Rim {
        #[unsafe(method(drawRect:))]
        fn draw(&self, _: NSRect) {
            let Some(screen) = self.window().and_then(|w| w.screen()) else { return };
            let frame = screen.frame();
            let left = screen.auxiliaryTopLeftArea();
            let right = screen.auxiliaryTopRightArea();
            let edge = Edge {
                size: self.bounds().size,
                top: screen.safeAreaInsets().top,
                camera_left: left.origin.x + left.size.width - frame.origin.x,
                camera_right: right.origin.x - frame.origin.x,
            };
            // Soft falloff behind a continuous two-point red stroke.
            for (width, alpha) in [(8., 0.045), (5., 0.09), (2., 0.82)] {
                let path = edge.outline(width / 2.);
                NSColor::colorWithSRGBRed_green_blue_alpha(1., 0.16, 0.14, alpha).setStroke();
                path.setLineWidth(width);
                path.stroke();
            }
        }
    }
);

// AppKit exposes the safe area rather than the physical panel radius. On
// MacBook displays allow an extra two points around the rounded top corners.
// Each stroke follows the same contour, inset by half its width, including
// around the concave turns beneath the camera housing.
struct Edge {
    size: NSSize,
    top: f64,
    camera_left: f64,
    camera_right: f64,
}

impl Edge {
    fn outline(&self, inset: f64) -> Retained<NSBezierPath> {
        let (x, y) = (self.size.width - inset, self.size.height - inset);
        let bottom = 5. - inset;
        let top = (self.top + 2.).max(5.) - inset;
        let path = NSBezierPath::bezierPath();
        let arc = |a, b, c, d, radius| {
            path.appendBezierPathWithArcFromPoint_toPoint_radius(
                NSPoint::new(a, b),
                NSPoint::new(c, d),
                radius,
            );
        };
        path.moveToPoint(NSPoint::new(inset, y / 2.));
        arc(inset, y, x, y, top);
        if self.top >= 16.
            && self.camera_left > top * 2.
            && self.camera_right > self.camera_left + 24.
            && self.camera_right < x - top * 2.
        {
            let left = self.camera_left - inset;
            let right = self.camera_right + inset;
            let under = y - self.top - 1.;
            arc(left, y, left, under, bottom);
            arc(left, under, right, under, 7. + inset);
            arc(right, under, right, y, 7. + inset);
            arc(right, y, x, y, bottom);
        }
        arc(x, y, x, inset, top);
        arc(x, inset, inset, inset, bottom);
        arc(inset, inset, inset, y, bottom);
        path.closePath();
        path
    }
}

pub struct Indicator {
    panel: Retained<NSPanel>,
}

impl Indicator {
    pub fn new(mtm: MainThreadMarker) -> Self {
        let panel = NSPanel::initWithContentRect_styleMask_backing_defer(
            NSPanel::alloc(mtm),
            NSRect::default(),
            NSWindowStyleMask::NonactivatingPanel,
            NSBackingStoreType::Buffered,
            false,
        );
        panel.setHidesOnDeactivate(false);
        panel.setIgnoresMouseEvents(true);
        panel.setHasShadow(false);
        panel.setOpaque(false);
        panel.setBackgroundColor(Some(&NSColor::clearColor()));
        panel.setAnimationBehavior(NSWindowAnimationBehavior::None);
        panel.setCollectionBehavior(
            NSWindowCollectionBehavior::CanJoinAllSpaces
                | NSWindowCollectionBehavior::FullScreenAuxiliary
                | NSWindowCollectionBehavior::Stationary
                | NSWindowCollectionBehavior::IgnoresCycle,
        );
        panel.setLevel(NSStatusWindowLevel + 1);
        // SAFETY: Use NSView's designated initializer for the stateless subclass.
        let rim: Retained<Rim> =
            unsafe { msg_send![Rim::alloc(mtm), initWithFrame: NSRect::default()] };
        panel.setContentView(Some(&rim));
        Self { panel }
    }

    pub fn update(&self, target: Option<&Target>) {
        let mtm = self.panel.mtm();
        let screens: Vec<_> = NSScreen::screens(mtm).iter().map(|s| s.frame()).collect();
        let Some(primary) = screens.first() else {
            return;
        };
        let frame = if screens.len() == 1 {
            *primary
        } else if let Some(target) = target {
            display(&screens, target.current_bounds())
        } else {
            NSScreen::mainScreen(mtm).map_or(*primary, |s| s.frame())
        };
        if self.panel.frame() != frame {
            self.panel.setFrame_display(frame, true);
            if let Some(view) = self.panel.contentView() {
                view.setNeedsDisplay(true);
            }
        }
        if !self.panel.isVisible() {
            self.panel.orderFrontRegardless();
        }
    }
}

impl Drop for Indicator {
    fn drop(&mut self) {
        self.panel.orderOut(None);
    }
}

/// Return the AppKit screen with the largest overlap with a Quartz window.
/// Pass a nonempty list in NSScreen order. The primary screen establishes
/// the origin for converting between top-left and bottom-left coordinates.
pub fn display(screens: &[NSRect], [x, y, w, h]: [f64; 4]) -> NSRect {
    let bottom = screens[0].size.height - y - h;
    let area = |screen: &NSRect| {
        let left = screen.origin.x;
        let low = screen.origin.y;
        let width = (x + w).min(left + screen.size.width) - x.max(left);
        let height = (bottom + h).min(low + screen.size.height) - bottom.max(low);
        width.max(0.) * height.max(0.)
    };
    *screens
        .iter()
        .max_by(|a, b| area(a).total_cmp(&area(b)))
        .unwrap()
}

#[test]
fn border_tracks_the_largest_intersection_in_appkit_coordinates() {
    let screen = |x, y| NSRect::new(NSPoint::new(x, y), NSSize::new(1440., 900.));
    let monitors = [screen(0., 0.), screen(-1440., 0.), screen(0., 900.)];
    assert_eq!(display(&monitors, [20., 90., 1100., 600.]), monitors[0]);
    assert_eq!(display(&monitors, [-650., 0., 900., 700.]), monitors[1]);
    assert_eq!(display(&monitors, [100., -700., 900., 800.]), monitors[2]);
}

#[test]
fn contour_clears_the_camera_and_top_corners_without_cutting_off_the_bottom() {
    let edge = Edge {
        size: NSSize::new(1312., 848.),
        top: 24.,
        camera_left: 586.,
        camera_right: 726.,
    };
    let rim = edge.outline(1.);
    for x in [6., 1306.] {
        assert!(!rim.containsPoint(NSPoint::new(x, 842.)));
        assert!(rim.containsPoint(NSPoint::new(x, 6.)));
    }
    assert!(rim.containsPoint(NSPoint::new(500., 846.)));
    assert!(!rim.containsPoint(NSPoint::new(656., 824.)));
    assert!(rim.containsPoint(NSPoint::new(656., 821.)));
    let flat = Edge {
        top: 0.,
        camera_left: 0.,
        camera_right: 0.,
        ..edge
    }
    .outline(1.);
    assert!(flat.containsPoint(NSPoint::new(6., 842.)));
    assert!(flat.containsPoint(NSPoint::new(656., 846.)));
}
