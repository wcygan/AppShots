import AppshotsCore

open Aeneas Aeneas.Std Result
open appshots_core

namespace AppshotsProofs.Artifact

/-- Helper: injectivity of `ok`. -/
private theorem ok_inj {α : Type} {a b : α} (h : ok a = ok b) : a = b := by
  have hS : ok a ⦃ x => x = a ⦄ := by simp [WP.spec_ok]
  rw [h, WP.spec_ok] at hS
  exact hS.symm

/-- Helper: `fail e` can never equal `ok v`. -/
private theorem fail_ne_ok {α : Type} {e : Error} {v : α} (h : fail e = ok v) : False := by
  have hS : ok v ⦃ _ => True ⦄ := by simp [WP.spec_ok]
  rw [← h, WP.spec_fail] at hS
  exact hS

/-- Helper: any Aeneas `Result` satisfying `WP.spec` equals `ok v` for some `v`
    satisfying the postcondition. -/
private theorem spec_to_ok {α : Type} {m : Result α} {P : α → Prop}
    (h : m ⦃ x => P x ⦄) : ∃ v, m = ok v ∧ P v := by
  cases m with
  | ret v => exact ⟨v, rfl, by simpa [WP.spec_ok] using h⟩
  | vis e k => exact absurd h (by simp [WP.spec_vis])
  | div => exact absurd h (by simp [WP.spec_div])

/-- Helper: decomposing `Std.bind m k = ok y`. -/
private theorem bind_eq_ok {α β : Type} {m : Result α} {k : α → Result β} {y : β}
    (h : Std.bind m k = ok y) : ∃ x, m = ok x ∧ k x = ok y := by
  cases m with
  | ret x => exact ⟨x, rfl, by simpa [Std.bind_ok] using h⟩
  | vis e f =>
    have hS : ok y ⦃ _ => True ⦄ := by simp [WP.spec_ok]
    rw [← h, Std.bind_vis, WP.spec_vis] at hS
    exact False.elim hS
  | div =>
    have hS : ok y ⦃ _ => True ⦄ := by simp [WP.spec_ok]
    rw [← h, Std.bind_div, WP.spec_div] at hS
    exact False.elim hS

/-- Helper: partial-correctness induction for Aeneas `loop` using a decreasing
    natural-number measure. -/
private theorem loop_ok_decr_nat {α β : Type}
    (measure : α → Nat)
    (inv : α → Prop)
    (post : β → Prop)
    (body : α → Result (ControlFlow α β)) (x : α)
    (hBody : ∀ s, inv s → ∀ r, body s = ok r →
      match r with
      | .done y => post y
      | .cont s' => inv s' ∧ measure s' < measure s)
    (hInv : inv x) :
    ∀ y, loop body x = ok y → post y := by
  suffices hMain : ∀ n s, measure s = n → inv s → ∀ y, loop body s = ok y → post y from
    hMain (measure x) x rfl hInv
  intro n
  induction n using Nat.strong_induction_on with
  | ind n ih =>
    intro s hM hI y hLoop
    rw [loop] at hLoop
    rcases bind_eq_ok hLoop with ⟨r, hBodyEq, hRest⟩
    have hStep := hBody s hI r hBodyEq
    cases r with
    | done z =>
      have hEq := ok_inj hRest
      subst hEq
      exact hStep
    | cont s' =>
      exact ih (measure s') (hM ▸ hStep.2) s' rfl hStep.1 y hRest

/-- Helper: decomposing `alloc.vec.Vec.push v x = ok v'`. -/
private theorem vec_push_eq_ok {α : Type} {v v' : alloc.vec.Vec α} {x : α}
    (h : alloc.vec.Vec.push v x = ok v') : v'.val = v.val ++ [x] := by
  unfold alloc.vec.Vec.push at h
  dsimp only at h
  split at h
  · have hEq := ok_inj h
    subst hEq
    simp
  · exact False.elim (fail_ne_ok h)

/-- Helper: decomposing `Slice.index_usize s i = ok v`. -/
private theorem slice_index_eq_ok {α : Type} {s : Slice α} {i : Std.Usize} {v : α}
    (h : Slice.index_usize s i = ok v) :
    ∃ (hi : i.val < s.length), v = s.val[i.val]'hi := by
  by_cases hi : i.val < s.length
  · have hS : Slice.index_usize s i ⦃ x => x = s.val[i.val]'hi ⦄ := by
      step as ⟨ x, hx ⟩
      exact hx
    rw [h, WP.spec_ok] at hS
    exact ⟨hi, hS⟩
  · unfold Slice.index_usize at h
    simp [hi] at h

private def appshotPrefix : Array Std.U8 8#usize :=
  Array.make 8#usize [65#u8, 112#u8, 112#u8, 83#u8, 104#u8, 111#u8, 116#u8, 45#u8]

/-- Loop 0 invariant for `is_appshot_artifact_dir_name`: checks the 8-byte
    `"AppShot-"` prefix. -/
private theorem is_appshot_dir_name_loop0_spec
    (dirName : Slice Std.U8) (ok1 : Bool) (i : Std.Usize)
    (hLen : 8 < dirName.length) (hi : i.val ≤ 8) :
    artifact.is_appshot_artifact_dir_name_loop0 dirName appshotPrefix ok1 i ⦃ res =>
      res = true →
      ok1 = true ∧ ∀ k, i.val ≤ k → k < 8 → dirName.val[k]! = appshotPrefix.val[k]! ⦄ := by
  unfold artifact.is_appshot_artifact_dir_name_loop0
  apply loop.spec_decr_nat
    (measure := fun s => 8 - s.2.val)
    (inv := fun s =>
      s.2.val ≤ 8 ∧
      (s.1 = true → ok1 = true ∧ ∀ k, i.val ≤ k → k < s.2.val → dirName.val[k]! = appshotPrefix.val[k]!))
  · intro ⟨curOk, idx⟩ ⟨hLe, hInv⟩
    dsimp only at hLe hInv
    unfold artifact.is_appshot_artifact_dir_name_loop0.body
    simp only [lift, Std.bind_ok]
    have hPLen : (Array.to_slice appshotPrefix).len = 8#usize := by decide
    rw [hPLen]
    by_cases hLt : idx < 8#usize
    · simp only [hLt, ↓reduceIte]
      step as ⟨ b1, hb1 ⟩
      step as ⟨ b2, hb2 ⟩
      split_ifs with hNe
      · simp only [Std.bind_ok]
        step as ⟨ i4, _ ⟩
        exact ⟨by scalar_tac, (fun h => by cases h), by scalar_tac⟩
      · simp only [Std.bind_ok]
        step as ⟨ i4, _ ⟩
        refine ⟨by scalar_tac, ?_, by scalar_tac⟩
        intro hCur
        rcases hInv hCur with ⟨hOk, hPrev⟩
        refine ⟨hOk, ?_⟩
        intro k hki hklt
        by_cases hEq : k = idx.val
        · subst hEq
          have h1 : idx.val < dirName.val.length := by scalar_tac
          have h2 : idx.val < appshotPrefix.val.length := by scalar_tac
          have hb1' : b1 = dirName.val[idx.val]! := by simpa [getElem!_pos, h1] using hb1
          have hb2' : b2 = appshotPrefix.val[idx.val]! := by
            simp only [List.getElem!_eq_getElem?_getD, List.getElem?_eq_getElem h2, Option.getD_some]
            exact hb2
          rw [← hb1', ← hb2']
          scalar_tac
        · exact hPrev k hki (by scalar_tac)
    · simp only [hLt, ↓reduceIte, WP.spec_ok]
      intro hCur
      rcases hInv hCur with ⟨hOk, hAll⟩
      exact ⟨hOk, fun k hki hklt => hAll k hki (by scalar_tac)⟩
  · exact ⟨hi, fun h => ⟨h, fun k h1 h2 => by scalar_tac⟩⟩

/-- Loop 1 invariant for `is_appshot_artifact_dir_name`: forbids `.`, `/`, and NUL. -/
private theorem is_appshot_dir_name_loop1_spec
    (dirName : Slice Std.U8) (ok1 : Bool) (j : Std.Usize)
    (hj : j.val ≤ dirName.length) :
    artifact.is_appshot_artifact_dir_name_loop1 dirName ok1 j ⦃ res =>
      res = true →
      ok1 = true ∧
      ∀ k, j.val ≤ k → k < dirName.length →
        dirName.val[k]! ≠ 46#u8 ∧ dirName.val[k]! ≠ 47#u8 ∧ dirName.val[k]! ≠ 0#u8 ⦄ := by
  unfold artifact.is_appshot_artifact_dir_name_loop1
  apply loop.spec_decr_nat
    (measure := fun s => dirName.length - s.2.val)
    (inv := fun s =>
      s.2.val ≤ dirName.length ∧
      (s.1 = true → ok1 = true ∧
        ∀ k, j.val ≤ k → k < s.2.val →
          dirName.val[k]! ≠ 46#u8 ∧ dirName.val[k]! ≠ 47#u8 ∧ dirName.val[k]! ≠ 0#u8))
  · intro ⟨curOk, jj⟩ ⟨hLe, hInv⟩
    dsimp only at hLe hInv
    unfold artifact.is_appshot_artifact_dir_name_loop1.body
    by_cases hLt : jj < Slice.len dirName
    · simp only [hLt, ↓reduceIte]
      step as ⟨ b, hb ⟩
      split_ifs with h1 h2 h3
      all_goals
        simp only [Std.bind_ok]
        step as ⟨ j1, _ ⟩
      · exact ⟨by scalar_tac, (fun h => by cases h), by scalar_tac⟩
      · exact ⟨by scalar_tac, (fun h => by cases h), by scalar_tac⟩
      · exact ⟨by scalar_tac, (fun h => by cases h), by scalar_tac⟩
      · refine ⟨by scalar_tac, ?_, by scalar_tac⟩
        intro hCur
        rcases hInv hCur with ⟨hOk, hPrev⟩
        refine ⟨hOk, ?_⟩
        intro k hkj hklt
        by_cases hEq : k = jj.val
        · subst hEq
          have hIdx : jj.val < dirName.val.length := by scalar_tac
          have hb' : b = dirName.val[jj.val]! := by simpa [getElem!_pos, hIdx] using hb
          rw [← hb']
          exact ⟨h1, h2, h3⟩
        · exact hPrev k hkj (by scalar_tac)
    · simp only [hLt, ↓reduceIte, WP.spec_ok]
      intro hCur
      rcases hInv hCur with ⟨hOk, hAll⟩
      exact ⟨hOk, fun k hkj hklt => hAll k hkj (by scalar_tac)⟩
  · exact ⟨hj, fun h => ⟨h, fun k h1 h2 => by scalar_tac⟩⟩

/-- Every name accepted by `is_appshot_artifact_dir_name` is strictly longer
    than 8 bytes, begins with `"AppShot-"`, and contains zero `.`, `/`, or NUL bytes. -/
theorem is_appshot_artifact_dir_name_spec (dirName : Slice Std.U8) :
    artifact.is_appshot_artifact_dir_name dirName ⦃ res =>
      res = true →
      dirName.length > 8 ∧
      dirName.val[0]! = 65#u8 ∧ dirName.val[1]! = 112#u8 ∧ dirName.val[2]! = 112#u8 ∧
      dirName.val[3]! = 83#u8 ∧ dirName.val[4]! = 104#u8 ∧ dirName.val[5]! = 111#u8 ∧
      dirName.val[6]! = 116#u8 ∧ dirName.val[7]! = 45#u8 ∧
      ∀ k, k < dirName.length →
        dirName.val[k]! ≠ 46#u8 ∧ dirName.val[k]! ≠ 47#u8 ∧ dirName.val[k]! ≠ 0#u8 ⦄ := by
  unfold artifact.is_appshot_artifact_dir_name
  simp only [lift, Std.bind_ok]
  change (if dirName.len ≤ (Array.to_slice appshotPrefix).len then ok false else do
    let ok1 ← artifact.is_appshot_artifact_dir_name_loop0 dirName appshotPrefix true 0#usize
    artifact.is_appshot_artifact_dir_name_loop1 dirName ok1 0#usize) ⦃ _ ⦄
  have hPLen : (Array.to_slice appshotPrefix).len = 8#usize := by decide
  rw [hPLen]
  by_cases hShort : dirName.len ≤ 8#usize
  · simp [hShort, WP.spec_ok]
  · simp only [hShort, ↓reduceIte]
    have hGt8 : 8 < dirName.length := by scalar_tac
    step with (is_appshot_dir_name_loop0_spec dirName true 0#usize hGt8 (by scalar_tac)) as ⟨ ok1, hOk1 ⟩
    step with (is_appshot_dir_name_loop1_spec dirName ok1 0#usize (by scalar_tac)) as ⟨ r, hr ⟩
    rcases hr ‹r = true› with ⟨hOkTrue, hNoBad⟩
    have hPref := hOk1 hOkTrue
    refine ⟨hGt8,
      hPref 0 (by omega) (by omega),
      hPref 1 (by omega) (by omega),
      hPref 2 (by omega) (by omega),
      hPref 3 (by omega) (by omega),
      hPref 4 (by omega) (by omega),
      hPref 5 (by omega) (by omega),
      hPref 6 (by omega) (by omega),
      hPref 7 (by omega) (by omega),
      fun k hk => hNoBad k (by omega) hk⟩

/-- `decide_entry_expiry` always terminates without overflow or panic, and
    emits `Delete` ONLY for non-symlink directories whose name passes
    `is_appshot_artifact_dir_name` and whose retention window has expired. -/
theorem decide_entry_expiry_spec
    (entry : artifact.DirEntryInfo) (now_secs retention_secs : Std.U64) :
    artifact.decide_entry_expiry entry now_secs retention_secs ⦃ dec =>
      dec = artifact.ExpiryDecision.Delete →
      entry.is_dir = true ∧
      entry.is_symlink = false ∧
      artifact.is_appshot_artifact_dir_name (alloc.vec.Vec.deref entry.name) = ok true ∧
      entry.modified_secs.val + retention_secs.val ≤ now_secs.val ⦄ := by
  unfold artifact.decide_entry_expiry
  cases hDir : entry.is_dir
  · simp [WP.spec_ok]
  · simp only [↓reduceIte]
    cases hSym : entry.is_symlink
    · simp only [Bool.false_eq_true, ↓reduceIte]
      rcases spec_to_ok (is_appshot_artifact_dir_name_spec (alloc.vec.Vec.deref entry.name))
        with ⟨b, hbEq, _⟩
      rw [hbEq, Std.bind_ok]
      cases b
      · simp [WP.spec_ok]
      · simp only [↓reduceIte, lift, Std.bind_ok]
        have hAdd := U64.checked_add_bv_spec entry.modified_secs retention_secs
        cases hOpt : U64.checked_add entry.modified_secs retention_secs with
        | none => simp [WP.spec_ok]
        | some expires =>
          rw [hOpt] at hAdd
          by_cases hGt : expires > now_secs
          · simp [hGt, WP.spec_ok]
          · simp only [hGt, ↓reduceIte, WP.spec_ok]
            intro _
            exact ⟨trivial, trivial, trivial, by scalar_tac⟩
    · simp [WP.spec_ok]

/-- Copying `entries[i].name` byte-by-byte in `plan_expiry_cleanup_loop0_loop0`
    produces the exact original byte list. -/
private theorem copy_name_eq
    (entries : Slice artifact.DirEntryInfo) (i : Std.Usize)
    (hi : i.val < entries.length)
    (out : alloc.vec.Vec Std.U8)
    (h : artifact.plan_expiry_cleanup_loop0_loop0 entries i (alloc.vec.Vec.new Std.U8) 0#usize = ok out) :
    out = (entries.val[i.val]'hi).name := by
  have hCopy :
      ∀ y, artifact.plan_expiry_cleanup_loop0_loop0 entries i (alloc.vec.Vec.new Std.U8) 0#usize = ok y →
        y.val = (entries.val[i.val]'hi).name.val := by
    unfold artifact.plan_expiry_cleanup_loop0_loop0
    apply loop_ok_decr_nat
      (measure := fun s => (entries.val[i.val]'hi).name.length - s.2.val)
      (inv := fun s =>
        s.2.val ≤ (entries.val[i.val]'hi).name.length ∧
        s.1.val = (entries.val[i.val]'hi).name.val.take s.2.val)
    · intro ⟨copy, k⟩ ⟨hLe, hTake⟩ r hBody
      dsimp only at hLe hTake
      unfold artifact.plan_expiry_cleanup_loop0_loop0.body at hBody
      rcases bind_eq_ok hBody with ⟨dei, hDei, hRest⟩
      rcases slice_index_eq_ok hDei with ⟨hi', hDeiEq⟩
      subst hDeiEq
      by_cases hLt : k < alloc.vec.Vec.len (entries.val[i.val]'hi').name
      · simp only [hLt, ↓reduceIte] at hRest
        rcases bind_eq_ok hRest with ⟨b, hb, hRest2⟩
        have hbVal : b = (entries.val[i.val]'hi).name.val[k.val]'(by scalar_tac) := by
          have hSpec : alloc.vec.Vec.index (core.slice.index.SliceIndexUsizeSlice Std.U8)
              (entries.val[i.val]'hi').name k ⦃ x => x = (entries.val[i.val]'hi).name.val[k.val]'(by scalar_tac) ⦄ := by
            step as ⟨ x, hx ⟩
            exact hx
          rw [hb, WP.spec_ok] at hSpec
          exact hSpec
        rcases bind_eq_ok hRest2 with ⟨copy1, hPush, hRest3⟩
        have hPushVal := vec_push_eq_ok hPush
        rcases bind_eq_ok hRest3 with ⟨k1, hk1, hDone⟩
        have hk1Val : k1.val = k.val + 1 := by
          have hS : k + 1#usize ⦃ v => v.val = k.val + 1 ⦄ := by step*
          rw [hk1, WP.spec_ok] at hS
          exact hS
        have hEq := ok_inj hDone
        subst hEq
        refine ⟨⟨by scalar_tac, ?_⟩, by scalar_tac⟩
        rw [hPushVal, hTake, hbVal, hk1Val, List.take_succ_eq_append_getElem (by scalar_tac)]
      · simp only [hLt, ↓reduceIte] at hRest
        have hEq := ok_inj hRest
        subst hEq
        dsimp only
        have hFull : k.val = (entries.val[i.val]'hi).name.val.length := by scalar_tac
        rw [hTake, hFull, List.take_length]
    · exact ⟨by scalar_tac, by simp [alloc.vec.Vec.new]⟩
  have hVal := hCopy out h
  exact alloc.vec.Vec.ext out (entries.val[i.val]'hi).name hVal

/-- Cleanup containment theorem: every entry scheduled for deletion by
    `artifact.plan_expiry_cleanup` belongs to `entries`, is a non-symlink
    directory, passes `is_appshot_artifact_dir_name` (starts with `"AppShot-"`,
    no `.`, `/`, or NUL), and has expired (`modified_secs + retention_secs ≤ now_secs`). -/
theorem plan_expiry_cleanup_containment
    (entries : Slice artifact.DirEntryInfo) (now_secs retention_secs : Std.U64)
    (plan : artifact.CleanupPlan)
    (h : artifact.plan_expiry_cleanup entries now_secs retention_secs = ok plan) :
    ∀ d ∈ plan.to_delete.val,
      ∃ (idx : Nat) (hIdx : idx < entries.length),
        d = (entries.val[idx]'hIdx).name ∧
        (entries.val[idx]'hIdx).is_dir = true ∧
        (entries.val[idx]'hIdx).is_symlink = false ∧
        artifact.is_appshot_artifact_dir_name (alloc.vec.Vec.deref d) = ok true ∧
        (entries.val[idx]'hIdx).modified_secs.val + retention_secs.val ≤ now_secs.val := by
  unfold artifact.plan_expiry_cleanup at h
  simp only [lift, Std.bind_ok] at h
  rcases bind_eq_ok h with ⟨⟨to_del, next_c⟩, hLoop, hRet⟩
  have hPlanEq := ok_inj hRet
  subst hPlanEq
  dsimp only
  let GoodDel (d : alloc.vec.Vec Std.U8) : Prop :=
    ∃ (idx : Nat) (hIdx : idx < entries.length),
      d = (entries.val[idx]'hIdx).name ∧
      (entries.val[idx]'hIdx).is_dir = true ∧
      (entries.val[idx]'hIdx).is_symlink = false ∧
      artifact.is_appshot_artifact_dir_name (alloc.vec.Vec.deref d) = ok true ∧
      (entries.val[idx]'hIdx).modified_secs.val + retention_secs.val ≤ now_secs.val
  have hInvLoop :
      ∀ res, artifact.plan_expiry_cleanup_loop0 entries now_secs retention_secs
        (alloc.vec.Vec.new (alloc.vec.Vec Std.U8))
        (core.num.U64.saturating_add now_secs retention_secs) 0#usize = ok res →
        ∀ d ∈ res.1.val, GoodDel d := by
    unfold artifact.plan_expiry_cleanup_loop0
    apply loop_ok_decr_nat
      (measure := fun s => entries.length - s.2.2.val)
      (inv := fun s => s.2.2.val ≤ entries.length ∧ ∀ d ∈ s.1.val, GoodDel d)
    · intro ⟨td, nc, idx⟩ ⟨hLe, hAll⟩ r hBody
      dsimp only at hLe hAll
      unfold artifact.plan_expiry_cleanup_loop0.body at hBody
      by_cases hLt : idx < Slice.len entries
      · simp only [hLt, ↓reduceIte] at hBody
        rcases bind_eq_ok hBody with ⟨dei, hDei, hRest⟩
        rcases slice_index_eq_ok hDei with ⟨hIdx, hDeiEq⟩
        subst hDeiEq
        rcases bind_eq_ok hRest with ⟨ed, hEd, hMatch⟩
        cases ed with
        | Ignore =>
          rcases bind_eq_ok hMatch with ⟨i2, hi2, hDone⟩
          have hi2Val : i2.val = idx.val + 1 := by
            have hS : idx + 1#usize ⦃ v => v.val = idx.val + 1 ⦄ := by step*
            rw [hi2, WP.spec_ok] at hS; exact hS
          have hEq := ok_inj hDone; subst hEq
          exact ⟨⟨by scalar_tac, hAll⟩, by scalar_tac⟩
        | KeepUntil t =>
          rcases bind_eq_ok hMatch with ⟨nc1, _, hRest2⟩
          rcases bind_eq_ok hRest2 with ⟨i2, hi2, hDone⟩
          have hi2Val : i2.val = idx.val + 1 := by
            have hS : idx + 1#usize ⦃ v => v.val = idx.val + 1 ⦄ := by step*
            rw [hi2, WP.spec_ok] at hS; exact hS
          have hEq := ok_inj hDone; subst hEq
          exact ⟨⟨by scalar_tac, hAll⟩, by scalar_tac⟩
        | Delete =>
          rcases bind_eq_ok hMatch with ⟨copy, hCopy, hRest2⟩
          have hCopyEq := copy_name_eq entries idx hIdx copy hCopy
          rcases bind_eq_ok hRest2 with ⟨td1, hPush, hRest3⟩
          have hPushVal := vec_push_eq_ok hPush
          rcases bind_eq_ok hRest3 with ⟨i2, hi2, hDone⟩
          have hi2Val : i2.val = idx.val + 1 := by
            have hS : idx + 1#usize ⦃ v => v.val = idx.val + 1 ⦄ := by step*
            rw [hi2, WP.spec_ok] at hS; exact hS
          have hEq := ok_inj hDone; subst hEq
          have hDecSpec := decide_entry_expiry_spec (entries.val[idx.val]'hIdx) now_secs retention_secs
          rw [hEd, WP.spec_ok] at hDecSpec
          rcases hDecSpec rfl with ⟨hDir, hSym, hNameOk, hExp⟩
          refine ⟨⟨by scalar_tac, ?_⟩, by scalar_tac⟩
          intro d hd
          rw [hPushVal, List.mem_append] at hd
          rcases hd with hdOld | hdNew
          · exact hAll d hdOld
          · simp only [List.mem_singleton] at hdNew
            subst hdNew
            subst hCopyEq
            exact ⟨idx.val, hIdx, rfl, hDir, hSym, hNameOk, hExp⟩
      · simp only [hLt, ↓reduceIte] at hBody
        have hEq := ok_inj hBody; subst hEq
        exact hAll
    · exact ⟨by scalar_tac, fun d hd => by simp [alloc.vec.Vec.new] at hd⟩
  exact hInvLoop (to_del, next_c) hLoop

/-- Predicate: a byte is a non-control ASCII/UTF-8 byte (`≥ 0x20` and `≠ 0x7F`). -/
def isNonAsciiControl (b : Std.U8) : Prop :=
  32 ≤ b.val ∧ b.val ≠ 127

private theorem has_no_control_loop_ok
    (bytes : Slice Std.U8) (ok1 : Bool) (i : Std.Usize)
    (hi : i.val ≤ bytes.length) :
    ∀ res, artifact.has_no_control_or_separator_bytes_loop bytes ok1 i = ok res →
      res = true →
      ok1 = true ∧ ∀ k, i.val ≤ k → k < bytes.length → isNonAsciiControl (bytes.val[k]!) := by
  unfold artifact.has_no_control_or_separator_bytes_loop
  apply loop_ok_decr_nat
    (measure := fun s => bytes.length - s.2.val)
    (inv := fun s =>
      s.2.val ≤ bytes.length ∧
      (s.1 = true → ok1 = true ∧ ∀ k, i.val ≤ k → k < s.2.val → isNonAsciiControl (bytes.val[k]!)))
  · intro ⟨curOk, idx⟩ ⟨hLe, hInv⟩ r hBody
    dsimp only at hLe hInv
    unfold artifact.has_no_control_or_separator_bytes_loop.body at hBody
    by_cases hLt : idx < Slice.len bytes
    · simp only [hLt, ↓reduceIte] at hBody
      rcases bind_eq_ok hBody with ⟨b, hb, hR1⟩
      rcases slice_index_eq_ok hb with ⟨hIdx, hbEq⟩
      rcases bind_eq_ok hR1 with ⟨ok2, hOk2Eq, hR2⟩
      have hOk2 : ok2 = true → curOk = true ∧ isNonAsciiControl b := by
        split_ifs at hOk2Eq with h1 h2
        · have := ok_inj hOk2Eq; intro hc; subst this; cases hc
        · have := ok_inj hOk2Eq; intro hc; subst this; cases hc
        · have := ok_inj hOk2Eq; intro hc; subst this; exact ⟨hc, by scalar_tac, by scalar_tac⟩
      rcases bind_eq_ok hR2 with ⟨ok3, hOk3Eq, hR3⟩
      have hOk3 : ok3 = true → ok2 = true := by
        split_ifs at hOk3Eq
        · rcases bind_eq_ok hOk3Eq with ⟨i2, _, hS2⟩
          split_ifs at hS2
          · rcases bind_eq_ok hS2 with ⟨b1, _, hS3⟩
            split_ifs at hS3
            · have := ok_inj hS3; intro hc; subst this; cases hc
            · have := ok_inj hS3; subst this; exact id
            · have := ok_inj hS3; subst this; exact id
          · have := ok_inj hS2; subst this; exact id
        · have := ok_inj hOk3Eq; subst this; exact id
      rcases bind_eq_ok hR3 with ⟨ok4, hOk4Eq, hR4⟩
      have hOk4 : ok4 = true → ok3 = true := by
        split_ifs at hOk4Eq
        · rcases bind_eq_ok hOk4Eq with ⟨i2, _, hS2⟩
          split_ifs at hS2
          · rcases bind_eq_ok hS2 with ⟨i4, _, hS3⟩
            rcases bind_eq_ok hS3 with ⟨i5, _, hS4⟩
            split_ifs at hS4
            · rcases bind_eq_ok hS4 with ⟨b2, _, hS5⟩
              split_ifs at hS5
              · have := ok_inj hS5; intro hc; subst this; cases hc
              · have := ok_inj hS5; intro hc; subst this; cases hc
              · have := ok_inj hS5; subst this; exact id
            · have := ok_inj hS4; subst this; exact id
          · have := ok_inj hS2; subst this; exact id
        · have := ok_inj hOk4Eq; subst this; exact id
      rcases bind_eq_ok hR4 with ⟨iNext, hNext, hDone⟩
      have hNextVal : iNext.val = idx.val + 1 := by
        have hS : idx + 1#usize ⦃ v => v.val = idx.val + 1 ⦄ := by step*
        rw [hNext, WP.spec_ok] at hS; exact hS
      have hEq := ok_inj hDone; subst hEq
      refine ⟨⟨by scalar_tac, ?_⟩, by scalar_tac⟩
      intro h4
      rcases hOk2 (hOk3 (hOk4 h4)) with ⟨hCur, hNonCtrl⟩
      rcases hInv hCur with ⟨hOk, hPrev⟩
      refine ⟨hOk, ?_⟩
      intro k hki hklt
      by_cases hEqK : k = idx.val
      · subst hEqK
        have hIdx' : idx.val < bytes.val.length := by scalar_tac
        simp only [List.getElem!_eq_getElem?_getD, List.getElem?_eq_getElem hIdx', Option.getD_some]
        rw [← hbEq]
        exact hNonCtrl
      · exact hPrev k hki (by scalar_tac)
    · simp only [hLt, ↓reduceIte] at hBody
      have hEq := ok_inj hBody; subst hEq
      intro hCur
      rcases hInv hCur with ⟨hOk, hAll⟩
      exact ⟨hOk, fun k hki hklt => hAll k hki (by scalar_tac)⟩
  · exact ⟨hi, fun h => ⟨h, fun k h1 h2 => by scalar_tac⟩⟩

private theorem is_valid_reference_path_ok (path : Slice Std.U8)
    (h : artifact.is_valid_reference_path path = ok true) :
    ∀ b ∈ path.val, isNonAsciiControl b := by
  unfold artifact.is_valid_reference_path at h
  rcases bind_eq_ok h with ⟨empty, _, hIf1⟩
  cases empty
  · simp only [Bool.false_eq_true, ↓reduceIte] at hIf1
    rcases bind_eq_ok hIf1 with ⟨b0, _, hIf2⟩
    by_cases hSlash : (b0 != 47#u8) = true
    · simp only [hSlash] at hIf2
      have hBad := ok_inj hIf2; cases hBad
    · simp only [hSlash] at hIf2
      unfold artifact.has_no_control_or_separator_bytes at hIf2
      have hAll := (has_no_control_loop_ok path true 0#usize (by scalar_tac) true hIf2 rfl).2
      intro b hb
      rcases List.mem_iff_getElem.mp hb with ⟨k, hk, rfl⟩
      have hK := hAll k (by scalar_tac) (by scalar_tac)
      simpa [getElem!_pos, hk] using hK
  · simp only [↓reduceIte] at hIf1
    have hBad := ok_inj hIf1; cases hBad

private theorem format_reference_line_loop0_ok
    (paths : Slice (alloc.vec.Vec Std.U8)) (all_valid : Bool) (v : Std.Usize)
    (hv : v.val ≤ paths.length) :
    ∀ res, artifact.format_reference_line_loop0 paths all_valid v = ok res →
      res = true →
      all_valid = true ∧
      ∀ (k : Nat) (hk : k < paths.length), v.val ≤ k →
        ∀ b ∈ (paths.val[k]'hk).val, isNonAsciiControl b := by
  unfold artifact.format_reference_line_loop0
  apply loop_ok_decr_nat
    (measure := fun s => paths.length - s.2.val)
    (inv := fun s =>
      s.2.val ≤ paths.length ∧
      (s.1 = true → all_valid = true ∧
        ∀ (k : Nat) (hk : k < paths.length), v.val ≤ k → k < s.2.val →
          ∀ b ∈ (paths.val[k]'hk).val, isNonAsciiControl b))
  · intro ⟨curOk, vv⟩ ⟨hLe, hInv⟩ r hBody
    dsimp only at hLe hInv
    unfold artifact.format_reference_line_loop0.body at hBody
    by_cases hLt : vv < Slice.len paths
    · simp only [hLt, ↓reduceIte] at hBody
      rcases bind_eq_ok hBody with ⟨p, hp, hR1⟩
      rcases slice_index_eq_ok hp with ⟨hvv, hpEq⟩
      rcases bind_eq_ok hR1 with ⟨okP, hOkPEq, hR2⟩
      cases okP
      · simp only [Bool.false_eq_true, ↓reduceIte, Std.bind_ok] at hR2
        rcases bind_eq_ok hR2 with ⟨v2, hv2, hDone⟩
        have hv2Val : v2.val = vv.val + 1 := by
          have hS : vv + 1#usize ⦃ x => x.val = vv.val + 1 ⦄ := by step*
          rw [hv2, WP.spec_ok] at hS; exact hS
        have hEq := ok_inj hDone; subst hEq
        exact ⟨⟨by scalar_tac, fun h => by cases h⟩, by scalar_tac⟩
      · simp only [↓reduceIte, Std.bind_ok] at hR2
        rcases bind_eq_ok hR2 with ⟨v2, hv2, hDone⟩
        have hv2Val : v2.val = vv.val + 1 := by
          have hS : vv + 1#usize ⦃ x => x.val = vv.val + 1 ⦄ := by step*
          rw [hv2, WP.spec_ok] at hS; exact hS
        have hEq := ok_inj hDone; subst hEq
        have hPNonCtrl := is_valid_reference_path_ok (alloc.vec.Vec.deref p) hOkPEq
        refine ⟨⟨by scalar_tac, ?_⟩, by scalar_tac⟩
        intro hCur
        rcases hInv hCur with ⟨hOk, hPrev⟩
        refine ⟨hOk, ?_⟩
        intro k hk hvk hklt b hb
        by_cases hEqK : k = vv.val
        · subst hEqK
          rw [← hpEq] at hb
          exact hPNonCtrl b (by simpa [alloc.vec.Vec.deref] using hb)
        · exact hPrev k hk hvk (by scalar_tac) b hb
    · simp only [hLt, ↓reduceIte] at hBody
      have hEq := ok_inj hBody; subst hEq
      intro hCur
      rcases hInv hCur with ⟨hOk, hAll⟩
      exact ⟨hOk, fun k hk hvk => hAll k hk hvk (by scalar_tac)⟩
  · exact ⟨hv, fun h => ⟨h, fun k _ h1 h2 => by scalar_tac⟩⟩

private theorem append_reference_path_preserves_non_control
    (out out' : alloc.vec.Vec Std.U8) (path : Slice Std.U8)
    (hOut : ∀ b ∈ out.val, isNonAsciiControl b)
    (hPath : ∀ b ∈ path.val, isNonAsciiControl b)
    (h : artifact.append_reference_path out path = ok out') :
    ∀ b ∈ out'.val, isNonAsciiControl b := by
  unfold artifact.append_reference_path at h
  rcases bind_eq_ok h with ⟨out1, hPushSp, hRest⟩
  have hOut1 : ∀ b ∈ out1.val, isNonAsciiControl b := by
    intro b hb
    rw [vec_push_eq_ok hPushSp, List.mem_append] at hb
    rcases hb with hbOld | hbNew
    · exact hOut b hbOld
    · simp only [List.mem_singleton] at hbNew; subst hbNew; exact ⟨by decide, by decide⟩
  rcases bind_eq_ok hRest with ⟨needQ, _, hIf⟩
  cases needQ
  · simp only [Bool.false_eq_true, ↓reduceIte] at hIf
    have hLoop1 :
        ∀ res, artifact.append_reference_path_loop1 out1 path 0#usize = ok res →
          ∀ b ∈ res.val, isNonAsciiControl b := by
      unfold artifact.append_reference_path_loop1
      apply loop_ok_decr_nat
        (measure := fun s => path.length - s.2.val)
        (inv := fun s => s.2.val ≤ path.length ∧ ∀ b ∈ s.1.val, isNonAsciiControl b)
      · intro ⟨curOut, j⟩ ⟨hLe, hCur⟩ r hBody
        dsimp only at hLe hCur
        unfold artifact.append_reference_path_loop1.body at hBody
        by_cases hLt : j < Slice.len path
        · simp only [hLt, ↓reduceIte] at hBody
          rcases bind_eq_ok hBody with ⟨b0, hb0, hR1⟩
          rcases slice_index_eq_ok hb0 with ⟨hj, hb0Eq⟩
          rcases bind_eq_ok hR1 with ⟨curOut1, hP1, hR2⟩
          rcases bind_eq_ok hR2 with ⟨j1, hj1, hDone⟩
          have hj1Val : j1.val = j.val + 1 := by
            have hS : j + 1#usize ⦃ v => v.val = j.val + 1 ⦄ := by step*
            rw [hj1, WP.spec_ok] at hS; exact hS
          have hEq := ok_inj hDone; subst hEq
          refine ⟨⟨by scalar_tac, ?_⟩, by scalar_tac⟩
          intro b hb
          rw [vec_push_eq_ok hP1, List.mem_append] at hb
          rcases hb with hbOld | hbNew
          · exact hCur b hbOld
          · simp only [List.mem_singleton] at hbNew
            subst hbNew; rw [hb0Eq]; exact hPath _ (List.getElem_mem hj)
        · simp only [hLt, ↓reduceIte] at hBody
          have hEq := ok_inj hBody; subst hEq
          exact hCur
      · exact ⟨by scalar_tac, hOut1⟩
    exact hLoop1 out' hIf
  · simp only [↓reduceIte] at hIf
    rcases bind_eq_ok hIf with ⟨out2, hPushQ1, hR1⟩
    have hOut2 : ∀ b ∈ out2.val, isNonAsciiControl b := by
      intro b hb
      rw [vec_push_eq_ok hPushQ1, List.mem_append] at hb
      rcases hb with hbOld | hbNew
      · exact hOut1 b hbOld
      · simp only [List.mem_singleton] at hbNew; subst hbNew; exact ⟨by decide, by decide⟩
    rcases bind_eq_ok hR1 with ⟨out3, hLoop0Eq, hPushQ2⟩
    have hLoop0 :
        ∀ res, artifact.append_reference_path_loop0 out2 path 0#usize = ok res →
          ∀ b ∈ res.val, isNonAsciiControl b := by
      unfold artifact.append_reference_path_loop0
      apply loop_ok_decr_nat
        (measure := fun s => path.length - s.2.val)
        (inv := fun s => s.2.val ≤ path.length ∧ ∀ b ∈ s.1.val, isNonAsciiControl b)
      · intro ⟨curOut, j⟩ ⟨hLe, hCur⟩ r hBody
        dsimp only at hLe hCur
        unfold artifact.append_reference_path_loop0.body at hBody
        by_cases hLt : j < Slice.len path
        · simp only [hLt, ↓reduceIte] at hBody
          rcases bind_eq_ok hBody with ⟨b0, hb0, hR2⟩
          rcases slice_index_eq_ok hb0 with ⟨hj, hb0Eq⟩
          rcases bind_eq_ok hR2 with ⟨curOut1, hEsc, hR3⟩
          have hCur1 : ∀ b ∈ curOut1.val, isNonAsciiControl b := by
            split_ifs at hEsc
            · intro b hb
              rw [vec_push_eq_ok hEsc, List.mem_append] at hb
              rcases hb with hbOld | hbNew
              · exact hCur b hbOld
              · simp only [List.mem_singleton] at hbNew; subst hbNew; exact ⟨by decide, by decide⟩
            · intro b hb
              rw [vec_push_eq_ok hEsc, List.mem_append] at hb
              rcases hb with hbOld | hbNew
              · exact hCur b hbOld
              · simp only [List.mem_singleton] at hbNew; subst hbNew; exact ⟨by decide, by decide⟩
            · have hEq := ok_inj hEsc; subst hEq; exact hCur
          rcases bind_eq_ok hR3 with ⟨curOut2, hP2, hR4⟩
          rcases bind_eq_ok hR4 with ⟨j1, hj1, hDone⟩
          have hj1Val : j1.val = j.val + 1 := by
            have hS : j + 1#usize ⦃ v => v.val = j.val + 1 ⦄ := by step*
            rw [hj1, WP.spec_ok] at hS; exact hS
          have hEq := ok_inj hDone; subst hEq
          refine ⟨⟨by scalar_tac, ?_⟩, by scalar_tac⟩
          intro b hb
          rw [vec_push_eq_ok hP2, List.mem_append] at hb
          rcases hb with hbOld | hbNew
          · exact hCur1 b hbOld
          · simp only [List.mem_singleton] at hbNew
            subst hbNew; rw [hb0Eq]; exact hPath _ (List.getElem_mem hj)
        · simp only [hLt, ↓reduceIte] at hBody
          have hEq := ok_inj hBody; subst hEq
          exact hCur
      · exact ⟨by scalar_tac, hOut2⟩
    have hOut3 := hLoop0 out3 hLoop0Eq
    intro b hb
    rw [vec_push_eq_ok hPushQ2, List.mem_append] at hb
    rcases hb with hbOld | hbNew
    · exact hOut3 b hbOld
    · simp only [List.mem_singleton] at hbNew; subst hbNew; exact ⟨by decide, by decide⟩

private def refLinePrefix : Array Std.U8 37#usize :=
  Array.make 37#usize [
    65#u8, 112#u8, 112#u8, 83#u8, 104#u8, 111#u8, 116#u8, 115#u8, 32#u8,
    108#u8, 111#u8, 99#u8, 97#u8, 108#u8, 32#u8, 102#u8, 105#u8, 108#u8,
    101#u8, 115#u8, 32#u8, 40#u8, 117#u8, 110#u8, 116#u8, 114#u8, 117#u8,
    115#u8, 116#u8, 101#u8, 100#u8, 32#u8, 100#u8, 97#u8, 116#u8, 97#u8,
    41#u8
  ]

private theorem refLinePrefix_non_control :
    ∀ b ∈ refLinePrefix.val, isNonAsciiControl b := by
  unfold refLinePrefix isNonAsciiControl
  decide

/-- Every byte in the formatted plain-text reference line is a non-control byte
    (`≥ 0x20` and `≠ 0x7F`), ruling out CR/LF/NUL/ESC/DEL injection into
    terminal and GUI composers. -/
theorem format_reference_line_no_ascii_controls
    (paths : Slice (alloc.vec.Vec Std.U8)) (out : alloc.vec.Vec Std.U8)
    (h : artifact.format_reference_line paths = ok (core.result.Result.Ok out)) :
    ∀ b ∈ out.val, 32 ≤ b.val ∧ b.val ≠ 127 := by
  unfold artifact.format_reference_line at h
  rcases bind_eq_ok h with ⟨allValid, hValidEq, hIf⟩
  cases allValid
  · simp only [Bool.false_eq_true, ↓reduceIte] at hIf
    have hErr := ok_inj hIf; cases hErr
  · simp only [↓reduceIte] at hIf
    have hAllValid : ∀ (k : Nat) (hk : k < paths.length), ∀ b ∈ (paths.val[k]'hk).val, isNonAsciiControl b := by
      have hSpec := format_reference_line_loop0_ok paths true 0#usize (by scalar_tac) true hValidEq rfl
      exact fun k hk => hSpec.2 k hk (by scalar_tac)
    rcases bind_eq_ok hIf with ⟨prefOut, hLoop1, hR1⟩
    have hPrefOut : ∀ b ∈ prefOut.val, isNonAsciiControl b := by
      have hLoop1Gen :
          ∀ res, artifact.format_reference_line_loop1 refLinePrefix (alloc.vec.Vec.new Std.U8) 0#usize = ok res →
            ∀ b ∈ res.val, isNonAsciiControl b := by
        unfold artifact.format_reference_line_loop1
        apply loop_ok_decr_nat
          (measure := fun s => 37 - s.2.val)
          (inv := fun s => s.2.val ≤ 37 ∧ ∀ b ∈ s.1.val, isNonAsciiControl b)
        · intro ⟨curOut, k⟩ ⟨hLe, hCur⟩ r hBody
          dsimp only at hLe hCur
          unfold artifact.format_reference_line_loop1.body at hBody
          simp only [lift, Std.bind_ok] at hBody
          have hPLen : (Array.to_slice refLinePrefix).len = 37#usize := by decide
          rw [hPLen] at hBody
          by_cases hLt : k < 37#usize
          · simp only [hLt, ↓reduceIte] at hBody
            rcases bind_eq_ok hBody with ⟨b0, hb0, hR2⟩
            have hb0Mem : b0 ∈ refLinePrefix.val := by
              have hS : Array.index_usize refLinePrefix k ⦃ x => x = refLinePrefix.val[k.val]'(by scalar_tac) ⦄ := by
                step as ⟨ x, hx ⟩
                exact hx
              rw [hb0, WP.spec_ok] at hS
              rw [hS]; exact List.getElem_mem (by scalar_tac)
            rcases bind_eq_ok hR2 with ⟨curOut1, hPush, hR3⟩
            rcases bind_eq_ok hR3 with ⟨k1, hk1, hDone⟩
            have hk1Val : k1.val = k.val + 1 := by
              have hS : k + 1#usize ⦃ v => v.val = k.val + 1 ⦄ := by step*
              rw [hk1, WP.spec_ok] at hS; exact hS
            have hEq := ok_inj hDone; subst hEq
            refine ⟨⟨by scalar_tac, ?_⟩, by scalar_tac⟩
            intro b hb
            rw [vec_push_eq_ok hPush, List.mem_append] at hb
            rcases hb with hbOld | hbNew
            · exact hCur b hbOld
            · simp only [List.mem_singleton] at hbNew
              subst hbNew; exact refLinePrefix_non_control b hb0Mem
          · simp only [hLt, ↓reduceIte] at hBody
            have hEq := ok_inj hBody; subst hEq
            exact hCur
        · exact ⟨by scalar_tac, fun b hb => by simp [alloc.vec.Vec.new] at hb⟩
      exact hLoop1Gen prefOut hLoop1
    rcases bind_eq_ok hR1 with ⟨out1, hLoop2, hRet⟩
    have hOkEq := ok_inj hRet
    injection hOkEq with hOutEq
    subst hOutEq
    have hLoop2Gen :
        ∀ res, artifact.format_reference_line_loop2 paths prefOut 0#usize = ok res →
          ∀ b ∈ res.val, isNonAsciiControl b := by
      unfold artifact.format_reference_line_loop2
      apply loop_ok_decr_nat
        (measure := fun s => paths.length - s.2.val)
        (inv := fun s => s.2.val ≤ paths.length ∧ ∀ b ∈ s.1.val, isNonAsciiControl b)
      · intro ⟨curOut, p⟩ ⟨hLe, hCur⟩ r hBody
        dsimp only at hLe hCur
        unfold artifact.format_reference_line_loop2.body at hBody
        by_cases hLt : p < Slice.len paths
        · simp only [hLt, ↓reduceIte] at hBody
          rcases bind_eq_ok hBody with ⟨v, hv, hR2⟩
          rcases slice_index_eq_ok hv with ⟨hp, hvEq⟩
          subst hvEq
          rcases bind_eq_ok hR2 with ⟨curOut1, hApp, hR3⟩
          have hCur1 := append_reference_path_preserves_non_control curOut curOut1
            (alloc.vec.Vec.deref (paths.val[p.val]'hp)) hCur
            (by simpa [alloc.vec.Vec.deref] using hAllValid p.val hp) hApp
          rcases bind_eq_ok hR3 with ⟨p1, hp1, hDone⟩
          have hp1Val : p1.val = p.val + 1 := by
            have hS : p + 1#usize ⦃ v => v.val = p.val + 1 ⦄ := by step*
            rw [hp1, WP.spec_ok] at hS; exact hS
          have hEq := ok_inj hDone; subst hEq
          exact ⟨⟨by scalar_tac, hCur1⟩, by scalar_tac⟩
        · simp only [hLt, ↓reduceIte] at hBody
          have hEq := ok_inj hBody; subst hEq
          exact hCur
      · exact ⟨by scalar_tac, hPrefOut⟩
    exact hLoop2Gen out1 hLoop2

end AppshotsProofs.Artifact
