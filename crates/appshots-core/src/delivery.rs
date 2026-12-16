//! Pure anti-confused-deputy delivery guard and focus-routing state machines.
//!
//! Every precondition required before pasting into an external assistant is
//! centralized here so Lean 4 can prove that `Effect::RequestPaste` is
//! unreachable after clipboard drift, user input, focus/chat change,
//! ambiguity, protected ancestry, unapproved preview, or prior delivery.

use crate::effect::{Destination, Effect};

#[derive(Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "debug", derive(Debug))]
pub enum DeliveryState {
    Pending,
    AwaitingPreview,
    ReadyToPaste,
    Completed,
    Aborted,
}

#[derive(Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "debug", derive(Debug))]
pub enum DeliveryError {
    NotAutoPasteDestination,
    AlreadyCompleted,
    Aborted,
    PreviewRequired,
    ClipboardChanged,
    UserInputDetected,
    TargetUnavailable,
    FocusOrWindowChanged,
    ChatIdentityChanged,
    AmbiguousOrMissingComposer,
    ProtectedAncestor,
    ModifiersHeld,
    PasteMenuDisabled,
}

#[derive(Clone, Copy)]
#[cfg_attr(test, derive(Debug, PartialEq, Eq))]
pub struct DeliverySnapshot {
    pub destination: Destination,
    pub target_pid: i32,
    pub expected_clipboard_version: isize,
    pub current_clipboard_version: isize,
    pub initial_input_counts: [u32; 4],
    pub current_input_counts: [u32; 4],
    pub unique_instance: bool,
    pub frontmost_matches: bool,
    pub window_matches: bool,
    pub editor_focused: bool,
    pub identity_unchanged: bool,
    pub composer_matches: u32,
    pub has_protected_ancestor: bool,
    pub modifiers_released: bool,
    pub paste_menu_enabled: Option<bool>,
    pub preview_required: bool,
    pub preview_approved: bool,
}

fn input_counts_unchanged(a: [u32; 4], b: [u32; 4]) -> bool {
    a[0] == b[0] && a[1] == b[1] && a[2] == b[2] && a[3] == b[3]
}

/// Evaluate all delivery invariants and, if and only if every check passes,
/// transition to `Completed` and emit a single `Effect::RequestPaste`.
pub fn decide_paste(
    state: DeliveryState,
    snap: &DeliverySnapshot,
) -> (DeliveryState, Result<Effect, DeliveryError>) {
    match state {
        DeliveryState::Completed => {
            return (
                DeliveryState::Completed,
                Err(DeliveryError::AlreadyCompleted),
            );
        }
        DeliveryState::Aborted => {
            return (DeliveryState::Aborted, Err(DeliveryError::Aborted));
        }
        DeliveryState::Pending | DeliveryState::AwaitingPreview | DeliveryState::ReadyToPaste => {}
    }

    if !snap.destination.is_auto_paste_target() {
        return (
            DeliveryState::Aborted,
            Err(DeliveryError::NotAutoPasteDestination),
        );
    }

    if snap.preview_required && !snap.preview_approved {
        return (
            DeliveryState::AwaitingPreview,
            Err(DeliveryError::PreviewRequired),
        );
    }

    if snap.current_clipboard_version != snap.expected_clipboard_version {
        return (DeliveryState::Aborted, Err(DeliveryError::ClipboardChanged));
    }

    if !input_counts_unchanged(snap.initial_input_counts, snap.current_input_counts) {
        return (
            DeliveryState::Aborted,
            Err(DeliveryError::UserInputDetected),
        );
    }

    if !snap.unique_instance {
        return (
            DeliveryState::Aborted,
            Err(DeliveryError::TargetUnavailable),
        );
    }

    if !snap.frontmost_matches || !snap.window_matches || !snap.editor_focused {
        return (
            DeliveryState::Aborted,
            Err(DeliveryError::FocusOrWindowChanged),
        );
    }

    if !snap.identity_unchanged {
        return (
            DeliveryState::Aborted,
            Err(DeliveryError::ChatIdentityChanged),
        );
    }

    if snap.composer_matches != 1 {
        return (
            DeliveryState::Aborted,
            Err(DeliveryError::AmbiguousOrMissingComposer),
        );
    }

    if snap.has_protected_ancestor {
        return (
            DeliveryState::Aborted,
            Err(DeliveryError::ProtectedAncestor),
        );
    }

    if !snap.modifiers_released {
        return (DeliveryState::Aborted, Err(DeliveryError::ModifiersHeld));
    }

    let use_menu_press = match snap.paste_menu_enabled {
        Some(true) => true,
        Some(false) => {
            return (
                DeliveryState::Aborted,
                Err(DeliveryError::PasteMenuDisabled),
            );
        }
        None => false,
    };

    (
        DeliveryState::Completed,
        Ok(Effect::RequestPaste {
            target_pid: snap.target_pid,
            use_menu_press,
        }),
    )
}

/// Pure session-local focus routing history (4-second self-activation guard).
#[derive(Clone, Copy)]
#[cfg_attr(test, derive(Debug, PartialEq, Eq))]
pub struct FocusHistory {
    pub last_pid: Option<i32>,
    pub last_dest: Option<Destination>,
    pub activating_pid: Option<i32>,
    pub activating_at_ms: u64,
}

impl FocusHistory {
    pub const fn empty() -> Self {
        Self {
            last_pid: None,
            last_dest: None,
            activating_pid: None,
            activating_at_ms: 0,
        }
    }
}

pub const SELF_ACTIVATION_WINDOW_MS: u64 = 4000;

/// Record an OS application activation event without letting AppShots's own
/// return-to-paste activation overwrite a newer user assistant choice.
pub fn observe_activation(
    mut history: FocusHistory,
    pid: i32,
    dest: Option<Destination>,
    at_ms: u64,
) -> FocusHistory {
    if let Some(expected) = history.activating_pid {
        let elapsed = at_ms.saturating_sub(history.activating_at_ms);
        if elapsed >= SELF_ACTIVATION_WINDOW_MS {
            history.activating_pid = None;
        } else if pid == expected && at_ms >= history.activating_at_ms {
            history.activating_pid = None;
            return history;
        }
    }
    match dest {
        Some(d) if d.is_auto_paste_target() => {
            history.last_pid = Some(pid);
            history.last_dest = Some(d);
        }
        _ => {}
    }
    history
}

pub fn begin_self_activation(mut history: FocusHistory, pid: i32, at_ms: u64) -> FocusHistory {
    history.activating_pid = Some(pid);
    history.activating_at_ms = at_ms;
    history
}

pub fn finish_self_activation(mut history: FocusHistory) -> FocusHistory {
    history.activating_pid = None;
    history
}

#[cfg(test)]
mod tests {
    use super::*;

    fn valid_snapshot() -> DeliverySnapshot {
        DeliverySnapshot {
            destination: Destination::T3Code,
            target_pid: 1234,
            expected_clipboard_version: 7,
            current_clipboard_version: 7,
            initial_input_counts: [1, 2, 3, 4],
            current_input_counts: [1, 2, 3, 4],
            unique_instance: true,
            frontmost_matches: true,
            window_matches: true,
            editor_focused: true,
            identity_unchanged: true,
            composer_matches: 1,
            has_protected_ancestor: false,
            modifiers_released: true,
            paste_menu_enabled: Some(true),
            preview_required: false,
            preview_approved: false,
        }
    }

    #[test]
    fn paste_is_single_shot_and_enforces_every_guard() {
        let snap = valid_snapshot();
        let (next, res) = decide_paste(DeliveryState::Pending, &snap);
        assert_eq!(next, DeliveryState::Completed);
        assert_eq!(
            res,
            Ok(Effect::RequestPaste {
                target_pid: 1234,
                use_menu_press: true,
            })
        );
        let (again, res2) = decide_paste(next, &snap);
        assert_eq!(again, DeliveryState::Completed);
        assert_eq!(res2, Err(DeliveryError::AlreadyCompleted));

        let mut s = valid_snapshot();
        s.current_clipboard_version = 8;
        assert_eq!(
            decide_paste(DeliveryState::Pending, &s),
            (DeliveryState::Aborted, Err(DeliveryError::ClipboardChanged))
        );

        let mut s = valid_snapshot();
        s.current_input_counts[0] = 2;
        assert_eq!(
            decide_paste(DeliveryState::Pending, &s),
            (
                DeliveryState::Aborted,
                Err(DeliveryError::UserInputDetected)
            )
        );

        let mut s = valid_snapshot();
        s.preview_required = true;
        s.preview_approved = false;
        assert_eq!(
            decide_paste(DeliveryState::Pending, &s),
            (
                DeliveryState::AwaitingPreview,
                Err(DeliveryError::PreviewRequired)
            )
        );
    }

    #[test]
    fn focus_history_ignores_self_activation_within_window() {
        let mut h = FocusHistory::empty();
        h = observe_activation(h, 1, Some(Destination::T3Code), 100);
        h = observe_activation(h, 2, Some(Destination::Claude), 200);
        h = begin_self_activation(h, 1, 250);
        h = observe_activation(h, 1, Some(Destination::T3Code), 300);
        assert_eq!(h.last_dest, Some(Destination::Claude));
        h = observe_activation(h, 1, Some(Destination::T3Code), 350);
        assert_eq!(h.last_dest, Some(Destination::T3Code));
    }
}
