//! Freeze the window identity synchronously. ScreenCaptureKit can finish later,
//! even after the user has switched to the destination app.
use block2::RcBlock;
use objc2::runtime::AnyObject;
use objc2::{AnyThread, rc::Retained};
use objc2_app_kit::{NSImage, NSRunningApplication, NSWorkspace};
use objc2_core_foundation::{CFDictionary, CFMutableData, CFNumber, CFRetained, CFString, Type};
use objc2_core_graphics::{CGImage, CGWindowListCopyWindowInfo, CGWindowListOption};
use objc2_foundation::{
    NSArray, NSData, NSDictionary, NSError, NSNumber, NSSize, NSString, ns_string,
};
use objc2_image_io::{
    CGImageDestination, IMAGEIO_PNG_FILTER_SUB, IMAGEIO_PNG_FILTER_UP,
    kCGImagePropertyPNGCompressionFilter, kCGImagePropertyPNGDictionary,
};
use objc2_screen_capture_kit::{
    SCContentFilter, SCScreenshotConfiguration, SCScreenshotDisplayIntent,
    SCScreenshotDynamicRange, SCScreenshotManager, SCScreenshotOutput, SCShareableContent,
    SCStreamConfiguration,
};
use std::sync::mpsc::{self, Receiver};

pub struct Image {
    png: Vec<u8>,
    original: Option<Snapshot>,
}

// Only the capture callback constructs this wrapper.
struct Snapshot(CFRetained<CGImage>);

// SAFETY: The macOS SDK declares CGImageRef Swift Sendable. This holds
// only retained, immutable ScreenCaptureKit stills, with no caller-provided
// data provider or callbacks. The same owner travels through the channel.
unsafe impl Send for Snapshot {}

impl Image {
    pub fn from_png(png: Vec<u8>) -> Self {
        Self {
            png,
            original: None,
        }
    }

    pub fn png(&self) -> &[u8] {
        &self.png
    }

    pub(crate) fn original(&self) -> Option<&CGImage> {
        self.original.as_ref().map(|frame| &*frame.0)
    }

    /// Draw the frozen frame directly in review. Decoding our own PNG
    /// during the first draw can block the menu thread for several frames.
    pub fn preview(&self) -> Option<Retained<NSImage>> {
        if let Some(frame) = self.original() {
            // NSZeroSize adopts the source image's pixel dimensions.
            return Some(NSImage::initWithCGImage_size(
                NSImage::alloc(),
                frame,
                NSSize::new(0., 0.),
            ));
        }
        NSImage::initWithData(NSImage::alloc(), &NSData::with_bytes(self.png()))
    }
}

#[derive(Clone, PartialEq)]
pub struct Target {
    pub(crate) pid: i32,
    pub(crate) id: u32,
    pub(crate) frame: [f64; 4],
    pub(crate) title: Option<String>,
}

/// A snapshot of one application's window order at the instant of the chord.
pub struct Source {
    pub name: String,
    pub(crate) bundle: String,
    pub(crate) windows: Vec<Target>,
}

impl Source {
    pub fn frontmost() -> Option<Self> {
        let app = NSWorkspace::sharedWorkspace().frontmostApplication()?;
        Self::for_app(&app)
    }

    /// Snapshot all siblings, even when only one particular window is requested.
    pub fn for_app(app: &NSRunningApplication) -> Option<Self> {
        let windows = Target::windows(app.processIdentifier())?;
        windows.first()?;
        Some(Self {
            name: app
                .localizedName()
                .map_or_else(|| "Window".into(), |s| s.to_string()),
            bundle: app
                .bundleIdentifier()
                .map(|s| s.to_string())
                .unwrap_or_default(),
            windows,
        })
    }

    pub fn documents(&self) -> impl Iterator<Item = &Target> {
        self.windows.iter().filter(|w| w.is_document())
    }
}

impl Target {
    pub fn id(&self) -> u32 {
        self.id
    }

    pub fn bounds(&self) -> [f64; 4] {
        self.frame
    }

    pub fn for_pid(pid: i32) -> Option<Self> {
        Self::windows(pid)?.into_iter().find(Self::is_document)
    }

    /// Display placement only. Never re-resolve the capture from focus.
    pub fn current_bounds(&self) -> [f64; 4] {
        Self::windows(self.pid)
            .and_then(|windows| windows.into_iter().find(|window| window.id == self.id))
            .map_or(self.frame, |window| window.frame)
    }

    pub(crate) fn core_rect(frame: [f64; 4]) -> Option<appshots_core::window::Rect> {
        let scale = |v: f64| -> Option<i64> {
            let scaled = (v * 10.0).round();
            (scaled.is_finite() && scaled >= i64::MIN as f64 && scaled <= i64::MAX as f64)
                .then_some(scaled as i64)
        };
        Some(appshots_core::window::Rect {
            x: scale(frame[0])?,
            y: scale(frame[1])?,
            w: scale(frame[2])?,
            h: scale(frame[3])?,
        })
    }

    pub(crate) fn to_window_info(&self) -> Option<appshots_core::window::WindowInfo> {
        Some(appshots_core::window::WindowInfo {
            pid: self.pid,
            id: self.id,
            frame: Self::core_rect(self.frame)?,
            title: self
                .title
                .as_deref()
                .map_or_else(Vec::new, |t| t.as_bytes().to_vec()),
            has_title: self.title.is_some(),
        })
    }

    pub(crate) fn is_document(&self) -> bool {
        Self::core_rect(self.frame)
            .is_some_and(|rect| appshots_core::window::is_document_rect(rect, self.title.is_some()))
    }

    pub(crate) fn windows(pid: i32) -> Option<Vec<Self>> {
        let mut result = Vec::new();
        let list = CGWindowListCopyWindowInfo(
            CGWindowListOption::OptionOnScreenOnly | CGWindowListOption::ExcludeDesktopElements,
            0,
        )?;
        // SAFETY: Core Graphics returns a CFArray of CFDictionary window records.
        // Both bridge to immutable Foundation collections. Borrow only while list lives.
        let windows = unsafe {
            &*std::ptr::from_ref(&*list).cast::<NSArray<NSDictionary<NSString, AnyObject>>>()
        };
        for row in windows.iter() {
            let number = |key: &NSString| row.objectForKey(key)?.downcast::<NSNumber>().ok();
            if number(ns_string!("kCGWindowOwnerPID"))?.intValue() == pid
                && number(ns_string!("kCGWindowLayer"))?.intValue() == 0
                && number(ns_string!("kCGWindowAlpha"))?.doubleValue() > 0.0
            {
                // Both sharing badges and Chrome's full-width overlay strips
                // can sit above the document at layer zero.
                let bounds = row
                    .objectForKey(ns_string!("kCGWindowBounds"))?
                    .downcast::<NSDictionary>()
                    .ok()?;
                let dimension = |key: &NSString| {
                    Some(
                        bounds
                            .objectForKey(key)?
                            .downcast::<NSNumber>()
                            .ok()?
                            .doubleValue(),
                    )
                };
                let id = number(ns_string!("kCGWindowNumber"))?.unsignedIntValue();
                let frame = [
                    dimension(ns_string!("X"))?,
                    dimension(ns_string!("Y"))?,
                    dimension(ns_string!("Width"))?,
                    dimension(ns_string!("Height"))?,
                ];
                let title = row
                    .objectForKey(ns_string!("kCGWindowName"))
                    .and_then(|v| v.downcast::<NSString>().ok())
                    .map(|v| v.to_string())
                    .filter(|s| !s.is_empty());
                result.push(Self {
                    pid,
                    id,
                    frame,
                    title,
                });
            }
        }
        Some(result)
    }

    pub fn capture(self) -> Receiver<Result<Image, &'static str>> {
        let (tx, rx) = mpsc::channel();
        self.with_window(move |window| {
            let (filter, config) = match window {
                Ok(pair) => pair,
                Err(error) => {
                    let _ = tx.send(Err(error));
                    return;
                }
            };
            let tx = tx.clone();
            screenshot(&filter, &config, move |frame| {
                let image = frame.and_then(encode);
                let _ = tx.send(image.ok_or("Couldn’t capture this window"));
            });
        });
        rx
    }

    pub(crate) fn with_window(
        self,
        ready: impl Fn(Result<WindowConfig, &'static str>) + Send + Sync + 'static,
    ) {
        let own_process = self.pid == std::process::id() as i32;
        let content = RcBlock::new(move |ptr: *mut SCShareableContent, _: *mut NSError| {
            // SAFETY: ScreenCaptureKit lends the content for this callback only.
            ready(
                unsafe { ptr.as_ref() }
                    .ok_or("Check Screen Recording access and retry")
                    .and_then(|content| self.window_config(content)),
            );
        });
        // SAFETY: Both APIs copy the completion block. It owns its channel and ID.
        unsafe {
            if own_process {
                SCShareableContent::getCurrentProcessShareableContentWithCompletionHandler(
                    &content,
                );
            } else {
                SCShareableContent::getShareableContentExcludingDesktopWindows_onScreenWindowsOnly_completionHandler(true, true, &content);
            }
        }
    }

    fn window_config(&self, content: &SCShareableContent) -> Result<WindowConfig, &'static str> {
        // SAFETY: macOS 14.4+ provides these selectors. The retained window and
        // configuration live through submission. The copied block owns its sender.
        unsafe {
            let window = content
                .windows()
                .iter()
                .find(|w| {
                    w.windowID() == self.id
                        && w.owningApplication()
                            .is_some_and(|a| a.processID() == self.pid)
                })
                .ok_or("Window no longer available")?;
            if let (Some(expected), Some(actual)) = (&self.title, window.title())
                && !actual.is_empty()
                && actual.to_string() != *expected
            {
                return Err("Window changed — capture again");
            }
            let filter = SCContentFilter::initWithDesktopIndependentWindow(
                SCContentFilter::alloc(),
                &window,
            );
            let scale = f64::from(filter.pointPixelScale());
            let size = window.frame().size;
            let config = SCStreamConfiguration::new();
            config.setWidth((size.width * scale).round() as usize);
            config.setHeight((size.height * scale).round() as usize);
            config.setShowsCursor(false);
            config.setIgnoreShadowsSingleWindow(true);
            config.setIncludeChildWindows(false);
            Ok((filter, config))
        }
    }
}

pub(crate) type WindowConfig = (Retained<SCContentFilter>, Retained<SCStreamConfiguration>);

fn screenshot(
    filter: &SCContentFilter,
    stream: &SCStreamConfiguration,
    finish: impl Fn(Option<&CGImage>) + Send + Sync + 'static,
) {
    // Both calls retain the inputs and copy the completion block. Encode
    // the image inside the callback while ScreenCaptureKit lends it to us.
    if objc2::available!(macos = 26.0) {
        let completion = RcBlock::new(move |ptr: *mut SCScreenshotOutput, _: *mut NSError| {
            // SAFETY: A non-null output is valid until this block returns.
            let image = unsafe { ptr.as_ref().and_then(|output| output.sdrImage()) };
            finish(image.as_deref());
        });
        // SAFETY: macOS 26+ provides the screenshot-specific configuration.
        // Its default dimensions capture the window at native resolution.
        unsafe {
            let config = SCScreenshotConfiguration::new();
            config.setShowsCursor(false);
            config.setIgnoreShadows(true);
            config.setIncludeChildWindows(false);
            config.setDynamicRange(SCScreenshotDynamicRange::SDR);
            config.setDisplayIntent(SCScreenshotDisplayIntent::Canonical);
            SCScreenshotManager::captureScreenshotWithFilter_configuration_completionHandler(
                filter,
                &config,
                Some(&completion),
            );
        }
    } else {
        let completion = RcBlock::new(move |ptr: *mut CGImage, _: *mut NSError| {
            // SAFETY: A non-null image is valid until this block returns.
            finish(unsafe { ptr.as_ref() });
        });
        // SAFETY: The stream-based screenshot API is available on macOS 14+.
        unsafe {
            SCScreenshotManager::captureImageWithFilter_configuration_completionHandler(
                filter,
                stream,
                Some(&completion),
            );
        }
    }
}

#[cfg(test)]
fn document_size(width: f64, height: f64) -> bool {
    Target::core_rect([0., 0., width, height])
        .is_some_and(|r| appshots_core::window::document_size(r.w, r.h))
}

#[test]
fn skips_chrome_strips_at_either_display_scale() {
    assert!(!document_size(2000., 63.));
    assert!(!document_size(1000., 31.5));
    assert!(!document_size(66., 20.));
    assert!(document_size(160., 100.));
    assert!(document_size(2000., 1253.));
}

#[test]
fn ignores_untitled_selection_badges_in_the_pixel_fallback() {
    let mut badge = Target {
        pid: 1,
        id: 2,
        frame: [90., 120., 53., 48.],
        title: None,
    };
    assert!(!badge.is_document());
    badge.title = Some("Swatch".to_owned());
    assert!(badge.is_document());
}

fn encode(image: &CGImage) -> Option<Image> {
    let bytes = CFMutableData::new(None, 0)?;
    let format = CFString::from_str("public.png");
    // Horizontal and vertical prediction keep flat areas and text compact
    // without trying every lossless PNG filter on every scanline.
    let filters = CFNumber::new_isize((IMAGEIO_PNG_FILTER_SUB | IMAGEIO_PNG_FILTER_UP) as isize);
    // SAFETY: ImageIO expects a CFNumber mask in the PNG properties.
    // Only the destination accesses the buffer until finalization.
    unsafe {
        let dest = CGImageDestination::with_data(&bytes, &format, 1, None)?;
        let png = CFDictionary::from_slices(&[kCGImagePropertyPNGCompressionFilter], &[&*filters]);
        let props = CFDictionary::from_slices(&[kCGImagePropertyPNGDictionary], &[png.as_opaque()]);
        dest.add_image(image, Some(props.as_opaque()));
        dest.finalize().then_some(())?;
    }
    Some(Image {
        png: bytes.to_vec(),
        original: (CGImage::bits_per_component(Some(image)) == 8
            && CGImage::bits_per_pixel(Some(image)) == 32)
            .then(|| Snapshot(image.retain())),
    })
}
