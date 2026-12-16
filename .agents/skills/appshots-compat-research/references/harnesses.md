# Add a harness or repair a broken integration

Use the [compatibility matrix](../../../../COMPATIBILITY.md) for tested versions.
Keep a working desktop client as a control. Use disposable synthetic drafts,
respect clipboard and upload permissions, and never log draft contents or AX dumps.

## Prove the transport

1. Identify the installed app and version. Run
   `plutil -extract CFBundleIdentifier raw -o - "/Applications/Example.app/Contents/Info.plist"`
   with the actual app path. Confirm the foreground process owns the composer.
   A shared browser, terminal, helper or IDE bundle alone cannot identify a chat.
2. Run the [two-token test](../../appshots-e2e/references/live.md) manually
   first. Use **Copy Window** and paste once. If a file disappears, try
   **Copy Window Paths** with a model allowed to read local files. Test single
   PNG, PNG + Markdown, single MP4 and MP4 + Markdown separately. Use **Stop
   and Copy** or **Stop and Copy Paths** for movies. Disable the microphone
   and isolate app sound before any external test.
3. Record what the draft accepted and what the model could independently
   read. Only submit verified synthetic data with explicit authorization.
   If no reliable desktop composer exists, keep manual delivery. For a CLI,
   document a verified prompt invocation and add its version probe to
   [run.sh](../../../../run.sh). Never target the terminal process or type a command.

## Register a desktop assistant

- In [destination.rs](../../../../src/destination.rs) add one enum variant,
  include it in `ALL` and adjust the array length. Set `name()`, the exact
  `bundle()` and `uses_paths(requires_files)`. Test unique bundle round trips,
  unknown bundles and both transport branches. For example, Antigravity uses
  paths for pairs and movies because paired file URLs lost Markdown. A lone
  screenshot uses PNG. Keep extraction and backing files shared.
- [focus.rs](../../../../src/focus.rs) and `--check-clients` use the same
  registry. `from_bundle` makes a registered desktop app eligible automatically.
  Manual formats have no bundle. Keep one workspace observer and no saved
  target, picker, launch-on-demand or previous-assistant fallback.
- Inspect roles, classes and ancestors in a synthetic empty and populated
  chat. Add a narrow `is_editor` arm in [delivery.rs](../../../../src/delivery.rs).
  For example, Codex requires ProseMirror inside its composer parent.
  Reject search, rename, transcript editing, password fields and terminals.
  Check both focused and unfocused cases. Preserve bounded discovery, the
  focused-or-unique rule and the pre-paste identity checks. If the app uses
  another role, review both traversal and role gates with negative tests.
- `Ticket::prepare` binds the process at shortcut-down and resolves the
  window and editor on a worker. Preserve `unique_instance`, `Recipient::unchanged`,
  page URL, active focus, clipboard and modifier checks. Keep at most one
  paste and no send. If two chats reuse the same AX elements and metadata,
  investigate a stable chat identifier before claiming safe disambiguation.
- Electron source extraction in [context.rs](../../../../src/context.rs) is
  independent. Change that opt-in list only after testing the app as a source.

## Verify routing and monitor changes

Run `sh run.sh`, then `.agents/skills/appshots-e2e/scripts/check --rust`.
Update the desktop or CLI minimum in [check](../../appshots-e2e/scripts/check)
when expanding the matrix. Confirm each expected row and format. Discovery
alone proves neither correct routing nor receipt.

| Exercise with disposable chats | Expected result |
| --- | --- |
| Launch on an unrelated app, including with an old saved preference | Copy only until an eligible app gains focus |
| Focus A, then B, then a source | Menu names B. A tap reaches B once |
| Start on B, focus A during recording or preview, approve | B receives this capture. A remains next despite automatic activation |
| Quit B, change its window or chat, expose ambiguous composers or multiple instances | No relaunch, redirect or speculative paste |
| Cancel preview, replace clipboard, hold modifiers | Cancel preserves clipboard, replacement wins, no paste with modifiers down |
| Copy files or paths manually | No activation or change to routing history |

To test quitting without closing personal chats, use a disposable local
AppKit app with two windows and a matching synthetic composer. In a
temporary test build only, substitute its unique bundle ID for the profile.
Check composer discovery first. During preview, switch the fixture's main
window, approve, and check for “Chat changed” plus a readable clipboard pair.
Repeat with the fixture quitting and check for “Last assistant unavailable”
and a cleared target. Restore the ordinary signed build and verify discovery.
This tests the routing guards. Test the actual client's selectors separately.

Give the disposable receiver a standard Paste command with a counter in
each field and no send action. Start with Paste disabled, then enable it
one second after activation. Check for exactly one paste in the original
composer. Repeat with a translated title and the same `paste:` identifier.
On separate runs, type a character or click inside that same composer
while Paste is disabled. Neither run should produce a paste, even though
the clipboard and focused element are unchanged. Keep Paste disabled past
1.15 seconds in a final run. The files must stay available for manual use.

Repeat after app updates with [appshots-e2e](../../appshots-e2e/SKILL.md).
Document version, mode, selectors, transport, negative cases and any unverified
stage in the matrix. Refresh the local version baseline only after receipt passes.
