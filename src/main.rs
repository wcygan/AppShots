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
    video::{self, AudioSources, Command},
};
use block2::RcBlock;
use objc2::{MainThreadMarker, rc::autoreleasepool};
use objc2_app_kit::{
    NSApplication, NSApplicationActivationOptions, NSApplicationActivationPolicy, NSPasteboard,
    NSWorkspace,
};
use objc2_foundation::{NSRunLoop, NSRunLoopCommonModes, NSTimer};
use permissions::{Grants, Permission};
use shortcut::{Gesture, HOLD, Shortcut};
use std::time::{Duration, Instant};
use std::{
    cell::RefCell,
    sync::mpsc::{self, Receiver, TryRecvError},
    thread,
};
use ui::{MenuAction, Ui};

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
    image_only: bool,
    gesture: Gesture,
    audio: AudioSources,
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
                let _ = tx.send(capture(source, image_only, audio, rx, target_tx));
            })
        });
        Ok(Self {
            route,
            source: name,
            version,
            preview,
            image_only,
            receiver,
            commands,
            pressed,
            last_second: None,
            audio,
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
                    ui.show(
                        "30-second limit reached · Release to finish or Esc to discard",
                        30,
                    );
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
            Media::Video(video::record(prepared.target.clone(), &commands, audio)?)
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
) -> Result<(isize, String), &'static str> {
    let board = NSPasteboard::generalPasteboard();
    let md = shot.markdown.as_deref();
    let reference = destination.uses_paths(shot.requires_files());
    let description = match shot.media {
        Media::Video(clip) => {
            let size = format!(
                "{} · {:.1}s · {:.0} KB",
                clip.audio.description(),
                clip.duration.as_secs_f64(),
                clip.bytes as f64 / 1000.
            );
            clipboard::copy_video(&board, clip, md, version, reference)?;
            let context = if md.is_some() { " + Markdown" } else { "" };
            let paths = if reference { " paths" } else { "" };
            format!("MP4{context}{paths} · {size}")
        }
        Media::Still(image) if reference => {
            clipboard::copy_reference(&board, &image, md, version)?;
            if md.is_some() {
                "PNG + Markdown paths"
            } else {
                "PNG path"
            }
            .into()
        }
        Media::Still(image) => {
            if let Some(text) = md {
                clipboard::copy_pair(&board, &image, text, version)?;
                "PNG + Markdown".into()
            } else {
                clipboard::copy(&board, &image, destination, version)?;
                "PNG only".into()
            }
        }
    };
    Ok((board.changeCount(), description))
}

struct App {
    focus: focus::Focus,
    ui: Ui,
    shortcut: Shortcut,
    pending: Option<Pending>,
    delivery: Option<Receiver<Outcome>>,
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
            match delivery.try_recv() {
                Ok(Ok(message)) => self.ui.show(&message, 3),
                Ok(Err(message)) => {
                    self.ui.show(message, 5);
                    if !Grants::current().ready() {
                        self.ui.open_setup();
                    }
                }
                Err(TryRecvError::Empty) => return,
                Err(_) => self.ui.show("Delivery interrupted", 4),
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
            if !Permission::Screen.granted() {
                self.ui.open_setup();
                return;
            }
            let route = match action {
                Some(MenuAction::Copy(dest)) => Route::Manual(dest),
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
            image_only,
            ..
        } = pending;
        let destination = route.destination();
        if NSPasteboard::generalPasteboard().changeCount() != version {
            self.ui.show("Skipped capture · Clipboard changed", 4);
            return;
        }
        if preview {
            let previous = NSWorkspace::sharedWorkspace().frontmostApplication();
            let approved = self.ui.review(&shot, &source, destination);
            if (!approved || destination.bundle().is_none())
                && let Some(previous) = previous
            {
                previous.activateWithOptions(NSApplicationActivationOptions::empty());
            }
            if !approved {
                self.ui.show("Cancelled · Clipboard unchanged", 2);
                return;
            }
        }
        let fallback = if !image_only && shot.markdown.is_none() {
            " · Text unavailable"
        } else {
            ""
        };
        let (tx, rx) = mpsc::channel();
        self.delivery = Some(rx);
        thread::spawn(move || {
            autoreleasepool(|_| {
                let result = copy(shot, destination, version).and_then(|(version, description)| {
                    if let Route::Assistant(ticket) = route {
                        ticket
                            .paste(version)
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
                let _ = tx.send(result);
            })
        });
    }
}

fn main() {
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
    unsafe {
        let timer = NSTimer::scheduledTimerWithTimeInterval_repeats_block(1. / 60., true, &tick);
        NSRunLoop::mainRunLoop().addTimer_forMode(&timer, NSRunLoopCommonModes);
    }
    app.run();
}
