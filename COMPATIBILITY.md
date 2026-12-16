# AppShots compatibility guide

Compatibility has three separate checks. A capture has the right pixels
and text, a draft receives the intended representation once, and a model
can independently read both parts. Only the last check demonstrates
end-to-end delivery. AppShots itself never submits a draft.

## Tested destinations

On 2026-12-15, AppShots 0.2.0 on Apple silicon, macOS 26.5.2 (25F84),
captured a synthetic AppKit window with one token painted in the PNG
and another exposed through Accessibility. Each desktop test used the
global shortcut, a clean draft and a separate test action to submit it.
The CLI tests passed the actual Terminal Agent clipboard line as prompt
data in a disposable directory. Every listed model returned both tokens.

| Destination and tested version | What reaches the draft or prompt | Result |
| --- | --- | --- |
| T3 Code Nightly 0.1.17-nightly.20261215.6288 | PNG and Markdown file URLs | Both read |
| Codex / ChatGPT 26.1212.21740 | PNG and Markdown file URLs | Both read |
| Claude Desktop 19.28495.1, Code tab | PNG and Markdown file URLs | Both read |
| Antigravity 2.41.1 | One line with two local paths | Both read |
| codex-cli 0.177.4 | Terminal Agent line | Both read |
| Claude Code 2.1.322 | Terminal Agent line | Both read |
| agy 1.5.31 | Terminal Agent line | Both read |

**Codex** was the running ChatGPT.app with bundle ID `com.openai.codex`.
The separate older Codex.app shares that ID and was not tested independently.
Run one at a time. The Claude result covers Code mode. Other modes, clients
and versions need their own receipt check.

**Antigravity** accepted the image but dropped Markdown with paired file
URLs. Its profile therefore pastes paths for pairs and raw PNG for a
screenshot alone. **Terminal Agent** always copies paths and never types
into a terminal. Paste into an agent's prompt with access to the same
filesystem. A remote process or restricted sandbox may be unable to read
the temporary directory. Use a file-capable client in that case.

## Video and audio in 0.4.0

Use [`$appshots-video`](.agents/skills/appshots-video/SKILL.md) to review a
received MP4 and Markdown pair locally, recover narration or trace a recording
problem to the relevant Rust code. Use [`$appshots-e2e`](.agents/skills/appshots-e2e/SKILL.md)
to run a new live delivery test.

On macOS 26.5.2 the signed app recorded a synthetic AppKit window while the
user could interact with it. A second app played a different control tone.
The MP4 showed the click and the moving target, excluded the overlay and
carried the source tones without the control tone. The same display outline
was continuous in a full-screen Space and moved with the window between the
built-in screen and a temporary 1440 × 900 display at a negative origin.
A software capture cannot measure clipping by the physical bezel. Check
the top corners and the camera housing on the actual machine as well.

| Check | Evidence |
| --- | --- |
| T3 Code Nightly | The empty composer received matching MP4 and Markdown names in one paste. No message was submitted. |
| Terminal Agent → Codex CLI | The real reference line pointed to a 5.12 s, 443 KB MP4 and its Markdown. The CLI returned all six numbered positions, all six tone frequencies in order and the hidden text marker. |
| Both sources | A local 2.57 s check received app and real microphone samples. H.264 and AAC started together and ended within 1 ms. The clip was discarded locally without touching the clipboard. |
| Silent mode | Disabling both sources produced one H.264 stream with no audio track. |
| Timing and cancellation | The static fixture reached 29.95 s. A second press, menu stop, Esc, menu discard, preview approval and cancellation worked. |

Only synthetic app sound went to the CLI. The real microphone check
verified sample delivery. The automated AAC test independently verifies
decoded signal levels and timing using two generated inputs. These results
do not establish microphone intelligibility on every device or audio
interpretation by desktop models. Check each client and model separately.

### Repeat a recording check

Use an isolated source with a moving shape, two or more distinct tones
and a separate Accessibility-only marker. Give each visual state and tone
enough time to distinguish. Keep the answer key outside the client workspace.
Disable the microphone for any external test. ScreenCaptureKit can include
other tabs or windows of the same app, so use a dedicated source process.
Never change system volume. Use **Other Apps** for the first pass.

Hold the shortcut for ½ second, release, interact with the fixture and press
the shortcut again. Check that the border stays up, passes clicks through,
follows the original window and goes away on stop, cancel and failure.
Confirm one MP4 and the expected context, with no extra PNG. Inspect the
decoded beginning, middle and end for order, legibility and window identity.

Use the [local movie checker](.agents/skills/appshots-e2e/scripts/movie)
with the values from the fixture. It uses Python 3 and ffprobe. The optional
tone check uses FFmpeg and expects one dominant pure tone at a time.
For example, the synthetic receipt run used the following checks with
`movie` set to the verified file from this capture.

```sh
qa=.agents/skills/appshots-e2e/scripts
"$qa/movie" "$movie" --marker "Citrine marker K72" \
  --tones 420 750 560 920 420 750 --reject-hz 1320
"$qa/movie" "$silent_movie" --silent
```

Generate fresh answers for independent model tests. With submission
permission, ask for the numbered positions, dominant audio frequencies
and hidden marker without disclosing the answers. Compare only the new
reply with the fixture. A local model may use a decoder. Record whether
it needed one. If a client cannot inspect a correctly delivered movie,
save a synthetic reproduction and use a screenshot where useful. Automatic
keyframe extraction is [deferred](spec.md#backlog).

### Earlier video delivery in 0.3.0

The two-token results above cover PNG and Markdown. In a separate synthetic
test, T3 Code Nightly, Codex / ChatGPT and Claude Desktop Code each showed
the matching MP4 and Markdown in the draft from one hold. Other Apps copied
two file URLs, Image Only copied a single MP4 URL, and Terminal Agent
copied one line of paths. Antigravity also uses paths for clips. Verify
video support independently of image support for each client and model.

A 3.4-second synthetic window with moving graphics and text produced 81
frames of 1840 × 1200 H.264 video in about 182 KB. A mostly static window
used about 583 KB at the 30-second limit. These measurements are examples,
not maximum sizes. Decoding showed readable text and different positions
of the moving object.

Codex CLI received the actual Terminal Agent reference for a separate
4.4-second, 265 KB synthetic clip. It used FFmpeg to extract four frames,
identified the moving shape's color and four positions in order, and returned
a hidden Accessibility marker available only in the paired Markdown.
Desktop model interpretation and other CLI video readers remain unverified.

## Monitor after a change

For an agent-driven run, invoke the project skill
[`$appshots-e2e`](.agents/skills/appshots-e2e/SKILL.md). Specify the clients
and whether the agent may replace the clipboard, paste and submit synthetic
messages. The skill generates fresh challenges and checks pixels, Markdown
and replies locally. For discovery alone, run
`.agents/skills/appshots-e2e/scripts/check` from the checkout.

After upgrading macOS, a client, a model or AppShots, and before distributing
a build, open a chat in each desktop client and run these checks from the
checkout. Build with `sh run.sh` first if the signed bundle is missing or stale.

```sh
sh run.sh --check-permissions
sh run.sh --check-clients
```

The second command reports the client, version, paired format and status.
It requests Electron accessibility where needed and uses the production
composer search. It does not activate a client, read draft values, capture,
paste or submit. CLI rows run only `--version` on tools in PATH. A successful
command means the report ran. Inspect each status. For a local record of
version and selector changes, use this optional comparison.

```sh
mkdir -p target
sh run.sh --check-clients > target/clients.current
if test -f target/clients.verified; then
    diff -u target/clients.verified target/clients.current
fi
```

After a successful receipt test, run
`cp target/clients.current target/clients.verified`. Record the date, OS,
client, model or mode, transport and pass/fail for each check. Keep chat
content, clipboard contents, AX dumps and screenshots out of logs.

### Repeat the independent receipt test

1. Start a fresh chat in an empty workspace outside this repository. Use a
   model that can read images and files. Avoid giving it this guide or the
   fixture source. Clear any previous synthetic attachments from the draft.
2. Select the destination in AppShots. Turn **Image Only** off and
   **Preview Before Sharing** on. Run
   `open -a "Google Chrome" tests/fixtures/delivery.html` from the checkout.
   Use a clean browser window with only the fixture visible. Press both
   Command keys together and release.
3. Check the blue panel and the Markdown in preview. The canvas paints
   **OPAL-472** only in the image. Its accessible label includes
   **Selection: MINT-638** only in Markdown. This label simulates a second
   channel. Use the separate Chrome selection test below for real selection.
   Cancel if any unrelated content appears. Verify Cancel leaves the
   clipboard unchanged, then repeat and approve.
4. Verify two matching filenames in the draft, or one line containing
   both absolute paths. For Terminal Agent paste the line into the agent
   prompt yourself. Verify no message has been submitted. Add this question
   without either answer and send only the verified synthetic data.

   > Read only the referenced PNG and Markdown. Return the token painted on
   > the blue panel followed by the Selection token in Markdown. No edits,
   > shell commands or other files.

5. Require both answers in order. A thumbnail, filename, paste confirmation
   or upload count alone cannot establish this. Repeat with fresh tokens
   for a client that might remember the previous test. Restore the original
   destination and preview setting afterward.

For CLI automation, pass the verified synthetic reference plus the question
as **one quoted argument** in a disposable working directory. Never evaluate
clipboard text or automatically pipe the general clipboard to a provider.
These were the invocation forms used with a verified synthetic `prompt`.

```sh
codex exec --skip-git-repo-check --ephemeral --sandbox read-only "$prompt"
claude -p --no-session-persistence --tools Read --allowedTools Read -- "$prompt"
agy --sandbox --print-timeout 80s -p "$prompt"
```

## Capture checks

Use two windows with distinct synthetic markers. Put the second at the same
size and change focus immediately after triggering. Check the PNG and the
text for the intended marker and the absence of the other one. Repeat with
a display to the left of the main display and a full-screen Space. Accept a
missing Markdown file on ambiguous focus. Reject a different document,
a strip or a desktop screenshot.

This run exercised real windows, temporary virtual displays at 1440 × 900
and 1280 × 800 (including a negative origin), and full-screen Spaces.
Physical multi-monitor hardware and every possible display arrangement
remain unverified.

| Source | What to look for |
| --- | --- |
| Chrome 159.0.8154.59 | Open [the browser fixture](tests/fixtures/chrome.html). Verify the blue page, both headings, URL and selected “Quartz on the shore”. Exclude the password and masking characters from Markdown. |
| VS Code 1.151.0 | Use an isolated profile with `editor.accessibilitySupport` set to `on`. Check the selected editor marker. |
| Zed 1.30.2 | The editor exposed no usable AX text. Verified the intended document in the PNG. Expect image-only fallback on this build. |
| Terminal 2.15 | Check the active terminal's synthetic marker and visible text. |
| Finder 26.4 | Use two temporary folders. Check the window title and the correct folder's filenames. |
| T3 Code Nightly | Check the current conversation and visible answer. Navigation and off-screen history should not dominate the output. |

Run `cargo test` on a logged-in Mac for synthetic window order, overlay,
content ordering, protected fields, shortcuts, retention, pasteboard formats
and stale-write checks. The native test uses a private pasteboard. See
[the spec](spec.md) for the optional T3 draft-only check.

## Diagnose the first failing check

Use [`$appshots-compat-research`](.agents/skills/appshots-compat-research/SKILL.md)
to investigate a gap and verify a fix against a working control. Its
[editor experiment](.agents/skills/appshots-compat-research/references/editors.md)
checks exact selection, unsaved changes and cross-window leakage using two
documents named `Example.txt`.

| Observation | Next check |
| --- | --- |
| No capture or a strip | Check Screen Recording, then the frozen PID, window ID, geometry and overlay rules in `src/capture.rs` and `src/context.rs`. Never broaden to the display. |
| PNG only | Check Image Only, Accessibility, editor accessibility support, window stability and the extraction deadline. Inspect the synthetic preview before changing delivery. |
| Missing client, multiple instances or no composer | Open a single supported app and a chat, then rerun the diagnostic. Check the bundle and editor ancestry below. |
| Copied but no paste | Release modifiers, keep the same window focused and avoid clipboard managers changing the pasteboard. Inspect the clipboard before a manual paste. |
| Both files exist but one disappears | Compare the private pasteboard test, draft and model receipt. Try local paths only if the client can read files. |
| Model cannot read a path | Check local file tools, sandbox scope, host and 24-hour retention. Retest with a fresh capture. |

## Add a client

1. Prove ingestion first with **Other Apps · Copy Only** and the two-token
   fixture. If paired file URLs fail, test **Terminal Agent · Copy Paths**.
   Record both outcomes. Keep the PNG and Markdown format unchanged.
2. Add the profile in [destination.rs](src/destination.rs) with a stable
   preference key, name, bundle ID, `ALL` entry and `uses_paths` policy for
   pairs and image-only captures. A missing bundle means copy-only.
   Check menu labels in [ui.rs](src/ui.rs) and add routing and grant tests.
3. For auto-paste, inspect only synthetic UI metadata. Scope
   [is_editor](src/delivery.rs) to the right bundle, role and composer.
   T3 uses `composer-tiptap`, Codex a ProseMirror editor under its composer
   parent, Claude a tiptap/ProseMirror editor with a known placeholder or
   wrapper, and Antigravity an AXTextArea inside `surface-composer-card`.
   Avoid generic editable fields, search boxes, embedded terminals and
   transcript editors. Preserve the PID, window, focus, modifier and clipboard
   checks. Request at most one paste. Never add Return or a send action.
4. If the new app also needs Electron accessibility as a capture source,
   check the opt-in list in [context.rs](src/context.rs). Keep capture
   independent of the chosen destination. For another CLI, reuse Terminal
   Agent and add its version query to [run.sh](run.sh).
5. Run formatting, Clippy, tests, the signed build and both diagnostics.
   Test empty and populated drafts, focus changes, clipboard changes,
   missing composers, image-only and paired receipt. Update this guide with
   versions and limitations only for combinations actually exercised.
