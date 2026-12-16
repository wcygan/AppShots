---
name: appshots-compat-research
description: Add new AI harnesses, repair most-recent assistant routing, and investigate and fix AppShots compatibility gaps on macOS, including missing Zed editor text, noisy or incomplete Accessibility context, wrong windows, and awkward assistant delivery. Use app-specific research and synthetic comparisons to improve the capture experience. Use appshots-e2e for routine regression runs.
---

# Improve AppShots compatibility

Start with what the user wanted the assistant to understand or what they
had to do by hand. Use [the spec](../../../spec.md) and
[known results](../../../COMPATIBILITY.md) to pick a concrete improvement.
For example, can a selected, unsaved diagnostic reach the assistant in one
gesture, with its indentation intact and enough nearby code to explain it?

## Boundaries

Use synthetic documents, isolated profiles and disposable drafts. Honor
existing permissions for the run. Get permission before replacing the
general clipboard or pasting into a live client that may upload attachments.
External submission needs explicit authorization. Never send personal
captures or add automatic submission to AppShots. Keep captured values and
AX dumps out of logs and fixtures. Restore the user's settings and focus.
Leave privacy grants and personal documents untouched.

## Add or adapt a harness

Follow [the harness guide](references/harnesses.md) for desktop registration,
composer selectors, terminal support and focus-switch tests. Prove transport
before enabling automatic targeting. Keep one routing policy for every app.

## Find the first loss of information

- Reproduce on the installed versions. Compare a failing case with a working
  control under the same conditions. Inspect the actual PNG and Markdown
  before involving a client. For Zed or other editors, use the
  [editor investigation](references/editors.md) and its synthetic scorer.
- Separate window identification, source API support, extraction and
  formatting, pasteboard representation, draft ingestion and model access.
  Find the earliest stage where the intended signal disappears. A missing
  grant, an unsupported attribute, an empty value and a timeout call for
  different fixes.
- Check current upstream documentation, release notes, issues or source
  for the relevant version when app behavior is uncertain. Record primary
  links and distinguish observations from hypotheses. Test promising
  settings in isolation. A version-specific finding can change.
- Compare options on the same fixture. Favor exact selection, useful visible
  context, minimal UI noise, responsive capture, and fewer manual steps.
  Record what each option costs in latency, permissions, setup and exposure
  of unrelated content. More Markdown alone is not a win.

## Close the gap

When the task includes fixes, implement the smallest supported change that
improves the observed result. Prefer shared extraction fixes where the
evidence generalizes. Keep app-specific behavior narrow and independent of
the portable format. Preserve source identity, protected-field exclusions,
bounded work and honest image-only fallback. Never silently replace a live
selection with disk, clipboard, inferred or unrelated window text.

Add a regression for the failure and use
[$appshots-e2e](../appshots-e2e/SKILL.md) to verify the affected path and a
working control. Repeat the original interaction. If a client is blocked,
finish independent checks and give the precise missing capability and the
next experiment that would change the decision.

Record reproducible findings in [COMPATIBILITY.md](../../../COMPATIBILITY.md)
with versions, trigger, evidence, before/after user impact, remaining limits
and a retest condition. Update the spec when behavior changes. Report each
verified stage separately, including what remains untested.
