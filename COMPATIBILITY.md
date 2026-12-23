# AppShots compatibility guide

Compatibility has three separate checks. A capture has the right pixels
and text, a draft receives the intended representation once, and a model
can independently read both parts. Only the last check demonstrates
end-to-end delivery. AppShots itself never submits a draft.

[Sources](#capture-checks) · [Browsers](#browser-viewport-checks) ·
[Editors](#native-applications-and-editors) · [Performance](#screenshot-performance) ·
[Video](#video-seeking-and-shortcuts-in-050) · [Troubleshooting](#diagnose-the-first-failing-check)

## Agent CLI prototype

On 2026-12-16, on macOS 26.5.2 (Apple silicon), a separate Rust share
process pinned the covered one of two identically titled AppKit windows.
The test used a new random pair for each harness. A custom drawing view
painted one marker. A separate Accessibility label supplied the other.
Local Vision OCR and a Markdown check confirmed channel separation before
the authorized synthetic tests. The request contained no answers.

| Harness | Observed result |
| --- | --- |
| T3 Code Nightly 0.1.17-nightly.20261215.6288, current Codex-backed conversation | The agent ran the snapshot CLI and inspected the fresh image and Markdown marker. The ordered pair matched a digest computed privately by the fixture driver. |
| codex-cli 0.177.4, ephemeral session | The default read-only sandbox denied socket access. Both markers arrived via pre-generated file paths. With a temporary read-only filesystem profile, network proxy and a rule for just the test socket, the agent invoked the CLI, created one fresh pair and returned both markers in order. |
| Antigravity CLI 1.5.31, sandboxed print mode | The first run produced pixels without text. With the fixture kept behind other windows across Spaces, the agent requested a fresh pair and returned both markers in order. |

The two external CLI checks used empty working directories and scored
only the final reply. These checks cover the CLI request and model receipt,
not desktop draft ingestion. No permanent client configuration was changed.
The early fixture could move or leave the on-screen window list during
testing. Window identity can become unverifiable during such changes.
The CLI omits uncertain text or ends the share when the target disappears.
Repeat on client or sandbox updates using the [CLI instructions](CLI.md).

The [local test](tests/agent_cli.py) also checked a silent MP4 and initial
Markdown, decoded a blue-to-red transition, sought within the clip and
verified cleanup. Three concurrent clients received distinct files in one
share. The earlier paste and file-path results below are separate.

### Ghostty video comprehension

On 2026-12-16, the [HTTP demo](CLI.md#ghostty-splits) recorded an isolated
Ghostty 1.4.0 window. A Python server started on loopback, a new pane
appeared on the right and curl made three requests in random order. Each
response carried a fresh four-digit ticket. Each new exchange cleared the
preceding one. The final PNG showed only the last ticket. The recording's
initial Markdown contained none.

All three agents identified the split direction, server language, client
and port and returned all three paths, status codes and tickets in order.
Only the synthetic MP4 was supplied as capture evidence. Results were
scored against the fixture's local answer key.

- T3 Code Nightly 0.1.17-nightly.20261215.6288 used the existing Codex-backed
  conversation and a local FFmpeg frame overview. The agent knew the test
  scenario in advance.
- codex-cli 0.177.4 ran in an ephemeral session with workspace write access.
  Its tool trace showed ffprobe and FFmpeg frame extraction.
- Antigravity CLI 1.5.32 ran in sandboxed print mode and reported inspecting
  frames with ffprobe and FFmpeg.

Each standalone CLI started in a separate disposable folder containing only
the same movie. This demonstrates tool-assisted review of a local recording.
Native video input, automatic attachment delivery and independent model
families were outside this check. To repeat, get approval for model use,
copy only the MP4 into each test workspace and ask for the sequence of
requests with exact response tickets before reading the answer key.

### Ghostty splits and tabs

Ghostty has [native tabs and splits](https://ghostty.org/docs/features).
[Split zoom](https://ghostty.org/docs/config/keybind/reference#toggle_split_zoom)
hides the other splits. The prototype checks each terminal against the
captured window and verifies the pane at its center. In local CLI checks,
both side-by-side panes contributed text to a snapshot and the Markdown at
recording start. Zoom exposed just the client. Splitting the client down
produced left, top right and bottom right sections. A new tab exposed only
its own marker. Switching back restored all three markers and excluded the
other tab. Each new sample selected the currently visible window by ID.
With 240 numbered rows in the unfocused left pane, the last marker and
a bounded tail appeared while the earlier marker stayed out. The test uses
10 points of vertical padding. At the top and bottom, AppShots allows one
extra row of padding when the height difference still fits a whole-row
grid. Middle offsets retain the stricter check.

After a tab bar appeared, the scrollbar sometimes read 1 even when the
document and viewport heights were identical. Both endpoints now work for
a buffer that fits. Only the focused pane can supply a selection or the
20-line fallback described in [viewport checks](#ghostty-viewport-checks).
The MP4 check preceded the pane extraction fix. The split and tab assertions
were run separately against the updated code.

## Tested destinations

On 2026-12-16, signed AppShots 0.5.0 development builds on Apple silicon,
macOS 26.5.2 (25F84), captured a 720 × 360 point AppKit window at 2×.
Each run used a fresh random pair, one token painted only in the PNG and
one exposed only through Accessibility. Each desktop test used the global
shortcut, a clean draft, preview and a separate test action to submit the
verified pair once. CLI tests used **Copy Window Paths** in a separate
empty workspace for each client. All eight original replies contained both
tokens in order. Neither filenames nor prompts supplied the answers.

| Destination and tested version | What reaches the draft or prompt | Result |
| --- | --- | --- |
| T3 Code Nightly 0.1.17-nightly.20261215.6288 | PNG thumbnail and inline Markdown chip | Both read |
| Codex / ChatGPT 26.1212.21740 | Both file URLs in a project-free chat | Both read |
| Claude Desktop 19.28495.1, Code tab | Both file URLs in a fresh local session | Both read |
| [GitHub Copilot Desktop](#github-copilot-desktop) 1.8.0, Computer → Chat | PNG attachment and inline Markdown filename | Both read |
| Antigravity 2.41.1 | One line with two local paths | Both read |
| codex-cli 0.177.4 | One line with two local paths | Both read |
| Claude Code 2.1.322 | One line with two local paths | Both read |
| agy 1.5.31 | One line with two local paths | Both read |
| Pi 1.7.0 with `openai-codex/gpt-6.2-sol` | One line with two local paths, only the Read tool enabled | Both read |

**T3 Code** started with the project selector focused. AppShots found the
composer and pasted once. Only the PNG had a Remove button. The Markdown
filename appeared on a file attachment button inside the editor. The
[optional draft check](spec.md#verification) now checks both controls
within the same composer and requires the two filenames generated for
that run. It checks for an empty draft before copying and again just
before pasting. In a fresh chat the check recognized both files without
submitting anything.
It left the clipboard unchanged for a different title, existing files
and an existing text draft. Recheck the button labels and composer
structure after a T3 update or language change.

**Codex** was the running ChatGPT.app with bundle ID `com.openai.codex`.
The separate older Codex.app shares that ID and was not tested independently.
Run one at a time. The Claude result covers Code mode. Other modes, clients
and versions need their own receipt check.

**Antigravity** accepted the image but dropped Markdown with paired file
URLs. Its profile therefore pastes paths for pairs and raw PNG for a
screenshot alone. **Copy Window Paths** always copies paths and never types
into a terminal. Paste into an agent's prompt with access to the same
filesystem. A remote process or restricted sandbox may be unable to read
the temporary directory. Use a file-capable client in that case.

For **Copy Window Paths**, also test a PNG and a pair on a private
pasteboard with a custom temporary directory. A space, apostrophe, mixed
quotes or backslash could split one filename into several tokens or
change it. With quotes around each ambiguous path, all 12 clipboard
checks passed across six folder names, including ASCII and Unicode names.
Folders containing a tab, a newline or a Unicode line separator caused
all six writes to be declined without replacing the clipboard. These
checks parsed the text locally and opened the files. The live receipts
above used the Mac's usual temporary directory.

**Pi** listed its default model without image support. The receipt test
used an image-capable model on an already configured account for that
invocation only. The test ran in memory with no extensions, MCP, project
instructions or shell tool. Both files stayed unchanged. OpenCode 1.18.18
reported no credentials here, so its model receipt remains unverified.

### GitHub Copilot Desktop

All four formats passed end to end in the [GitHub Copilot desktop app](https://docs.github.com/en/copilot/concepts/copilot-surfaces/github-copilot-app)
1.8.0 under **Computer → Chat** on macOS 26.5.2. We tested a signed
AppShots development build from `main` after the `v0.5.0` tag on 2026-12-16.
Each shortcut test used a fresh chat, preview and one paste. A separate
test action submitted the checked draft. AppShots never pressed Send.

| Capture | What appeared in the draft | What Copilot returned |
| --- | --- | --- |
| PNG | One image attachment | Exact text painted on the blue panel |
| PNG + Markdown | One image and the inline `.md` filename | Both independent tokens in order |
| MP4 | One video attachment | All six positions and six tone frequencies in order |
| MP4 + Markdown | One video and the inline `.md` filename | All six positions, six frequencies and the Markdown-only marker in order |

For the screenshot pair, manual paste also passed in a separate chat.
Switching to New during preview left the new draft empty and the pair
on the clipboard. In both paired formats, the media had a Remove button
and the Markdown filename appeared inside Message.

Both recording tests used GPT-6.1. Each recording
used a new random sequence in an isolated AppKit window on the built-in
display. We checked the 7.84 s standalone clip and 7.83 s paired clip
locally for frame order, tone order and seeking. The prompts supplied
no answers. Copilot used local FFmpeg and Python tools to analyze the
attachments. Repeat the [recording check](#repeat-a-recording-check)
when the model, tool permissions or client changes.

The microphone was off. These tests cover synthetic app audio. Speech
recognition, video without local decoding tools, Cloud sessions, localized
controls and Copilot CLI remain unverified.

When capturing Copilot itself, the initial test already produced Markdown
after Accessibility had initialized, but included sidebar text and duplicate
headings. We couldn't reproduce the reported missing Markdown in that state.
To diagnose a missing file, turn off **Image Only**, enable **Preview Before
Sharing** and choose **Copy Window** with Copilot frontmost. The preview
shows the extracted text or the reason AppShots omitted it. Paste the pair
manually into another assistant because focusing Copilot selects it as the
next automatic destination.

## Video seeking and shortcuts in 0.5.0

On 2026-12-16, a signed development build recorded a static 1440 × 720
synthetic window on the built-in display. Apple’s image generator could
read all eight requested times in the original 29.95 s MP4, holding a
previous frame. [FFmpeg 9.0.2 input seeking](https://ffmpeg.org/ffmpeg.html#Main-options)
discarded earlier frames. It returned no image at the midpoint of a
1.69 s clip or at 25% of the longer clip. The last packet was marked
for discard at the [session end](https://developer.apple.com/documentation/avfoundation/avassetwriter/endsession%28atsourcetime%3A%29).

AppShots now repeats the last idle frame one interval inside playback.
Disabling [frame reordering](https://developer.apple.com/documentation/avfoundation/avvideoallowframereorderingkey)
also eliminated large negative video decode timestamps in these files.
Changing only reordering left the seek failure. Both revised clips passed
all five seeks. File size depends on motion. One busy 4.3 s sample grew
from 887 to 964 KB. An exact seek within the last frame can still yield
no image. To review a specific instant in a static segment, use a player
that shows the frame covering that time.

An additional packet check passed on 18 revised clips, including
short, mostly idle and moving windows. All 16 clips at least one second
long decoded at all five seek positions. On 14 earlier clips selected
to test regressions, the checker detected 12 with reordered frames and
two with a discarded final sample. These are local decoder tests.

- A click through the recording outline started six changes in position
  and tone. All six matched in order, with no 1510 Hz control tone from
  a separate process. The Markdown retained the original label after
  the click changed it. The microphone stayed off.
- Esc, menu discard, preview cancellation and clipboard replacement
  prevented delivery. A new press, **Stop and Copy** and **Stop and Copy
  Paths** finalized the correct clip. Holding through the limit kept
  review and the clipboard waiting for release. The MP4 lasted 29.96 s.
- A temporary ⌃⌥S binding supported taps and hands-free recording.
  Image Only produced a PNG with TIFF for manual copy or one MP4 URL.
  With hold disabled, even a 984 ms press produced a screenshot.
  Relaunch restored the existing two-Command shortcut. The test left
  the saved preference unchanged.
- Press the custom shortcut again during a preview, then cancel. Repeat
  after returning to the source, including two extra presses. Each of
  these cases previously opened a second review after cancellation.
  With queued presses discarded on exit, six trials including controls
  returned to the source with an unchanged clipboard and no second
  review. The next deliberate press still opened one review.
- On this authorized Mac, [modifier change notifications](https://developer.apple.com/library/archive/documentation/Cocoa/Conceptual/EventOverview/MonitoringEvents/MonitoringEvents.html)
  let AppShots check the Command chord between timer ticks. A diagnostic
  compared both methods on the same 320 synthetic overlaps of 2–52 ms
  in both key orders. Timer polling alone detected 200. The combined
  check detected 314, missing six of the 40 two-millisecond overlaps.
  Median detection time among detected presses fell from 6.4 to 2.1 ms.
  This measures shortcut detection only.
- With Image Only and no assistant selected, compare 5, 10, 15, 24 and
  52 ms overlaps on the synthetic card. Before the change, 24/30 trials
  copied the image. Afterward 50/50 copied it once and kept source focus.
  Verify both clipboard formats, image identity and cancellation. The
  fallback on a Mac without event access still needs separate testing.
- In the same Image Only setup, alternate the timing of main-thread
  checks within one build. Use 41 and 113 ms taps, four warm-ups and 40
  trials per method and shortcut. All 168 taps produced one correct copy.
  Advancing the next timer tick when work finishes reduced median time
  from capture completion to UI handling from 10.8 to 0.06 ms with both
  Command keys and 8.7 to 0.05 ms with ⌃⌥S. Median time from key down
  to copy, including the tap, fell from 129 to 122 ms and 141 to 132 ms
  respectively. Six video previews displayed the expected first frame.
  Running modal review directly inside a main-queue callback had left
  the player black even though the saved movie decoded correctly.
- In both a regular and a full-screen Space, review appeared above the
  captured window. The source could retain keyboard focus with the default
  shortcut. A single click on Cancel dismissed review and left the source
  active and the clipboard unchanged. Apple treats [activation as a request](https://developer.apple.com/documentation/appkit/nsapplication/activate%28%29).

These checks cover local recording and transfer. See the
[Copilot Desktop results](#github-copilot-desktop) for video receipt and
[earlier audio tests](#video-and-audio-in-040) for microphone checks.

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
Never change system volume. Use **Stop and Copy** for the first pass.

Hold the shortcut for ½ second, release, interact with the fixture and press
the shortcut again. Check that the border stays up, passes clicks through,
follows the original window and goes away on stop, cancel and failure.
Confirm one MP4 and the expected context, with no extra PNG. Inspect the
decoded beginning, middle and end for order, legibility and window identity.

Use the [local movie checker](.agents/skills/appshots-e2e/scripts/movie)
with the values from the fixture. It uses Python 3 and ffprobe. The optional
tone and seek checks use FFmpeg. Use one dominant pure tone at a time.
For clips at least one second long, `--seeks` checks for nonnegative,
increasing video timestamps and a usable sample in the last 100 ms. It
also requires a decoded frame at 1%, 25%, 50%, 75% and 90% in separate
processes. The packet check covers only video because AAC can start with
[priming samples](https://developer.apple.com/documentation/quicktime-file-format/appendix_g_audio_priming_handling_encoder_delay_in_aac).
Inspect the frames as well.
For example, the synthetic receipt run used the following checks with
`movie` set to the verified file from this capture.

```sh
qa=.agents/skills/appshots-e2e/scripts
"$qa/movie" "$movie" --marker "Citrine marker K72" \
  --tones 420 750 560 920 420 750 --reject-hz 1320
"$qa/movie" "$silent_movie" --silent --seeks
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
That run left desktop video interpretation unverified. The later
[Copilot Desktop tests](#github-copilot-desktop) cover motion and app audio.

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
paste or submit. CLI rows run only `--version` on tools in PATH, while
the desktop checks run. Pi is optional. A successful command means
the report ran. Inspect each status. For a local record of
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
2. Focus the intended chat, then the fixture. Check **Auto-paste** in the menu. Turn **Image Only** off and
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
   both absolute paths. For a CLI use **Copy Window Paths** and paste the line into the agent
   prompt yourself. Verify no message has been submitted. Add this question
   without either answer and send only the verified synthetic data.

   > Read only the referenced PNG and Markdown. Return the token painted on
   > the blue panel followed by the Selection token in Markdown. No edits,
   > shell commands or other files.

5. Require both answers in order. A thumbnail, filename, paste confirmation
   or upload count alone cannot establish this. Repeat with fresh tokens
   for a client that might remember the previous test. Restore the original
   focus and preview setting afterward.

For CLI automation, pass the verified synthetic reference plus the question
as **one quoted argument** in a disposable working directory. Never evaluate
clipboard text or automatically pipe the general clipboard to a provider.
These were the invocation forms used with a verified synthetic `prompt`.
Score only the final answer from [Codex](https://learn.chatgpt.com/docs/non-interactive-mode),
[Claude Code](https://code.claude.com/docs/en/cli-reference),
[Antigravity CLI](https://antigravity.google/docs/cli/headless/) or
[Pi](https://docs.pi.dev/latest/cli). For Pi, use `pi --list-models` to
choose a configured model with image support. Its `--offline` flag
suppresses automatic network activity. An explicit prompt still goes
to the provider.

```sh
codex exec --skip-git-repo-check --ephemeral --sandbox read-only --json "$prompt"
claude -p --no-session-persistence --tools Read --allowedTools Read --output-format json -- "$prompt"
agy --sandbox --print-timeout 80s --output-format json -p "$prompt"
pi --offline --no-context-files --no-approve --no-extensions --no-mcp \
  --no-prompt-templates --no-skills --no-themes --tools read --no-session \
  --model "$model" --thinking low --print "$prompt"
```

## Capture checks

Use two windows with distinct synthetic markers. Put the second at the same
size and change focus immediately after triggering. Check the PNG and the
text for the intended marker and the absence of the other one. Repeat with
a display to the left of the main display and a full-screen Space. Accept a
missing Markdown file on ambiguous focus. Reject a different document,
a strip or a desktop screenshot.

Earlier checks exercised real windows, temporary virtual displays at 1440 × 900
and 1280 × 800 (including a negative origin), and full-screen Spaces.
Physical multi-monitor hardware and every possible display arrangement
remain unverified.

| Source | What to look for |
| --- | --- |
| Chrome 159.0.8154.59 | Open [the browser fixture](tests/fixtures/chrome.html). Verify the blue page, both headings, URL and selected “Quartz on the shore”. Exclude the password and masking characters from Markdown. |
| Safari 27.0 and Firefox 160.0.1 | Use the same page as Chrome. Check page selection, including when Safari also has the address selected. In Firefox, repeat after selecting the text again. |
| TextEdit 1.20 | Use two plain-text windows with the same filename. Change the selected lines without saving and check the other document is absent. |
| Script Editor 2.11 | Open two comment-only scripts with the same name. Check selections, unsaved edits and the last visible lines without running either script. |
| Preview 11.0 | Compare a text PDF at both ends, a graphics-only PDF and a PNG with text exposed by Preview. Verify the page, selection and window independently. |
| Pages and Numbers 14.4 | With each app freshly launched, check the selected word or cell and nearby text on the first and last screens. Use a separate marker for another open document and an inactive sheet. |
| VS Code 1.151.0, earlier run | Use an isolated profile with `editor.accessibilitySupport` set to `on`. Check the selected editor marker. |
| Zed 1.30.2 | The editor exposed no usable AX text. Verified the intended document in the PNG. Expect image-only fallback on this build. |
| Terminal 2.15 | Check the active terminal's synthetic marker and visible text. |
| Ghostty 1.4.0 | Compare [visible rows and scrollback](#ghostty-viewport-checks) at both ends and in the middle, with and without a selection. |
| Finder 26.4 | Use two temporary folders. Check the window title and the correct folder's filenames. |
| GitHub Copilot 1.8.0 | Copy Window produced Markdown on New and in a populated Computer chat. Check selected text, the question and the reply. Exclude session navigation and the disk notice. |
| T3 Code Nightly | Check the current conversation and visible answer. Navigation and off-screen history should not dominate the output. |

Run `cargo test` on a logged-in Mac for synthetic window order, overlay,
content ordering, protected fields, shortcuts, retention, pasteboard formats
and stale-write checks. The native test uses a private pasteboard. See
[the spec](spec.md) for the optional T3 draft-only check.

### Ghostty viewport checks

On macOS 26.5.2 with a built-in 2× display, a local Rust driver exercised
AppShots window matching, ScreenCaptureKit and Markdown extraction in an
isolated Ghostty 1.4.0 process. Compare the numbered rows in each PNG
with the Markdown independently. These checks bypassed the shortcut,
clipboard and assistant delivery.

1. Start with a clear history in a 100 × 34 terminal at 14 pt. Print 241
   numbered diagnostic lines shorter than 60 characters. Put an emoji
   on the last line and omit the final newline. Use Ghostty's `scroll_to_top`,
   `scroll_to_row:107` and `scroll_to_bottom`. Previously the ends gave
   20 lines and the middle gave no terminal text. The updated Markdown
   matched rows 1–34, 108–141 and 208–241. Drag over an eight-character
   marker including a trailing space on the sixth row. All three direct
   selections matched. At 11 and 16 pt, the middle excerpts matched
   42 and 24 rows. A 12-row window excluded the eight earlier lines.
2. Repeat with a 256-line stack trace and compiler diagnostic. The final
   34 rows preserved indentation, CJK, a combining accent and emoji.
   Put different markers in two side-by-side panes and a second tab.
   In the original check, only the focused pane's output appeared in
   Markdown. The PNG included both visible panes. See the newer
   [split and tab checks](#ghostty-splits-and-tabs) for the prototype.
3. In Vim 9.1, move from the first to last page of a 150-line file.
   Both captures included 32 file rows and the status line. LazyGit
   0.66.3 included its bottom controls and stash section. Claude Code
   2.1.322 was limited to the offline theme picker, where the 20-line
   fallback retained the theme choices. No prompts were submitted.
4. Print 120 lines that each wrap onto a second row, followed by one
   short final line without a newline. The middle page
   fell back to selection only or pixels alone. At the bottom, the
   20-line fallback included three earlier line starts beyond the 17
   visible ones. Disabling the scrollbar also left just the selection
   or pixels. Large vertical padding can prevent a match.
5. Emit 20 numbered lines a second and capture eight times in quick
   succession. The last Markdown line was 2–12 lines behind the PNG
   in one run and 2–9 in another. Pause after output settles or select
   the exact diagnostic.

Ghostty's [scroll view](https://github.com/ghostty-org/ghostty/blob/v1.4.0/macos/Sources/Ghostty/Surface%20View/SurfaceScrollView.swift#L350-L367)
adds the same padding to the viewport and history. AppShots estimates
row height from the logical line count and checks that the difference
in heights and the scroll offset correspond to whole rows. This is a
heuristic. Soft wraps, trailing blank rows, font metrics and stale text
can defeat it. Retest when Ghostty changes scroll geometry, its
[500 ms cache](https://github.com/ghostty-org/ghostty/blob/v1.4.0/macos/Sources/Ghostty/Surface%20View/SurfaceView_AppKit.swift#L253-L296)
or the [Accessibility ranges](https://github.com/ghostty-org/ghostty/blob/v1.4.0/macos/Sources/Ghostty/Surface%20View/SurfaceView_AppKit.swift#L2366-L2425).

### Screenshot performance

On a built-in 2× display running macOS 26.5.2, compare the
[screenshot configuration](https://developer.apple.com/documentation/screencapturekit/scscreenshotconfiguration)
with the stream-based still API. Rotate both configurations with both
PNG writers. The new writer uses ImageIO's lossless
[Sub and Up filters](https://developer.apple.com/documentation/imageio/kcgimagepropertypngcompressionfilter).
Use the same synthetic windows, freeze animations, and compare decoded
RGBA bytes and embedded color profiles. Let transient scroll bars fade.

Across eight windows from 746 × 458 to 3,382 × 2,174 pixels, all eight
settled images matched. Median time from window preparation through PNG
and context fell from 36 to 33 ms for a text window, 67 to 63 ms for a
translucent window, and 119 to 112 ms for a dense pattern. Each median
uses 30 samples after one warm-up per configuration. These measurements
exclude launch, preview and paste. Both APIs ran on macOS 26. Earlier
macOS releases still need testing on their own hardware.

**Image Only and slow windows.** Open a single 880 × 592 point AppKit
window. Alternate builds with and without a source Accessibility query.
Have its window title getter answer immediately, wait 32 ms or stall for
750 ms. The median time through PNG encoding stayed near 52 ms with
an immediate response, fell from 99 to 53 ms with the short delay and
fell from 331 to 55 ms with the stall. The stalled query timed out before
the full delay. In all 168 measured captures the PNG matched the control
byte for byte and there was no Markdown. With two windows, even if one
looks like a badge, AppShots still resolves focus before capture.

**Image-only manual copy.** On the same Mac, alternate two writes of a
single screenshot to a private pasteboard. Compare decoding its PNG in
AppKit with converting the retained frame using Accelerate and the PNG's
color profile. In seven fixtures the PNG and TIFF bytes matched their
respective baselines in all 112 pairs, including a translucent window.
Retain [straight alpha](https://developer.apple.com/documentation/appkit/nsbitmapimagerep/format/alphanonpremultiplied)
and the embedded profile when repeating this check. A direct bitmap copy
changed the TIFF alpha flag and included a display-specific profile.

Median write time fell from 1.8 to 0.9 ms for a 746 × 458 window, 9.4 to
4.0 ms for the translucent window, and 17.4 to 4.4 ms for a 2,422 × 1,404
dense pattern. Each median covers 15 samples after one warm-up. These
measurements exclude capture. Clients receiving PNG alone, file URLs or
paths skip TIFF conversion entirely.

**Preview.** Rotate the draw order on each frame. Compare an AppKit
image decoded from the PNG with an [image built from the frozen
frame](https://developer.apple.com/documentation/appkit/nsimage/init%28cgimage%3Asize%3A%29-8oznv).
In a 490 × 252 point image view, the rendered pixels matched in all
126 comparisons across seven synthetic windows. Median time to prepare
the image and draw it once fell from 14.7 to 3.7 ms for a text editor,
34.3 to 4.7 ms for the dense pattern and 49.0 to 7.3 ms for the largest
window. Each median covers 17 draws after one warm-up. These figures
exclude capture, PNG encoding and opening the review panel.

**Repeated capture.** On macOS 26, alternate the two screenshot APIs
every 1.5 seconds while switching between two windows at four sizes.
Check the colors, a covered region, child-window exclusion and a private
paste. In three hours each API passed 3,598 of 3,600 attempts. During
rapid Space changes, four attempts returned ScreenCaptureKit error
`-3811` and no image. Two immediate diagnostic retries also failed.
AppShots leaves the clipboard alone on a failed screenshot. Switch to a
stable Space and capture again.

In a separate 80-minute run, capture once a second, alternating between
a translucent red window and a blue one with a green child at four sizes.
Write PNG alone 2,400 times and PNG with TIFF 2,400 times to a private
pasteboard. All 4,800 previews matched the PNG dimensions. The center and
four corner samples agreed across formats within one level per 8-bit
channel. Each TIFF kept the PNG's color profile. Each paste into an AppKit
rich text view produced one attachment, and AppShots detected the next
clipboard change every time. This exercise used the macOS 26 screenshot API.

### Browser viewport checks

On 2026-12-16, signed development builds on Apple silicon, macOS 26.5.2,
captured [a synthetic page](tests/fixtures/viewport.html) on the built-in
Retina display. The table combines 19 viewport cases with 40
[form cases](#single-line-fields-and-protected-text) per browser. A pass
requires both visual markers, the right source, nearby text, the expected
selection or omission, and no excluded text. The 531 images all contained
both markers. The differences were in the Markdown.

| Browser | Original repeat (a986648) | Updated first | Updated repeat | Median repeat time, original → updated |
| --- | ---: | ---: | ---: | ---: |
| Chrome | 16/59 | 59/59 | 59/59 | 167 → 139 ms |
| Firefox | 16/59 | 33/59 | 59/59 | 169 → 141 ms |
| Safari | 0/59 | 59/59 | 59/59 | 172 → 138 ms |
| **Total** | **32/177** | **151/177** | **177/177** | |

For the first capture, open each case in a fresh Chrome or Firefox
profile or a new single-tab Safari window. For the repeat, switch away
and back in Chrome and Firefox so the fixture reselects the text. Safari
keeps the same selection. Alternate the order of builds on the same loaded
page. Time from source preparation until the PNG and Markdown are ready,
excluding preview and paste. These are capture checks on synthetic pages.
See [tested destinations](#tested-destinations) for independent model receipt.

To reproduce individual cases, open the local file with the indicated URL
fragment and reload it. Keep another tab with a different marker open in
Chrome and Firefox.

| Fragment | Compare the image with the Markdown |
| --- | --- |
| `#top`, `#middle`, `#bottom` | Find both headings, the exact “Quartz on the shore” selection, the center paragraph and footer among 2,300 rows. Reject `FAR-OFF-SENTINEL`, the hidden sentinel and the other tab. |
| `#sticky`, `#nested`, `#reverse` | Repeat the middle check with pinned items, a nested scroll region and reversed row order. In the first two, also expect “Tidal forecast” and “Current bulletin”. |
| `#editor` | The selection starts with two spaces, includes a blank line and ends with a tab followed by “return 🦀”. Check both adjacent lines and exclude the distant prefix and suffix. |
| `#plain`, `#plain-top`, `#plain-end`, `#plain-long` | Check the exact selection with “Center paragraph” above it and “Important footer” below. Exclude every distant marker. The final line in the end case must survive. |
| `#plain-caret`, `#plain-blur` | Check a caret without a selection, then an unfocused text area. Reject distant text and a Selection block in both. Firefox can still expose the previous range after blur. AppShots checks which control owns it. Chrome can omit the unfocused value. |
| `#rich`, `#rich-scroll` | The highlighted phrase spans several inline styles. Check the exact phrase and surrounding paragraphs without the scrolled-out prefix. |
| `#overflow`, `#clipped` | Keep visible text below a short container. Exclude the marker clipped above a scrolling container. |
| `#frames` | Two embedded pages have independent selections. Never label “Older choice” as the current selection. It remains visible page text. |
| `#password` | The password is selected. Expect readable page text, no selection block, no password and no string of masking bullets. |

With Accessibility active, compare each build on the same loaded page
and alternate which build goes first. The baseline (a986648) passed
10/57 cases across the three browsers. The updated build passed 57/57.
Both found the expected visual markers in all 57 images. The Markdown
check required the expected selection or omission, nearby content, URL
and no password, hidden text, distant marker or unrelated tab marker.
Safari used a separate single-tab window. These counts describe the 19
fixtures, including the known omissions above.

First capture is a separate test. Chrome and Safari passed all 19 cases
each. In a new Firefox profile, 15 selections made before the first
capture were missing until the fixture selected the text again. All
19 first shots still had the page URL and headings. Firefox [activates Accessibility
on a role query](https://github.com/mozilla-firefox/firefox/blob/main/accessible/mac/Platform.mm#L425-L445)
and [returns its cached selection](https://github.com/mozilla-firefox/firefox/blob/main/accessible/mac/MOXTextMarkerDelegate.mm#L235-L240).
On some first reads Firefox listed 2,303 children before the page had
dimensions. Waiting for a visible page recovered the headings within
the original budget. Its [first glyph query can request a cache](https://github.com/mozilla-firefox/firefox/blob/main/accessible/base/TextLeafRange.cpp#L2278-L2286)
and return an empty rectangle. Retrying that initial miss recovered the
neighboring lines on the first shot in all seven plain-text fixtures.
AppShots leaves the browser's selection alone.

The previous build exhausted the 900-node budget before reaching the
middle panel in Chrome and Safari. Firefox initially supplied pixels alone.
The updated walk reached the panel in 51–76 checks across all nine page
positions and browsers. Chrome clamps scrolled rows to an edge. Firefox and
Safari supplied positions beyond the viewport. For large sibling lists
AppShots probes the edges to skip runs of clipped rows. Unusual reading
orders and missing geometry can still produce incomplete context.

The first version of that search missed pinned items. A second comparison
used 11 layouts per browser with variations on sticky headers and footers,
nested scrolling, grids, gaps and reversed order. After reselecting, the
number with complete nearby text, no distant markers and no truncation
rose from 10/33 to 33/33. Both pinned items survived in 12/12 applicable
cases, up from 0/12. The updated walk used 54–94 checks. Median time in
Accessibility fell from 63 to 26 ms in Chrome, 67 to 22 ms in Firefox and
48 to 24 ms in Safari. These timings exclude the screenshot and paste.

**Chrome timing.** Alternate builds with a fresh profile and the
[small fixture](tests/fixtures/chrome.html) in a 1,000 × 654 window,
then capture twice. Across ten profiles per build, median time from
source preparation to PNG and Markdown ready changed from 2,294 to
102 ms on the first capture and 112 to 88 ms on the second. All 40
captures preserved both headings, URL and selection and excluded the
password, mask and other tab. Timings exclude app launch, preview and
paste. [Chromium's application role query](https://chromium.googlesource.com/chromium/src/+/refs/heads/main/chrome/browser/chrome_browser_application_mac.mm#363)
avoids the two-second delay on its enhanced-UI request. AppShots retains
that request as a fallback for a slow renderer.

**Scrolled `height: 100%` app roots in Chrome.** Single-page web apps
(for example, React roots with `height: 100%` and `overflow: visible`)
scroll their outer wrapper `AXGroup`s above the viewport once the page
scrolls past one screen height, causing Chromium to clamp those wrapper
groups to a 1-point strip at the top edge even while their inner content
fills the viewport. AppShots now traverses a bounded chain of clamped
`AXGroup` wrappers without reading their labels or shrinking the
viewport (while still pruning clamped leaves and non-group controls
immediately) and restores viewport bounds against `page_bounds` when a
Chromium descendant group intersects the narrowed viewport and extends
into the visible page.

Safari exposed an independent location-bar selection and a page marker
pointing inside a secure field. Checking both marker endpoints removed the
masking bullets. In the editor, [WebKit can return an unavailable range](https://github.com/WebKit/WebKit/blob/main/Source/WebCore/accessibility/cocoa/WebAccessibilityObjectWrapperBase.mm#L562-L588)
and [Firefox can report the entire buffer](https://github.com/mozilla-firefox/firefox/blob/main/accessible/mac/mozTextAccessible.mm#L108-L112).
Chrome reported 9,050 characters for a selection starting at UTF-16 offset
32,334. A bounded range request verified against the selected string
recovered nearby text in both Chrome and Safari. Repeat after browser or
macOS updates, particularly when range or marker support changes.

**Scrollable editors.** A separate comparison put the selection near the
top, middle and end of plain text areas and in a longer buffer. Across the
12 browser and position pairs, an earlier version included 389 distant
test rows. The updated build included zero and kept both neighboring lines
and the exact selection in all 12. In Firefox a bounded search uses
[character bounds](https://developer.apple.com/documentation/applicationservices/kaxboundsforrangeparameterizedattribute).
In Safari, [screen positions](https://developer.apple.com/documentation/applicationservices/kaxrangeforpositionparameterizedattribute)
inside the editor work even when a point over the scroll bar reports
offset zero. Chrome supplied empty bounds and [a whole-value range](https://github.com/chromium/chromium/blob/main/ui/accessibility/platform/browser_accessibility_cocoa.mm#L1941-L1967).
An excerpt at the caret can still include off-screen lines. An unfocused
Chrome field with 144 distant rows lost its value. In `#plain-blur` the
field label remained available.

In rich editors, WebKit sometimes shifted the selected string by one
character per paragraph break. Its [text markers](https://github.com/WebKit/WebKit/blob/main/Source/WebCore/accessibility/mac/WebAccessibilityObjectWrapperMac.mm#L3905-L3945)
identified the correct selection. Using paragraph positions also removed
28 distant rows in Chrome and 64 in Firefox on the scrolled fixture.
Check rich text after changing browser or editor versions. Safari omitted
a scripted selection in a separate shadow-root example.

**Page structure.** A group can be smaller than its visible text.
AppShots checks [which element occupies the text position](https://developer.apple.com/documentation/applicationservices/1462077-axuielementcopyelementatposition)
inside the page. [Chromium's first answer can be approximate](https://github.com/chromium/chromium/blob/main/ui/accessibility/platform/browser_accessibility_manager.cc#L2106-L2137).
Bounded repeat checks and a frame check passed 17 Chrome cases including
visible overflow and clipping on every side. In the two-frame test Chrome
identified the active selection. Firefox did not expose it after scripted
selection, and Safari reported conflicting selections while the location
bar held focus. Both omitted the Selection block.

**Double-click selections.** Open the [selection fixture](tests/fixtures/selection.html)
and reload it with each fragment. The page never sets a selection. Capture
once before clicking. Double-click “Quartzite” and capture twice. Compare
the highlight in the PNG with the exact Selection block in Markdown. Check
that the surrounding paragraphs remain and the URL belongs to the outer page.

| Fragment | Location of the word |
| --- | --- |
| `#ordinary`, `#field` | A paragraph or a text field in the main document |
| `#shadow`, `#shadowclosed`, `#shadowedit` | An open or closed shadow root, then an editable element in an open root |
| `#shadowfield`, `#shadowarea` | A text field or text area in a shadow root |
| `#frame`, `#framefield`, `#frameedit` | A paragraph, text field or editable element in one embedded document |

All 30 initial captures had no selection. After a simulated mouse
double-click, all 60 captures had the visible highlight and the exact
word. This includes the Safari shadow root and the Firefox frame. The
first capture in this experiment had already started Accessibility.

In 20 more fresh Firefox profiles, double-clicking *before* starting
Accessibility gave a visible highlight and the surrounding text, but
no Selection block. Simply double-clicking again worked in four of ten
cases. In the other ten profiles, clicking the nearby “Center paragraph”
once to clear the highlight before double-clicking the word again worked
in all ten. This also got Firefox to report focus inside the text fields.
If a selection is missing, cancel the preview, click outside the field,
then select again. AppShots never simulates these clicks during capture.

### Single-line fields and protected text

Open the [forms fixture](tests/fixtures/forms.html) in the same browsers
and repeat each fragment after Accessibility starts. The first shot in
a fresh Firefox profile can still lack a selection. Both builds captured
the headings in all 120 cases. The baseline passed 22 of 120 combined
image and Markdown checks. Safari supplied a selected address in all
40 baseline cases. The updated build passed 109 of 120 on first capture
and all 120 on repeat, including the deliberate omissions below. All 11
first-pass misses were Firefox selections. Two narrow inputs also lacked
the words beside the selection until it was made again.

| Fragment | Expected result |
| --- | --- |
| `#field`, `#search`, `#readonly`, `#unicode`, `#arabic` | Check the highlighted phrase and surrounding text, including right-to-left text. |
| `#narrow`, `#narrow-blur`, `#combo`, `#combo-blur` | Check the center of a long, horizontally scrolled field with and without a suggestion list. After blur, exclude the previous selection. All four cases must exclude distant markers. |
| `#bullet-field` | Preserve the leading bullet and the selected text in an ordinary field. |
| `#amount`, `#amount-blur` | Keep the visible number in both. Chrome and Safari expose its selection when focused. Firefox can expose only the digits. |
| `#mask-disc`, `#mask-circle`, `#mask-square`, `#mask-blur`, `#mask-single`, `#mask-unicode`, `#mask-all` | The page uses CSS to obscure an ordinary text input. Reject its literal value and masking characters, including during a selection across the field. |
| `#mask-number`, `#mask-number-blur`, `#mask-number-all` | Omit masked digits while selected, after blur and when the selection crosses the field. |
| `#mask-area-all`, `#mask-combo-all`, `#mask-rich-all`, `#mask-list` | Exclude masked characters from a text area, a field with suggestions and an editable region. Keep the selected bulleted list above a masked field. |
| `#mask-number-far-all`, `#mask-combo-far-all`, `#mask-rich-far-all` | A selection crosses 130 rows. Exclude the literal and mask from a field midway through the selection, far below the visible area. |
| `#password`, `#passwordblur`, `#offblur` | No selection or masking characters, even after focus leaves the field or the field scrolls out of view. |
| `#selectall`, `#reverseall`, `#shortall`, `#richall`, `#offscreen` | The selection crosses a password field. Chrome and Firefox omit the selection. Safari returns both ordinary paragraphs without the protected value or mask. |
| `#list`, `#dots`, `#adjacent` | Keep genuine bullets. Firefox can map the start of the adjacent line to the preceding secure field. AppShots then keeps the line as visible text and omits the selection. |

In Chrome and Firefox the baseline included one mask character per
password character in 14 of 16 protected cases. The updated build did
so in zero. Neither build included the literal test password.
[Chromium](https://github.com/chromium/chromium/blob/main/ui/accessibility/platform/browser_accessibility_cocoa.mm#L2672-L2695)
and [Firefox](https://github.com/mozilla-firefox/firefox/blob/main/accessible/mac/MOXTextMarkerDelegate.mm#L265-L282)
can order two text markers. Compare the ends of a selection against
each protected field before requesting the selected string. Numeric
character offsets can be local to separate controls.

Ordinary inputs styled with
[`-webkit-text-security`](https://developer.mozilla.org/en-US/docs/Web/CSS/Reference/Properties/-webkit-text-security)
can still expose their value. Across 17 masked inputs and selection
patterns per browser, the baseline included the literal or its mask in
48 of 51 cases. In 26 it included the complete literal value, 13 each
in Safari and Chrome. The updated build included neither in any of the
51 cases, on the first capture or the repeat.

For ordinary web text controls, check the first character of the
[attributed string](https://developer.apple.com/documentation/applicationservices/kaxattributedstringforrangeparameterizedattribute)
before reading the value. If it looks masked, inspect up to 32 UTF-16
units to distinguish a list from repeated bullets, circles or squares.
Safari also exposed the literal through the plain range API.

A [number field can appear as a stepper](https://github.com/chromium/chromium/blob/main/ui/accessibility/platform/ax_platform_node_cocoa.mm#L979-L980).
Firefox exposed its rendered characters only through attributed text
markers. Its text-field search missed steppers and some editable regions.
Checking only visible fields left the mask in all three long selections
in Firefox and the long rich-text selection in Safari. All four now
omit it. AppShots asks [Firefox for each symbol's owner](https://github.com/mozilla-firefox/firefox/blob/main/accessible/mac/MOXTextMarkerDelegate.mm#L436-L477)
using the position immediately after that character. It also checks
Safari's positions. WebKit counted one fewer character than appeared
in the long rich-text selection. AppShots discards the selection when
the positions disagree or more than 32 symbols need checking.

These checks depend on the browser reporting the rendered characters. A custom
control can still expose sensitive text, and a genuine run of mask
characters can hide a field. Keep the preview on for sensitive windows.

All three browsers could expose distant text in the narrow control.
Chrome and Firefox reported the full buffer as visible. WebKit returned
an unavailable range. A short excerpt around the active selection kept
both neighboring words. For a short WebKit field the glyphs can fit even
if the border extends one point past the parent. Check that the glyphs
fit both the control and the visible area.

Use the [local scorer](.agents/skills/appshots-compat-research/scripts/browser-case)
for any of the three pages. It checks the Markdown and prints only pass
or fail for each property. It expects the file URL of the fixture in
this checkout. For a local copy, supply its path with `--page`. It
compares the full path and any reported fragment without opening a URL
from captured text. Check the PNG separately. Repeat after browser or
macOS changes to field roles, marker ordering or focus.

```sh
score=.agents/skills/appshots-compat-research/scripts/browser-case
"$score" firefox forms narrow-blur "$markdown"
"$score" chrome viewport rich-scroll "$other_markdown"
"$score" safari selection shadowclosed "$after_double_click"
```

### Native applications and editors

The same run used the [editor fixture](.agents/skills/appshots-compat-research/references/editors.md)
with two 820 × 515 TextEdit windows. Both saved and unsaved selections
preserved Unicode, leading spaces, a blank line and a tab. The disk still
contained the saved version. Scrolling each window to the bottom exchanged
the nearby marker for the distant one. In four of six pre-fix snapshots an
untitled 53 × 48 badge would have won the pixel fallback. The updated
fallback chose the document in all six repeats.

Script Editor 2.11 passed the same saved, unsaved and scrolled cases in
two comment-only documents. The earlier capture missed the document in
all four selection cases. The new captures preserved the selected lines
and the nearby marker from the active window. After scrolling, the PNG
and context both showed the distant marker. Undo restored both original
buffers and the files on disk stayed unchanged.

**Multiple selections.** In both editors,
[AXSelectedTextRanges](https://developer.apple.com/documentation/applicationservices/kaxselectedtextrangesattribute)
exposed disjoint ranges while the singular attributes returned only the
first. Test a single selection, two runs separated by a blank line,
whitespace plus an indented line with an emoji, three runs including a
distant fragment, an initial caret plus a selection, and empty carets.
Across the two TextEdit windows the earlier result was exact in 4 of 12
cases. Both editors passed all 12 cases twice after the change. Only the
selected fragment from the distant line appeared, with no text from the
other document. Check the separate numbered blocks and repeat after
changing a range mid-read to verify that the set is discarded.

An AppKit test editor also withheld individual attributes and reported
whole-buffer, empty or invalid viewports. The same ten cases included
nine nonempty selections and eight usable viewports, including one with a
caret. Exact selection improved from 6/9 to 9/9 and nearby text from 3/8 to 8/8.
Unrelated document prefixes fell from five to zero. AppShots uses
[range-based Accessibility requests](https://developer.apple.com/documentation/applicationservices/carbon_accessibility/parameterized_attributes)
and rejects a changed range. Separate controls checked protected ancestry,
wrong geometry, changed title, missing text and a stalled responder.

- **Finder 26.4.** Scroll two 183-file folders to the bottom in list view.
  The earlier walk reached its limit without any filenames. Visible rows
  recovered the selected file and its neighbors in both folders. The icon
  view control also passed. Unfocused outlines labeled “sidebar” were
  omitted in the tested English UI. Other localizations need checking.
- **Preview 11.0.** Open two PDFs with different document and page markers.
  Use [Text Selection](https://support.apple.com/guide/preview/prvw1499/mac)
  and double-click a word on the last page. In a 180-page file, the PNG
  and Markdown both showed the page 180 marker and the exact selected
  word. Returning to page 1 changed the nearby text. Preview can retain
  an off-screen selection. The window title already identified the page.
  Restricting extraction to the PDF document reduced visits from 99 to
  46 on page 180. Select All produced 12,288 bytes of selection text,
  including the truncation mark. A graphics-only PDF no longer produced
  an attachment made of viewer labels. A PNG opened separately still
  exposed its text via Accessibility. Retest when the document container
  or page [roles](https://developer.apple.com/documentation/appkit/nsaccessibility-c.protocol/accessibilityrole)
  change. This check used local files with a `.pdf` extension.
- **Pages and Numbers 14.4.** Launch each with a synthetic
  [imported document](https://support.apple.com/en-us/105050) and no
  previous windows. Before the first capture the focused scroll area had
  empty [contents](https://developer.apple.com/documentation/appkit/nsaccessibilityprotocol/accessibilitycontents%28%29).
  The old build returned formatting controls and no body markers. A brief
  request for `AXEnhancedUserInterface` exposed the layout. The flag was
  restored on both apps and a separate check kept a pre-enabled flag on.
  This is observed behavior. Repeat on app updates.
  - In a five-page DOCX, double-click a unique word on page one and then
    page five. Each appeared in the selection and with its own nearby
    lines. Pages reported focus on multiple text areas. Using the focused
    element and the text bounds excluded the preceding page's paragraph.
    A partially visible text area can still include off-screen text.
  - In an XLSX with a header and 164 data rows, click A8 and press
    Command–Down after capturing. The selected cell appeared once at
    each end. The final view contained data rows 144–164. Neither a
    separate sheet nor a second workbook's markers appeared.
- **T3 Code Nightly.** With the sidebar hidden in a full-screen synthetic
  conversation, the question and both parts of the visible reply appeared
  once in the Markdown. The image contained the same visible exchange.
  The [sidebar](https://github.com/pingdotgg/t3code/blob/main/apps/web/src/components/AppSidebarLayout.tsx#L491-L494)
  exposed a navigation landmark when restored. This check did not test a
  long, virtualized transcript.
- **Terminal 2.15 and Ghostty 1.4.0.** Both captured the current diagnostic
  and final line after 240 earlier lines. Ghostty's Accessibility API
  reported the whole history as visible and cut off a Unicode tail.
  The selected range pointed to unrelated lines. Four direct selections
  matched at the bottom, one page up, the top and the bottom again.
  See [Ghostty viewport checks](#ghostty-viewport-checks) for the updated
  scrollback behavior and remaining limits.
- **Zed 1.30.2.** In an isolated profile, the PNG showed the saved,
  unsaved and scrolled states. The default tree exposed no editor text.
  [Experimental accessibility](https://github.com/zed-industries/zed/blob/v1.30.2/crates/zed/src/main.rs#L98-L101)
  added groups and buttons but no live text. The earlier build attached the
  same 385-byte description for all three states. The updated build keeps
  just the PNG. Retest when Zed exposes a live editor or text markers.
- **Coverage limits.** VS Code was absent. Xcode 26.6 requested component
  downloads before opening the fixture. Keynote 14.4 required accepting
  license terms. This run left installation and license choices untouched.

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

## Automatic targeting in 0.5.0

When both permissions are available, the camera menu shows the most
recently focused supported desktop app.
Tested on macOS 26.5.2 with T3 Code, Codex, Claude, Antigravity and GitHub Copilot.
An unrelated source preserved each selection. Launching on the fixture with
an old saved T3 preference copied locally. Both manual copy actions preserved
focus. During a synthetic recording, switching from T3 to Claude left the
MP4 and Markdown in T3 once and kept Claude as the next target.

A separate test build mapped the T3 profile to a disposable two-window
AppKit fixture. Changing windows during preview produced “Chat changed.”
Quitting during preview produced “Last assistant unavailable” and cleared
the target. Both left the fixture PNG and Markdown on the clipboard.
These checks cover routing and draft delivery. The earlier model results above are separate.

**Permission changes.** A test build simulated denied preflight checks
without changing any macOS grants. With Screen Recording alone and a
remembered assistant, the earlier preview still offered to paste. It
copied a PNG and reopened Setup when the paste failed. The new menu
shows **Copy only** and the preview says **Copy**. The shortcut and
**Copy Window** both left PNG and TIFF on the clipboard. **Copy Window
Paths** left one local PNG path. Focus returned to the source in all
three cases. Cancel kept the previous clipboard. Simulating a missing
Screen Recording grant opened Setup without copying. After both checks
passed, the same receiver got one paste with the PNG and Markdown.
Retest on a fresh macOS account to check the actual system dialogs.

**Fast app switching.** Alternate two disposable receivers. Focus the
source after 0, 3, 12, 36, 90 or 170 ms, then immediately open the camera
menu. Verify that the status item is selected before reading its label.
The menu initially showed the previous receiver in 21 of 180 trials,
all at 0 or 3 ms. Waking the UI on workspace activation corrected all
180. In a separate test, trigger the shortcut instead of opening the
menu and cancel the preview. Both builds named the correct receiver in
all 60 trials each and left the clipboard unchanged.

### Composer changes and clipboard ownership

On 2026-12-16 the signed test build used two disposable AppKit receivers.
Each had two same-title windows, a search field and one or two composers
matching the T3 placeholder. Only the test build substituted their bundle
IDs. Each field counted paste calls. The receivers had no send action.
Use the [focus matrix](.agents/skills/appshots-compat-research/references/harnesses.md)
and repeat these cases after changing activation, discovery or clipboard code.

| Change during review | Result |
| --- | --- |
| Add a second composer with the search field focused, or focus the new composer | The earlier build pasted into the first field. The new build skipped the paste. |
| Give the original composer a protected parent before or after the shortcut | Previously accepted. Now rejected. |
| Disable the enclosing scroll area but leave the composer enabled | The receiver previously accepted a paste, even with the disabled parent. Now the pair stays on the clipboard. |
| Withhold a second scroll area's child list while it still has contents | An incomplete search previously selected the first composer. Now AppShots skips activation and paste. |
| Make the first composer appear during preview after a completed search found none | The earlier search retried and pasted. Now AppShots leaves the source active and asks for a manual paste. |
| Start with two composers and focus one before capture | One paste reached that composer. With neither focused, discovery reported ambiguity in 9 ms, down from 3,032 ms of retries. |
| Change the title, switch windows, quit, start a second instance or disable Paste | No paste. The synthetic PNG and Markdown remained readable. |
| Switch assistants | The original received one paste. The newer choice remained next. |
| Cancel, or replace the clipboard before approval | No paste or overwrite. Both manual copy actions kept the source active and preserved the next target. |

Hold Shift while approving to separate the clipboard write from the paste.
Release it after one second for a positive control. In separate runs, replace
the clipboard, switch apps, change the title, protect the editor or keep
Shift down past two seconds. Only the control pasted. AppShots carries
the [pasteboard ownership count](https://developer.apple.com/documentation/appkit/nspasteboard/changecount)
from the write to the last check. A later process can still race the
receiving app after the request.

**Delayed Paste.** Switch assistants during preview. A 150 ms limit on
menu validation left the files for manual paste in two of 11 trials.
In a longer diagnostic run, the receiver took about one second to enable
Paste in five of 27 trials. Looking up the menu again did not eliminate
the delay. AppShots now checks immediately and waits up to 1.15 seconds
only if the command is disabled. The original receiver then got one
paste in all 30 trials, including six that took over a second. The
other receiver stayed selected for the next shortcut.

Repeat with **Edit → Paste** and **Édition → Coller**. Enable the item
65, 800 or 1,010 ms after activation. Both menus delivered once at
each delay. At 1,600 ms neither delivered. For the translated command
the earlier shortcut fallback could report a request even with Paste
disabled. The native `paste:` identifier was present in T3, Codex and
Claude. Antigravity exposed the English title with a different identifier.
Retest other languages and apps that customize the action.

While Paste is disabled, type one character or click inside the same
composer. Both actions canceled the request, even with unchanged focus
and clipboard. AppShots compares [Quartz event counts](https://developer.apple.com/documentation/coregraphics/cgeventsource/counterforeventtype%28_%3Aeventtype%3A%29)
before the request. It does not inspect keystrokes or mouse locations.
Events directed straight to a process can bypass the session counts,
so retain the independent checks on focus, clipboard and destination.

For timing, use 24 image-only taps per build with preview off and an
84 ms chord. Alternate the receivers, starting half the trials in a
search field. The baseline and the build with the checks above each
reached the intended composer exactly once in every trial. Median time
from clipboard write to paste request fell from 53.5 to 19.3 ms. The
new build checks readiness immediately, then backs off while waiting
for focus or key release. These local timings exclude attachment
ingestion and model processing.

**Long transcripts in web-based assistants.** When an assistant window
is in the background and focus is outside its composer (for example, on
a link after opening a browser), the full-window Accessibility walk can
exceed its 1,500-node cap on long conversations and fail closed with
`Copied · Couldn’t verify the composer · Paste manually`. AppShots now
queries each `AXWebArea` directly via `AXUIElementsForSearchPredicate`
(`AXTextFieldSearchKey`, capped at 256 text controls) and falls back to
the bounded tree walk only when a web view reports the predicate as
unsupported (`-25205`, `-25208`, or `-25213`). Overflow, timeouts and
other errors still fail closed. On live Electron windows (T3 Code,
Codex, Claude and Antigravity), outer traversal dropped to 9–15 nodes
in 1.3–2.1 ms instead of walking over a thousand transcript elements.
GitHub Copilot (WebKit) was not running during this check and remains
to be re-verified live.

**Assistants that just started.** On 2026-12-23, on macOS 26.5.2 with Antigravity
2.43.0 and Claude Desktop 19.56994.1, the first capture after an assistant
started stayed on the clipboard with `Copied · Open a chat and press ⌘V`.
Electron builds its Accessibility tree only after `AXManualAccessibility`
is set. In three cold trials Antigravity exposed its page 2.06 s after the
request. Before that the window had no `AXWebArea`, so the single search
finished empty. Claude exposed nothing within eight seconds while its window
was off screen. AppShots now makes the request when an assistant gains focus
and waits up to four seconds for a page before searching it. After resetting
Antigravity to the cold state, `--check-clients` missed the composer in three
of three runs with the earlier build and found it in three of three with the
new one. These checks cover discovery. Separately, a
screenshot of AppShots Settings and its Markdown both reached Claude
Desktop's Code tab with the new build.
Retest T3 Code, Codex and GitHub Copilot, which were not running.

**Missing menu bar icon.** The same day, the icon was absent from the installed sandboxed build.
Its launcher used `execve()`, which changes the process's pid version, and
Control Center rejected the item about once a second with `process has
mismatched pid version`. Loading the worker in-process fixed it. To check
a build, look for that message in `log show --last 1m`.

## Add a client

Follow the [harness guide](.agents/skills/appshots-compat-research/references/harnesses.md)
for transport experiments, bundle registration, composer recognition, CLI
support and regression checks. Record the version and evidence for each stage.
