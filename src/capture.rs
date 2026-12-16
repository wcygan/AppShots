//! Freeze the window identity synchronously. ScreenCaptureKit can finish later,
//! even after the user has switched to the destination app.
use block2::RcBlock;
use objc2::runtime::AnyObject;
use objc2::{AnyThread, rc::Retained};
use objc2_app_kit::{NSBitmapImageFileType, NSBitmapImageRep, NSWorkspace};
use objc2_core_graphics::{CGImage, CGWindowListCopyWindowInfo, CGWindowListOption};
use objc2_foundation::{NSArray, NSDictionary, NSError, NSNumber, NSString, ns_string};
use objc2_screen_capture_kit::{
    SCContentFilter, SCScreenshotManager, SCShareableContent, SCStreamConfiguration,
};
use std::sync::mpsc::{self, Receiver};

pub struct Image {
    pub png: Vec<u8>,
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
}

impl Target {
    pub fn for_pid(pid: i32) -> Option<Self> {
        Self::windows(pid)?.into_iter().find(Self::is_document)
    }

    /// Display placement only. Never re-resolve the capture from focus.
    pub fn current_bounds(&self) -> [f64; 4] {
        Self::windows(self.pid)
            .and_then(|windows| windows.into_iter().find(|window| window.id == self.id))
            .map_or(self.frame, |window| window.frame)
    }

    pub(crate) fn is_document(&self) -> bool {
        document_size(self.frame[2], self.frame[3])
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
            let completion = RcBlock::new(move |ptr: *mut CGImage, _: *mut NSError| {
                // SAFETY: Encode the borrowed image before the callback returns.
                let image = unsafe { ptr.as_ref() }.and_then(encode);
                let _ = tx.send(image.ok_or("Couldn’t capture this window"));
            });
            // SAFETY: ScreenCaptureKit copies the block and retains its inputs.
            unsafe {
                SCScreenshotManager::captureImageWithFilter_configuration_completionHandler(
                    &filter,
                    &config,
                    Some(&completion),
                );
            }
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

fn document_size(width: f64, height: f64) -> bool {
    width > 40. && height > 40. && width < height * 16.
}

#[test]
fn skips_chrome_strips_at_either_display_scale() {
    assert!(!document_size(2000., 63.));
    assert!(!document_size(1000., 31.5));
    assert!(!document_size(66., 20.));
    assert!(document_size(160., 100.));
    assert!(document_size(2000., 1253.));
}

fn encode(image: &CGImage) -> Option<Image> {
    let bitmap = NSBitmapImageRep::initWithCGImage(NSBitmapImageRep::alloc(), image);
    // SAFETY: An empty properties dictionary requests the default PNG options.
    let png = unsafe {
        bitmap.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new())
    }?;
    Some(Image { png: png.to_vec() })
}
