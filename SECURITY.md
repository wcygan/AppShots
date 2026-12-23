# AppShots Offline & Formal Verification Security Model

AppShots is engineered to operate **entirely offline on macOS** with zero network
capability, enforced by the macOS kernel (Seatbelt), verified at the Mach-O binary
level, and backed by machine-checked Lean 4 proofs extracted directly from the Rust
core via Charon + Aeneas.

## Layered Defense Architecture

```text
+-----------------------------------------------------------------------------+
| Layer 1: Kernel Confinement (macOS Seatbelt / sandbox_init)                 |
|                                                                             |
|  AppShots.app/Contents/MacOS/AppShots  (libSystem-only launcher)            |
|    1. Validates $TMPDIR, cache paths, and worker library path               |
|    2. Calls sandbox_init(GUI SBPL profile):                                 |
|         (deny network*)               -- blocks TCP, UDP, Unix sockets, DNS |
|         (deny mach-lookup ... 15 net daemons)                               |
|         (deny process-fork)                                                 |
|         (deny process-exec*)                                                |
|         (deny file-write*)   + allow ONLY $TMPDIR/dev.wcygan.AppShots       |
|                                and minimal Apple GPU/cache directories      |
|    3. Fails closed (_exit(78)) on any error; otherwise loads the worker     |
|       library (Contents/Frameworks) into this same process                  |
|                                                                             |
|  appshots-cli                                                               |
|    - Enters sandbox_init(CLI SBPL profile) before parsing CLI arguments:    |
|      (deny network*), allows ONLY Unix domain sockets under                 |
|      ^/private/tmp/appshots-[0-9A-Za-z]+/control$, denies all fork/exec     |
|      and arbitrary file writes.                                             |
+-----------------------------------------------------------------------------+
                                      |
                                      v
+-----------------------------------------------------------------------------+
| Layer 2: Minimal Binary Linkage & Static Mach-O Audit (scripts/audit-binary)|
|                                                                             |
|  - AppShots launcher links ONLY libSystem (+ libiconv); zero Apple          |
|    frameworks so no ObjC/C++ +load initializer can run before sandbox_init. |
|  - The worker library uses minimal objc2-* features (no CloudKit, CoreData, |
|    CFNetwork, Network, Security, WebKit, or SystemConfiguration) and        |
|    imports zero socket, DNS, or fork/exec/posix_spawn symbols.              |
|  - Every packaging and run build fails if scripts/audit-binary.sh finds     |
|    any non-allowlisted dylib or forbidden symbol.                           |
+-----------------------------------------------------------------------------+
                                      |
                                      v
+-----------------------------------------------------------------------------+
| Layer 3: Machine-Checked Lean 4 Proofs over Rust Core (Charon + Aeneas)     |
|                                                                             |
|  crates/appshots-core (#![no_std], #![forbid(unsafe_code)], 0 crates)       |
|     --[Charon]--> LLBC --[Aeneas]--> proofs/AppshotsCore.lean (0 axioms)    |
|     --[Lean 4]--> proofs/AppshotsProofs/*.lean (31 theorems, 0 sorry)       |
+-----------------------------------------------------------------------------+
```

## Why Seatbelt Instead of App Sandbox Entitlements

AppShots needs macOS **Accessibility** (`AXUIElement`) and **Screen Recording**
(`ScreenCaptureKit`) to read UI text from other windows and auto-paste into
supported desktop assistants. Apple's App Sandbox (`com.apple.security.app-sandbox`)
forbids arbitrary cross-application Accessibility inspection and posting synthetic
paste events.

Instead, AppShots enters a custom **kernel Seatbelt profile** directly via
`sandbox_init()` inside a tiny `libSystem`-only launcher binary
(`Contents/MacOS/AppShots`) *before* loading the real GUI worker
(`Contents/Frameworks/libappshots_worker.dylib`) into the same process. Because a
Seatbelt profile cannot be widened once applied, the worker and every framework it
links run under
`(deny network*)`, `(deny process-fork)`, `(deny process-exec*)`, and
`(deny file-write*)` from their first instruction — before `AppKit`, `ScreenCaptureKit`,
or any dynamic initializer runs — while retaining full Accessibility, Screen
Recording, and Microphone TCC grants under `dev.wcygan.AppShots`.

## Machine-Checked Lean 4 Theorems

All security-critical pure logic lives in `crates/appshots-core` (`#![no_std]`,
`#![forbid(unsafe_code)]`, zero third-party dependencies) and is extracted directly
into `proofs/AppshotsCore.lean` using pinned Charon + Aeneas (`flake.nix`,
`flake.lock`). `scripts/verify-proofs.sh` proves the following 31 theorems with
zero `sorry` and only Lean 4's standard axioms (`propext`, `Classical.choice`,
`Quot.sound`):

| Proof Module | Key Verified Properties |
|---|---|
| `AppshotsProofs.Effects` | Closed `Effect` algebra is strictly local-only (no network/URL/subprocess/Return-key variants exist); `SettingsPane::url` only emits the 3 `x-apple.systempreferences:com.apple.preference.security?Privacy_*` URLs; `OtherApps`/`Terminal` are never auto-paste targets; missing Screen Recording or Accessibility forbids `AutoPaste`; Escape cancels active gestures; terminal gesture states are absorbing. |
| `AppshotsProofs.SandboxPolicy` | `GuiLauncher` denies all IP, mDNS, Unix socket, network Mach lookup, `fork`, all `exec`, and arbitrary file-write ops; `CliSession` denies all IP, mDNS, arbitrary Unix sockets, network Mach lookups, `fork`, all `exec`, and arbitrary file writes; `is_safe_sbpl_path` guarantees non-empty `/`-rooted paths with zero ASCII controls or SBPL metacharacters (`"`, `\`, `(`, `)`). |
| `AppshotsProofs.Delivery` | `decide_paste` only emits `RequestPaste(target_pid, useMenu)` when all anti-confused-deputy invariants hold simultaneously (auto-paste target, preview approved if required, clipboard version unchanged, all 4 HID event counters unchanged, unique instance, frontmost/window/editor/identity verified, exactly 1 composer match, no protected ancestor, modifiers released, paste menu not disabled), transitions to `Completed`, and can never emit a second paste (`decide_paste_no_retry`); self-activation within 4,000 ms clears `activating_pid` without overwriting user choice. |
| `AppshotsProofs.Window` | `document_size` enforces minimum dimensions (`> 40pt`) and aspect ratio (`< 16:1`) without signed overflow; `is_document_rect` rejects untitled `≤ 64×64pt` badges; `window_matches` enforces PID binding and `CGWindowID` equality; `identify_window` returns `some idx` **only** when `windows[idx]` is the unique match (0 or ≥ 2 matches return `none`). |
| `AppshotsProofs.Artifact` | `is_appshot_artifact_dir_name` enforces `len > 8`, `"AppShot-"` prefix, and zero `.`, `/`, or NUL bytes; `decide_entry_expiry` emits `Delete` only for expired non-symlink `AppShot-*` directories; `plan_expiry_cleanup` never schedules any non-AppShot, non-directory, symlink, or unexpired entry; `format_reference_line` emits zero ASCII control/DEL bytes (`< 0x20` or `0x7F`). |
| `AppshotsProofs.Noninterference` | Protected windows always yield `none`; `node_is_protected` always terminates (even on cyclic parent pointers) and depends only on tree topology and `protected`/`masked` flags; `sanitize_and_render` satisfies full noninterference (`PublicAgree s₁ s₂ → sanitize_and_render s₁ = sanitize_and_render s₂`) so protected/masked nodes, their descendants, and protected focus/selections/focused text can never influence the rendered Markdown; output length is strictly bounded by `48 KiB` (`49,152` bytes). |

## Reproducing All Verification Checks

```sh
# 1. Rust formatting, lints, unit tests, kernel Seatbelt tests, and native macOS tests
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace

# 2. Signed app bundle + Mach-O linkage and symbol audit
sh package.sh

# 3. End-to-end Rust -> Charon -> Aeneas -> Lean 4 -> Axiom Audit gate
sh scripts/verify-proofs.sh

# 4. Confirm the live running AppShots has zero open IP sockets
lsof -nP -a -p "$(pgrep -x AppShots)" -i
```

## Caveats & Trusted Computing Base (TCB)

Formal verification and kernel sandboxing narrow the attack surface dramatically,
but they do **not** magically verify everything below the Rust core. You must still
trust:

1. **macOS kernel & Seatbelt (`sandbox_init`)**: Apple's XNU kernel, Seatbelt
   profile compiler, and TCC enforcement. (`sandbox_init` is marked deprecated in
   Apple's SDK headers, though it remains active and enforced on macOS 14–26.)
2. **Thin FFI shell (`src/`, `crates/appshots-sandbox`, `crates/appshots-launcher`)**:
   Objective-C / CoreGraphics / Accessibility / ScreenCaptureKit bindings that
   translate OS objects into `appshots-core` inputs and execute returned effects.
   These are audited via `scripts/audit-binary.sh`, `cargo clippy`, and native
   macOS tests, not extracted to Lean 4.
3. **Verification toolchain**: Rust compiler (`rustc`), Charon, Aeneas, Lean 4
   kernel, and `codesign`.
4. **Recipient applications & pasteboard**: Once AppShots puts a capture on the
   macOS pasteboard or pastes it into a chat composer you selected, the *receiving
   assistant* (which is outside AppShots's sandbox) may store or upload the
   attachment according to its own network policy.
5. **Local-only side channels**: Within the same user login session, Seatbelt
   explicitly allows Launch Services / `NSWorkspace` (needed for System Settings
   privacy panes and app relaunch) and the general pasteboard (needed for delivery).
   The launcher and worker prevent arbitrary `openURL` calls by restricting URL
   opening to the closed `SettingsPane` enum (`x-apple.systempreferences:` only)
   and preventing all subprocess execution (`fork`/`exec`/`posix_spawn` absent
   from the worker library and denied by Seatbelt).
6. **Non-protected content in pixels**: Noninterference applies to Accessibility
   Markdown extraction (`appshots_core::context`). Visible pixels captured by
   ScreenCaptureKit can still contain sensitive data shown on screen; use
   **Preview Before Sharing** to review captures before delivery.
