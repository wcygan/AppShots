mod indicator;
mod options;
mod setup;
use crate::permissions::{Grants, Permission};
use crate::shortcut::Shortcut;
use appshots::capture::Target;
use appshots::clipboard::Destination;
use appshots::context::Shot;
use appshots::video::{self, AudioSources};
use objc2::{
    DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, rc::Retained,
    runtime::AnyObject, sel,
};
use objc2_app_kit::*;
use objc2_av_foundation::AVAuthorizationStatus;
use objc2_foundation::{NSObject, NSPoint, NSRect, NSSize, NSString, NSUserDefaults, ns_string};
use setup::Setup;
use std::cell::{Cell, OnceCell};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum MenuAction {
    Capture,
    Discard,
}

struct MenuState {
    action: Cell<Option<MenuAction>>,
    setup: OnceCell<Setup>,
    show_setup: Cell<bool>,
    destinations: Vec<(Destination, Retained<NSMenuItem>)>,
    preview: Retained<NSMenuItem>,
    configure: Cell<bool>,
    image_only: Retained<NSMenuItem>,
    hold_video: Retained<NSMenuItem>,
    app_audio: Retained<NSMenuItem>,
    mic: Retained<NSMenuItem>,
}

impl MenuState {
    fn destination(&self) -> Destination {
        self.destinations
            .iter()
            .find(|(_, entry)| entry.state() == NSControlStateValueOn)
            .map(|(d, _)| *d)
            .unwrap_or(Destination::T3Code)
    }
    fn select(&self, destination: Destination) {
        for (d, entry) in &self.destinations {
            entry.setState((*d == destination).into());
        }
    }
}

define_class!(
    // SAFETY: NSObject has no subclass requirements. AppKit invokes these
    // one-argument actions on the main thread.
    #[unsafe(super = NSObject)]
    #[thread_kind = MainThreadOnly]
    #[ivars = MenuState]
    struct Actions;

    impl Actions {
        #[unsafe(method(captureWindow:))]
        fn capture(&self, _sender: &AnyObject) {
            self.ivars().action.set(Some(MenuAction::Capture));
        }

        #[unsafe(method(discardRecording:))]
        fn discard(&self, _sender: &AnyObject) {
            self.ivars().action.set(Some(MenuAction::Discard));
        }

        #[unsafe(method(selectDestination:))]
        fn select_destination(&self, sender: &NSMenuItem) {
            let Some((dest, _)) = self.ivars().destinations.iter().find(|(_, item)| sender == &**item) else {
                return;
            };
            self.ivars().select(*dest);
            if !Grants::current().ready(*dest) {
                self.ivars().show_setup.set(true);
            }
            // SAFETY: NSString is a property-list value copied by NSUserDefaults.
            unsafe {
                NSUserDefaults::standardUserDefaults().setObject_forKey(
                    Some(&NSString::from_str(dest.key())), ns_string!("Destination"),
                )
            };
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

        #[unsafe(method(microphoneAccess:))]
        fn microphone_access(&self, _sender: &AnyObject) {
            if video::microphone_access() == AVAuthorizationStatus::NotDetermined {
                video::request_microphone();
            } else if let Some(url) = objc2_foundation::NSURL::URLWithString(ns_string!("x-apple.systempreferences:com.apple.preference.security?Privacy_Microphone")) {
                NSWorkspace::sharedWorkspace().openURL(&url);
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
    discard_item: Retained<NSMenuItem>,
    actions: Retained<Actions>,
    status: Retained<NSMenuItem>,
    notice: Option<(Retained<NSPanel>, Instant)>,
    indicator: Option<indicator::Indicator>,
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
        menu.addItem(&NSMenuItem::separatorItem(mtm));

        let choices = MenuState {
            action: Cell::new(None),
            setup: OnceCell::new(),
            show_setup: Cell::new(false),
            destinations: Destination::ALL
                .into_iter()
                .map(|d| (d, NSMenuItem::new(mtm)))
                .collect(),
            preview: NSMenuItem::new(mtm),
            configure: Cell::new(false),
            image_only: NSMenuItem::new(mtm),
            hold_video: NSMenuItem::new(mtm),
            app_audio: NSMenuItem::new(mtm),
            mic: NSMenuItem::new(mtm),
        };
        let defaults = NSUserDefaults::standardUserDefaults();
        let saved = defaults
            .stringForKey(ns_string!("Destination"))
            .map(|s| s.to_string());
        let legacy = if defaults.boolForKey(ns_string!("UseGenericClipboard")) {
            Destination::OtherApps
        } else {
            Destination::T3Code
        };
        choices.select(
            Destination::ALL
                .into_iter()
                .find(|d| Some(d.key()) == saved.as_deref())
                .unwrap_or(legacy),
        );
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
            video.setToolTip(Some(ns_string!("Tap for a screenshot. Hold for half a second to start recording this window, then release. Press the shortcut again to stop or Esc to discard. Maximum 30 seconds.")));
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
            menu.addItem(&NSMenuItem::sectionHeaderWithTitle(
                ns_string!("Paste destination"),
                mtm,
            ));
            for (dest, entry) in &actions.ivars().destinations {
                let mode = match dest {
                    Destination::Terminal => "Copy Paths",
                    Destination::OtherApps => "Copy Only",
                    Destination::Antigravity => "Paste Paths",
                    _ => "Auto-paste",
                };
                entry.setTitle(&NSString::from_str(&format!("{} · {mode}", dest.name())));
                entry.setAction(Some(sel!(selectDestination:)));
                entry.setTarget(Some(&actions));
                menu.addItem(entry);
            }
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
        item.setMenu(Some(&menu));
        let ui = Self {
            item,
            actions,
            capture_item,
            discard_item,
            status,
            notice: None,
            indicator: None,
        };
        ui.refresh_shortcut(shortcut);
        ui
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

    // The recording keeps the destination, audio and binding from key-down.
    // Avoid offering controls that cannot affect the active capture.
    fn recording_menu(&self, active: bool) {
        if let Some(menu) = self.item.menu(self.actions.mtm()) {
            for entry in menu.itemArray().iter() {
                if entry == self.discard_item {
                    entry.setHidden(!active);
                } else if entry != self.status && entry != self.capture_item {
                    entry.setHidden(active);
                }
            }
        }
    }

    pub fn recording(
        &mut self,
        source: &str,
        seconds: u64,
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
        let status = NSString::from_str(&format!(
            "Recording {source} · 0:{seconds:02} / 0:30 · {} · Esc to discard",
            audio.label()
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

    pub fn review(&self, shot: &Shot, name: &str, dest: Destination) -> bool {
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
            let result = options::configure(self.actions.mtm(), shortcut);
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
        if state.show_setup.replace(false) {
            self.open_setup();
        } else if let Some(setup) = state.setup.get() {
            setup.poll(state.destination());
        }
        state.action.take()
    }

    pub fn destination(&self) -> Destination {
        self.actions.ivars().destination()
    }

    pub fn image_only(&self) -> bool {
        self.actions.ivars().image_only.state() == NSControlStateValueOn
    }

    pub fn open_setup(&self) {
        self.actions
            .ivars()
            .setup
            .get_or_init(|| Setup::new(&self.actions))
            .show(self.destination());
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
