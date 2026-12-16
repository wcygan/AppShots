import AppshotsCore

open Aeneas Aeneas.Std Result
open appshots_core

namespace AppshotsProofs.Window

/-- Helper: any Aeneas `Result` satisfying `WP.spec` equals `ok v` for some `v`
    satisfying the postcondition. -/
private theorem spec_to_ok {α : Type} {m : Result α} {P : α → Prop}
    (h : m ⦃ x => P x ⦄) : ∃ v, m = ok v ∧ P v := by
  cases m with
  | ret v => exact ⟨v, rfl, by simpa [WP.spec_ok] using h⟩
  | vis e k => exact absurd h (by simp [WP.spec_vis])
  | div => exact absurd h (by simp [WP.spec_div])

/-- `window.document_size` always terminates without overflow or panic, and
    returns `true` only when `w > 400`, `h > 400`, and (whenever `h * 16`
    fits in `i64`) `w < h * 16`. -/
@[step]
theorem document_size_spec (w h : Std.I64) :
    window.document_size w h ⦃ res =>
      res = true →
      w.val > 400 ∧ h.val > 400 ∧
      (h.val ≤ core.num.I64.MAX.val / 16 → w.val < h.val * 16) ⦄ := by
  unfold window.document_size
  simp only [window.MIN_DOC_DIM_TENTHS]
  have hDiv : (I64.rMax.tdiv 16 : Int) = 576460752303423487 := by decide
  have hDiv2 : (core.num.I64.MAX.val : Int) / 16 = 576460752303423487 := by decide
  step*

/-- `window.is_document_rect` rejects untitled small badges (`w ≤ 640`,
    `h ≤ 640`, `has_title = false`), regardless of other fields. -/
theorem is_document_rect_rejects_untitled_badges
    (rect : window.Rect)
    (hw : rect.w.val ≤ 640)
    (hh : rect.h.val ≤ 640) :
    window.is_document_rect rect false = ok false := by
  have hSpec : window.is_document_rect rect false ⦃ r => r = false ⦄ := by
    unfold window.is_document_rect
    simp only [window.MIN_UNTITLED_DIM_TENTHS]
    step*
  rcases spec_to_ok hSpec with ⟨v, hv, hFalse⟩
  rw [hv, hFalse]

/-- `within_tol` always terminates cleanly without signed overflow for all `i64`. -/
@[step]
private theorem within_tol_total (a b tol : Std.I64) :
    window.within_tol a b tol ⦃ _ => True ⦄ := by
  unfold window.within_tol
  have hMinVal : core.num.I64.MIN.val = I64.rMin := by
    simp [core.num.I64.MIN]
  have hMaxVal : core.num.I64.MAX.val = I64.rMax := by
    simp [core.num.I64.MAX]
  have hRMin : I64.rMin = I64.min := by simp [I64.min, I64.rMin, I64.numBits]
  have hRMax : I64.rMax = I64.max := by simp [I64.max, I64.rMax, I64.numBits]
  by_cases hNeg : tol < 0#i64
  · simp [hNeg, WP.spec_ok]
  · simp only [hNeg, ↓reduceIte]
    step as ⟨ i, hi ⟩
    by_cases hGt : b > i
    · simp only [hGt, ↓reduceIte]
      step as ⟨ lo, hlo ⟩
      step as ⟨ i1, hi1 ⟩
      by_cases hLt : b < i1
      · simp only [hLt, ↓reduceIte]
        step as ⟨ hiVal, _ ⟩
        by_cases hGe : a ≥ lo <;> simp [hGe, WP.spec_ok]
      · simp only [hLt, ↓reduceIte, Std.bind_ok]
        by_cases hGe : a ≥ lo <;> simp [hGe, WP.spec_ok]
    · simp only [hGt, ↓reduceIte, Std.bind_ok]
      step as ⟨ i1, hi1 ⟩
      by_cases hLt : b < i1
      · simp only [hLt, ↓reduceIte]
        step as ⟨ hiVal, _ ⟩
        by_cases hGe : a ≥ core.num.I64.MIN <;> simp [hGe, WP.spec_ok]
      · simp only [hLt, ↓reduceIte, Std.bind_ok]
        by_cases hGe : a ≥ core.num.I64.MIN <;> simp [hGe, WP.spec_ok]

/-- `same_frame` always terminates cleanly without overflow for all rects. -/
@[step]
private theorem same_frame_total (a b : window.Rect) :
    window.same_frame a b ⦃ _ => True ⦄ := by
  unfold window.same_frame
  simp only [window.FRAME_TOLERANCE_TENTHS]
  step*

/-- `bytes_eq` always terminates cleanly without panic for all byte slices. -/
@[step]
private theorem bytes_eq_total (a b : Slice Std.U8) :
    effect.bytes_eq a b ⦃ _ => True ⦄ := by
  unfold effect.bytes_eq
  dsimp only
  split_ifs with hLen
  · simp [WP.spec_ok]
  · unfold effect.bytes_eq_loop
    apply loop.spec_decr_nat
      (measure := fun s => a.length - s.2.val)
      (inv := fun s => s.2.val ≤ a.length)
    · intro ⟨ok1, idx⟩ hLe
      dsimp only at hLe
      unfold effect.bytes_eq_loop.body
      dsimp only
      split_ifs with hLt
      · step as ⟨ x, _ ⟩
        step as ⟨ y, _ ⟩
        split_ifs
        all_goals
          simp only [Std.bind_ok]
          step as ⟨ i1, _ ⟩
          exact ⟨by scalar_tac, by scalar_tac⟩
      · simp [WP.spec_ok]
    · scalar_tac

/-- `strip_chrome_suffix_eq` always terminates cleanly without panic. -/
@[step]
private theorem strip_chrome_suffix_eq_total (ax_title cg_title : Slice Std.U8) :
    window.strip_chrome_suffix_eq ax_title cg_title ⦃ _ => True ⦄ := by
  unfold window.strip_chrome_suffix_eq
  simp only [lift, Std.bind_ok]
  split_ifs with hSmall
  · simp [WP.spec_ok]
  · step as ⟨ prefix_len, hPref ⟩
    split_ifs with hNe
    · simp [WP.spec_ok]
    · have hLoop0 :
          window.strip_chrome_suffix_eq_loop0 ax_title
            (Array.make 16#usize [
              32#u8, 45#u8, 32#u8, 71#u8, 111#u8, 111#u8, 103#u8, 108#u8, 101#u8,
              32#u8, 67#u8, 104#u8, 114#u8, 111#u8, 109#u8, 101#u8
            ]) prefix_len true 0#usize ⦃ _ => True ⦄ := by
        unfold window.strip_chrome_suffix_eq_loop0
        apply loop.spec_decr_nat
          (measure := fun s => 16 - s.2.val)
          (inv := fun s => s.2.val ≤ 16)
        · intro ⟨ok1, idx⟩ hLe
          dsimp only at hLe
          unfold window.strip_chrome_suffix_eq_loop0.body
          simp only [lift, Std.bind_ok]
          split_ifs with hLt
          · step as ⟨ i2, _ ⟩
            step as ⟨ b1, _ ⟩
            step as ⟨ b2, _ ⟩
            split_ifs
            all_goals
              simp only [Std.bind_ok]
              step as ⟨ i5, _ ⟩
              exact ⟨by scalar_tac, by scalar_tac⟩
          · simp [WP.spec_ok]
        · scalar_tac
      step with hLoop0 as ⟨ ok1 ⟩
      unfold window.strip_chrome_suffix_eq_loop1
      apply loop.spec_decr_nat
        (measure := fun s => prefix_len.val - s.2.val)
        (inv := fun s => s.2.val ≤ prefix_len.val)
      · intro ⟨curOk, jj⟩ hLe
        dsimp only at hLe
        unfold window.strip_chrome_suffix_eq_loop1.body
        dsimp only
        split_ifs with hLt
        · step as ⟨ c1, _ ⟩
          step as ⟨ c2, _ ⟩
          split_ifs
          all_goals
            simp only [Std.bind_ok]
            step as ⟨ j1, _ ⟩
            exact ⟨by scalar_tac, by scalar_tac⟩
        · simp [WP.spec_ok]
      · scalar_tac

/-- `window_matches` always terminates cleanly and enforces PID binding and
    (when provided) exact `CGWindowID` equality. -/
theorem window_matches_spec
    (win : window.WindowInfo) (expected_pid : Std.I32)
    (ax_id : Option Std.U32) (ax_frame : window.Rect) (ax_title : Slice Std.U8) :
    window.window_matches win expected_pid ax_id ax_frame ax_title ⦃ matched =>
      matched = true →
      win.pid = expected_pid ∧ (∀ n, ax_id = some n → win.id = n) ⦄ := by
  unfold window.window_matches
  by_cases hPid : (win.pid != expected_pid) = true
  · simp [hPid, WP.spec_ok]
  · simp only [hPid, Bool.false_eq_true, ↓reduceIte]
    cases ax_id with
    | none =>
      simp only [Std.bind_ok, ↓reduceIte]
      step with (same_frame_total win.frame ax_frame) as ⟨ sf ⟩
      cases sf
      · simp [WP.spec_ok]
      · simp only [↓reduceIte]
        cases win.has_title
        · simp only [Bool.false_eq_true, ↓reduceIte, WP.spec_ok]
          intro _; exact ⟨by scalar_tac, fun _ h => by cases h⟩
        · simp only [↓reduceIte]
          change (if (Option.isSome (none : Option Std.U32)) = true then _ else _) ⦃ _ ⦄
          simp only [Option.isSome, Bool.false_eq_true, ↓reduceIte]
          step as ⟨ empty, _ ⟩
          cases empty
          · simp only [Bool.false_eq_true, ↓reduceIte]
            step with (bytes_eq_total (alloc.vec.Vec.deref win.title) ax_title) as ⟨ eqTitle ⟩
            cases eqTitle
            · simp only [Bool.false_eq_true, ↓reduceIte]
              step with (strip_chrome_suffix_eq_total ax_title (alloc.vec.Vec.deref win.title)) as ⟨ stripped ⟩
              exact ⟨by scalar_tac, fun _ h => by cases h⟩
            · simp only [↓reduceIte, WP.spec_ok]
              intro _; exact ⟨by scalar_tac, fun _ h => by cases h⟩
          · simp only [↓reduceIte, WP.spec_ok]
            intro _; exact ⟨by scalar_tac, fun _ h => by cases h⟩
    | some n =>
      simp only [Std.bind_ok]
      by_cases hId : (n = win.id)
      · simp only [hId, decide_true, ↓reduceIte]
        step with (same_frame_total win.frame ax_frame) as ⟨ sf ⟩
        cases sf
        · simp [WP.spec_ok]
        · simp only [↓reduceIte]
          cases win.has_title
          · simp only [Bool.false_eq_true, ↓reduceIte, WP.spec_ok]
            intro _
            refine ⟨by scalar_tac, fun m hm => ?_⟩
            cases hm; rfl
          · simp only [↓reduceIte]
            change (if (Option.isSome (some win.id)) = true then _ else _) ⦃ _ ⦄
            simp only [Option.isSome, ↓reduceIte, WP.spec_ok]
            intro _
            refine ⟨by scalar_tac, fun m hm => ?_⟩
            cases hm; rfl
      · simp [hId, WP.spec_ok]

/-- Inductive invariant for `identify_window_rec`:
    when `count = 0`, no index `< i` matches;
    when `count = 1`, `found < i`, `windows[found]` matches, and no other index `< i` matches;
    when `count ≥ 2`, `identify_window_rec` always returns `ok none`. -/
private theorem identify_window_rec_spec
    (windows : Slice window.WindowInfo) (expected_pid : Std.I32)
    (ax_id : Option Std.U32) (ax_frame : window.Rect) (ax_title : Slice Std.U8) :
    ∀ (rem : Nat) (i found count : Std.Usize)
      (_hRem : rem = windows.length - i.val)
      (hLe : i.val ≤ windows.length),
      (count.val = 0 → ∀ (j : Nat) (hj : j < i.val),
        window.window_matches (windows.val[j]'(by scalar_tac)) expected_pid ax_id ax_frame ax_title = ok false) →
      (count.val = 1 →
        ∃ (hFLt : found.val < i.val),
        window.window_matches (windows.val[found.val]'(by scalar_tac)) expected_pid ax_id ax_frame ax_title = ok true ∧
        ∀ (j : Nat) (hj : j < i.val), j ≠ found.val →
          window.window_matches (windows.val[j]'(by scalar_tac)) expected_pid ax_id ax_frame ax_title = ok false) →
      window.identify_window_rec windows expected_pid ax_id ax_frame ax_title i found count ⦃ opt =>
        match opt with
        | none => True
        | some idx =>
          ∃ (hIdx : idx.val < windows.length),
          window.window_matches (windows.val[idx.val]'hIdx) expected_pid ax_id ax_frame ax_title = ok true ∧
          (windows.val[idx.val]'hIdx).pid = expected_pid ∧
          (∀ n, ax_id = some n → (windows.val[idx.val]'hIdx).id = n) ∧
          (∀ (j : Nat) (hj : j < windows.length), j ≠ idx.val →
            window.window_matches (windows.val[j]'hj) expected_pid ax_id ax_frame ax_title = ok false) ⦄ := by
  intro rem
  induction rem with
  | zero =>
    intro i found count hRem hLe hC0 hC1
    rw [window.identify_window_rec]
    have hGe : i ≥ Slice.len windows := by scalar_tac
    simp only [hGe, ↓reduceIte]
    by_cases hOne : count = 1#usize
    · simp only [hOne, ↓reduceIte, WP.spec_ok]
      have hEqLen : i.val = windows.length := by scalar_tac
      rcases hC1 (by scalar_tac) with ⟨hFLt, hFMatch, hFUnique⟩
      have hFLtLen : found.val < windows.length := by omega
      have hSpec := window_matches_spec (windows.val[found.val]'hFLtLen) expected_pid ax_id ax_frame ax_title
      rw [hFMatch, WP.spec_ok] at hSpec
      rcases hSpec rfl with ⟨hPid, hId⟩
      exact ⟨hFLtLen, hFMatch, hPid, hId, fun j hj hne => hFUnique j (by omega) hne⟩
    · simp only [hOne, ↓reduceIte, WP.spec_ok]
  | succ rem ih =>
    intro i found count hRem hLe hC0 hC1
    rw [window.identify_window_rec]
    have hLt : i.val < windows.length := by omega
    have hNotGe : ¬ (i ≥ Slice.len windows) := by scalar_tac
    simp only [hNotGe, ↓reduceIte]
    step as ⟨ wi, hWi ⟩
    rcases spec_to_ok (window_matches_spec wi expected_pid ax_id ax_frame ax_title)
      with ⟨m, hmEq, _⟩
    rw [hmEq, Std.bind_ok]
    cases m
    · simp only [Bool.false_eq_true, ↓reduceIte, Std.bind_ok]
      step as ⟨ i2, hi2 ⟩
      apply ih i2 found count (by scalar_tac) (by scalar_tac)
      · intro hZ j hj
        by_cases hEq : j = i.val
        · subst hEq; rw [← hWi]; exact hmEq
        · exact hC0 hZ j (by scalar_tac)
      · intro hO
        rcases hC1 hO with ⟨hFLt, hFMatch, hFUnique⟩
        refine ⟨by scalar_tac, hFMatch, fun j hj hne => ?_⟩
        by_cases hEq : j = i.val
        · subst hEq; rw [← hWi]; exact hmEq
        · exact hFUnique j (by scalar_tac) hne
    · simp only [↓reduceIte]
      split_ifs with hZ hLt2 hLt2'
      · simp only [Std.bind_ok]
        step as ⟨ next_count, hNextCount ⟩
        step as ⟨ i2, hi2 ⟩
        apply ih i2 i next_count (by scalar_tac) (by scalar_tac)
        · intro hBad; scalar_tac
        · intro _
          refine ⟨by scalar_tac, ?_, fun j hj hne => ?_⟩
          · rw [← hWi]; exact hmEq
          · exact hC0 (by scalar_tac) j (by scalar_tac)
      · scalar_tac
      · simp only [Std.bind_ok]
        step as ⟨ next_count, hNextCount ⟩
        step as ⟨ i2, hi2 ⟩
        apply ih i2 found next_count (by scalar_tac) (by scalar_tac)
        · intro hBad; scalar_tac
        · intro hBad; scalar_tac
      · simp only [Std.bind_ok]
        step as ⟨ i2, hi2 ⟩
        apply ih i2 found count (by scalar_tac) (by scalar_tac)
        · intro hBad; scalar_tac
        · intro hBad; scalar_tac

/-- Uniqueness & PID-binding theorem for `window.identify_window`:
    `identify_window` always terminates cleanly, and returns `some idx` ONLY
    when `windows[idx]` is the **unique** matching window in `windows`, its PID
    equals `expected_pid`, and (if `ax_id = some n`) its window ID equals `n`.
    Any ambiguity (0 matches or ≥ 2 matches) forces `none`. -/
theorem identify_window_unique_and_pid_bound
    (windows : Slice window.WindowInfo) (expected_pid : Std.I32)
    (ax_id : Option Std.U32) (ax_frame : window.Rect) (ax_title : Slice Std.U8) :
    window.identify_window windows expected_pid ax_id ax_frame ax_title ⦃ opt =>
      match opt with
      | none => True
      | some idx =>
        ∃ (hIdx : idx.val < windows.length),
        window.window_matches (windows.val[idx.val]'hIdx) expected_pid ax_id ax_frame ax_title = ok true ∧
        (windows.val[idx.val]'hIdx).pid = expected_pid ∧
        (∀ n, ax_id = some n → (windows.val[idx.val]'hIdx).id = n) ∧
        (∀ (j : Nat) (hj : j < windows.length), j ≠ idx.val →
          window.window_matches (windows.val[j]'hj) expected_pid ax_id ax_frame ax_title = ok false) ⦄ := by
  unfold window.identify_window
  apply identify_window_rec_spec windows expected_pid ax_id ax_frame ax_title
    windows.length 0#usize 0#usize 0#usize
    (by scalar_tac) (by scalar_tac)
    (fun _ j hj => by scalar_tac)
    (fun h => by scalar_tac)

end AppshotsProofs.Window
