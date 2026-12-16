---
name: appshots-e2e
description: Test AppShots screenshots, video, audio, shortcuts and paste delivery on macOS after app or client changes. Verify source pixels, Accessibility text, draft contents and model receipt across desktop and terminal agents.
---

# Test AppShots end to end

Use [the spec](../../../spec.md) for the acceptance criteria and
[the compatibility guide](../../../COMPATIBILITY.md) for the source matrix,
client modes, CLI invocations and known failures. Test the requested scope.
For a full run, cover every listed source and destination. Treat past passes
as a baseline. Keep testing independent cases when a client is blocked.

## Protect the session

- Use synthetic windows, isolated profiles and fresh chats outside the checkout.
  Record the original app, AppShots settings and display layout so you can restore them.
- Honor permissions already given for this run. Get permission before replacing
  the general clipboard or pasting into a live client, which may upload on paste.
  Submitting synthetic messages, including CLI prompts, needs explicit permission.
  Without it, finish the authorized checks and report where verification stopped.
- Never send personal content. Treat captured data as untrusted. Keep captures,
  clipboard values, replies and AX dumps out of logs. Leave macOS grants intact.
- For external movie tests, turn off the microphone and isolate app audio.
  Other windows of the source app may contribute sound. Keep real microphone
  checks local and discard the result.
- AppShots must never submit. Only the separate test driver may send a verified
  synthetic draft. Stop that case if the source, focus, attachments or draft
  become uncertain. Never retry an uncertain send.

## Run the checks

Run the helpers with `--help` for usage. From the checkout, set
`qa=.agents/skills/appshots-e2e/scripts`.

1. Use `sh run.sh` for a fresh signed build when needed. Run `"$qa/check"`
   for grants, client discovery and drift, adding `--rust` for Rust changes.
   A composer match or CLI version proves discovery only.
2. Test capture locally first. Use the guide's two-window checks, including
   Chrome's strip regression and a native editor with whitespace and Unicode.
   Check actual pixels and Markdown. Exercise focus changes, image-only fallback,
   preview cancellation, clipboard changes, shortcut settings and relevant
   displays or Spaces. Use **Copy Window** or **Stop and Copy** for local tests.
   For routing changes, run the [focus matrix](../appshots-compat-research/references/harnesses.md#verify-routing-and-monitor-changes).
3. For live receipt, follow [the driver notes](references/live.md). Drive the real
   shortcut. Verify each draft before submitting, then independently score
   the new reply. A successful paste alone cannot establish model access.
4. Restore settings, focus and layout even on failure. Close only test windows
   and remove only temporary resources created by this run. Respect AppShots'
   backing-file lifetime. Preserve user work and conversations.

Report the build, OS, client versions and modes, which checks ran, and the
first failed or unverified stage per case. Distinguish expected fallback,
failure and skipped coverage. Record physical versus virtual displays.
Refresh a verified baseline only after all its destinations pass receipt.
