use appshots::ax;
mod delivery;
mod focus;
mod permissions;
mod shortcut;
mod smoke;
mod ui;

use appshots::{
    capture::{Source, Target},
    clipboard::{self, Destination},
    context::{Media, Shot},
    login,
    video::{self, AudioSources, Command, RecordingOptions},
};
use block2::RcBlock;
use dispatch2::DispatchQueue;
use objc2::{
    MainThreadMarker,
    rc::{Retained, autoreleasepool},
};
use objc2_app_kit::{
    NSApplication, NSApplicationActivationOptions, NSApplicationActivationPolicy, NSEvent,
    NSEventMask, NSPasteboard, NSRunningApplication, NSWorkspace,
};
use objc2_core_graphics::CGPreflightListenEventAccess;
use objc2_foundation::{NSDate, NSRunLoop, NSRunLoopCommonModes, NSTimer};
use permissions::Grants;
use shortcut::{Gesture, HOLD, Shortcut};
use std::time::{Duration, Instant};
use std::{
    cell::{OnceCell, RefCell},
    sync::mpsc::{self, Receiver, TryRecvError},
    thread,
};
use ui::{MenuAction, Ui};

thread_local! {
    // Only the main thread owns the timer and the AppKit state in its block.
    static UI_TIMER: OnceCell<Retained<NSTimer>> = const { OnceCell::new() };
}

// Bring the next AppKit tick forward, then return to the run loop. Calling
// fire() inside a main-queue block can open a modal preview in that block,
// preventing AVPlayer's own main-queue callbacks from showing the movie.
fn poll_soon() {
    UI_TIMER.with(|slot| {
        if let Some(timer) = slot.get() {
            timer.setFireDate(&NSDate::date());
        }
    });
}

// Enqueue the result first. A cancelled job has no receiver to wake.
fn notify_ui<T>(sender: &mpsc::Sender<T>, value: T) {
    if sender.send(value).is_ok() {
        DispatchQueue::main().exec_async(poll_soon);
    }
}

enum Route {
    Assistant(delivery::Ticket),
    Manual(Destination),
    NoAssistant,
}

impl Route {
    fn destination(&self) -> Destination {
        match self {
            Self::Assistant(ticket) => ticket.destination,
            Self::Manual(destination) => *destination,
            Self::NoAssistant => Destination::OtherApps,
        }
    }
}

struct Pending {
    route: Route,
    source: String,
    version: isize,
    preview: bool,
    gesture: Gesture,
    audio: AudioSources,
    recording: RecordingOptions,
    target: Option<Target>,
    resolved: Receiver<Target>,
    commands: mpsc::Sender<Command>,
    pressed: Instant,
    last_second: Option<u64>,
    receiver: Receiver<Result<Shot, &'static str>>,
}

impl Pending {
    fn start(
        route: Route,
        image_only: bool,
        preview: bool,
        allow_hold: bool,
        audio: AudioSources,
        recording: RecordingOptions,
    ) -> Result<Self, &'static str> {
        let pressed = Instant::now();
        let version = NSPasteboard::generalPasteboard().changeCount();
        let source = Source::frontmost().ok_or("No frontmost window to capture")?;
        let name = source.name.clone();
        let (tx, receiver) = mpsc::channel();
        let (target_tx, resolved) = mpsc::channel();
        let (commands, rx) = mpsc::channel();
        if !allow_hold {
            let _ = commands.send(Command::Still);
        }
        thread::spawn(move || {
            autoreleasepool(|_| {
                notify_ui(
                    &tx,
                    capture(source, image_only, audio, recording, rx, target_tx),
                );
            })
        });
        Ok(Self {
            route,
            source: name,
            version,
            preview,
            receiver,
            commands,
            pressed,
            last_second: None,
            audio,
            recording,
            resolved,
            target: None,
            gesture: if allow_hold {
                Gesture::Pressed
            } else {
                Gesture::Done
            },
        })
    }

    fn advance(
        &mut self,
        shortcut: &Shortcut,
        pressed: bool,
        discard: bool,
        ui: &mut Ui,
    ) -> Result<(), &'static str> {
        if self.gesture == Gesture::Done {
            return Ok(());
        }
        let elapsed = self.pressed.elapsed();
        if let Some(action) = self.gesture.update(
            elapsed,
            self.recording.limit,
            shortcut.held(),
            pressed,
            discard || shortcut.escape(),
        ) {
            if action == Command::Record
                && self.audio.mic
                && video::microphone_access()
                    == objc2_av_foundation::AVAuthorizationStatus::NotDetermined
            {
                // A delayed system dialog must never start a recording after
                // the user has moved on to a different window.
                let _ = self.commands.send(Command::Cancel);
                video::request_microphone();
                return Err("Choose microphone access, then hold again to record");
            }
            let _ = self.commands.send(action);
            if action == Command::Stop {
                ui.end_recording(shortcut);
                if self.gesture == Gesture::Capped {
                    ui.show(&video::format_limit_reached(self.recording.limit), 30);
                } else {
                    ui.show("Finishing video…", 5);
                }
            }
        }
        if self.gesture == Gesture::Recording {
            if let Ok(target) = self.resolved.try_recv() {
                self.target = Some(target);
                self.last_second = None;
            }
            let seconds = elapsed.saturating_sub(HOLD).as_secs();
            if self.last_second != Some(seconds) {
                self.last_second = Some(seconds);
                let mut active = self.audio;
                active.mic &= video::microphone_access()
                    == objc2_av_foundation::AVAuthorizationStatus::Authorized;
                ui.recording(
                    &self.source,
                    seconds,
                    self.recording.limit,
                    self.target.as_ref(),
                    shortcut,
                    active,
                );
            }
        }
        Ok(())
    }
}

// Start the still at key-down, before focus or window contents can change.
// Both media paths use the same resolved target and initial AX snapshot.
fn capture(
    source: Source,
    image_only: bool,
    audio: AudioSources,
    recording: RecordingOptions,
    commands: Receiver<Command>,
    target: mpsc::Sender<Target>,
) -> Result<Shot, &'static str> {
    let prepared = source.prepare(image_only)?;
    let _ = target.send(prepared.target.clone());
    let still = prepared.target.clone().capture();
    let media = match commands.recv_timeout(Duration::from_secs(4)) {
        Ok(Command::Still) => Media::Still(
            still
                .recv_timeout(Duration::from_secs(8))
                .map_err(|_| "Screenshot timed out")??,
        ),
        Ok(Command::Record) => {
            drop(still);
            Media::Video(video::record(
                prepared.target.clone(),
                &commands,
                audio,
                recording,
            )?)
        }
        _ => return Err(video::CANCELLED),
    };
    Ok(prepared.finish(media))
}

type Outcome = Result<String, &'static str>;

fn copy(
    shot: Shot,
    destination: Destination,
    version: isize,
) -> Result<(clipboard::PasteboardWrite, String), &'static str> {
    let board = NSPasteboard::generalPasteboard();
    let md = shot.markdown.as_deref().ok();
    let reference = destination.uses_paths(shot.requires_files());
    let (written, description) = match shot.media {
        Media::Video(clip) => {
            let size = format!(
                "{} · {:.1}s · {:.0} KB",
                clip.audio.description(),
                clip.duration.as_secs_f64(),
                clip.bytes as f64 / 1000.
            );
            let written = clipboard::copy_video(&board, clip, md, version, reference)?;
            let context = if md.is_some() { " + Markdown" } else { "" };
            let paths = if reference { " paths" } else { "" };
            (written, format!("MP4{context}{paths} · {size}"))
        }
        Media::Still(image) if reference => {
            let written = clipboard::copy_reference(&board, &image, md, version)?;
            let description = if md.is_some() {
                "PNG + Markdown paths"
            } else {
                "PNG path"
            };
            (written, description.into())
        }
        Media::Still(image) => {
            if let Some(text) = md {
                let written = clipboard::copy_pair(&board, &image, text, version)?;
                (written, "PNG + Markdown".into())
            } else {
                let written = clipboard::copy(&board, &image, destination, version)?;
                (written, "PNG only".into())
            }
        }
    };
    Ok((written, description))
}

struct Delivery {
    result: Receiver<Outcome>,
    before_preview: Option<Retained<NSRunningApplication>>,
}

// Approval can leave the menu bar app active without a window if delivery
// fails. Give focus back only while the preview still owns it.
fn restore_focus(previous: Option<&NSRunningApplication>) {
    if let Some(previous) = previous
        && NSRunningApplication::currentApplication().isActive()
        && !previous.isTerminated()
    {
        previous.activateWithOptions(NSApplicationActivationOptions::empty());
    }
}

struct App {
    focus: focus::Focus,
    ui: Ui,
    shortcut: Shortcut,
    pending: Option<Pending>,
    delivery: Option<Delivery>,
}

impl App {
    fn tick(&mut self) {
        let recent = self.focus.recent();
        if self.pending.is_none() {
            self.ui.set_target(recent.map(|client| client.destination));
        }
        let action = self.ui.poll(&mut self.shortcut);
        let menu_request = matches!(action, Some(MenuAction::Capture | MenuAction::Copy(_)));
        let shortcut = self.shortcut.pressed();
        if let Some(delivery) = &self.delivery {
            let outcome = match delivery.result.try_recv() {
                Ok(result) => result,
                Err(TryRecvError::Empty) => return,
                Err(_) => Err("Delivery interrupted"),
            };
            match outcome {
                Ok(message) => self.ui.show(&message, 3),
                Err(message) => {
                    restore_focus(delivery.before_preview.as_deref());
                    self.ui.show(message, 5);
                    if !Grants::current().ready() {
                        self.ui.open_setup();
                    }
                }
            }
            self.delivery = None;
        } else if let Some(pending) = &mut self.pending {
            if let Some(MenuAction::Copy(destination)) = action
                && pending.gesture == Gesture::Recording
            {
                pending.route = Route::Manual(destination);
            }
            if let Err(message) = pending.advance(
                &self.shortcut,
                shortcut || menu_request,
                action == Some(MenuAction::Discard),
                &mut self.ui,
            ) {
                self.pending = None;
                self.ui.end_recording(&self.shortcut);
                self.ui.show(message, 5);
                return;
            }
            // At the cap, stop encoding immediately but keep the file private
            // until release. Escape also discards an already finalized result.
            if pending.gesture == Gesture::Capped {
                return;
            }
            if pending.gesture == Gesture::Cancelled {
                self.pending = None;
                self.ui.end_recording(&self.shortcut);
                self.ui.show(video::CANCELLED, 2);
                return;
            }
            let result = match pending.receiver.try_recv() {
                Ok(result) => result,
                Err(TryRecvError::Empty) => return,
                Err(_) => Err("Capture interrupted — try again"),
            };
            let pending = self.pending.take().unwrap();
            self.ui.end_recording(&self.shortcut);
            match result {
                Ok(shot) => self.finish(pending, shot),
                Err(message) => self.ui.show(message, 4),
            }
        } else if shortcut || menu_request {
            let grants = Grants::current();
            if !grants.screen {
                self.ui.open_setup();
                return;
            }
            let route = match action {
                Some(MenuAction::Copy(dest)) => Route::Manual(dest),
                // With screen access alone, stay in the source app.
                // A remembered assistant cannot accept an automated paste.
                _ if !grants.accessibility => Route::Manual(Destination::OtherApps),
                _ => recent.cloned().map_or(Route::NoAssistant, |client| {
                    Route::Assistant(delivery::Ticket::prepare(client))
                }),
            };
            match Pending::start(
                route,
                self.ui.image_only(),
                self.ui.previews(),
                shortcut && !menu_request && self.ui.hold_video(),
                self.ui.audio(),
                self.ui.recording_options(),
            ) {
                Ok(pending) => self.pending = Some(pending),
                Err(message) => self.ui.show(message, 5),
            }
        }
    }

    fn finish(&mut self, pending: Pending, shot: Shot) {
        let Pending {
            source,
            route,
            version,
            preview,
            ..
        } = pending;
        let destination = route.destination();
        if NSPasteboard::generalPasteboard().changeCount() != version {
            self.ui.show("Skipped capture · Clipboard changed", 4);
            return;
        }
        let mut before_preview = None;
        if preview {
            before_preview = NSWorkspace::sharedWorkspace().frontmostApplication();
            let approved = self.ui.review(&shot, &source, destination);
            self.shortcut.resume_after_modal();
            if !approved || destination.bundle().is_none() {
                restore_focus(before_preview.take().as_deref());
            }
            if !approved {
                self.ui.show("Cancelled · Clipboard unchanged", 2);
                return;
            }
        }
        let fallback = match &shot.markdown {
            Err(reason) if *reason != appshots::context::Omission::ImageOnly => {
                format!(" · {}", reason.message())
            }
            _ => String::new(),
        };
        let (tx, rx) = mpsc::channel();
        self.delivery = Some(Delivery {
            result: rx,
            before_preview,
        });
        thread::spawn(move || {
            autoreleasepool(|_| {
                let result = copy(shot, destination, version).and_then(|(written, description)| {
                    if let Route::Assistant(ticket) = route {
                        ticket
                            .paste(written)
                            .recv()
                            .map_err(|_| "Copied · Delivery interrupted")??;
                        Ok(format!(
                            "✓  {source} · {description}{fallback} · Paste requested in {}",
                            destination.name()
                        ))
                    } else {
                        let hint = if matches!(route, Route::NoAssistant) {
                            "No recent assistant · Paste manually"
                        } else {
                            "⌘V to paste"
                        };
                        Ok(format!(
                            "✓  {source} · Copied {description}{fallback} · {hint}"
                        ))
                    }
                });
                notify_ui(&tx, result);
            })
        });
    }
}

/// Called once by the launcher on the main thread, inside the sandbox.
#[unsafe(no_mangle)]
pub extern "C" fn appshots_main() {
    let mtm = MainThreadMarker::new().unwrap();
    let app = NSApplication::sharedApplication(mtm);
    app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
    let mode = std::env::args_os().nth(1);
    if mode.as_deref() == Some(std::ffi::OsStr::new("--check-permissions")) {
        let grants = Grants::current();
        println!("Accessibility granted: {}", grants.accessibility);
        println!("Screen Recording granted: {}", grants.screen);
        println!(
            "Microphone granted: {}",
            video::microphone_access() == objc2_av_foundation::AVAuthorizationStatus::Authorized
        );
        return;
    }
    if mode.as_deref() == Some(std::ffi::OsStr::new("--launch-at-login")) {
        let ok = match std::env::args().nth(2).as_deref() {
            Some("on") => login::set(true),
            Some("off") => login::set(false),
            _ => true,
        };
        println!(
            "Launch at login: {}{}",
            match login::status() {
                login::Login::On => "on",
                login::Login::Off => "off",
                login::Login::NeedsApproval => "needs approval in System Settings",
            },
            if ok {
                ""
            } else {
                " (macOS refused the change)"
            }
        );
        return;
    }
    if mode.as_deref() == Some(std::ffi::OsStr::new("--check-clients")) {
        app.finishLaunching();
        delivery::check_clients();
        return;
    }
    if mode.as_deref() == Some(std::ffi::OsStr::new("--test-paste")) {
        app.finishLaunching();
        smoke::run();
        return;
    }
    thread::spawn(clipboard::cleanup_expired);
    let mut shortcut = Shortcut::default();
    let restored = shortcut.restore();
    let mut ui = Ui::new(mtm, &shortcut);
    if !Grants::current().ready() {
        ui.setup_on_launch();
    } else if restored.is_err() {
        ui.show("Shortcut unavailable · Using both Command keys", 5);
    } else {
        let hint = if ui.hold_video() {
            "    Tap for screenshot · Hold ½s to record · Press again to stop"
        } else {
            ""
        };
        ui.show(&format!("AppShots ready    {}{hint}", shortcut.label()), 3);
    }
    let state = RefCell::new(App {
        focus: focus::Focus::new(),
        ui,
        shortcut,
        pending: None,
        delivery: None,
    });
    let tick = RcBlock::new(move |_| {
        // Permission dialogs can spin a nested run loop.
        if let Ok(mut state) = state.try_borrow_mut() {
            state.tick();
        }
    });
    // SAFETY: Schedule on the main run loop only. The copied block owns all UI
    // state. Track release during menu tracking as well as in the default mode.
    let timer = unsafe {
        let timer = NSTimer::scheduledTimerWithTimeInterval_repeats_block(1. / 60., true, &tick);
        NSRunLoop::mainRunLoop().addTimer_forMode(&timer, NSRunLoopCommonModes);
        timer
    };
    UI_TIMER.with(|slot| slot.set(timer).expect("one AppShots timer"));
    // A brief overlap of the two Command keys can fit between timer ticks.
    // On an already authorized Mac, let modifier changes wake the same poll
    // on the main thread. Ignore the event itself. Sampling current state
    // avoids replaying stale presses, and the timer still works without AX.
    let monitor = if ax::trusted(false) && CGPreflightListenEventAccess() {
        let wake = RcBlock::new(|_| poll_soon());
        NSEvent::addGlobalMonitorForEventsMatchingMask_handler(NSEventMask::FlagsChanged, &wake)
    } else {
        None
    };
    app.run();
    if let Some(monitor) = monitor {
        // SAFETY: This is the retained token for our one global monitor.
        unsafe { NSEvent::removeMonitor(&monitor) }
    }
}
