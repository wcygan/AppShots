//! Session-local history. Workspace notifications also arrive while AppKit
//! runs a modal preview. Keep only the last eligible process, never a list
//! of previous conversations or a persisted application preference.
use appshots::{
    ax::{self, Element},
    destination::Destination,
};
use block2::RcBlock;
use objc2::{
    rc::{Retained, autoreleasepool},
    runtime::ProtocolObject,
};
use objc2_app_kit::{
    NSRunningApplication, NSWorkspace, NSWorkspaceApplicationKey,
    NSWorkspaceDidActivateApplicationNotification,
};
use objc2_foundation::{NSNotification, NSObjectProtocol};
use std::{
    ptr::NonNull,
    sync::mpsc::{self, Receiver, Sender},
    thread,
    time::{Duration, Instant},
};

enum Event {
    Activated(Retained<NSRunningApplication>, Instant),
    Activating(i32, Instant),
    Finished,
}

#[derive(Clone)]
pub struct Client {
    pub destination: Destination,
    pub app: Retained<NSRunningApplication>,
    events: Sender<Event>,
}

impl Client {
    /// Electron builds its Accessibility tree on request, about two seconds
    /// later, and only for a window on screen. By the time of a shortcut the
    /// assistant is usually behind the source. Ask while it has focus.
    fn warm(&self) {
        if self.destination == Destination::GitHubCopilot || !ax::trusted(false) {
            return;
        }
        let app = self.app.clone();
        thread::spawn(move || {
            autoreleasepool(|_| {
                // An app that is still starting can refuse the first requests.
                for _ in 0..20 {
                    let accepted = Element::application(app.processIdentifier())
                        .is_some_and(|app| app.enable("AXManualAccessibility"));
                    if accepted || app.isTerminated() {
                        return;
                    }
                    thread::sleep(Duration::from_millis(250));
                }
            })
        });
    }

    pub fn pid(&self) -> i32 {
        self.app.processIdentifier()
    }

    pub fn activate(&self) {
        if !self.app.isActive() {
            let _ = self
                .events
                .send(Event::Activating(self.pid(), Instant::now()));
            if self.app.isHidden() {
                self.app.unhide();
            }
            self.app
                .activateWithOptions(objc2_app_kit::NSApplicationActivationOptions::empty());
        }
    }

    pub fn finished(&self) {
        let _ = self.events.send(Event::Finished);
    }
}

#[derive(Default)]
struct History<T> {
    last: Option<T>,
    activating: Option<(i32, Instant)>,
}

impl<T> History<T> {
    fn observe(&mut self, pid: i32, at: Instant, client: Option<T>) {
        // Delegate suppression-window logic to `appshots-core::delivery`.
        let (core, at_ms) = match self.activating {
            Some((expected, start)) => {
                let elapsed_ms = if at >= start {
                    u64::try_from(at.duration_since(start).as_millis()).unwrap_or(u64::MAX)
                } else {
                    0
                };
                let base_ms = 1u64;
                let mut h = appshots_core::delivery::FocusHistory::empty();
                h = appshots_core::delivery::begin_self_activation(h, expected, base_ms);
                (
                    h,
                    if at >= start {
                        base_ms.saturating_add(elapsed_ms)
                    } else {
                        0
                    },
                )
            }
            None => (appshots_core::delivery::FocusHistory::empty(), 0),
        };
        let next = appshots_core::delivery::observe_activation(
            core,
            pid,
            client.as_ref().map(|_| Destination::T3Code),
            at_ms,
        );
        if self.activating.is_some() && next.activating_pid.is_none() {
            self.activating = None;
            if next.last_pid.is_none() {
                return;
            }
        }
        if client.is_some() {
            self.last = client;
        }
    }
}

pub struct Focus {
    history: History<Client>,
    events: Sender<Event>,
    receiver: Receiver<Event>,
    observer: Retained<ProtocolObject<dyn NSObjectProtocol>>,
}

impl Focus {
    pub fn new() -> Self {
        let (events, receiver) = mpsc::channel();
        let sender = events.clone();
        let workspace = NSWorkspace::sharedWorkspace();
        // SAFETY: The workspace owns the notification during the callback.
        // Only retained, thread-safe running applications cross the channel.
        let observer = unsafe {
            let handler = RcBlock::new(move |note: NonNull<NSNotification>| {
                if let Some(app) = note
                    .as_ref()
                    .userInfo()
                    .and_then(|info| info.objectForKey(NSWorkspaceApplicationKey))
                    .and_then(|value| value.downcast::<NSRunningApplication>().ok())
                {
                    // Refresh before a quick menu open can display the last
                    // tick's destination. The next tick still drains events
                    // in order and leaves an in-progress capture pinned.
                    crate::notify_ui(&sender, Event::Activated(app, Instant::now()));
                }
            });
            workspace
                .notificationCenter()
                .addObserverForName_object_queue_usingBlock(
                    Some(NSWorkspaceDidActivateApplicationNotification),
                    None,
                    None,
                    &handler,
                )
        };
        if let Some(app) = workspace.frontmostApplication() {
            let _ = events.send(Event::Activated(app, Instant::now()));
        }
        Self {
            history: History {
                last: None,
                activating: None,
            },
            events,
            receiver,
            observer,
        }
    }

    pub fn client(&self, app: Retained<NSRunningApplication>) -> Option<Client> {
        let bundle = app.bundleIdentifier()?.to_string();
        let destination = appshots::destination::from_bundle(&bundle)?;
        Some(Client {
            destination,
            app,
            events: self.events.clone(),
        })
    }

    pub fn recent(&mut self) -> Option<&Client> {
        for event in self.receiver.try_iter() {
            match event {
                Event::Activated(app, time) => {
                    let pid = app.processIdentifier();
                    let client = self.client(app);
                    if let Some(client) = &client {
                        client.warm();
                    }
                    self.history.observe(pid, time, client);
                }
                Event::Activating(pid, time) => self.history.activating = Some((pid, time)),
                Event::Finished => self.history.activating = None,
            }
        }
        if self
            .history
            .last
            .as_ref()
            .is_some_and(|c| c.app.isTerminated())
        {
            self.history.last = None;
        }
        self.history.last.as_ref()
    }
}

impl Drop for Focus {
    fn drop(&mut self) {
        // SAFETY: This is the registration token from this notification center.
        unsafe {
            NSWorkspace::sharedWorkspace()
                .notificationCenter()
                .removeObserver(self.observer.as_ref())
        }
    }
}

#[test]
fn user_focus_wins_over_intervening_apps_and_automatic_paste() {
    let now = Instant::now();
    let mut h = History::default();
    h.observe(10, now, None);
    assert_eq!(h.last, None);
    h.observe(1, now, Some("T3"));
    h.observe(10, now, None);
    let pinned = h.last;
    h.observe(2, now, Some("Claude"));
    h.observe(11, now, None);
    h.activating = Some((1, now));
    h.observe(1, now, Some("T3"));
    assert_eq!(pinned, Some("T3"));
    assert_eq!(h.last, Some("Claude"));
    h.observe(1, now, Some("T3"));
    assert_eq!(h.last, Some("T3"));
}

#[test]
fn unexpected_or_late_activation_is_a_real_user_choice() {
    let now = Instant::now();
    for (pid, delay) in [(2, 0), (1, 5)] {
        let mut h = History {
            last: None,
            activating: Some((1, now)),
        };
        h.observe(pid, now + Duration::from_secs(delay), Some(pid));
        assert_eq!(h.last, Some(pid));
    }
}

#[test]
fn unrelated_activations_do_not_consume_the_automatic_return() {
    let now = Instant::now();
    let mut h = History {
        last: Some("T3"),
        activating: Some((1, now)),
    };
    h.observe(3, now, None);
    h.observe(2, now, Some("Claude"));
    h.observe(1, now, Some("T3"));
    assert_eq!(h.last, Some("Claude"));
    h.observe(1, now, Some("T3"));
    assert_eq!(h.last, Some("T3"));
}
