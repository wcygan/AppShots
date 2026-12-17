use appshots::indicator;
mod options;
mod setup;
use crate::permissions::{self, Grants, Permission};
use crate::shortcut::{Binding, Shortcut};
use appshots::capture::Target;
use appshots::clipboard::Destination;
use appshots::context::Shot;
use appshots::settings::{self, Preferences, SettingsWindow};
use appshots::video::{self, AudioSources, RecordingLimit, RecordingOptions, RecordingQuality};
use appshots_core::effect::SettingsPane;
use objc2::{
    DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send,
    rc::Retained,
    runtime::{AnyObject, ProtocolObject},
    sel,
};
use objc2_app_kit::*;
use objc2_av_foundation::AVAuthorizationStatus;
use objc2_foundation::{
    NSObject, NSObjectProtocol, NSPoint, NSRect, NSSize, NSString, NSUserDefaults, ns_string,
};
use setup::Setup;
use std::cell::{Cell, OnceCell};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum MenuAction {
    Capture,
    Copy(Destination),
    Discard,
}

const LIMIT_KEY: &str = "RecordingLimitSeconds";
const QUALITY_KEY: &str = "RecordingQuality";

fn hold_video_tooltip(limit: RecordingLimit) -> String {
    format!(
        "Tap for a screenshot. Hold for half a second to start recording this window, then release. Press the shortcut again to stop or Esc to discard. Maximum {}.",
        limit.limit_phrase()
    )
}

struct MenuState {
    action: Cell<Option<MenuAction>>,
    target: Cell<Option<Destination>>,
    target_item: Retained<NSMenuItem>,
    setup: OnceCell<Setup>,
    show_setup: Cell<bool>,
    settings_window: OnceCell<SettingsWindow>,
    show_settings: Cell<bool>,
    preview: Retained<NSMenuItem>,
    configure: Cell<bool>,
    image_only: Retained<NSMenuItem>,
    hold_video: Retained<NSMenuItem>,
    app_audio: Retained<NSMenuItem>,
    mic: Retained<NSMenuItem>,
    recording_limit: Cell<RecordingLimit>,
    limit_items: Vec<(RecordingLimit, Retained<NSMenuItem>)>,
    recording_quality: Cell<RecordingQuality>,
    quality_items: Vec<(RecordingQuality, Retained<NSMenuItem>)>,
}

fn target_title(grants: Grants, target: Option<Destination>) -> String {
    match appshots_core::policy::routing_mode(grants.screen, grants.accessibility, target) {
        appshots_core::policy::RoutingMode::Unavailable => {
            "Capture unavailable · Allow Screen Recording".into()
        }
        appshots_core::policy::RoutingMode::CopyOnlyNoAccessibility => {
            "Copy only · Allow Accessibility to enable paste".into()
        }
        appshots_core::policy::RoutingMode::CopyOnlyNoAssistant => {
            "Copy only · Focus an assistant to enable paste".into()
        }
        appshots_core::policy::RoutingMode::AutoPaste(dest) => {
            format!("Auto-paste · {}", dest.name())
        }
    }
}

#[test]
fn a_remembered_client_does_not_override_missing_permissions() {
    let client = Some(Destination::T3Code);
    let mut grants = Grants {
        screen: false,
        accessibility: true,
    };
    assert!(target_title(grants, client).starts_with("Capture unavailable"));
    grants.screen = true;
    grants.accessibility = false;
    assert_eq!(target_title(grants, client), target_title(grants, None));
    assert!(target_title(grants, client).starts_with("Copy only"));
    grants.accessibility = true;
    assert!(target_title(grants, None).starts_with("Copy only"));
    assert_eq!(target_title(grants, client), "Auto-paste · T3 Code");
}

#[test]
fn hold_video_tooltip_reflects_active_recording_limit() {
    assert!(hold_video_tooltip(RecordingLimit::Seconds30).ends_with("Maximum 30 seconds."));
    assert!(hold_video_tooltip(RecordingLimit::Minutes1).ends_with("Maximum 1 minute."));
    assert!(hold_video_tooltip(RecordingLimit::Minutes2).ends_with("Maximum 2 minutes."));
    assert!(hold_video_tooltip(RecordingLimit::Minutes3).ends_with("Maximum 3 minutes."));
    assert!(hold_video_tooltip(RecordingLimit::Minutes5).ends_with("Maximum 5 minutes."));
}

#[test]
fn recording_preferences_persist_in_user_defaults_suite() {
    let suite = NSString::from_str(&format!("dev.wcygan.AppShots.test.{}", std::process::id()));
    let defaults =
        NSUserDefaults::initWithSuiteName(objc2::AnyThread::alloc(), Some(&suite)).unwrap();
    defaults.removePersistentDomainForName(&suite);

    // Unset keys fall back to defaults.
    assert_eq!(
        RecordingLimit::from_preference(defaults.integerForKey(&NSString::from_str(LIMIT_KEY))),
        RecordingLimit::Seconds30
    );
    assert_eq!(
        RecordingQuality::from_preference(defaults.integerForKey(&NSString::from_str(QUALITY_KEY))),
        RecordingQuality::Standard
    );

    // Saved presets round-trip accurately.
    defaults.setInteger_forKey(
        RecordingLimit::Minutes3.preference(),
        &NSString::from_str(LIMIT_KEY),
    );
    defaults.setInteger_forKey(
        RecordingQuality::Compact.preference(),
        &NSString::from_str(QUALITY_KEY),
    );
    assert_eq!(
        RecordingLimit::from_preference(defaults.integerForKey(&NSString::from_str(LIMIT_KEY))),
        RecordingLimit::Minutes3
    );
    assert_eq!(
        RecordingQuality::from_preference(defaults.integerForKey(&NSString::from_str(QUALITY_KEY))),
        RecordingQuality::Compact
    );

    defaults.removePersistentDomainForName(&suite);
}

define_class!(
    // SAFETY: NSObject has no subclass requirements. AppKit invokes these
    // one-argument actions on the main thread.
    #[unsafe(super = NSObject)]
    #[thread_kind = MainThreadOnly]
    #[ivars = MenuState]
    struct Actions;

    // SAFETY: The status menu and its delegate live on the main thread.
    unsafe impl NSObjectProtocol for Actions {}
    // SAFETY: Only the setup window uses this delegate, on the main thread.
    unsafe impl NSWindowDelegate for Actions {
        #[unsafe(method(windowWillClose:))]
        fn setup_will_close(&self, _: &objc2_foundation::NSNotification) {
            if let Some(setup) = self.ivars().setup.get() {
                setup.stop_following();
            }
            NSApplication::sharedApplication(self.mtm())
                .setActivationPolicy(NSApplicationActivationPolicy::Accessory);
        }
    }

    unsafe impl NSMenuDelegate for Actions {
        #[unsafe(method(menuNeedsUpdate:))]
        fn update_menu(&self, _menu: &NSMenu) {
            // Check when the menu opens, without polling grants on idle ticks.
            let state = self.ivars();
            let title = target_title(Grants::current(), state.target.get());
            state.target_item.setTitle(&NSString::from_str(&title));
        }
    }

    impl Actions {
        #[unsafe(method(captureWindow:))]
        fn capture(&self, _sender: &AnyObject) {
            self.ivars().action.set(Some(MenuAction::Capture));
        }

        #[unsafe(method(discardRecording:))]
        fn discard(&self, _sender: &AnyObject) {
            self.ivars().action.set(Some(MenuAction::Discard));
        }

        #[unsafe(method(copyWindow:))]
        fn copy_window(&self, _sender: &AnyObject) {
            self.ivars().action.set(Some(MenuAction::Copy(Destination::OtherApps)));
        }

        #[unsafe(method(copyPaths:))]
        fn copy_paths(&self, _sender: &AnyObject) {
            self.ivars().action.set(Some(MenuAction::Copy(Destination::Terminal)));
        }

        #[unsafe(method(configureShortcut:))]
        fn configure_shortcut(&self, _sender: &AnyObject) {
            self.ivars().configure.set(true);
        }

        #[unsafe(method(loginItem:))]
        fn login_item(&self, sender: &NSMenuItem) {
            options::toggle_login(sender);
        }

        #[unsafe(method(toggleVideo:))]
        fn toggle_video(&self,sender:&NSMenuItem){
            let enabled=sender.state()!=NSControlStateValueOn;
            sender.setState(enabled.into());
            NSUserDefaults::standardUserDefaults().setBool_forKey(!enabled,ns_string!("DisableHoldVideo"));
        }

        #[unsafe(method(toggleAudio:))]
        fn toggle_audio(&self, sender: &NSMenuItem) {
            let key = if sender == &*self.ivars().mic { ns_string!("MuteMicrophone") } else { ns_string!("MuteAppAudio") };
            let enabled = sender.state() != NSControlStateValueOn;
            sender.setState(enabled.into());
            NSUserDefaults::standardUserDefaults().setBool_forKey(!enabled, key);
        }

        #[unsafe(method(selectRecordingLimit:))]
        fn select_recording_limit(&self, sender: &NSMenuItem) {
            let state = self.ivars();
            let Some(selected) = state
                .limit_items
                .iter()
                .find(|(_, item)| sender == &**item)
                .map(|(preset, _)| *preset)
            else {
                return;
            };
            state.recording_limit.set(selected);
            for (preset, item) in &state.limit_items {
                item.setState((*preset == selected).into());
            }
            state
                .hold_video
                .setToolTip(Some(&NSString::from_str(&hold_video_tooltip(selected))));
            NSUserDefaults::standardUserDefaults()
                .setInteger_forKey(selected.preference(), &NSString::from_str(LIMIT_KEY));
        }

        #[unsafe(method(selectRecordingQuality:))]
        fn select_recording_quality(&self, sender: &NSMenuItem) {
            let state = self.ivars();
            let Some(selected) = state
                .quality_items
                .iter()
                .find(|(_, item)| sender == &**item)
                .map(|(preset, _)| *preset)
            else {
                return;
            };
            state.recording_quality.set(selected);
            for (preset, item) in &state.quality_items {
                item.setState((*preset == selected).into());
            }
            NSUserDefaults::standardUserDefaults()
                .setInteger_forKey(selected.preference(), &NSString::from_str(QUALITY_KEY));
        }

        #[unsafe(method(microphoneAccess:))]
        fn microphone_access(&self, _sender: &AnyObject) {
            if video::microphone_access() == AVAuthorizationStatus::NotDetermined {
                video::request_microphone();
            } else {
                permissions::open_settings(SettingsPane::Microphone);
            }
        }

        #[unsafe(method(togglePreview:))]
        fn toggle_preview(&self, sender: &NSMenuItem) {
            let enabled = sender.state() != NSControlStateValueOn;
            sender.setState(enabled.into());
            NSUserDefaults::standardUserDefaults().setBool_forKey(enabled, ns_string!("Preview"));
        }

        #[unsafe(method(toggleImageOnly:))]
        fn toggle_image_only(&self, sender: &NSMenuItem) {
            let enabled = sender.state() != NSControlStateValueOn;
            sender.setState(enabled.into());
            NSUserDefaults::standardUserDefaults().setBool_forKey(enabled, ns_string!("ImageOnly"));
        }

        #[unsafe(method(showSetup:))]
        fn show_setup(&self, _sender: &AnyObject) {
            self.ivars().show_setup.set(true);
        }

        #[unsafe(method(showSettings:))]
        fn show_settings(&self, _sender: &AnyObject) {
            self.ivars().show_settings.set(true);
        }

        #[unsafe(method(enableScreen:))]
        fn enable_screen(&self, _sender: &AnyObject) {
            setup::request(Permission::Screen);
        }

        #[unsafe(method(enableAccessibility:))]
        fn enable_accessibility(&self, _sender: &AnyObject) {
            setup::request(Permission::Accessibility);
        }

        #[unsafe(method(repairScreen:))]
        fn repair_screen(&self, _sender: &AnyObject) {
            setup::repair(self.mtm(), Permission::Screen);
        }

        #[unsafe(method(repairAccessibility:))]
        fn repair_accessibility(&self, _sender: &AnyObject) {
            setup::repair(self.mtm(), Permission::Accessibility);
        }

        #[unsafe(method(relaunchApp:))]
        fn relaunch(&self, _sender: &AnyObject) {
            setup::relaunch(self.mtm());
        }
    }
);

pub struct Ui {
    item: Retained<NSStatusItem>,
    capture_item: Retained<NSMenuItem>,
    copy_item: Retained<NSMenuItem>,
    paths_item: Retained<NSMenuItem>,
    discard_item: Retained<NSMenuItem>,
    actions: Retained<Actions>,
    status: Retained<NSMenuItem>,
    notice: Option<(Retained<NSPanel>, Instant)>,
    indicator: Option<indicator::Indicator>,
    last_prefs: Preferences,
    last_prefs_sync: Instant,
}

impl Ui {
    pub fn new(mtm: MainThreadMarker, shortcut: &Shortcut) -> Self {
        let item = NSStatusBar::systemStatusBar().statusItemWithLength(NSSquareStatusItemLength);
        let button = item.button(mtm).unwrap();
        let icon = NSImage::imageWithSystemSymbolName_accessibilityDescription(
            ns_string!("camera.viewfinder"),
            Some(ns_string!("AppShots")),
        )
        .unwrap();
        icon.setTemplate(true);
        button.setImage(Some(&icon));

        let menu = NSMenu::new(mtm);
        let status = NSMenuItem::new(mtm);
        status.setTitle(ns_string!("AppShots"));
        menu.addItem(&status);
        let target_item = NSMenuItem::new(mtm);
        menu.addItem(&target_item);
        menu.addItem(&NSMenuItem::separatorItem(mtm));

        let defaults = NSUserDefaults::standardUserDefaults();
        let initial_limit =
            RecordingLimit::from_preference(defaults.integerForKey(&NSString::from_str(LIMIT_KEY)));
        let initial_quality = RecordingQuality::from_preference(
            defaults.integerForKey(&NSString::from_str(QUALITY_KEY)),
        );
        let limit_items: Vec<_> = RecordingLimit::ALL
            .into_iter()
            .map(|preset| (preset, NSMenuItem::new(mtm)))
            .collect();
        let quality_items: Vec<_> = RecordingQuality::ALL
            .into_iter()
            .map(|preset| (preset, NSMenuItem::new(mtm)))
            .collect();

        let choices = MenuState {
            action: Cell::new(None),
            target: Cell::new(None),
            target_item,
            setup: OnceCell::new(),
            show_setup: Cell::new(false),
            settings_window: OnceCell::new(),
            show_settings: Cell::new(false),
            preview: NSMenuItem::new(mtm),
            configure: Cell::new(false),
            image_only: NSMenuItem::new(mtm),
            hold_video: NSMenuItem::new(mtm),
            app_audio: NSMenuItem::new(mtm),
            mic: NSMenuItem::new(mtm),
            recording_limit: Cell::new(initial_limit),
            limit_items,
            recording_quality: Cell::new(initial_quality),
            quality_items,
        };
        let copy_item = NSMenuItem::new(mtm);
        let paths_item = NSMenuItem::new(mtm);
        let capture_item = NSMenuItem::new(mtm);
        let discard_item = NSMenuItem::new(mtm);
        let login = NSMenuItem::new(mtm);
        let this = Actions::alloc(mtm).set_ivars(choices);
        // SAFETY: Initialize NSObject and pair each selector with a live target
        // implementing that action. NSApplication handles terminate:.
        let actions: Retained<Actions> = unsafe { msg_send![super(this), init] };
        unsafe {
            capture_item.setAction(Some(sel!(captureWindow:)));
            capture_item.setTarget(Some(&actions));
            menu.addItem(&capture_item);
            discard_item.setTitle(ns_string!("Discard Recording"));
            discard_item.setAction(Some(sel!(discardRecording:)));
            discard_item.setTarget(Some(&actions));
            discard_item.setHidden(true);
            menu.addItem(&discard_item);
            let video = &actions.ivars().hold_video;
            video.setTitle(ns_string!("Hold Shortcut to Start Video"));
            video.setToolTip(Some(&NSString::from_str(&hold_video_tooltip(
                initial_limit,
            ))));
            video.setState((!defaults.boolForKey(ns_string!("DisableHoldVideo"))).into());
            video.setAction(Some(sel!(toggleVideo:)));
            video.setTarget(Some(&actions));
            menu.addItem(video);
            let sources = NSMenu::new(mtm);
            let audio = NSMenuItem::new(mtm);
            audio.setTitle(ns_string!("Recording Audio"));
            for (entry, title, key) in [
                (
                    &actions.ivars().app_audio,
                    ns_string!("App Audio · All Windows"),
                    ns_string!("MuteAppAudio"),
                ),
                (
                    &actions.ivars().mic,
                    ns_string!("Microphone"),
                    ns_string!("MuteMicrophone"),
                ),
            ] {
                entry.setTitle(title);
                entry.setState((!defaults.boolForKey(key)).into());
                entry.setAction(Some(sel!(toggleAudio:)));
                entry.setTarget(Some(&actions));
                sources.addItem(entry);
            }
            actions.ivars().app_audio.setToolTip(Some(ns_string!(
                "Includes sound from other windows and tabs of the captured app."
            )));
            sources.addItem(&NSMenuItem::separatorItem(mtm));
            sources
                .addItemWithTitle_action_keyEquivalent(
                    ns_string!("Microphone Access…"),
                    Some(sel!(microphoneAccess:)),
                    ns_string!(""),
                )
                .setTarget(Some(&actions));
            audio.setSubmenu(Some(&sources));
            menu.addItem(&audio);
            let limits = NSMenu::new(mtm);
            let limit_menu = NSMenuItem::new(mtm);
            limit_menu.setTitle(ns_string!("Recording Limit"));
            for (preset, entry) in &actions.ivars().limit_items {
                entry.setTitle(&NSString::from_str(preset.menu_label()));
                entry.setState((*preset == initial_limit).into());
                entry.setAction(Some(sel!(selectRecordingLimit:)));
                entry.setTarget(Some(&actions));
                limits.addItem(entry);
            }
            limit_menu.setSubmenu(Some(&limits));
            menu.addItem(&limit_menu);
            let qualities = NSMenu::new(mtm);
            let quality_menu = NSMenuItem::new(mtm);
            quality_menu.setTitle(ns_string!("Recording Quality"));
            for (preset, entry) in &actions.ivars().quality_items {
                entry.setTitle(&NSString::from_str(preset.menu_label()));
                entry.setToolTip(Some(&NSString::from_str(preset.tooltip())));
                entry.setState((*preset == initial_quality).into());
                entry.setAction(Some(sel!(selectRecordingQuality:)));
                entry.setTarget(Some(&actions));
                qualities.addItem(entry);
            }
            quality_menu.setSubmenu(Some(&qualities));
            menu.addItem(&quality_menu);
            let preview = &actions.ivars().preview;
            preview.setTitle(ns_string!("Preview Before Sharing"));
            preview.setState(defaults.boolForKey(ns_string!("Preview")).into());
            preview.setAction(Some(sel!(togglePreview:)));
            preview.setTarget(Some(&actions));
            menu.addItem(preview);
            let toggle = &actions.ivars().image_only;
            toggle.setTitle(ns_string!("Image Only"));
            toggle.setToolTip(Some(ns_string!("Skip Markdown for screenshots and videos. Recording Audio controls sound. Temporary files expire after 24 hours at launch or on the next file capture.")));
            toggle.setState(
                NSUserDefaults::standardUserDefaults()
                    .boolForKey(ns_string!("ImageOnly"))
                    .into(),
            );
            toggle.setAction(Some(sel!(toggleImageOnly:)));
            toggle.setTarget(Some(&actions));
            menu.addItem(toggle);
            menu.addItem(&NSMenuItem::separatorItem(mtm));
            copy_item.setTitle(ns_string!("Copy Window"));
            copy_item.setAction(Some(sel!(copyWindow:)));
            copy_item.setTarget(Some(&actions));
            menu.addItem(&copy_item);
            paths_item.setTitle(ns_string!("Copy Window Paths"));
            paths_item.setToolTip(Some(ns_string!(
                "Copy local file paths for a terminal agent without switching apps."
            )));
            paths_item.setAction(Some(sel!(copyPaths:)));
            paths_item.setTarget(Some(&actions));
            menu.addItem(&paths_item);
            menu.addItem(&NSMenuItem::separatorItem(mtm));
            menu.addItemWithTitle_action_keyEquivalent(
                ns_string!("Change Shortcut…"),
                Some(sel!(configureShortcut:)),
                ns_string!(""),
            )
            .setTarget(Some(&actions));
            options::refresh_login(&login);
            login.setAction(Some(sel!(loginItem:)));
            login.setTarget(Some(&actions));
            menu.addItem(&login);
            menu.addItemWithTitle_action_keyEquivalent(
                ns_string!("Settings…"),
                Some(sel!(showSettings:)),
                ns_string!(","),
            )
            .setTarget(Some(&actions));
            menu.addItemWithTitle_action_keyEquivalent(
                ns_string!("Setup & Repair…"),
                Some(sel!(showSetup:)),
                ns_string!(""),
            )
            .setTarget(Some(&actions));
            menu.addItem(&NSMenuItem::separatorItem(mtm));
            menu.addItemWithTitle_action_keyEquivalent(
                ns_string!("Quit AppShots"),
                Some(sel!(terminate:)),
                ns_string!("q"),
            );
        }
        menu.setDelegate(Some(ProtocolObject::from_ref(&*actions)));
        item.setMenu(Some(&menu));
        let ui = Self {
            item,
            actions,
            capture_item,
            copy_item,
            paths_item,
            discard_item,
            status,
            notice: None,
            indicator: None,
            last_prefs: Preferences::load_from(&defaults),
            last_prefs_sync: Instant::now(),
        };
        ui.refresh_shortcut(shortcut);
        ui
    }

    fn sync_preferences(&mut self, shortcut: &mut Shortcut) {
        if self.last_prefs_sync.elapsed() < Duration::from_millis(500) {
            return;
        }
        self.last_prefs_sync = Instant::now();
        let prefs = Preferences::load();
        if prefs == self.last_prefs {
            return;
        }
        let state = self.actions.ivars();
        state.hold_video.setState(prefs.hold_video.into());
        state.app_audio.setState(prefs.app_audio.into());
        state.mic.setState(prefs.microphone.into());
        state.preview.setState(prefs.preview.into());
        state.image_only.setState(prefs.image_only.into());
        state.recording_limit.set(prefs.recording_limit);
        for (preset, item) in &state.limit_items {
            item.setState((*preset == prefs.recording_limit).into());
        }
        state
            .hold_video
            .setToolTip(Some(&NSString::from_str(&hold_video_tooltip(
                prefs.recording_limit,
            ))));
        state.recording_quality.set(prefs.recording_quality);
        for (preset, item) in &state.quality_items {
            item.setState((*preset == prefs.recording_quality).into());
        }
        if prefs.shortcut != self.last_prefs.shortcut {
            let next = prefs.shortcut.map(|s| Binding {
                modifiers: s.modifiers,
                key: s.key,
            });
            let _ = shortcut.sync_external(next);
            self.refresh_shortcut(shortcut);
        }
        self.last_prefs = prefs;
    }

    pub fn hold_video(&self) -> bool {
        self.actions.ivars().hold_video.state() == NSControlStateValueOn
    }

    pub fn audio(&self) -> AudioSources {
        AudioSources {
            app: self.actions.ivars().app_audio.state() == NSControlStateValueOn,
            mic: self.actions.ivars().mic.state() == NSControlStateValueOn,
        }
    }

    pub fn recording_options(&self) -> RecordingOptions {
        let state = self.actions.ivars();
        RecordingOptions {
            limit: state.recording_limit.get().duration(),
            quality: state.recording_quality.get(),
        }
    }

    // The recording keeps the destination, audio and binding from key-down.
    // Avoid offering controls that cannot affect the active capture.
    fn recording_menu(&self, active: bool) {
        self.copy_item.setTitle(if active {
            ns_string!("Stop and Copy")
        } else {
            ns_string!("Copy Window")
        });
        self.paths_item.setTitle(if active {
            ns_string!("Stop and Copy Paths")
        } else {
            ns_string!("Copy Window Paths")
        });
        if let Some(menu) = self.item.menu(self.actions.mtm()) {
            for entry in menu.itemArray().iter() {
                if entry == self.discard_item {
                    entry.setHidden(!active);
                } else if entry != self.status
                    && entry != self.capture_item
                    && entry != self.copy_item
                    && entry != self.paths_item
                    && entry != self.actions.ivars().target_item
                {
                    entry.setHidden(active);
                }
            }
        }
    }

    pub fn recording(
        &mut self,
        source: &str,
        seconds: u64,
        limit: Duration,
        target: Option<&Target>,
        shortcut: &Shortcut,
        audio: AudioSources,
    ) {
        let mtm = self.actions.mtm();
        if self.indicator.is_none() {
            self.hide();
            self.indicator = Some(indicator::Indicator::new(mtm));
            self.recording_menu(true);
            self.capture_item.setTitle(&NSString::from_str(&format!(
                "Stop Recording     {}",
                shortcut.label()
            )));
            if let Some(button) = self.item.button(mtm) {
                button.setTitle(ns_string!("🔴"));
                button.setImage(None);
            }
        }
        if let Some(border) = &self.indicator {
            border.update(target);
        }
        let status = NSString::from_str(&video::format_recording_status(
            source,
            seconds,
            limit,
            audio.label(),
        ));
        self.status.setTitle(&status);
        if let Some(button) = self.item.button(mtm) {
            button.setToolTip(Some(&status));
        }
    }

    pub fn end_recording(&mut self, shortcut: &Shortcut) {
        if self.indicator.take().is_none() {
            return;
        }
        self.recording_menu(false);
        self.refresh_shortcut(shortcut);
        if let Some(button) = self.item.button(self.actions.mtm()) {
            let icon = NSImage::imageWithSystemSymbolName_accessibilityDescription(
                ns_string!("camera.viewfinder"),
                Some(ns_string!("AppShots")),
            )
            .unwrap();
            icon.setTemplate(true);
            button.setTitle(ns_string!(""));
            button.setImage(Some(&icon));
        }
    }

    pub fn previews(&self) -> bool {
        self.actions.ivars().preview.state() == NSControlStateValueOn
    }

    pub fn review(&mut self, shot: &Shot, name: &str, dest: Destination) -> bool {
        // A status-level notice would cover the review until its modal
        // loop exits and our normal expiry check runs again.
        self.hide();
        options::preview(self.actions.mtm(), shot, name, dest)
    }

    fn refresh_shortcut(&self, shortcut: &Shortcut) {
        let label = shortcut.label();
        self.capture_item
            .setTitle(&NSString::from_str(&format!("Capture Window     {label}")));
        if let Some(button) = self.item.button(self.actions.mtm()) {
            button.setToolTip(Some(&NSString::from_str(&format!("AppShots · {label}"))));
        }
    }

    pub fn poll(&mut self, shortcut: &mut Shortcut) -> Option<MenuAction> {
        // A modal shortcut editor would block the stop gesture and timer.
        if self.indicator.is_some() {
            return self.actions.ivars().action.take();
        }
        if self.actions.ivars().configure.replace(false) {
            self.hide();
            let result = options::configure(self.actions.mtm(), shortcut);
            shortcut.resume_after_modal();
            self.refresh_shortcut(shortcut);
            if let Err(message) = result {
                self.show(message, 5);
            }
        }
        if self
            .notice
            .as_ref()
            .is_some_and(|(_, until)| Instant::now() >= *until)
        {
            self.hide();
        }
        let state = self.actions.ivars();
        if state.show_settings.replace(false) {
            self.open_settings();
        }
        if state.show_setup.replace(false) {
            self.open_setup();
        } else if let Some(setup) = state.setup.get() {
            setup.poll();
        }
        let action = state.action.take();
        self.sync_preferences(shortcut);
        action
    }

    pub fn open_settings(&self) {
        let mtm = self.actions.mtm();
        self.actions
            .ivars()
            .settings_window
            .get_or_init(|| settings::SettingsWindow::new(mtm, false))
            .show();
    }

    pub fn set_target(&self, next: Option<Destination>) {
        self.actions.ivars().target.set(next);
    }

    pub fn image_only(&self) -> bool {
        self.actions.ivars().image_only.state() == NSControlStateValueOn
    }

    pub fn open_setup(&self) {
        // macOS can place an accessory window in another app's full-screen
        // Space. Switch before creating the window, then restore on close.
        NSApplication::sharedApplication(self.actions.mtm())
            .setActivationPolicy(NSApplicationActivationPolicy::Regular);
        self.actions
            .ivars()
            .setup
            .get_or_init(|| Setup::new(&self.actions))
            .show();
    }

    pub fn setup_on_launch(&self) {
        self.actions.ivars().show_setup.set(true);
    }

    fn hide(&mut self) {
        if let Some((panel, _)) = self.notice.take() {
            panel.orderOut(None);
        }
    }

    pub fn show(&mut self, message: &str, seconds: u64) {
        self.hide();
        let text = NSString::from_str(message);
        self.status.setTitle(&text);
        let mtm = self.actions.mtm();
        let Some(screen) = NSScreen::mainScreen(mtm) else {
            return;
        };
        let area = screen.visibleFrame();
        let label = NSTextField::labelWithString(&text, mtm);
        label.setFont(Some(&NSFont::boldSystemFontOfSize(13.)));
        label.sizeToFit();
        let size = label.frame().size;
        let width = size.width + 40.;
        let frame = NSRect::new(
            NSPoint::new(
                (area.origin.x + (area.size.width - width) / 2.).round(),
                area.origin.y + area.size.height - 76.,
            ),
            NSSize::new(width, size.height + 26.),
        );
        let panel = NSPanel::initWithContentRect_styleMask_backing_defer(
            NSPanel::alloc(mtm),
            frame,
            NSWindowStyleMask::NonactivatingPanel,
            NSBackingStoreType::Buffered,
            false,
        );
        panel.setHidesOnDeactivate(false);
        panel.setIgnoresMouseEvents(true);
        panel.setCollectionBehavior(
            NSWindowCollectionBehavior::CanJoinAllSpaces
                | NSWindowCollectionBehavior::FullScreenAuxiliary,
        );
        panel.setLevel(NSStatusWindowLevel);
        panel.setOpaque(false);
        panel.setBackgroundColor(Some(&NSColor::clearColor()));
        panel.setHasShadow(true);
        let view = NSVisualEffectView::initWithFrame(
            NSVisualEffectView::alloc(mtm),
            NSRect::new(NSPoint::default(), frame.size),
        );
        view.setMaterial(NSVisualEffectMaterial::HUDWindow);
        view.setState(NSVisualEffectState::Active);
        view.setWantsLayer(true);
        if let Some(layer) = view.layer() {
            layer.setCornerRadius(14.);
            layer.setMasksToBounds(true);
        }
        label.setFrameOrigin(NSPoint::new(20., 13.));
        view.addSubview(&label);
        panel.setContentView(Some(&view));
        panel.orderFrontRegardless();
        self.notice = Some((panel, Instant::now() + Duration::from_secs(seconds)));
    }
}
