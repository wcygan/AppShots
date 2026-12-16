use super::setup::rect;
use crate::shortcut::{Binding, KEYS, MODIFIERS, Shortcut};
use appshots::{
    context::{Media, Shot},
    destination::Destination,
};
use objc2::AnyThread;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::*;
use objc2_av_foundation::AVPlayer;
use objc2_av_kit::AVPlayerView;
use objc2_foundation::{NSData, NSSize, NSString, NSURL, ns_string};
use objc2_service_management::{SMAppService, SMAppServiceStatus};

pub fn refresh_login(item: &NSMenuItem) {
    // SAFETY: the signed main bundle is its own login item on macOS 13+.
    let status = unsafe { SMAppService::mainAppService().status() };
    item.setState((status == SMAppServiceStatus::Enabled).into());
    item.setTitle(if status == SMAppServiceStatus::RequiresApproval {
        ns_string!("Approve Launch at Login…")
    } else {
        ns_string!("Launch at Login")
    });
}

pub fn toggle_login(item: &NSMenuItem) {
    // SAFETY: only act on the calling app, from the user's menu action.
    let ok = unsafe {
        let service = SMAppService::mainAppService();
        match service.status() {
            SMAppServiceStatus::Enabled => service.unregisterAndReturnError().is_ok(),
            SMAppServiceStatus::RequiresApproval => {
                SMAppService::openSystemSettingsLoginItems();
                true
            }
            _ => service.registerAndReturnError().is_ok(),
        }
    };
    refresh_login(item);
    if !ok {
        let alert = NSAlert::new(item.mtm());
        alert.setMessageText(ns_string!("Couldn’t change launch at login"));
        alert.setInformativeText(ns_string!("Run the signed AppShots app from a stable location and check Login Items in System Settings."));
        alert.runModal();
    }
}

pub fn configure(mtm: MainThreadMarker, shortcut: &mut Shortcut) -> Result<(), &'static str> {
    let alert = NSAlert::new(mtm);
    alert.setMessageText(ns_string!("Capture shortcut"));
    alert.setInformativeText(ns_string!("Choose a global shortcut or use both Command keys together. If another app uses the same keys, choose a different combination."));
    let view = NSView::initWithFrame(NSView::alloc(mtm), rect(0., 0., 300., 36.));
    let modifiers = NSPopUpButton::initWithFrame_pullsDown(
        NSPopUpButton::alloc(mtm),
        rect(0., 0., 155., 32.),
        false,
    );
    let keys = NSPopUpButton::initWithFrame_pullsDown(
        NSPopUpButton::alloc(mtm),
        rect(160., 0., 120., 32.),
        false,
    );
    for (label, _) in MODIFIERS {
        modifiers.addItemWithTitle(&NSString::from_str(label));
    }
    for &key in KEYS {
        keys.addItemWithTitle(&NSString::from_str(&(key as char).to_string()));
    }
    let current = shortcut.current().unwrap_or(Binding {
        modifiers: 0,
        key: 18,
    });
    modifiers.selectItemAtIndex(current.modifiers as isize);
    keys.selectItemAtIndex(current.key as isize);
    view.addSubview(&modifiers);
    view.addSubview(&keys);
    alert.setAccessoryView(Some(&view));
    alert.addButtonWithTitle(ns_string!("Use Shortcut"));
    alert.addButtonWithTitle(ns_string!("Cancel"));
    alert.addButtonWithTitle(ns_string!("Use Both Command Keys"));
    NSApplication::sharedApplication(mtm).activate();
    match alert.runModal() {
        response if response == NSAlertFirstButtonReturn => shortcut.change(Some(Binding {
            modifiers: modifiers.indexOfSelectedItem() as usize,
            key: keys.indexOfSelectedItem() as usize,
        })),
        response if response == NSAlertThirdButtonReturn => shortcut.change(None),
        _ => Ok(()),
    }
}

pub fn preview(mtm: MainThreadMarker, shot: &Shot, source: &str, dest: Destination) -> bool {
    let alert = NSAlert::new(mtm);
    alert.setMessageText(&NSString::from_str(&format!("Review {source} capture")));
    let kind = match &shot.media {
        Media::Still(_) => "PNG".to_string(),
        Media::Video(clip) => format!(
            "MP4 · {} · {:.1}s · {:.0} KB",
            clip.audio.description(),
            clip.duration.as_secs_f64(),
            clip.bytes as f64 / 1000.
        ),
    };
    let kind = if shot.markdown.is_some() {
        format!("{kind} and Markdown")
    } else {
        kind
    };
    let action = if dest.bundle().is_some() {
        format!("Paste into {}", dest.name())
    } else {
        "Copy".into()
    };
    let hint = if dest.uses_paths(shot.requires_files()) {
        "Local paths will be copied. The agent needs access to these files."
    } else {
        "Check for sensitive information before sharing."
    };
    alert.setInformativeText(&NSString::from_str(&format!("{kind} · {hint}")));
    let text_height = if shot.markdown.is_some() { 180. } else { 0. };
    let view = NSView::initWithFrame(NSView::alloc(mtm), rect(0., 0., 490., 264. + text_height));
    let frame = rect(0., text_height + 6., 490., 252.);
    let mut playback = None;
    match &shot.media {
        Media::Still(image) => {
            let Some(image) =
                NSImage::initWithData(NSImage::alloc(), &NSData::with_bytes(&image.png))
            else {
                return false;
            };
            let picture = NSImageView::imageViewWithImage(&image, mtm);
            picture.setFrame(frame);
            picture.setImageScaling(NSImageScaling::ScaleProportionallyUpOrDown);
            view.addSubview(&picture);
        }
        Media::Video(clip) => {
            let url = NSURL::fileURLWithPath(&NSString::from_str(&clip.path().to_string_lossy()));
            // SAFETY: Local finalized clip, AppKit main thread. Keep the player
            // alive through the modal review so playback and scrubbing work.
            unsafe {
                let player = AVPlayer::playerWithURL(&url, mtm);
                let player_view = AVPlayerView::initWithFrame(AVPlayerView::alloc(mtm), frame);
                player_view.setPlayer(Some(&player));
                view.addSubview(&player_view);
                // The reviewer chooses when to play potentially private audio.
                playback = Some(player);
            }
        }
    }
    if let Some(md) = &shot.markdown {
        let scroll =
            NSScrollView::initWithFrame(NSScrollView::alloc(mtm), rect(0., 0., 490., text_height));
        scroll.setHasVerticalScroller(true);
        let text =
            NSTextView::initWithFrame(NSTextView::alloc(mtm), rect(0., 0., 470., text_height));
        text.setRichText(false);
        text.setEditable(false);
        text.setSelectable(true);
        text.setVerticallyResizable(true);
        text.setHorizontallyResizable(false);
        text.setMaxSize(NSSize::new(470., 1_000_000.));
        text.setTextContainerInset(NSSize::new(6., 6.));
        text.setFont(NSFont::userFixedPitchFontOfSize(11.).as_deref());
        text.setString(&NSString::from_str(md));
        scroll.setDocumentView(Some(&text));
        view.addSubview(&scroll);
    }
    alert.setAccessoryView(Some(&view));
    alert.addButtonWithTitle(&NSString::from_str(&action));
    alert.addButtonWithTitle(ns_string!("Cancel"));
    NSApplication::sharedApplication(mtm).activate();
    let approved = alert.runModal() == NSAlertFirstButtonReturn;
    if let Some(player) = playback {
        // SAFETY: Pause on the same main thread before releasing the view.
        unsafe { player.pause() }
    }
    approved
}
