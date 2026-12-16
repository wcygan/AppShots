import AppshotsCore

open Aeneas Aeneas.Std Result
open appshots_core

namespace AppshotsProofs.Effects

/-- Every value of the closed `Effect` algebra is strictly local-only:
    network calls, arbitrary URLs, subprocesses, and synthetic Return/Submit
    keystrokes are unrepresentable. -/
theorem effect_always_local (e : effect.Effect) :
    effect.Effect.is_local_only e = ok true := by
  cases e <;> rfl

/-- `SettingsPane.url` only ever returns one of the three fixed macOS
    System Settings privacy pane URLs (`x-apple.systempreferences:...`). -/
theorem settings_pane_url_is_system_preferences (p : effect.SettingsPane) :
    effect.SettingsPane.url p =
      ok (toStr "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture") ∨
    effect.SettingsPane.url p =
      ok (toStr "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility") ∨
    effect.SettingsPane.url p =
      ok (toStr "x-apple.systempreferences:com.apple.preference.security?Privacy_Microphone") := by
  cases p
  · exact Or.inl rfl
  · exact Or.inr (Or.inl rfl)
  · exact Or.inr (Or.inr rfl)

/-- Manual clipboard destinations (`OtherApps`, `Terminal`) are never
    auto-paste targets; only the five supported desktop assistants are. -/
theorem auto_paste_targets_exact (d : effect.Destination) :
    effect.Destination.is_auto_paste_target d = ok true ↔
      (d ≠ effect.Destination.OtherApps ∧ d ≠ effect.Destination.Terminal) := by
  cases d <;> simp [effect.Destination.is_auto_paste_target]

/-- Missing Screen Recording or missing Accessibility permission guarantees
    `routing_mode` can never enter `AutoPaste`, even if an assistant was
    previously focused. -/
theorem routing_requires_screen_and_ax
    (screen ax : Bool) (recent : Option effect.Destination)
    (hMissing : screen = false ∨ ax = false) :
    ∀ m, policy.routing_mode screen ax recent = ok m →
      ∀ dst, m ≠ policy.RoutingMode.AutoPaste dst := by
  intro m hm dst
  rcases hMissing with rfl | rfl
  · simp [policy.routing_mode] at hm
    subst hm; intro h; cases h
  · cases screen <;> simp [policy.routing_mode] at hm <;> subst hm <;> intro h <;> cases h

/-- Pressing Escape during any active gesture (`Pressed`, `Recording`, or
    `Capped`) always transitions immediately to `Cancelled` with `Cancel`. -/
theorem escape_cancels_active_gesture
    (st : policy.GestureState) (elapsed : Std.U64) (held pressed : Bool)
    (hNotDone : st ≠ policy.GestureState.Done)
    (hNotCancelled : st ≠ policy.GestureState.Cancelled) :
    policy.step_gesture st elapsed held pressed true =
      ok (policy.GestureState.Cancelled, policy.GestureAction.Cancel) := by
  cases st
  · rfl
  · rfl
  · rfl
  · exact absurd rfl hNotCancelled
  · exact absurd rfl hNotDone

/-- Terminal gesture states (`Done` and `Cancelled`) are absorbing and emit
    no further actions. -/
theorem terminal_gesture_is_absorbing
    (st : policy.GestureState) (elapsed : Std.U64) (held pressed escape : Bool)
    (hTerm : st = policy.GestureState.Done ∨ st = policy.GestureState.Cancelled) :
    policy.step_gesture st elapsed held pressed escape =
      ok (st, policy.GestureAction.None) := by
  rcases hTerm with rfl | rfl <;> rfl

end AppshotsProofs.Effects
