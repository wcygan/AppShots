//! Pure capture-gesture state machine and permission-gated routing policy.

use crate::effect::Destination;

pub const HOLD_MS: u64 = 500;
pub const VIDEO_LIMIT_MS: u64 = 30_000;

#[derive(Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "debug", derive(Debug))]
pub enum GestureState {
    Pressed,
    Recording,
    Capped,
    Cancelled,
    Done,
}

#[derive(Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "debug", derive(Debug))]
pub enum GestureAction {
    None,
    Still,
    Record,
    Stop,
    Cancel,
}

/// Pure transition function for tap-vs-hold capture gestures with a
/// configurable recording limit in milliseconds.
pub fn step_gesture_with_limit(
    state: GestureState,
    elapsed_ms: u64,
    limit_ms: u64,
    held: bool,
    pressed: bool,
    escape: bool,
) -> (GestureState, GestureAction) {
    match state {
        GestureState::Done | GestureState::Cancelled => (state, GestureAction::None),
        GestureState::Capped => {
            if escape {
                (GestureState::Cancelled, GestureAction::Cancel)
            } else if !held {
                (GestureState::Done, GestureAction::None)
            } else {
                (GestureState::Capped, GestureAction::None)
            }
        }
        GestureState::Pressed => {
            if escape {
                (GestureState::Cancelled, GestureAction::Cancel)
            } else if !held {
                (GestureState::Done, GestureAction::Still)
            } else if elapsed_ms >= HOLD_MS {
                (GestureState::Recording, GestureAction::Record)
            } else {
                (GestureState::Pressed, GestureAction::None)
            }
        }
        GestureState::Recording => {
            if escape {
                (GestureState::Cancelled, GestureAction::Cancel)
            } else if pressed || elapsed_ms >= HOLD_MS.saturating_add(limit_ms) {
                let next = if held && !pressed {
                    GestureState::Capped
                } else {
                    GestureState::Done
                };
                (next, GestureAction::Stop)
            } else {
                (GestureState::Recording, GestureAction::None)
            }
        }
    }
}

/// Pure transition function for tap-vs-hold capture gestures.
pub fn step_gesture(
    state: GestureState,
    elapsed_ms: u64,
    held: bool,
    pressed: bool,
    escape: bool,
) -> (GestureState, GestureAction) {
    step_gesture_with_limit(state, elapsed_ms, VIDEO_LIMIT_MS, held, pressed, escape)
}

#[derive(Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "debug", derive(Debug))]
pub enum RoutingMode {
    Unavailable,
    CopyOnlyNoAccessibility,
    CopyOnlyNoAssistant,
    AutoPaste(Destination),
}

/// Permission-gated delivery mode: a remembered assistant never overrides a
/// missing Screen Recording or Accessibility grant.
pub fn routing_mode(
    screen_granted: bool,
    accessibility_granted: bool,
    recent_assistant: Option<Destination>,
) -> RoutingMode {
    if !screen_granted {
        return RoutingMode::Unavailable;
    }
    if !accessibility_granted {
        return RoutingMode::CopyOnlyNoAccessibility;
    }
    match recent_assistant {
        Some(dest) if dest.is_auto_paste_target() => RoutingMode::AutoPaste(dest),
        _ => RoutingMode::CopyOnlyNoAssistant,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gesture_tap_hold_cap_and_escape_transitions() {
        assert_eq!(
            step_gesture(GestureState::Pressed, 100, false, false, false),
            (GestureState::Done, GestureAction::Still)
        );
        assert_eq!(
            step_gesture(GestureState::Pressed, 500, true, false, false),
            (GestureState::Recording, GestureAction::Record)
        );
        assert_eq!(
            step_gesture(GestureState::Recording, 30_500, true, false, false),
            (GestureState::Capped, GestureAction::Stop)
        );
        assert_eq!(
            step_gesture(GestureState::Capped, 31_000, false, false, false),
            (GestureState::Done, GestureAction::None)
        );
        assert_eq!(
            step_gesture(GestureState::Recording, 2000, false, false, true),
            (GestureState::Cancelled, GestureAction::Cancel)
        );
    }

    #[test]
    fn gesture_respects_custom_recording_limit() {
        assert_eq!(
            step_gesture_with_limit(
                GestureState::Recording,
                30_500,
                120_000,
                false,
                false,
                false
            ),
            (GestureState::Recording, GestureAction::None)
        );
        assert_eq!(
            step_gesture_with_limit(
                GestureState::Recording,
                120_499,
                120_000,
                false,
                false,
                false
            ),
            (GestureState::Recording, GestureAction::None)
        );
        assert_eq!(
            step_gesture_with_limit(
                GestureState::Recording,
                120_500,
                120_000,
                true,
                false,
                false
            ),
            (GestureState::Capped, GestureAction::Stop)
        );
        assert_eq!(
            step_gesture_with_limit(
                GestureState::Recording,
                120_500,
                120_000,
                false,
                false,
                false
            ),
            (GestureState::Done, GestureAction::Stop)
        );
    }

    #[test]
    fn routing_never_enables_autopaste_without_both_grants() {
        let t3 = Some(Destination::T3Code);
        assert_eq!(routing_mode(false, true, t3), RoutingMode::Unavailable);
        assert_eq!(
            routing_mode(true, false, t3),
            RoutingMode::CopyOnlyNoAccessibility
        );
        assert_eq!(
            routing_mode(true, true, None),
            RoutingMode::CopyOnlyNoAssistant
        );
        assert_eq!(
            routing_mode(true, true, Some(Destination::Terminal)),
            RoutingMode::CopyOnlyNoAssistant
        );
        assert_eq!(
            routing_mode(true, true, t3),
            RoutingMode::AutoPaste(Destination::T3Code)
        );
    }
}
