import AppshotsCore

open Aeneas Aeneas.Std Result
open appshots_core

namespace AppshotsProofs.SandboxPolicy

/-- Helper predicate classifying all network and DNS/socket operations. -/
def isNetworkOp : sandbox_policy.SandboxOp → Prop
  | .IpOutbound
  | .IpInbound
  | .IpBind
  | .MdnsUnixSocket
  | .CliControlUnixSocket
  | .OtherUnixSocket
  | .NetworkMachLookup => True
  | _ => False

/-- Helper predicate classifying IP, mDNS/DNS, arbitrary Unix sockets, and
    network-proxying Mach daemons (denied in BOTH GUI and CLI profiles). -/
def isExternalOrMdnsNetworkOp : sandbox_policy.SandboxOp → Prop
  | .IpOutbound
  | .IpInbound
  | .IpBind
  | .MdnsUnixSocket
  | .OtherUnixSocket
  | .NetworkMachLookup => True
  | _ => False

/-- In `GuiLauncher` mode, EVERY socket/network operation (including Unix
    domain sockets and `/var/run/mDNSResponder`) is denied. -/
theorem gui_denies_all_network_ops (op : sandbox_policy.SandboxOp)
    (hNet : isNetworkOp op) :
    sandbox_policy.evaluate sandbox_policy.ProfileKind.GuiLauncher op =
      ok sandbox_policy.Decision.Deny := by
  cases op <;> simp [isNetworkOp] at hNet <;> rfl

/-- In `GuiLauncher` mode, `fork`, ALL `exec`, CLI socket directory
    writes, and arbitrary user filesystem writes are all denied. -/
theorem gui_denies_fork_exec_other_and_arbitrary_writes :
    sandbox_policy.evaluate .GuiLauncher .ProcessFork = ok .Deny ∧
    sandbox_policy.evaluate .GuiLauncher .ProcessExecWorker = ok .Deny ∧
    sandbox_policy.evaluate .GuiLauncher .ProcessExecOther = ok .Deny ∧
    sandbox_policy.evaluate .GuiLauncher .FileWriteCliControl = ok .Deny ∧
    sandbox_policy.evaluate .GuiLauncher .FileWriteUserArbitrary = ok .Deny := by
  refine ⟨rfl, rfl, rfl, rfl, rfl⟩

/-- In `CliSession` mode, ALL IP sockets, `/var/run/mDNSResponder`, arbitrary
    Unix sockets, network Mach daemons, `fork`, ALL `exec`, and arbitrary user
    filesystem writes are denied. -/
theorem cli_denies_external_network_mdns_fork_exec_and_arbitrary_writes
    (op : sandbox_policy.SandboxOp) (hNet : isExternalOrMdnsNetworkOp op) :
    sandbox_policy.evaluate sandbox_policy.ProfileKind.CliSession op =
      ok sandbox_policy.Decision.Deny := by
  cases op <;> simp [isExternalOrMdnsNetworkOp] at hNet <;> rfl

theorem cli_denies_process_spawn_and_arbitrary_writes :
    sandbox_policy.evaluate .CliSession .ProcessFork = ok .Deny ∧
    sandbox_policy.evaluate .CliSession .ProcessExecWorker = ok .Deny ∧
    sandbox_policy.evaluate .CliSession .ProcessExecOther = ok .Deny ∧
    sandbox_policy.evaluate .CliSession .FileWriteUserArbitrary = ok .Deny := by
  refine ⟨rfl, rfl, rfl, rfl⟩

/-- Predicate: a byte is safe inside an SBPL double-quoted path literal
    (no ASCII control `< 0x20` or `0x7F`, no `"`, `\`, `(`, `)`). -/
def isSafeSbplByte (b : Std.U8) : Prop :=
  b.val ≥ 32 ∧ b.val ≠ 127 ∧ b.val ≠ 34 ∧ b.val ≠ 92 ∧ b.val ≠ 40 ∧ b.val ≠ 41

/-- Loop invariant for `is_safe_sbpl_path_loop0`: terminates without panic and
    returns `true` only when `ok1 = true` and every byte from `i` onward
    satisfies `isSafeSbplByte`. -/
theorem is_safe_sbpl_path_loop0_spec (path : Slice Std.U8) (ok1 : Bool) (i : Std.Usize)
    (hi : i.val ≤ path.length) :
    sandbox_policy.is_safe_sbpl_path_loop0 path ok1 i ⦃ res =>
      res = true → ok1 = true ∧ ∀ k, i.val ≤ k → k < path.length → isSafeSbplByte (path.val[k]!) ⦄ := by
  unfold sandbox_policy.is_safe_sbpl_path_loop0
  apply loop.spec_decr_nat
    (measure := fun s => path.length - s.2.val)
    (inv := fun s =>
      s.2.val ≤ path.length ∧
      (s.1 = true → ok1 = true ∧ ∀ k, i.val ≤ k → k < s.2.val → isSafeSbplByte (path.val[k]!)))
  · intro ⟨curOk, idx⟩ ⟨hLe, hInv⟩
    dsimp only at hLe hInv
    unfold sandbox_policy.is_safe_sbpl_path_loop0.body
    by_cases hLt : idx < Slice.len path
    · simp only [hLt, ↓reduceIte]
      step as ⟨ b, hb ⟩
      split_ifs with h1 h2 h3 h4 h5 h6
      all_goals
        simp only [Std.bind_ok]
        step as ⟨ i2, hi2 ⟩
      · exact ⟨by scalar_tac, (fun h => by cases h), by scalar_tac⟩
      · exact ⟨by scalar_tac, (fun h => by cases h), by scalar_tac⟩
      · exact ⟨by scalar_tac, (fun h => by cases h), by scalar_tac⟩
      · exact ⟨by scalar_tac, (fun h => by cases h), by scalar_tac⟩
      · exact ⟨by scalar_tac, (fun h => by cases h), by scalar_tac⟩
      · exact ⟨by scalar_tac, (fun h => by cases h), by scalar_tac⟩
      · refine ⟨by scalar_tac, ?_, by scalar_tac⟩
        intro hCur
        rcases hInv hCur with ⟨hOk, hPrev⟩
        refine ⟨hOk, ?_⟩
        intro k hki hklt
        by_cases hEq : k = idx.val
        · subst hEq
          have hIdxLt : idx.val < path.val.length := by scalar_tac
          have hbEq : b = path.val[idx.val]! := by
            simpa [getElem!_pos, hIdxLt] using hb
          rw [← hbEq]
          exact ⟨by scalar_tac, by scalar_tac, by scalar_tac, by scalar_tac, by scalar_tac, by scalar_tac⟩
        · exact hPrev k hki (by scalar_tac)
    · simp only [hLt, ↓reduceIte, WP.spec_ok]
      intro hCur
      rcases hInv hCur with ⟨hOk, hAll⟩
      exact ⟨hOk, fun k hki hklt => hAll k hki (by scalar_tac)⟩
  · exact ⟨hi, fun h => ⟨h, fun k h1 h2 => by scalar_tac⟩⟩

/-- Loop invariant for `is_safe_sbpl_path_loop1`: terminates cleanly for any
    path with `path.length < Usize.max` and preserves `ok1 = false`. -/
theorem is_safe_sbpl_path_loop1_spec (path : Slice Std.U8) (ok1 : Bool)
    (seg_start j : Std.Usize)
    (hMax : path.length < Usize.max)
    (hSeg : seg_start.val ≤ j.val)
    (hJ : j.val ≤ path.length + 1) :
    sandbox_policy.is_safe_sbpl_path_loop1 path ok1 seg_start j ⦃ res =>
      res = true → ok1 = true ⦄ := by
  unfold sandbox_policy.is_safe_sbpl_path_loop1
  apply loop.spec_decr_nat
    (measure := fun s => path.length + 1 - s.2.2.val)
    (inv := fun s =>
      s.2.1.val ≤ s.2.2.val ∧ s.2.2.val ≤ path.length + 1 ∧ (s.1 = true → ok1 = true))
  · intro ⟨curOk, seg, jj⟩ ⟨hSegLe, hJLe, hImp⟩
    dsimp only at hSegLe hJLe hImp
    unfold sandbox_policy.is_safe_sbpl_path_loop1.body
    by_cases hLe : jj ≤ Slice.len path
    · simp only [hLe, ↓reduceIte]
      have hBdy : sandbox_policy.is_path_boundary path jj ⦃ _ => True ⦄ := by
        unfold sandbox_policy.is_path_boundary
        step*
      step with hBdy as ⟨ b ⟩
      cases b
      · simp only [Bool.false_eq_true, ↓reduceIte, Std.bind_ok]
        step as ⟨ j1, hj1 ⟩
        exact ⟨by scalar_tac, by scalar_tac, hImp, by scalar_tac⟩
      · simp only [↓reduceIte]
        step as ⟨ seg_len, hSegLen ⟩
        by_cases hTwo : seg_len = 2#usize
        · simp only [hTwo, ↓reduceIte]
          step as ⟨ c0, _ ⟩
          by_cases hDot0 : c0 = 46#u8
          · simp only [hDot0, ↓reduceIte]
            step as ⟨ idx1, _ ⟩
            step as ⟨ c1, _ ⟩
            by_cases hDot1 : c1 = 46#u8
            · simp only [hDot1, ↓reduceIte, Std.bind_ok]
              step as ⟨ seg_start2, _ ⟩
              step as ⟨ j1, _ ⟩
              exact ⟨by scalar_tac, by scalar_tac, (fun h => by cases h), by scalar_tac⟩
            · simp only [hDot1, ↓reduceIte, Std.bind_ok]
              step as ⟨ seg_start2, _ ⟩
              step as ⟨ j1, _ ⟩
              exact ⟨by scalar_tac, by scalar_tac, hImp, by scalar_tac⟩
          · simp only [hDot0, ↓reduceIte, Std.bind_ok]
            step as ⟨ seg_start2, _ ⟩
            step as ⟨ j1, _ ⟩
            exact ⟨by scalar_tac, by scalar_tac, hImp, by scalar_tac⟩
        · simp only [hTwo, ↓reduceIte, Std.bind_ok]
          step as ⟨ seg_start2, _ ⟩
          step as ⟨ j1, _ ⟩
          exact ⟨by scalar_tac, by scalar_tac, hImp, by scalar_tac⟩
    · simp only [hLe, ↓reduceIte, WP.spec_ok]
      exact hImp
  · exact ⟨hSeg, hJ, id⟩

/-- Total correctness + SBPL injection-safety theorem:
    for any slice with `path.length < Usize.max`, `is_safe_sbpl_path` terminates
    without panic, and whenever it returns `true`, `path` is non-empty, starts
    with `'/'`, and contains zero ASCII control bytes or SBPL metacharacters
    (`"`, `\`, `(`, `)`). -/
theorem safe_sbpl_path_spec (path : Slice Std.U8) (hMax : path.length < Usize.max) :
    sandbox_policy.is_safe_sbpl_path path ⦃ r =>
      r = true →
      0 < path.length ∧
      path.val[0]! = 47#u8 ∧
      ∀ k, k < path.length → isSafeSbplByte (path.val[k]!) ⦄ := by
  unfold sandbox_policy.is_safe_sbpl_path
  step as ⟨ empty, hEmpty ⟩
  split_ifs with hE
  · simp [WP.spec_ok]
  · step as ⟨ b0, hb0Post ⟩
    split_ifs with hSlash
    · simp [WP.spec_ok]
    · step with (is_safe_sbpl_path_loop0_spec path true 0#usize (by scalar_tac)) as ⟨ ok1, hOk1Post ⟩
      split_ifs with hOk1
      · step with (is_safe_sbpl_path_loop1_spec path ok1 1#usize 1#usize hMax (by scalar_tac) (by scalar_tac)) as ⟨ r, hrPost ⟩
        have hPos : 0 < path.length := by scalar_tac
        have hb0 : path.val[0]! = b0 := by
          simpa [getElem!_pos, hPos] using hb0Post.symm
        refine ⟨hPos, ?_, fun k hk => ?_⟩
        · rw [hb0]; scalar_tac
        · have hBytes := hOk1Post hOk1
          exact hBytes k (by scalar_tac) hk
      · simp [WP.spec_ok]

end AppshotsProofs.SandboxPolicy
