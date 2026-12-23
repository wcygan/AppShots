//! Shared AppShots preferences and native macOS Settings window.
//!
//! Both the menu bar app (`AppShots`) and the CLI (`appshots-cli settings`)
//! read and write the `dev.wcygan.AppShots` `NSUserDefaults` domain via
//! `cfprefsd`, so changes take effect without leaving the Seatbelt sandbox.

use crate::login::{self, Login};
use crate::video::{RecordingLimit, RecordingQuality};
use objc2::{
    AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send,
    rc::Retained,
    runtime::{AnyObject, ProtocolObject},
    sel,
};
use objc2_app_kit::*;
use objc2_foundation::{
    NSBundle, NSNotification, NSObject, NSObjectProtocol, NSPoint, NSRect, NSSize, NSString,
    NSUserDefaults, ns_string,
};
use std::cell::Cell;

pub const APP_BUNDLE_ID: &str = "dev.wcygan.AppShots";

pub const KEY_CAPTURE_SHORTCUT: &str = "CaptureShortcut";
pub const KEY_DISABLE_HOLD_VIDEO: &str = "DisableHoldVideo";
pub const KEY_MUTE_APP_AUDIO: &str = "MuteAppAudio";
pub const KEY_MUTE_MICROPHONE: &str = "MuteMicrophone";
pub const KEY_PREVIEW: &str = "Preview";
pub const KEY_IMAGE_ONLY: &str = "ImageOnly";
pub const KEY_RECORDING_LIMIT: &str = "RecordingLimitSeconds";
pub const KEY_RECORDING_QUALITY: &str = "RecordingQuality";

pub const SHORTCUT_MODIFIERS: [(&str, &str); 6] = [
    ("⌃⌥", "control+alt"),
    ("⌃⇧", "control+shift"),
    ("⌥⇧", "alt+shift"),
    ("⌥⌘", "alt+super"),
    ("⇧⌘", "shift+super"),
    ("⌃⌥⌘", "control+alt+super"),
];
pub const SHORTCUT_KEYS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShortcutPreference {
    pub modifiers: usize,
    pub key: usize,
}

impl ShortcutPreference {
    pub fn from_raw(value: isize) -> Option<Self> {
        let index = usize::try_from(value).ok()?.checked_sub(1)?;
        (index < SHORTCUT_MODIFIERS.len() * SHORTCUT_KEYS.len()).then_some(Self {
            modifiers: index / SHORTCUT_KEYS.len(),
            key: index % SHORTCUT_KEYS.len(),
        })
    }

    pub fn to_raw(self) -> isize {
        (1 + self.modifiers * SHORTCUT_KEYS.len() + self.key) as isize
    }

    pub fn label(self) -> String {
        format!(
            "{}{}",
            SHORTCUT_MODIFIERS[self.modifiers].0, SHORTCUT_KEYS[self.key] as char
        )
    }
}

/// All user-configurable AppShots preferences persisted in `NSUserDefaults`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Preferences {
    pub shortcut: Option<ShortcutPreference>,
    pub hold_video: bool,
    pub app_audio: bool,
    pub microphone: bool,
    pub preview: bool,
    pub image_only: bool,
    pub recording_limit: RecordingLimit,
    pub recording_quality: RecordingQuality,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            shortcut: None,
            hold_video: true,
            app_audio: true,
            microphone: true,
            preview: false,
            image_only: false,
            recording_limit: RecordingLimit::Seconds30,
            recording_quality: RecordingQuality::Standard,
        }
    }
}

/// Returns the `NSUserDefaults` handle for `dev.wcygan.AppShots` whether called
/// from the signed menu bar app bundle or from `appshots-cli`.
pub fn app_defaults() -> Retained<NSUserDefaults> {
    if NSBundle::mainBundle().bundleIdentifier().as_deref()
        == Some(&*NSString::from_str(APP_BUNDLE_ID))
    {
        NSUserDefaults::standardUserDefaults()
    } else {
        NSUserDefaults::initWithSuiteName(
            NSUserDefaults::alloc(),
            Some(&NSString::from_str(APP_BUNDLE_ID)),
        )
        .unwrap_or_else(NSUserDefaults::standardUserDefaults)
    }
}

impl Preferences {
    pub fn load_from(defaults: &NSUserDefaults) -> Self {
        Self {
            shortcut: ShortcutPreference::from_raw(
                defaults.integerForKey(&NSString::from_str(KEY_CAPTURE_SHORTCUT)),
            ),
            hold_video: !defaults.boolForKey(&NSString::from_str(KEY_DISABLE_HOLD_VIDEO)),
            app_audio: !defaults.boolForKey(&NSString::from_str(KEY_MUTE_APP_AUDIO)),
            microphone: !defaults.boolForKey(&NSString::from_str(KEY_MUTE_MICROPHONE)),
            preview: defaults.boolForKey(&NSString::from_str(KEY_PREVIEW)),
            image_only: defaults.boolForKey(&NSString::from_str(KEY_IMAGE_ONLY)),
            recording_limit: RecordingLimit::from_preference(
                defaults.integerForKey(&NSString::from_str(KEY_RECORDING_LIMIT)),
            ),
            recording_quality: RecordingQuality::from_preference(
                defaults.integerForKey(&NSString::from_str(KEY_RECORDING_QUALITY)),
            ),
        }
    }

    pub fn save_to(self, defaults: &NSUserDefaults) {
        defaults.setInteger_forKey(
            self.shortcut.map_or(0, ShortcutPreference::to_raw),
            &NSString::from_str(KEY_CAPTURE_SHORTCUT),
        );
        defaults.setBool_forKey(
            !self.hold_video,
            &NSString::from_str(KEY_DISABLE_HOLD_VIDEO),
        );
        defaults.setBool_forKey(!self.app_audio, &NSString::from_str(KEY_MUTE_APP_AUDIO));
        defaults.setBool_forKey(!self.microphone, &NSString::from_str(KEY_MUTE_MICROPHONE));
        defaults.setBool_forKey(self.preview, &NSString::from_str(KEY_PREVIEW));
        defaults.setBool_forKey(self.image_only, &NSString::from_str(KEY_IMAGE_ONLY));
        defaults.setInteger_forKey(
            self.recording_limit.preference(),
            &NSString::from_str(KEY_RECORDING_LIMIT),
        );
        defaults.setInteger_forKey(
            self.recording_quality.preference(),
            &NSString::from_str(KEY_RECORDING_QUALITY),
        );
    }

    pub fn load() -> Self {
        Self::load_from(&app_defaults())
    }

    pub fn save(self) {
        self.save_to(&app_defaults());
    }

    pub fn shortcut_label(self) -> String {
        self.shortcut
            .map_or_else(|| "⌘ + ⌘".to_owned(), ShortcutPreference::label)
    }
}

struct Controls {
    defaults: Retained<NSUserDefaults>,
    stop_app_on_close: bool,
    closed: Cell<bool>,
    shortcut_modifiers: Retained<NSPopUpButton>,
    shortcut_key: Retained<NSPopUpButton>,
    hold_video: Retained<NSButton>,
    preview: Retained<NSButton>,
    image_only: Retained<NSButton>,
    recording_limit: Retained<NSPopUpButton>,
    recording_quality: Retained<NSPopUpButton>,
    app_audio: Retained<NSButton>,
    microphone: Retained<NSButton>,
    // Only the menu bar app can register itself as a login item.
    launch_at_login: Option<Retained<NSButton>>,
}

impl Controls {
    fn snapshot(&self) -> Preferences {
        let mod_idx = self.shortcut_modifiers.indexOfSelectedItem();
        let shortcut = if mod_idx <= 0 {
            None
        } else {
            let modifiers = (mod_idx - 1) as usize;
            let key = self.shortcut_key.indexOfSelectedItem().max(0) as usize;
            (modifiers < SHORTCUT_MODIFIERS.len() && key < SHORTCUT_KEYS.len())
                .then_some(ShortcutPreference { modifiers, key })
        };
        let limit_idx = self.recording_limit.indexOfSelectedItem().max(0) as usize;
        let recording_limit = RecordingLimit::ALL
            .get(limit_idx)
            .copied()
            .unwrap_or_default();
        let quality_idx = self.recording_quality.indexOfSelectedItem().max(0) as usize;
        let recording_quality = RecordingQuality::ALL
            .get(quality_idx)
            .copied()
            .unwrap_or_default();
        Preferences {
            shortcut,
            hold_video: self.hold_video.state() == NSControlStateValueOn,
            app_audio: self.app_audio.state() == NSControlStateValueOn,
            microphone: self.microphone.state() == NSControlStateValueOn,
            preview: self.preview.state() == NSControlStateValueOn,
            image_only: self.image_only.state() == NSControlStateValueOn,
            recording_limit,
            recording_quality,
        }
    }

    fn apply(&self, prefs: Preferences) {
        if let Some(binding) = prefs.shortcut {
            self.shortcut_modifiers
                .selectItemAtIndex((binding.modifiers + 1) as isize);
            self.shortcut_key.selectItemAtIndex(binding.key as isize);
            self.shortcut_key.setEnabled(true);
        } else {
            self.shortcut_modifiers.selectItemAtIndex(0);
            self.shortcut_key.selectItemAtIndex(18); // 'S' default when enabling custom
            self.shortcut_key.setEnabled(false);
        }
        self.hold_video.setState(prefs.hold_video.into());
        self.preview.setState(prefs.preview.into());
        self.image_only.setState(prefs.image_only.into());
        let limit_idx = RecordingLimit::ALL
            .iter()
            .position(|&p| p == prefs.recording_limit)
            .unwrap_or(0);
        self.recording_limit.selectItemAtIndex(limit_idx as isize);
        let quality_idx = RecordingQuality::ALL
            .iter()
            .position(|&p| p == prefs.recording_quality)
            .unwrap_or(0);
        self.recording_quality
            .selectItemAtIndex(quality_idx as isize);
        self.app_audio.setState(prefs.app_audio.into());
        self.microphone.setState(prefs.microphone.into());
        self.refresh_login();
    }

    fn refresh_login(&self) {
        let Some(button) = &self.launch_at_login else {
            return;
        };
        let status = login::status();
        button.setState((status == Login::On).into());
        button.setTitle(if status == Login::NeedsApproval {
            ns_string!("Launch at login (approve in System Settings…)")
        } else {
            ns_string!("Launch at login")
        });
    }
}

define_class!(
    // SAFETY: NSObject has no subclass requirements. AppKit invokes these
    // actions and delegate callbacks on the main thread.
    #[unsafe(super = NSObject)]
    #[thread_kind = MainThreadOnly]
    #[ivars = Controls]
    struct Controller;

    unsafe impl NSObjectProtocol for Controller {}

    unsafe impl NSWindowDelegate for Controller {
        #[unsafe(method(windowWillClose:))]
        fn will_close(&self, _: &NSNotification) {
            let state = self.ivars();
            state.closed.set(true);
            if state.stop_app_on_close {
                NSApplication::sharedApplication(self.mtm()).stop(None);
            } else {
                NSApplication::sharedApplication(self.mtm())
                    .setActivationPolicy(NSApplicationActivationPolicy::Accessory);
            }
        }
    }

    impl Controller {
        #[unsafe(method(settingsChanged:))]
        fn changed(&self, _sender: &AnyObject) {
            let state = self.ivars();
            let custom = state.shortcut_modifiers.indexOfSelectedItem() > 0;
            state.shortcut_key.setEnabled(custom);
            state.snapshot().save_to(&state.defaults);
        }

        #[unsafe(method(loginChanged:))]
        fn login_changed(&self, _sender: &AnyObject) {
            // Show what macOS recorded, even if it refused the change.
            login::toggle();
            self.ivars().refresh_login();
        }
    }
);

pub struct SettingsWindow {
    window: Retained<NSWindow>,
    controller: Retained<Controller>,
}

impl SettingsWindow {
    pub fn new(mtm: MainThreadMarker, stop_app_on_close: bool) -> Self {
        const WIDTH: f64 = 460.;
        const HEIGHT: f64 = 460.;

        // SAFETY: Retain the window for reuse until dropped.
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
        window.setTitle(ns_string!("AppShots Settings"));
        window.center();

        let view = window.contentView().unwrap();
        let defaults = app_defaults();
        let prefs = Preferences::load_from(&defaults);

        label(&view, "AppShots Settings", 24., 414., 18., true);
        label(
            &view,
            "Changes save immediately and sync with the menu bar app.",
            24.,
            392.,
            12.,
            false,
        );
        separator(&view, 24., 378., WIDTH - 48.);

        // Capture section
        label(&view, "Capture", 24., 352., 13., true);
        label(&view, "Shortcut", 24., 323., 13., false);
        let shortcut_modifiers = NSPopUpButton::initWithFrame_pullsDown(
            NSPopUpButton::alloc(mtm),
            rect(164., 317., 196., 28.),
            false,
        );
        shortcut_modifiers.addItemWithTitle(ns_string!("Both Command Keys (⌘ + ⌘)"));
        for (mod_label, _) in SHORTCUT_MODIFIERS {
            shortcut_modifiers.addItemWithTitle(&NSString::from_str(mod_label));
        }
        view.addSubview(&shortcut_modifiers);

        let shortcut_key = NSPopUpButton::initWithFrame_pullsDown(
            NSPopUpButton::alloc(mtm),
            rect(368., 317., 68., 28.),
            false,
        );
        for &key in SHORTCUT_KEYS {
            shortcut_key.addItemWithTitle(&NSString::from_str(&(key as char).to_string()));
        }
        view.addSubview(&shortcut_key);

        let hold_video = checkbox(
            &view,
            "Hold shortcut (½s) to start video recording",
            24.,
            286.,
            WIDTH - 48.,
        );
        let preview = checkbox(&view, "Preview before sharing", 24., 260., WIDTH - 48.);
        let image_only = checkbox(
            &view,
            "Image only (skip Markdown context)",
            24.,
            234.,
            WIDTH - 48.,
        );

        separator(&view, 24., 218., WIDTH - 48.);

        // Video recording section
        label(&view, "Video Recording", 24., 192., 13., true);
        label(&view, "Recording Limit", 24., 162., 13., false);
        let recording_limit = NSPopUpButton::initWithFrame_pullsDown(
            NSPopUpButton::alloc(mtm),
            rect(164., 156., 272., 28.),
            false,
        );
        for preset in RecordingLimit::ALL {
            recording_limit.addItemWithTitle(&NSString::from_str(&format!(
                "{} ({})",
                preset.menu_label(),
                preset.limit_phrase()
            )));
        }
        view.addSubview(&recording_limit);

        label(&view, "Recording Quality", 24., 130., 13., false);
        let recording_quality = NSPopUpButton::initWithFrame_pullsDown(
            NSPopUpButton::alloc(mtm),
            rect(164., 124., 272., 28.),
            false,
        );
        for preset in RecordingQuality::ALL {
            recording_quality.addItemWithTitle(&NSString::from_str(preset.menu_label()));
        }
        recording_quality.setToolTip(Some(ns_string!(
            "Standard uses 24 fps H.264. Compact uses 4 fps with a bitrate cap to keep 2–5 minute clips small while keeping UI text crisp and audio at full clarity."
        )));
        view.addSubview(&recording_quality);

        let app_audio = checkbox(
            &view,
            "App audio (all windows of captured app)",
            24.,
            94.,
            WIDTH - 48.,
        );
        let microphone = checkbox(&view, "Microphone narration", 24., 68., WIDTH - 48.);

        separator(&view, 24., 54., WIDTH - 48.);

        let launch_at_login =
            (!stop_app_on_close).then(|| checkbox(&view, "Launch at login", 24., 19., 310.));

        // SAFETY: `window` handles `performClose:` and outlives this button.
        let done = unsafe {
            NSButton::buttonWithTitle_target_action(
                ns_string!("Done"),
                Some(&window),
                Some(sel!(performClose:)),
                mtm,
            )
        };
        done.setFrame(rect(WIDTH - 115., 14., 91., 32.));
        done.setKeyEquivalent(ns_string!("\r"));
        view.addSubview(&done);

        let controls = Controls {
            defaults,
            stop_app_on_close,
            closed: Cell::new(false),
            shortcut_modifiers,
            shortcut_key,
            hold_video,
            preview,
            image_only,
            recording_limit,
            recording_quality,
            app_audio,
            microphone,
            launch_at_login,
        };
        controls.apply(prefs);

        let this = Controller::alloc(mtm).set_ivars(controls);
        // SAFETY: Initialize NSObject and connect each control to `settingsChanged:`.
        let controller: Retained<Controller> = unsafe { msg_send![super(this), init] };
        let ivars = controller.ivars();
        unsafe {
            ivars
                .shortcut_modifiers
                .setAction(Some(sel!(settingsChanged:)));
            ivars.shortcut_modifiers.setTarget(Some(&controller));
            ivars.shortcut_key.setAction(Some(sel!(settingsChanged:)));
            ivars.shortcut_key.setTarget(Some(&controller));
            ivars.hold_video.setAction(Some(sel!(settingsChanged:)));
            ivars.hold_video.setTarget(Some(&controller));
            ivars.preview.setAction(Some(sel!(settingsChanged:)));
            ivars.preview.setTarget(Some(&controller));
            ivars.image_only.setAction(Some(sel!(settingsChanged:)));
            ivars.image_only.setTarget(Some(&controller));
            ivars
                .recording_limit
                .setAction(Some(sel!(settingsChanged:)));
            ivars.recording_limit.setTarget(Some(&controller));
            ivars
                .recording_quality
                .setAction(Some(sel!(settingsChanged:)));
            ivars.recording_quality.setTarget(Some(&controller));
            ivars.app_audio.setAction(Some(sel!(settingsChanged:)));
            ivars.app_audio.setTarget(Some(&controller));
            ivars.microphone.setAction(Some(sel!(settingsChanged:)));
            ivars.microphone.setTarget(Some(&controller));
            if let Some(button) = &ivars.launch_at_login {
                button.setAction(Some(sel!(loginChanged:)));
                button.setTarget(Some(&controller));
            }
        }
        window.setDelegate(Some(ProtocolObject::from_ref(&*controller)));

        Self { window, controller }
    }

    pub fn show(&self) {
        let state = self.controller.ivars();
        state.closed.set(false);
        state.apply(Preferences::load_from(&state.defaults));
        let app = NSApplication::sharedApplication(self.window.mtm());
        app.setActivationPolicy(NSApplicationActivationPolicy::Regular);
        #[allow(deprecated)]
        app.activateIgnoringOtherApps(true);
        self.window.orderFrontRegardless();
        self.window.makeKeyAndOrderFront(None);
    }

    pub fn current(&self) -> Preferences {
        self.controller.ivars().snapshot()
    }
}

/// Run the standalone Settings window until the user closes it, returning the
/// final saved preferences.
pub fn run_standalone(mtm: MainThreadMarker) -> Preferences {
    let app = NSApplication::sharedApplication(mtm);
    app.setActivationPolicy(NSApplicationActivationPolicy::Regular);
    app.finishLaunching();
    let window = SettingsWindow::new(mtm, true);
    window.show();
    app.run();
    window.current()
}

fn rect(x: f64, y: f64, w: f64, h: f64) -> NSRect {
    NSRect::new(NSPoint::new(x, y), NSSize::new(w, h))
}

fn label(
    view: &NSView,
    text: &str,
    x: f64,
    y: f64,
    size: f64,
    bold: bool,
) -> Retained<NSTextField> {
    let field = NSTextField::labelWithString(&NSString::from_str(text), view.mtm());
    let font = if bold {
        NSFont::boldSystemFontOfSize(size)
    } else {
        field.setTextColor(Some(&NSColor::secondaryLabelColor()));
        NSFont::systemFontOfSize(size)
    };
    field.setFont(Some(&font));
    field.sizeToFit();
    field.setFrameOrigin(NSPoint::new(x, y));
    view.addSubview(&field);
    field
}

fn separator(view: &NSView, x: f64, y: f64, w: f64) {
    let rule = NSBox::initWithFrame(NSBox::alloc(view.mtm()), rect(x, y, w, 1.));
    rule.setBoxType(NSBoxType::Separator);
    view.addSubview(&rule);
}

fn checkbox(view: &NSView, title: &str, x: f64, y: f64, w: f64) -> Retained<NSButton> {
    // SAFETY: `checkboxWithTitle:target:action:` creates a standard AppKit
    // switch button; target/action are wired once the controller is allocated.
    let button = unsafe {
        NSButton::checkboxWithTitle_target_action(
            &NSString::from_str(title),
            None,
            None,
            view.mtm(),
        )
    };
    button.setFrame(rect(x, y, w, 22.));
    view.addSubview(&button);
    button
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preferences_round_trip_through_user_defaults_suite() {
        let suite = NSString::from_str(&format!(
            "dev.wcygan.AppShots.settings.test.{}",
            std::process::id()
        ));
        let defaults = NSUserDefaults::initWithSuiteName(NSUserDefaults::alloc(), Some(&suite))
            .expect("suite defaults");
        defaults.removePersistentDomainForName(&suite);

        assert_eq!(Preferences::load_from(&defaults), Preferences::default());

        let custom = Preferences {
            shortcut: Some(ShortcutPreference {
                modifiers: 3,
                key: 18,
            }),
            hold_video: false,
            app_audio: false,
            microphone: true,
            preview: true,
            image_only: true,
            recording_limit: RecordingLimit::Minutes5,
            recording_quality: RecordingQuality::Compact,
        };
        custom.save_to(&defaults);
        assert_eq!(Preferences::load_from(&defaults), custom);
        assert_eq!(custom.shortcut_label(), "⌥⌘S");

        defaults.removePersistentDomainForName(&suite);
    }

    #[test]
    fn shortcut_preference_bounds_and_invalid_values() {
        assert_eq!(ShortcutPreference::from_raw(0), None);
        assert_eq!(ShortcutPreference::from_raw(-5), None);
        let max = (SHORTCUT_MODIFIERS.len() * SHORTCUT_KEYS.len()) as isize;
        assert!(ShortcutPreference::from_raw(max).is_some());
        assert_eq!(ShortcutPreference::from_raw(max + 1), None);
    }
}
