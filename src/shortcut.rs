use appshots::video::Command;
#[cfg(test)]
use appshots::video::DEFAULT_LIMIT;
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState, hotkey::HotKey};
use objc2_core_graphics::{CGEventSource, CGEventSourceStateID};
use objc2_foundation::{NSUserDefaults, ns_string};

use std::{sync::mpsc, time::Duration};

pub const HOLD: Duration = Duration::from_millis(500);

// Device-dependent modifier bits from IOKit's IOLLEvent.h. The generic
// Command flag alone can't distinguish the chord from a normal shortcut.
const LEFT: u64 = 0x08;
const RIGHT: u64 = 0x10;

pub const MODIFIERS: [(&str, &str); 6] = [
    ("⌃⌥", "control+alt"),
    ("⌃⇧", "control+shift"),
    ("⌥⇧", "alt+shift"),
    ("⌥⌘", "alt+super"),
    ("⇧⌘", "shift+super"),
    ("⌃⌥⌘", "control+alt+super"),
];
pub const KEYS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Binding {
    pub modifiers: usize,
    pub key: usize,
}

impl Binding {
    pub fn label(self) -> String {
        format!("{}{}", MODIFIERS[self.modifiers].0, KEYS[self.key] as char)
    }
    fn hotkey(self) -> HotKey {
        format!("{}+{}", MODIFIERS[self.modifiers].1, KEYS[self.key] as char)
            .parse()
            .expect("validated shortcut choices")
    }
    fn from_preference(value: isize) -> Option<Self> {
        let index = usize::try_from(value).ok()?.checked_sub(1)?;
        (index < MODIFIERS.len() * KEYS.len()).then_some(Self {
            modifiers: index / KEYS.len(),
            key: index % KEYS.len(),
        })
    }
    fn preference(self) -> isize {
        (1 + self.modifiers * KEYS.len() + self.key) as isize
    }
}

struct HotKeys {
    manager: GlobalHotKeyManager,
    events: mpsc::Receiver<GlobalHotKeyEvent>,
}

impl HotKeys {
    fn new() -> Result<Self, &'static str> {
        let manager = GlobalHotKeyManager::new().map_err(|_| "Global shortcuts unavailable")?;
        let (sender, events) = mpsc::channel();
        // The process has one manager. Install the handler before the
        // first registration and keep the same queue across rebindings.
        GlobalHotKeyEvent::set_event_handler(Some(move |event| crate::notify_ui(&sender, event)));
        Ok(Self { manager, events })
    }
}

#[derive(Default)]
pub struct Shortcut {
    held: bool,
    hotkeys: Option<HotKeys>,
    binding: Option<Binding>,
}

impl Shortcut {
    pub fn held(&self) -> bool {
        self.held
    }
    pub fn escape(&self) -> bool {
        // kVK_Escape. Query only during the capture gesture.
        CGEventSource::key_state(CGEventSourceStateID::CombinedSessionState, 0x35)
    }

    pub fn current(&self) -> Option<Binding> {
        self.binding
    }

    pub fn label(&self) -> String {
        self.binding
            .map_or_else(|| "⌘ + ⌘".to_owned(), Binding::label)
    }

    pub fn restore(&mut self) -> Result<(), &'static str> {
        // Launch-time overrides and temporary registration failures must
        // never rewrite the user's saved shortcut.
        let value =
            NSUserDefaults::standardUserDefaults().integerForKey(ns_string!("CaptureShortcut"));
        self.register(Binding::from_preference(value))
    }

    pub fn change(&mut self, next: Option<Binding>) -> Result<(), &'static str> {
        self.register(next)?;
        NSUserDefaults::standardUserDefaults().setInteger_forKey(
            next.map_or(0, Binding::preference),
            ns_string!("CaptureShortcut"),
        );
        Ok(())
    }

    pub fn sync_external(&mut self, next: Option<Binding>) -> Result<(), &'static str> {
        self.register(next)
    }

    fn register(&mut self, next: Option<Binding>) -> Result<(), &'static str> {
        if next != self.binding {
            if self.hotkeys.is_none() {
                self.hotkeys = Some(HotKeys::new()?);
            }
            let manager = &self.hotkeys.as_ref().unwrap().manager;
            if let Some(new) = next {
                manager
                    .register(new.hotkey())
                    .map_err(|_| "Shortcut unavailable · Choose a different combination")?;
            }
            if let Some(old) = self.binding
                && manager.unregister(old.hotkey()).is_err()
            {
                if let Some(new) = next {
                    let _ = manager.unregister(new.hotkey());
                }
                return Err("Couldn’t release shortcut · Relaunch AppShots");
            }
            self.binding = next;
            self.held = false;
        }
        Ok(())
    }

    pub fn pressed(&mut self) -> bool {
        if let Some(binding) = self.binding {
            let mut fired = false;
            while let Ok(event) = self.hotkeys.as_ref().unwrap().events.try_recv() {
                if event.id == binding.hotkey().id() {
                    fired |= self.edge(event.state == HotKeyState::Pressed);
                }
            }
            return fired;
        }
        let flags = CGEventSource::flags_state(CGEventSourceStateID::CombinedSessionState);
        self.update(flags.bits())
    }

    /// A modal alert runs the event loop while our normal poll is suspended.
    /// Drain presses from that interval, preserving the final held state so a
    /// key still down when the alert closes cannot start a second capture.
    pub fn resume_after_modal(&mut self) {
        self.pressed();
    }

    fn update(&mut self, flags: u64) -> bool {
        self.edge(flags & (LEFT | RIGHT) == LEFT | RIGHT)
    }

    fn edge(&mut self, down: bool) -> bool {
        let fire = down && !self.held;
        self.held = down;
        fire
    }
}

#[derive(PartialEq, Eq, Debug)]
pub enum Gesture {
    Pressed,
    Recording,
    Capped,
    Cancelled,
    Done,
}

impl Gesture {
    fn to_core(&self) -> appshots_core::policy::GestureState {
        match self {
            Self::Pressed => appshots_core::policy::GestureState::Pressed,
            Self::Recording => appshots_core::policy::GestureState::Recording,
            Self::Capped => appshots_core::policy::GestureState::Capped,
            Self::Cancelled => appshots_core::policy::GestureState::Cancelled,
            Self::Done => appshots_core::policy::GestureState::Done,
        }
    }

    fn from_core(state: appshots_core::policy::GestureState) -> Self {
        match state {
            appshots_core::policy::GestureState::Pressed => Self::Pressed,
            appshots_core::policy::GestureState::Recording => Self::Recording,
            appshots_core::policy::GestureState::Capped => Self::Capped,
            appshots_core::policy::GestureState::Cancelled => Self::Cancelled,
            appshots_core::policy::GestureState::Done => Self::Done,
        }
    }

    pub fn update(
        &mut self,
        elapsed: Duration,
        limit: Duration,
        held: bool,
        pressed: bool,
        escape: bool,
    ) -> Option<Command> {
        let elapsed_ms = u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX);
        let limit_ms = u64::try_from(limit.as_millis()).unwrap_or(u64::MAX);
        let (next, action) = appshots_core::policy::step_gesture_with_limit(
            self.to_core(),
            elapsed_ms,
            limit_ms,
            held,
            pressed,
            escape,
        );
        *self = Self::from_core(next);
        match action {
            appshots_core::policy::GestureAction::None => None,
            appshots_core::policy::GestureAction::Still => Some(Command::Still),
            appshots_core::policy::GestureAction::Record => Some(Command::Record),
            appshots_core::policy::GestureAction::Stop => Some(Command::Stop),
            appshots_core::policy::GestureAction::Cancel => Some(Command::Cancel),
        }
    }
}

#[test]
fn all_shortcut_choices_are_unique() {
    let mut ids = std::collections::HashSet::new();
    for modifiers in 0..MODIFIERS.len() {
        for key in 0..KEYS.len() {
            let binding = Binding { modifiers, key };
            assert!(ids.insert(binding.hotkey().id()));
            assert_eq!(
                Binding::from_preference(binding.preference()),
                Some(binding)
            );
        }
    }
}

#[test]
fn default_and_invalid_preferences_use_the_command_chord() {
    for value in [
        isize::MIN,
        -1,
        0,
        (MODIFIERS.len() * KEYS.len() + 1) as isize,
        isize::MAX,
    ] {
        assert_eq!(Binding::from_preference(value), None);
    }
}

#[test]
fn fires_once_per_chord_in_either_order() {
    let mut keys = Shortcut::default();
    for (a, b) in [(LEFT, RIGHT), (RIGHT, LEFT)] {
        assert!(!keys.update(a));
        assert!(keys.update(a | b));
        assert!(!keys.update(a | b));
        assert!(!keys.update(b));
        assert!(!keys.update(0));
    }
}

#[test]
fn double_tapping_one_side_does_not_capture() {
    let mut keys = Shortcut::default();
    for flags in [LEFT, 0, LEFT, 0, RIGHT, 0, RIGHT, 0] {
        assert!(!keys.update(flags));
    }
}

#[test]
fn tap_and_half_second_hold_are_mutually_exclusive() {
    let mut tap = Gesture::Pressed;
    assert_eq!(
        tap.update(
            HOLD - Duration::from_millis(1),
            DEFAULT_LIMIT,
            true,
            false,
            false
        ),
        None
    );
    assert_eq!(
        tap.update(HOLD / 2, DEFAULT_LIMIT, false, false, false),
        Some(Command::Still)
    );
    assert_eq!(tap.update(HOLD, DEFAULT_LIMIT, false, false, false), None);
    let mut hold = Gesture::Pressed;
    assert_eq!(
        hold.update(HOLD, DEFAULT_LIMIT, true, false, false),
        Some(Command::Record)
    );
    assert_eq!(
        hold.update(HOLD * 2, DEFAULT_LIMIT, true, false, false),
        None
    );
    assert_eq!(
        hold.update(HOLD * 3, DEFAULT_LIMIT, false, false, false),
        None
    );
    assert_eq!(hold, Gesture::Recording);
}

#[test]
fn recording_stops_on_a_new_press_even_if_already_released() {
    for held in [true, false] {
        let mut recording = Gesture::Recording;
        assert_eq!(
            recording.update(HOLD * 2, DEFAULT_LIMIT, false, false, false),
            None
        );
        assert_eq!(
            recording.update(HOLD * 3, DEFAULT_LIMIT, held, true, false),
            Some(Command::Stop)
        );
        assert_eq!(
            recording.update(HOLD * 4, DEFAULT_LIMIT, false, false, false),
            None
        );
        assert_eq!(recording, Gesture::Done);
    }
}

#[test]
fn escape_discards_recording_after_release_and_takes_precedence_over_stop() {
    let mut recording = Gesture::Recording;
    assert_eq!(
        recording.update(HOLD * 2, DEFAULT_LIMIT, false, true, true),
        Some(Command::Cancel)
    );
    assert_eq!(recording, Gesture::Cancelled);
}

#[test]
fn limit_stops_hands_free_and_waits_if_still_held() {
    let mut released = Gesture::Recording;
    assert_eq!(
        released.update(HOLD + DEFAULT_LIMIT, DEFAULT_LIMIT, false, false, false),
        Some(Command::Stop)
    );
    assert_eq!(released, Gesture::Done);
    let mut hold = Gesture::Recording;
    assert_eq!(
        hold.update(HOLD + DEFAULT_LIMIT, DEFAULT_LIMIT, true, false, false),
        Some(Command::Stop)
    );
    assert_eq!(hold, Gesture::Capped);
    assert_eq!(
        hold.update(HOLD + DEFAULT_LIMIT, DEFAULT_LIMIT, true, false, false),
        None
    );
    assert_eq!(
        hold.update(HOLD + DEFAULT_LIMIT, DEFAULT_LIMIT, true, false, true),
        Some(Command::Cancel)
    );
    assert_eq!(hold, Gesture::Cancelled);
    let mut second = Gesture::Capped;
    assert_eq!(
        second.update(HOLD + DEFAULT_LIMIT, DEFAULT_LIMIT, false, false, false),
        None
    );
    assert_eq!(second, Gesture::Done);
}

#[test]
fn longer_configured_limit_continues_past_thirty_seconds() {
    let two_minutes = Duration::from_secs(120);
    let mut recording = Gesture::Recording;
    assert_eq!(
        recording.update(HOLD + DEFAULT_LIMIT, two_minutes, false, false, false),
        None
    );
    assert_eq!(recording, Gesture::Recording);
    assert_eq!(
        recording.update(
            HOLD + two_minutes - Duration::from_millis(1),
            two_minutes,
            false,
            false,
            false,
        ),
        None
    );
    assert_eq!(
        recording.update(HOLD + two_minutes, two_minutes, false, false, false),
        Some(Command::Stop)
    );
    assert_eq!(recording, Gesture::Done);
}
