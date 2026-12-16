import AppshotsCore

open Aeneas Aeneas.Std Result
open appshots_core

namespace AppshotsProofs.Delivery

@[step]
private theorem is_auto_paste_target_spec (d : effect.Destination) :
    effect.Destination.is_auto_paste_target d ⦃ b =>
      effect.Destination.is_auto_paste_target d = ok b ⦄ := by
  cases d <;> simp [effect.Destination.is_auto_paste_target, WP.spec_ok]

@[step]
private theorem input_counts_unchanged_spec (a b : Array Std.U32 4#usize) :
    delivery.input_counts_unchanged a b ⦃ okFlag =>
      okFlag = true ↔ a = b ⦄ := by
  unfold delivery.input_counts_unchanged
  step*
  constructor
  · intro hOk
    apply Aeneas.Std.Array.ext
    apply List.ext_getElem (by scalar_tac)
    intro n hn1 hn2
    have hcases : n = 0 ∨ n = 1 ∨ n = 2 ∨ n = 3 := by scalar_tac
    rcases hcases with rfl | rfl | rfl | rfl <;> simp_all
  · intro hEq
    subst hEq
    simp_all

/-- Total-correctness Hoare specification for `delivery.decide_paste`:
    always terminates without panic, and whenever it returns `Result.Ok eff`,
    **every** anti-confused-deputy security invariant holds simultaneously. -/
theorem decide_paste_spec
    (state : delivery.DeliveryState)
    (snap : delivery.DeliverySnapshot) :
    delivery.decide_paste state snap ⦃ nextState res =>
      match res with
      | core.result.Result.Err _ => True
      | core.result.Result.Ok eff =>
        (∃ useMenu, eff = effect.Effect.RequestPaste snap.target_pid useMenu) ∧
        nextState = delivery.DeliveryState.Completed ∧
        state ≠ delivery.DeliveryState.Completed ∧
        state ≠ delivery.DeliveryState.Aborted ∧
        effect.Destination.is_auto_paste_target snap.destination = ok true ∧
        (snap.preview_required = true → snap.preview_approved = true) ∧
        snap.current_clipboard_version = snap.expected_clipboard_version ∧
        snap.initial_input_counts = snap.current_input_counts ∧
        snap.unique_instance = true ∧
        snap.frontmost_matches = true ∧
        snap.window_matches = true ∧
        snap.editor_focused = true ∧
        snap.identity_unchanged = true ∧
        snap.composer_matches = 1#u32 ∧
        snap.has_protected_ancestor = false ∧
        snap.modifiers_released = true ∧
        snap.paste_menu_enabled ≠ some false ⦄ := by
  unfold delivery.decide_paste
  cases state
  case Completed => simp [WP.spec_ok]
  case Aborted => simp [WP.spec_ok]
  all_goals
    step*
    all_goals simp_all
    all_goals constructor <;> scalar_tac

/-- Corollary: extracting the full invariant directly from an equality hypothesis. -/
theorem decide_paste_soundness
    (state : delivery.DeliveryState)
    (snap : delivery.DeliverySnapshot)
    (nextState : delivery.DeliveryState)
    (eff : effect.Effect)
    (h : delivery.decide_paste state snap =
      ok (nextState, core.result.Result.Ok eff)) :
    (∃ useMenu, eff = effect.Effect.RequestPaste snap.target_pid useMenu) ∧
    nextState = delivery.DeliveryState.Completed ∧
    state ≠ delivery.DeliveryState.Completed ∧
    state ≠ delivery.DeliveryState.Aborted ∧
    effect.Destination.is_auto_paste_target snap.destination = ok true ∧
    (snap.preview_required = true → snap.preview_approved = true) ∧
    snap.current_clipboard_version = snap.expected_clipboard_version ∧
    snap.initial_input_counts = snap.current_input_counts ∧
    snap.unique_instance = true ∧
    snap.frontmost_matches = true ∧
    snap.window_matches = true ∧
    snap.editor_focused = true ∧
    snap.identity_unchanged = true ∧
    snap.composer_matches = 1#u32 ∧
    snap.has_protected_ancestor = false ∧
    snap.modifiers_released = true ∧
    snap.paste_menu_enabled ≠ some false := by
  have hSpec := decide_paste_spec state snap
  rw [h] at hSpec
  simpa [WP.spec_ok] using hSpec

/-- Single-shot / no-retry guarantee: once `decide_paste` emits a paste effect,
    any subsequent call on the resulting state unconditionally returns
    `Err AlreadyCompleted` and can never emit a second paste. -/
theorem decide_paste_no_retry
    (state : delivery.DeliveryState)
    (snap snap2 : delivery.DeliverySnapshot)
    (nextState : delivery.DeliveryState)
    (eff : effect.Effect)
    (h : delivery.decide_paste state snap =
      ok (nextState, core.result.Result.Ok eff)) :
    delivery.decide_paste nextState snap2 =
      ok (delivery.DeliveryState.Completed,
        core.result.Result.Err delivery.DeliveryError.AlreadyCompleted) := by
  have hComp : nextState = delivery.DeliveryState.Completed :=
    (decide_paste_soundness state snap nextState eff h).2.1
  subst hComp
  rfl

/-- AppShots's own return-to-paste activation within the 4,000 ms window clears
    `activating_pid` without overwriting `last_pid` or `last_dest`. -/
theorem focus_history_self_activation_preserves_user_choice
    (h : delivery.FocusHistory) (pid : Std.I32) (dest : Option effect.Destination)
    (at_ms : Std.U64)
    (hAct : h.activating_pid = some pid)
    (hGe : at_ms.val ≥ h.activating_at_ms.val)
    (hWindow : at_ms.val - h.activating_at_ms.val < 4000) :
    delivery.observe_activation h pid dest at_ms ⦃ next =>
      next = { h with activating_pid := none } ⦄ := by
  unfold delivery.observe_activation
  rw [hAct]
  simp only [delivery.SELF_ACTIVATION_WINDOW_MS, lift, Std.bind_ok]
  have hSubVal : (core.num.U64.saturating_sub at_ms h.activating_at_ms).val =
      at_ms.val - h.activating_at_ms.val := by
    have hBound : at_ms.val - h.activating_at_ms.val < 2 ^ 64 := by scalar_tac
    unfold core.num.U64.saturating_sub UScalar.saturating_sub
    simp only [UScalar.val, BitVec.toNat_ofNat]
    exact Nat.mod_eq_of_lt hBound
  have hNotGe : ¬ (core.num.U64.saturating_sub at_ms h.activating_at_ms ≥ 4000#u64) := by
    intro hC
    have hVal : (core.num.U64.saturating_sub at_ms h.activating_at_ms).val ≥ 4000 := by
      scalar_tac
    omega
  have hAt : at_ms ≥ h.activating_at_ms := by scalar_tac
  simp [hNotGe, hAt, WP.spec_ok]

end AppshotsProofs.Delivery
