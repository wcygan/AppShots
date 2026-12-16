import AppshotsProofs

/-!
# Axiom Audit

`scripts/verify-proofs.sh` runs `lake env lean proofs/AppshotsProofs/AxiomAudit.lean`
and checks that every theorem below depends ONLY on Lean 4's standard logical
axioms (`propext`, `Classical.choice`, `Quot.sound`) — zero `sorryAx`, zero
`Lean.ofReduceBool` / `Lean.trustCompiler`, and zero custom axioms.
-/

-- Effects & Policy
#print axioms AppshotsProofs.Effects.effect_always_local
#print axioms AppshotsProofs.Effects.settings_pane_url_is_system_preferences
#print axioms AppshotsProofs.Effects.auto_paste_targets_exact
#print axioms AppshotsProofs.Effects.routing_requires_screen_and_ax
#print axioms AppshotsProofs.Effects.escape_cancels_active_gesture
#print axioms AppshotsProofs.Effects.terminal_gesture_is_absorbing

-- Sandbox Policy
#print axioms AppshotsProofs.SandboxPolicy.gui_denies_all_network_ops
#print axioms AppshotsProofs.SandboxPolicy.gui_denies_fork_exec_other_and_arbitrary_writes
#print axioms AppshotsProofs.SandboxPolicy.cli_denies_external_network_mdns_fork_exec_and_arbitrary_writes
#print axioms AppshotsProofs.SandboxPolicy.cli_denies_process_spawn_and_arbitrary_writes
#print axioms AppshotsProofs.SandboxPolicy.safe_sbpl_path_spec

-- Delivery Safety
#print axioms AppshotsProofs.Delivery.decide_paste_spec
#print axioms AppshotsProofs.Delivery.decide_paste_soundness
#print axioms AppshotsProofs.Delivery.decide_paste_no_retry
#print axioms AppshotsProofs.Delivery.focus_history_self_activation_preserves_user_choice

-- Window Resolution & PID Binding
#print axioms AppshotsProofs.Window.document_size_spec
#print axioms AppshotsProofs.Window.is_document_rect_rejects_untitled_badges
#print axioms AppshotsProofs.Window.window_matches_spec
#print axioms AppshotsProofs.Window.identify_window_unique_and_pid_bound

-- Artifact Containment & Reference Line Safety
#print axioms AppshotsProofs.Artifact.is_appshot_artifact_dir_name_spec
#print axioms AppshotsProofs.Artifact.decide_entry_expiry_spec
#print axioms AppshotsProofs.Artifact.plan_expiry_cleanup_containment
#print axioms AppshotsProofs.Artifact.format_reference_line_no_ascii_controls

-- Accessibility Noninterference & Size Bound
#print axioms AppshotsProofs.Noninterference.window_protected_returns_none
#print axioms AppshotsProofs.Noninterference.node_is_protected_total
#print axioms AppshotsProofs.Noninterference.node_is_protected_congruence
#print axioms AppshotsProofs.Noninterference.node_is_protected_self_true
#print axioms AppshotsProofs.Noninterference.collect_public_nodes_noninterference
#print axioms AppshotsProofs.Noninterference.sanitize_and_render_noninterference
#print axioms AppshotsProofs.Noninterference.finalize_markdown_bounded
#print axioms AppshotsProofs.Noninterference.sanitize_and_render_bounded
