import AppshotsCore

open Aeneas Aeneas.Std Result
open appshots_core

namespace AppshotsProofs.Noninterference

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

/-- Helper: any Aeneas `Result` satisfying `WP.spec` equals `ok v` for some `v`
    satisfying the postcondition. -/
private theorem spec_to_ok {α : Type} {m : Result α} {P : α → Prop}
    (h : m ⦃ x => P x ⦄) : ∃ v, m = ok v ∧ P v := by
  cases m with
  | ret v => exact ⟨v, rfl, by simpa [WP.spec_ok] using h⟩
  | vis e k => exact absurd h (by simp [WP.spec_vis])
  | div => exact absurd h (by simp [WP.spec_div])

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

/-- A protected window (e.g. a password manager, keychain prompt, or secure
    input sheet) unconditionally yields `none` — zero context markdown bytes
    are ever produced. -/
theorem window_protected_returns_none
    (snap : context.AxSnapshot)
    (h : snap.window_protected = true) :
    context.sanitize_and_render snap = ok none := by
  unfold context.sanitize_and_render
  simp [h]

/-- `node_is_protected` always terminates cleanly without panic or divergence
    (even on cyclic parent pointers, because fuel strictly bounds traversal). -/
theorem node_is_protected_total (nodes : Slice context.AxNode) (idx : Std.Usize) :
    context.node_is_protected nodes idx ⦃ _ => True ⦄ := by
  unfold context.node_is_protected
  by_cases hGe : idx ≥ Slice.len nodes
  · simp [hGe, WP.spec_ok]
  · simp only [hGe, ↓reduceIte]
    unfold context.node_is_protected_loop
    apply loop.spec_decr_nat
      (measure := fun s => 2 * s.2.1.val + (if s.2.2.2 then 0 else 1))
      (inv := fun s => s.1.val < nodes.length)
    · intro ⟨cur, fuel, res, d⟩ hCur
      dsimp only at hCur
      unfold context.node_is_protected_loop.body
      by_cases hFuel : fuel > 0#usize
      · simp only [hFuel, ↓reduceIte]
        cases d
        · simp only [Bool.false_eq_true, ↓reduceIte]
          step as ⟨ node, _ ⟩
          cases node.protected
          · simp only [Bool.false_eq_true, ↓reduceIte]
            cases node.masked
            · simp only [Bool.false_eq_true, ↓reduceIte]
              cases node.parent with
              | none =>
                simp only [WP.spec_ok]
                exact ⟨hCur, by scalar_tac⟩
              | some p =>
                by_cases hPLt : p < Slice.len nodes
                · simp only [hPLt, ↓reduceIte]
                  step as ⟨ fuel1, hF1 ⟩
                  exact ⟨by scalar_tac, by scalar_tac⟩
                · simp only [hPLt, ↓reduceIte, WP.spec_ok]
                  exact ⟨hCur, by scalar_tac⟩
            · simp only [↓reduceIte, WP.spec_ok]
              exact ⟨hCur, by scalar_tac⟩
          · simp only [↓reduceIte, WP.spec_ok]
            exact ⟨hCur, by scalar_tac⟩
        · simp only [↓reduceIte, WP.spec_ok]
      · simp only [hFuel, ↓reduceIte, WP.spec_ok]
    · scalar_tac

/-- Equivalence of the protection/tree-structure metadata of two Accessibility
    nodes (`parent`, `protected`, `masked`). Secret text fields (`role`, `label`)
    are unconstrained. -/
def NodeProtectionEquiv (n₁ n₂ : context.AxNode) : Prop :=
  n₁.parent = n₂.parent ∧ n₁.protected = n₂.protected ∧ n₁.masked = n₂.masked

/-- Protection classification depends ONLY on tree topology (`parent`) and
    protection flags (`protected`, `masked`), never on node labels or roles. -/
theorem node_is_protected_congruence
    (nodes₁ nodes₂ : Slice context.AxNode)
    (hLen : nodes₁.length = nodes₂.length)
    (hProt : ∀ (i : Nat) (h₁ : i < nodes₁.length) (h₂ : i < nodes₂.length),
      NodeProtectionEquiv (nodes₁.val[i]'h₁) (nodes₂.val[i]'h₂))
    (idx : Std.Usize) :
    context.node_is_protected nodes₁ idx = context.node_is_protected nodes₂ idx := by
  unfold context.node_is_protected
  have hLenU : Slice.len nodes₁ = Slice.len nodes₂ := by
    apply UScalar.eq_of_val_eq
    simpa [Slice.len] using hLen
  dsimp only
  rw [hLenU]
  by_cases hGe : idx ≥ Slice.len nodes₂
  · simp [hGe]
  · simp only [hGe, ↓reduceIte]
    unfold context.node_is_protected_loop
    congr 1
    funext ⟨cur, fuel, res, d⟩
    unfold context.node_is_protected_loop.body
    by_cases hFuel : fuel > 0#usize
    · simp only [hFuel, ↓reduceIte]
      cases d
      · simp only [Bool.false_eq_true, ↓reduceIte]
        by_cases hCur : cur.val < nodes₁.length
        · have hCur2 : cur.val < nodes₂.length := hLen ▸ hCur
          have hIdx1 : Slice.index_usize nodes₁ cur = ok (nodes₁.val[cur.val]'hCur) := by
            rcases spec_to_ok (show Slice.index_usize nodes₁ cur ⦃ x => x = nodes₁.val[cur.val]'hCur ⦄ by
              step as ⟨ x, hx ⟩; exact hx) with ⟨v, hv, hEq⟩
            rw [hv, hEq]
          have hIdx2 : Slice.index_usize nodes₂ cur = ok (nodes₂.val[cur.val]'hCur2) := by
            rcases spec_to_ok (show Slice.index_usize nodes₂ cur ⦃ x => x = nodes₂.val[cur.val]'hCur2 ⦄ by
              step as ⟨ x, hx ⟩; exact hx) with ⟨v, hv, hEq⟩
            rw [hv, hEq]
          rw [hIdx1, hIdx2, Std.bind_ok, Std.bind_ok]
          rcases hProt cur.val hCur hCur2 with ⟨hPar, hP, hM⟩
          rw [hP, hM, hPar, hLenU]
        · have hCur2 : ¬ cur.val < nodes₂.length := hLen ▸ hCur
          have hFail1 : Slice.index_usize nodes₁ cur = fail Error.arrayOutOfBounds := by
            unfold Slice.index_usize; simp [hCur]
          have hFail2 : Slice.index_usize nodes₂ cur = fail Error.arrayOutOfBounds := by
            unfold Slice.index_usize; simp [hCur2]
          rw [hFail1, hFail2, hLenU]
      · simp only [↓reduceIte]
    · simp only [hFuel, ↓reduceIte]

/-- Any directly protected or masked node is classified as protected. -/
theorem node_is_protected_self_true
    (nodes : Slice context.AxNode) (idx : Std.Usize)
    (hi : idx.val < nodes.length)
    (hSecret : (nodes.val[idx.val]'hi).protected = true ∨ (nodes.val[idx.val]'hi).masked = true) :
    context.node_is_protected nodes idx = ok true := by
  unfold context.node_is_protected
  have hNotGe : ¬ idx ≥ Slice.len nodes := by scalar_tac
  simp only [hNotGe, ↓reduceIte]
  unfold context.node_is_protected_loop
  rw [loop]
  dsimp only
  unfold context.node_is_protected_loop.body
  have hFuel : Slice.len nodes > 0#usize := by scalar_tac
  simp only [hFuel, ↓reduceIte, Bool.false_eq_true]
  have hIdx : Slice.index_usize nodes idx = ok (nodes.val[idx.val]'hi) := by
    rcases spec_to_ok (show Slice.index_usize nodes idx ⦃ x => x = nodes.val[idx.val]'hi ⦄ by
      step as ⟨ x, hx ⟩; exact hx) with ⟨v, hv, hEq⟩
    rw [hv, hEq]
  rw [hIdx, Std.bind_ok]
  rcases hSecret with hP | hM
  · simp only [hP, ↓reduceIte, Std.bind_ok]
    rw [loop]
    simp only [hFuel, ↓reduceIte, Std.bind_ok]
  · cases hP : (nodes.val[idx.val]'hi).protected
    · simp only [Bool.false_eq_true, ↓reduceIte, hM, Std.bind_ok]
      rw [loop]
      simp only [hFuel, ↓reduceIte, Std.bind_ok]
    · simp only [↓reduceIte, Std.bind_ok]
      rw [loop]
      simp only [hFuel, ↓reduceIte, Std.bind_ok]

/-- Low-equivalence (`PublicAgree`) between two Accessibility snapshots:
    they agree on all public metadata, protection topology, public focus state
    (when `focus_protected = false`), and every non-protected node; secret
    nodes (protected, masked, or descended from a protected/masked ancestor)
    and protected focus/selection/focused-text payloads may differ arbitrarily. -/
def PublicAgree (s₁ s₂ : context.AxSnapshot) : Prop :=
  s₁.app = s₂.app ∧
  s₁.bundle = s₂.bundle ∧
  s₁.title = s₂.title ∧
  s₁.document = s₂.document ∧
  s₁.window_protected = s₂.window_protected ∧
  s₁.focus_protected = s₂.focus_protected ∧
  (s₁.focus_protected = false →
    s₁.focus = s₂.focus ∧ s₁.selections = s₂.selections ∧ s₁.focused_text = s₂.focused_text) ∧
  s₁.initially_truncated = s₂.initially_truncated ∧
  s₁.nodes.length = s₂.nodes.length ∧
  (∀ (i : Nat) (h₁ : i < s₁.nodes.length) (h₂ : i < s₂.nodes.length),
    NodeProtectionEquiv (s₁.nodes.val[i]'h₁) (s₂.nodes.val[i]'h₂)) ∧
  (∀ (i : Std.Usize) (h₁ : i.val < s₁.nodes.length) (h₂ : i.val < s₂.nodes.length),
    context.node_is_protected (alloc.vec.Vec.deref s₁.nodes) i = ok false →
    s₁.nodes.val[i.val]'h₁ = s₂.nodes.val[i.val]'h₂)

/-- Node-collection noninterference: varying secret/protected/masked nodes
    (and their descendants) has zero effect on `collect_public_nodes`. -/
theorem collect_public_nodes_noninterference
    (nodes₁ nodes₂ : Slice context.AxNode) (limit : Std.Usize)
    (hLen : nodes₁.length = nodes₂.length)
    (hProt : ∀ (i : Nat) (h₁ : i < nodes₁.length) (h₂ : i < nodes₂.length),
      NodeProtectionEquiv (nodes₁.val[i]'h₁) (nodes₂.val[i]'h₂))
    (hPub : ∀ (i : Std.Usize) (h₁ : i.val < nodes₁.length) (h₂ : i.val < nodes₂.length),
      context.node_is_protected nodes₁ i = ok false →
      nodes₁.val[i.val]'h₁ = nodes₂.val[i.val]'h₂) :
    context.collect_public_nodes nodes₁ limit = context.collect_public_nodes nodes₂ limit := by
  unfold context.collect_public_nodes context.collect_public_nodes_loop
  congr 1
  funext ⟨vis, ctrls, hasT, idx⟩
  unfold context.collect_public_nodes_loop.body
  by_cases hLt : idx < limit
  · simp only [hLt, ↓reduceIte]
    have hNodeProtEq := node_is_protected_congruence nodes₁ nodes₂ hLen hProt idx
    rcases spec_to_ok (node_is_protected_total nodes₁ idx) with ⟨b, hbEq, _⟩
    rw [← hNodeProtEq, hbEq, Std.bind_ok, Std.bind_ok]
    cases b
    · simp only [Bool.false_eq_true, ↓reduceIte]
      by_cases hIn : idx.val < nodes₁.length
      · have hIn2 : idx.val < nodes₂.length := hLen ▸ hIn
        have hNodeEq : nodes₁.val[idx.val]'hIn = nodes₂.val[idx.val]'hIn2 :=
          hPub idx hIn hIn2 hbEq
        have hIdx1 : Slice.index_usize nodes₁ idx = ok (nodes₁.val[idx.val]'hIn) := by
          rcases spec_to_ok (show Slice.index_usize nodes₁ idx ⦃ x => x = nodes₁.val[idx.val]'hIn ⦄ by
            step as ⟨ x, hx ⟩; exact hx) with ⟨v, hv, hEq⟩
          rw [hv, hEq]
        have hIdx2 : Slice.index_usize nodes₂ idx = ok (nodes₂.val[idx.val]'hIn2) := by
          rcases spec_to_ok (show Slice.index_usize nodes₂ idx ⦃ x => x = nodes₂.val[idx.val]'hIn2 ⦄ by
            step as ⟨ x, hx ⟩; exact hx) with ⟨v, hv, hEq⟩
          rw [hv, hEq]
        rw [hIdx1, hIdx2, hNodeEq]
      · have hIn2 : ¬ idx.val < nodes₂.length := hLen ▸ hIn
        have hFail1 : Slice.index_usize nodes₁ idx = fail Error.arrayOutOfBounds := by
          unfold Slice.index_usize; simp [hIn]
        have hFail2 : Slice.index_usize nodes₂ idx = fail Error.arrayOutOfBounds := by
          unfold Slice.index_usize; simp [hIn2]
        rw [hFail1, hFail2]
    · simp only [↓reduceIte]
  · simp only [hLt, ↓reduceIte]

/-- End-to-end noninterference theorem for `context.sanitize_and_render`:
    two Accessibility snapshots that agree on public content produce the
    EXACT same output (byte-for-byte identical `Result`), regardless of any
    changes to:
    - protected, masked, or protected-descendant AX nodes; or
    - `focus`, `selections`, and `focused_text` when `focus_protected = true`. -/
theorem sanitize_and_render_noninterference
    (s₁ s₂ : context.AxSnapshot)
    (hAgree : PublicAgree s₁ s₂) :
    context.sanitize_and_render s₁ = context.sanitize_and_render s₂ := by
  rcases hAgree with ⟨hApp, hBundle, hTitle, hDoc, hWinProt, hFocProt, hFocPub,
    hInitTrunc, hNodesLen, hProt, hPub⟩
  have hHasSel : context.has_public_selection s₁ = context.has_public_selection s₂ := by
    unfold context.has_public_selection
    rw [← hFocProt]
    cases hFP : s₁.focus_protected
    · simp only [Bool.false_eq_true, ↓reduceIte]
      rw [(hFocPub hFP).2.1]
    · simp only [↓reduceIte]
  have hHasFoc : context.has_public_focused_text s₁ = context.has_public_focused_text s₂ := by
    unfold context.has_public_focused_text
    rw [← hFocProt]
    cases hFP : s₁.focus_protected
    · simp only [Bool.false_eq_true, ↓reduceIte]
      rw [(hFocPub hFP).2.2]
    · simp only [↓reduceIte]
  have hAppendFocus : ∀ out tr,
      context.append_focus_sections out s₁ tr = context.append_focus_sections out s₂ tr := by
    intro out tr
    unfold context.append_focus_sections
    rw [← hFocProt]
    cases hFP : s₁.focus_protected
    · simp only [Bool.false_eq_true, ↓reduceIte]
      rcases hFocPub hFP with ⟨hF, hSel, hFt⟩
      rw [hF, hSel, hFt]
    · simp only [↓reduceIte]
  have hCollect : ∀ lim,
      context.collect_public_nodes (alloc.vec.Vec.deref s₁.nodes) lim =
      context.collect_public_nodes (alloc.vec.Vec.deref s₂.nodes) lim := by
    intro lim
    exact collect_public_nodes_noninterference
      (alloc.vec.Vec.deref s₁.nodes) (alloc.vec.Vec.deref s₂.nodes) lim
      (by simpa [alloc.vec.Vec.deref] using hNodesLen)
      (fun i h₁ h₂ => by
        simpa [alloc.vec.Vec.deref] using
          hProt i (by simpa [alloc.vec.Vec.deref] using h₁) (by simpa [alloc.vec.Vec.deref] using h₂))
      (fun i h₁ h₂ hNP => by
        simpa [alloc.vec.Vec.deref] using
          hPub i (by simpa [alloc.vec.Vec.deref] using h₁) (by simpa [alloc.vec.Vec.deref] using h₂) hNP)
  have hNodesLenU : alloc.vec.Vec.len s₁.nodes = alloc.vec.Vec.len s₂.nodes := by
    apply UScalar.eq_of_val_eq
    simpa [alloc.vec.Vec.len] using hNodesLen
  unfold context.sanitize_and_render
  rw [hWinProt, hNodesLenU, hInitTrunc, hHasSel, hHasFoc, hApp, hBundle, hTitle, hDoc]
  simp only [hCollect, hAppendFocus]

/-- `floor_utf8_boundary` always returns an index `≤ limit` and `≤ bytes.length`. -/
private theorem floor_utf8_boundary_spec (bytes : Slice Std.U8) (limit : Std.Usize) :
    context.floor_utf8_boundary bytes limit ⦃ cut =>
      cut.val ≤ limit.val ∧ cut.val ≤ bytes.length ⦄ := by
  unfold context.floor_utf8_boundary
  have hInit :
      (if limit < Slice.len bytes then ok limit else ok (Slice.len bytes)) ⦃ e =>
        e.val ≤ limit.val ∧ e.val ≤ bytes.length ⦄ := by
    split_ifs <;> simp only [WP.spec_ok] <;> exact ⟨by scalar_tac, by scalar_tac⟩
  step with hInit as ⟨ e, he1, he2 ⟩
  unfold context.floor_utf8_boundary_loop
  apply loop.spec_decr_nat
    (measure := fun s => s.val)
    (inv := fun s => s.val ≤ limit.val ∧ s.val ≤ bytes.length)
  · intro cur ⟨h1, h2⟩
    unfold context.floor_utf8_boundary_loop.body
    by_cases hPos : cur > 0#usize
    · simp only [hPos, ↓reduceIte]
      by_cases hLt : cur < Slice.len bytes
      · simp only [hLt, ↓reduceIte]
        step as ⟨ b, _ ⟩
        simp only [lift, Std.bind_ok]
        split_ifs
        · step as ⟨ cur1, _ ⟩
          exact ⟨by scalar_tac, by scalar_tac, by scalar_tac⟩
        · simp only [WP.spec_ok]
          exact ⟨h1, h2⟩
      · simp only [hLt, ↓reduceIte, WP.spec_ok]
        exact ⟨h1, h2⟩
    · simp only [hPos, ↓reduceIte, WP.spec_ok]
      exact ⟨h1, h2⟩
  · exact ⟨he1, he2⟩

/-- `trim_to_len` outputs at most `limit` bytes. -/
private theorem trim_to_len_length_le
    (bytes : Slice Std.U8) (limit : Std.Usize) (out : alloc.vec.Vec Std.U8)
    (h : context.trim_to_len bytes limit = ok out) :
    out.length ≤ limit.val := by
  unfold context.trim_to_len at h
  rcases bind_eq_ok h with ⟨cut, hCut, hLoop⟩
  have hCutSpec := floor_utf8_boundary_spec bytes limit
  rw [hCut, WP.spec_ok] at hCutSpec
  have hLoopSpec :
      ∀ res, context.trim_to_len_loop bytes cut (alloc.vec.Vec.new Std.U8) 0#usize = ok res →
        res.length = cut.val := by
    unfold context.trim_to_len_loop
    apply loop_ok_decr_nat
      (measure := fun s => cut.val - s.2.val)
      (inv := fun s => s.2.val ≤ cut.val ∧ s.1.length = s.2.val)
    · intro ⟨acc, idx⟩ ⟨hLe, hEqLen⟩ r hBody
      dsimp only at hLe hEqLen
      unfold context.trim_to_len_loop.body at hBody
      by_cases hLt : idx < cut
      · simp only [hLt, ↓reduceIte] at hBody
        rcases bind_eq_ok hBody with ⟨b, _, hR1⟩
        rcases bind_eq_ok hR1 with ⟨acc1, hPush, hR2⟩
        rcases bind_eq_ok hR2 with ⟨idx1, hIdx1, hDone⟩
        have hIdx1Val : idx1.val = idx.val + 1 := by
          have hS : idx + 1#usize ⦃ v => v.val = idx.val + 1 ⦄ := by step*
          rw [hIdx1, WP.spec_ok] at hS; exact hS
        have hPushVal := vec_push_eq_ok hPush
        have hEq := ok_inj hDone; subst hEq
        refine ⟨⟨by scalar_tac, ?_⟩, by scalar_tac⟩
        dsimp only
        have hLen1 : acc1.length = acc1.val.length := rfl
        rw [hLen1, hPushVal, List.length_append, List.length_singleton]
        have hLen0 : acc.length = acc.val.length := rfl
        omega
      · simp only [hLt, ↓reduceIte] at hBody
        have hEq := ok_inj hBody; subst hEq
        scalar_tac
    · exact ⟨by scalar_tac, by simp [alloc.vec.Vec.new]⟩
  have hOutLen := hLoopSpec out hLoop
  omega

/-- `push_bytes` appends exactly `src.length` bytes to `out`. -/
private theorem push_bytes_length_eq
    (out out' : alloc.vec.Vec Std.U8) (src : Slice Std.U8)
    (h : context.push_bytes out src = ok out') :
    out'.length = out.length + src.length := by
  have hLoopSpec :
      ∀ res, context.push_bytes_loop out src 0#usize = ok res →
        res.length = out.length + src.length := by
    unfold context.push_bytes_loop
    apply loop_ok_decr_nat
      (measure := fun s => src.length - s.2.val)
      (inv := fun s => s.2.val ≤ src.length ∧ s.1.length = out.length + s.2.val)
    · intro ⟨acc, idx⟩ ⟨hLe, hEqLen⟩ r hBody
      dsimp only at hLe hEqLen
      unfold context.push_bytes_loop.body at hBody
      by_cases hLt : idx < Slice.len src
      · simp only [hLt, ↓reduceIte] at hBody
        rcases bind_eq_ok hBody with ⟨b, _, hR1⟩
        rcases bind_eq_ok hR1 with ⟨acc1, hPush, hR2⟩
        rcases bind_eq_ok hR2 with ⟨idx1, hIdx1, hDone⟩
        have hIdx1Val : idx1.val = idx.val + 1 := by
          have hS : idx + 1#usize ⦃ v => v.val = idx.val + 1 ⦄ := by step*
          rw [hIdx1, WP.spec_ok] at hS; exact hS
        have hPushVal := vec_push_eq_ok hPush
        have hEq := ok_inj hDone; subst hEq
        refine ⟨⟨by scalar_tac, ?_⟩, by scalar_tac⟩
        dsimp only
        have hLen1 : acc1.length = acc1.val.length := rfl
        rw [hLen1, hPushVal, List.length_append, List.length_singleton]
        have hLen0 : acc.length = acc.val.length := rfl
        omega
      · simp only [hLt, ↓reduceIte] at hBody
        have hEq := ok_inj hBody; subst hEq
        scalar_tac
    · exact ⟨by scalar_tac, by scalar_tac⟩
  exact hLoopSpec out' h

/-- Hard size bound on `context.finalize_markdown`: output never exceeds
    48 KiB (`49,152` bytes), even after appending the truncation notice. -/
theorem finalize_markdown_bounded
    (out res : alloc.vec.Vec Std.U8) (truncated : Bool)
    (h : context.finalize_markdown out truncated = ok res) :
    res.length ≤ 48 * 1024 := by
  unfold context.finalize_markdown at h
  have hNoticeLen : context.TRUNCATION_NOTICE.length = 36 := by
    simp [context.TRUNCATION_NOTICE]
  have hMaxMd : context.MAX_MARKDOWN_BYTES = ok 49152#usize := by
    unfold context.MAX_MARKDOWN_BYTES
    rcases spec_to_ok (show 48#usize * 1024#usize ⦃ v => v.val = 49152 ⦄ by step*) with ⟨v, hv, hvVal⟩
    have hvEq : v = 49152#usize := by scalar_tac
    rw [hv, hvEq]
  rw [hMaxMd, Std.bind_ok] at h
  rcases bind_eq_ok h with ⟨max_body, hSub, hRest⟩
  have hMaxBodyVal : max_body.val = 49152 - 36 := by
    have hSubSpec : 49152#usize - Slice.len context.TRUNCATION_NOTICE ⦃ v => v.val = 49152 - 36 ⦄ := by
      step as ⟨ v, hv ⟩
      scalar_tac
    rw [hSub, WP.spec_ok] at hSubSpec
    exact hSubSpec
  by_cases hGt : alloc.vec.Vec.len out > max_body
  · simp only [hGt, ↓reduceIte] at hRest
    rcases bind_eq_ok hRest with ⟨out1, hTrim, hPush⟩
    have hTrimLe := trim_to_len_length_le (alloc.vec.Vec.deref out) max_body out1 hTrim
    have hPushLen := push_bytes_length_eq out1 res context.TRUNCATION_NOTICE hPush
    omega
  · simp only [hGt, ↓reduceIte] at hRest
    cases truncated
    · simp only [Bool.false_eq_true, ↓reduceIte] at hRest
      have hEq := ok_inj hRest; subst hEq
      have hOutLe : out.length ≤ max_body.val := by scalar_tac
      omega
    · simp only [↓reduceIte] at hRest
      have hPushLen := push_bytes_length_eq out res context.TRUNCATION_NOTICE hRest
      have hOutLe : out.length ≤ max_body.val := by scalar_tac
      omega

/-- End-to-end size bound on `context.sanitize_and_render`: whenever context
    Markdown is emitted, its total byte length is strictly bounded by 48 KiB
    (`49,152` bytes). -/
theorem sanitize_and_render_bounded
    (snap : context.AxSnapshot) (res : alloc.vec.Vec Std.U8)
    (h : context.sanitize_and_render snap = ok (some res)) :
    res.length ≤ 48 * 1024 := by
  unfold context.sanitize_and_render at h
  cases hWP : snap.window_protected
  · simp only [hWP, Bool.false_eq_true, ↓reduceIte] at h
    rcases bind_eq_ok h with ⟨⟨tr, lim⟩, _, h1⟩
    rcases bind_eq_ok h1 with ⟨⟨vis, ctrls, hasT⟩, _, h2⟩
    rcases bind_eq_ok h2 with ⟨hasSel, _, h3⟩
    rcases bind_eq_ok h3 with ⟨hasFoc, _, h4⟩
    have hRenderBranch :
        ∀ (hBody : (do
          let out ← context.push_bytes (alloc.vec.Vec.new Std.U8) context.HEADER
          let s1 ← lift (Array.to_slice (Array.make 5#usize [65#u8, 112#u8, 112#u8, 58#u8, 32#u8]))
          let (out1, truncated1) ← context.append_field out s1 (alloc.vec.Vec.deref snap.app) tr
          let s3 ← lift (Array.to_slice (Array.make 8#usize [66#u8, 117#u8, 110#u8, 100#u8, 108#u8, 101#u8, 58#u8, 32#u8]))
          let (out2, truncated2) ← context.append_field out1 s3 (alloc.vec.Vec.deref snap.bundle) truncated1
          let s5 ← lift (Array.to_slice (Array.make 8#usize [87#u8, 105#u8, 110#u8, 100#u8, 111#u8, 119#u8, 58#u8, 32#u8]))
          let (out3, truncated3) ← context.append_field out2 s5 (alloc.vec.Vec.deref snap.title) truncated2
          let s7 ← lift (Array.to_slice (Array.make 10#usize [68#u8, 111#u8, 99#u8, 117#u8, 109#u8, 101#u8, 110#u8, 116#u8, 58#u8, 32#u8]))
          let (out4, truncated4) ← context.append_field out3 s7 (alloc.vec.Vec.deref snap.document) truncated3
          let (out5, truncated5) ← context.append_focus_sections out4 snap truncated4
          let s9 ← lift (Array.to_slice (Array.make 50#usize [10#u8, 35#u8, 35#u8, 32#u8, 87#u8, 105#u8, 110#u8, 100#u8, 111#u8, 119#u8, 32#u8, 99#u8, 111#u8, 110#u8, 116#u8, 101#u8, 110#u8, 116#u8, 32#u8, 40#u8, 109#u8, 97#u8, 121#u8, 32#u8, 105#u8, 110#u8, 99#u8, 108#u8, 117#u8, 100#u8, 101#u8, 32#u8, 111#u8, 102#u8, 102#u8, 45#u8, 115#u8, 99#u8, 114#u8, 101#u8, 101#u8, 110#u8, 32#u8, 116#u8, 101#u8, 120#u8, 116#u8, 41#u8, 10#u8, 10#u8]))
          let out6 ← context.append_section out5 s9 (alloc.vec.Vec.deref vis)
          let s11 ← lift (Array.to_slice (Array.make 28#usize [10#u8, 35#u8, 35#u8, 32#u8, 79#u8, 116#u8, 104#u8, 101#u8, 114#u8, 32#u8, 118#u8, 105#u8, 115#u8, 105#u8, 98#u8, 108#u8, 101#u8, 32#u8, 99#u8, 111#u8, 110#u8, 116#u8, 114#u8, 111#u8, 108#u8, 115#u8, 10#u8, 10#u8]))
          let out7 ← context.append_section out6 s11 (alloc.vec.Vec.deref ctrls)
          let v ← context.finalize_markdown out7 truncated5
          ok (some v)) = ok (some res)), res.length ≤ 48 * 1024 := by
      intro hBody
      rcases bind_eq_ok hBody with ⟨_, _, h5⟩
      rcases bind_eq_ok h5 with ⟨_, _, h5b⟩
      rcases bind_eq_ok h5b with ⟨⟨_, _⟩, _, h6⟩
      rcases bind_eq_ok h6 with ⟨_, _, h6b⟩
      rcases bind_eq_ok h6b with ⟨⟨_, _⟩, _, h7⟩
      rcases bind_eq_ok h7 with ⟨_, _, h7b⟩
      rcases bind_eq_ok h7b with ⟨⟨_, _⟩, _, h8⟩
      rcases bind_eq_ok h8 with ⟨_, _, h8b⟩
      rcases bind_eq_ok h8b with ⟨⟨_, _⟩, _, h9⟩
      rcases bind_eq_ok h9 with ⟨⟨_, t5⟩, _, h10⟩
      rcases bind_eq_ok h10 with ⟨_, _, h10b⟩
      rcases bind_eq_ok h10b with ⟨_, _, h11⟩
      rcases bind_eq_ok h11 with ⟨_, _, h11b⟩
      rcases bind_eq_ok h11b with ⟨out7, _, h12⟩
      rcases bind_eq_ok h12 with ⟨v, hFin, hRet⟩
      have hSomeEq := ok_inj hRet
      injection hSomeEq with hVEq
      subst hVEq
      exact finalize_markdown_bounded out7 v t5 hFin
    cases hasT
    · simp only [Bool.false_eq_true, ↓reduceIte] at h4
      cases hasSel
      · simp only [Bool.false_eq_true, ↓reduceIte] at h4
        cases hasFoc
        · simp only [Bool.false_eq_true, ↓reduceIte] at h4
          have hBad := ok_inj h4; cases hBad
        · simp only [↓reduceIte] at h4
          exact hRenderBranch h4
      · simp only [↓reduceIte] at h4
        exact hRenderBranch h4
    · simp only [↓reduceIte] at h4
      exact hRenderBranch h4
  · simp only [hWP, ↓reduceIte] at h
    have hBad := ok_inj h; cases hBad

end AppshotsProofs.Noninterference
