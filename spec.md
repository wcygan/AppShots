# AppShots

AppShots is a macOS utility written in Rust. Tap the shortcut for a screenshot
or hold it for half a second to start a narrated window recording. AppShots pairs
either with readable Markdown context and pastes into an assistant draft
or copies the result for another app or terminal agent.
The assistant should be able to see the window and read the relevant text
without you having to describe the screen or copy passages by hand.

The product reference is [OpenAI's Appshots](https://learn.chatgpt.com/docs/appshots).
We want the same frontmost-window capture experience across chat apps,
desktop coding tools, and terminal agents. AppShots needs no account, model, or connection to a chat service.

## Using AppShots 0.5.0

Run `sh run.sh` on macOS 14.4 or later to build, sign and restart the menu bar
app. Finish any capture first. When switching from ad hoc signing, macOS
may ask for Accessibility and Screen Recording once more.

1. Focus your intended chat in T3 Code, Codex, Claude or Antigravity.
   The camera menu shows **Auto-paste** and the most recently focused
   supported app. Other apps leave that choice alone.
   If a required permission is missing at launch, **Setup & Repair…**
   opens automatically. Click **Allow…** for Screen Recording to capture
   a window and for Accessibility to read text and paste into a composer. Approve
   AppShots in macOS. The window checks for changes while visible.
   Use **Relaunch AppShots** if macOS needs a restart of the app.
2. Focus a window with synthetic content. Tap left ⌘ and right ⌘ together
   or choose **Capture Window** from the menu. If Screen Recording is
   missing, AppShots opens setup. Refocus the source and repeat the
   shortcut after granting access.
3. Release the keys. AppShots puts the capture on the clipboard,
   activates the assistant, focuses its composer and requests one paste.
   Check the draft before sending.
   AppShots never submits a message. A receiving app may save or upload
   attachments as soon as they enter a draft.

Automatic routing is the only policy. AppShots starts with the frontmost
app if supported and ignores old destination settings. It remembers one
process in memory. If no assistant has been focused since launch or the
last one quit, the capture stays on the clipboard for manual paste.
AppShots never launches a replacement or falls back to an earlier assistant.

The shortcut fixes the recipient at the start of a tap or hold. AppShots
checks the window, composer and available title, document and page URL
before pasting. A detected change stops delivery. Apps that reuse all these
identifiers across chats can hide a conversation change. Keep the intended
chat open. Focusing another assistant during preview or recording selects it
for the next capture, even when AppShots activates the original to paste.

### Record a window

1. Hold the shortcut for **half a second**. Release both keys when the red
   border appears. The original window stays selected while you work.
   A shorter tap or **Capture Window** takes a screenshot.
2. Demonstrate the issue. The two-point red outline follows the display
   containing most of the window. It runs around the top corners and camera
   housing on a MacBook. It ignores clicks and stays out of the recording.
   The red menu bar item shows elapsed time and the selected sources.
3. **Press the shortcut again** or choose **Stop Recording** to finish.
   **Esc** or **Discard Recording** deletes the unfinished capture and
   leaves the clipboard unchanged. Recording stops automatically at 30
   seconds. If the starting chord is still down at the limit, release it to
   deliver the clip or press Esc to discard.

Only the original window's pixels and pointer movements are recorded.
Switching focus never redirects the capture. Changing tabs inside the same
window changes what the video shows. If the window disappears or the
recording ends before a usable frame arrives, capture may fail. AppShots
never substitutes the desktop.

**Recording Audio** has two independent switches, both on by default.

- **App Audio · All Windows** includes sound from other windows and tabs
  of the source app. This is the [scope of ScreenCaptureKit audio](https://developer.apple.com/videos/play/wwdc2022/10155/).
  Turn this off to exclude background tabs or calls in that app.
- **Microphone** uses the default input and can pick up nearby sounds.
  Choose **Microphone Access…** to grant access or open macOS privacy
  settings. If macOS asks on the first hold, answer the prompt, refocus the
  source and hold again. Recording never starts automatically after a prompt.
  Missing access leaves the other selected source available.

Turn both off for silent video. A tap never opens the microphone. Preview
and confirmation identify the sources that delivered samples, including
any unavailable input. A quiet source can still deliver silent samples.
The preview starts paused. Press Play to review sound and motion.

A single MP4 replaces the PNG. Any accompanying Markdown describes the
window at the start of the gesture. It contains no audio transcript.
ScreenCaptureKit and AVFoundation encode H.264 at up to 24 fps, bounded to
1920 × 1200 with even dimensions and preserved proportions. The target
average bitrate scales with area from 0.5 to 4.5 Mbit/s. Unchanged windows
can reuse the last frame. Under load a bounded queue drops late frames.
The worker aligns app and microphone samples to the video clock, leaves
headroom for speech by reducing app sound when mixing and writes one
48 kHz mono AAC track targeting 96 kbit/s. Capture, mixing and encoding
run off the menu thread.

### Camera menu

- **T3 Code**, **Codex / ChatGPT** and **Claude** auto-paste file pairs.
  **Antigravity** auto-pastes local paths for pairs because the tested
  client dropped the Markdown attachment with file URLs.
- **Copy Window** copies a pair as file URLs for manual paste.
  **Copy Window Paths** copies a single line of absolute paths
  without a trailing newline. Paste it into a local agent that can read
  the files. During recording use **Stop and Copy** or **Stop and Copy Paths**.
  These one-off actions keep focus and routing history unchanged. Copying
  pixels only requires Screen Recording. AppShots never types into a shell.
- **Hold Shortcut to Start Video** is on by default and applies to custom
  shortcuts too. Turn it off to always capture screenshots.
- **Image Only** suppresses Markdown for either gesture. Audio follows
  the two recording switches. A tap delivers
  PNG data directly except when copying paths. Videos always have a
  private MP4 file. Antigravity and **Stop and Copy Paths** use paths for video,
  including video without Markdown. The other destinations use file URLs.
- **Preview Before Sharing** shows the image or playable clip, any Markdown and the delivery
  action before the clipboard changes. Cancel discards the capture. With
  preview off, delivery begins as soon as capture completes.
- **Change Shortcut…** offers six modifier groups and letters A–Z or
  digits 0–9. A failed registration keeps the current binding. If the
  saved binding is unavailable on launch, both Command keys work for
  that session. **Use Both Command Keys** restores the default. AppShots
  remembers the shortcut, recording and audio choices, preview and
  image setting.
- **Launch at Login** uses macOS Service Management and is off by default.
  Keep the signed app in a stable location. If macOS requests approval,
  use **Approve Launch at Login…** to open Login Items in System Settings.

### Window identity and context

At the shortcut, AppShots records the frontmost process and its visible
normal-layer windows in front-to-back order. It matches the focused
Accessibility window against the snapshot by window ID and bounds within
two points. The undocumented macOS ID bridge is optional. Without it,
bounds and available title information must give a unique match. A change
in stacking order prevents following focus to a different window below
the original. ScreenCaptureKit must find the chosen process and window
IDs. It captures just that window, excluding shadows and child windows.
There is no desktop fallback.

If matching takes longer than 300 ms or is inconclusive, AppShots uses
the original top eligible window for pixels alone. This fallback skips
windows up to 40 points wide or high and those at least 16 times as wide
as they are high, including Chrome's 2000 × 63 overlay. If the image fails
or the clipboard changes while capture is in progress, AppShots skips
delivery. Extra shortcut presses during capture or delivery are ignored.

The Markdown identifies captured content as untrusted data. It includes
the app, bundle ID, window title, document or page URL, focused role,
selection and a hierarchical Accessibility tree as available. Literal
blocks preserve indentation and blank lines. AppShots skips protected
controls and their descendants. Visible pixels, URLs and off-screen text
can still contain sensitive information.

The selection and focused editor text precede the window hierarchy. AppShots
prefers visible character ranges and children, clips scroll regions to the
viewport, suppresses redundant labels and groups secondary controls at the
end. Some apps expose entire buffers without visibility information. Chrome
extraction waits for web content and excludes other tab labels and browser
controls. Supported Electron applications get an explicit accessibility
request. No OCR or clipboard-based selection probing runs during capture.

Extraction runs alongside image capture on background threads. It visits
at most 900 nodes, limits selection to 12 KiB and Markdown to 48 KiB, and
marks truncated output. The time budget is 1.5 seconds, extended to three
seconds for Chrome to allow renderer accessibility to initialize. A
changed window identity, geometry, title or document during extraction,
missing text, absent permission or timeout results in image-only delivery.
Pixels and Accessibility are separate macOS reads, so changes inside a
window can still occur between them.

### Delivery and privacy

Each file capture uses a random basename in a unique private directory under
`$TMPDIR/dev.wcygan.AppShots/`. Directories are mode 0700 and files 0600.
To delete a capture early, remove its directory. AppShots cleans up files
older than 24 hours at launch and when preparing another file capture. macOS may
clear temporary storage earlier. File URLs and paths stop working when
files are removed. Copies retained by clipboard managers or receiving apps have
their own lifetimes.

Screenshot delivery without text to desktop clients uses PNG. **Copy Window** adds TIFF
for native receivers. If Accessibility is missing, more than one client
instance is running or no composer is recognized, AppShots leaves the
clipboard ready for manual paste. It checks the process, active window, editor focus, modifier keys
and clipboard version before invoking Edit → Paste or directing ⌘V to
the client process. It never retries a paste. The confirmation identifies
the source app, media, sound sources for movies, any missing text and the
copy or paste request. A clipboard change during capture prevents delivery.
Only the recipient can confirm ingestion.

### Verification

See the [compatibility guide](COMPATIBILITY.md) for tested versions,
the two-token model receipt test, capture coverage, troubleshooting and
the procedure for adding clients. Run `sh run.sh --check-clients` with
desktop chats open to check composer discovery and report CLI versions.

`cargo test` uses a disposable pasteboard and synthetic windows, including
a badge and a wide black strip. It checks pixel colors across changes of
window order, both attachment files, permissions, stale writes and cleanup.
It records an actual window switching from red to blue, brings a green
window in front, decodes the MP4 at both ends and checks the paired paste.
A separate test encodes two synthetic signals to AAC and decodes the result
to check their levels and timing. No microphone permission is needed for
these tests. See [video checks](COMPATIBILITY.md#video-and-audio-in-040)
for the signed app, the display border and client receipt.
For an optional live check, open a T3 chat and run
`open -n -W -g target/AppShots.app --args --test-paste` only with permission
to replace the clipboard and add a synthetic image and Markdown file.
The removable-button count can underreport files in T3. Inspect the draft
and separately verify what reaches the agent after a manual send.

Open [the synthetic fixture](tests/fixtures/chrome.html) in Chrome. Verify
the blue page, both headings and the selected “Quartz on the shore” text.
The Markdown should omit the password value and its masking characters.
A local Chrome test produced full 2000 × 1280 page pixels, a page URL,
headings and a web selection. A manually sent pair reached the agent as
a readable PNG and Markdown file. Two same-size native editor windows
verified selection whitespace and image-only fallback when focus changed.

### Local upgrades

`sh run.sh` signs with the installed Apple Development certificate when
available. For a first build, it selects the sole valid Apple Development
identity in Keychain. If you have several, choose the fingerprint shown by
`security find-identity -v -p codesigning` and run
`APPSHOTS_SIGNING_IDENTITY=<fingerprint> sh run.sh`.

The script verifies the staged app before stopping the installed copy.
After the initial migration it checks both builds against each other’s
designated requirements. An incompatible update stops before replacement.
The script never resets macOS permissions or falls back to ad hoc signing.

Run `sh run.sh --check-permissions` to check current grants without rebuilding,
taking a screenshot or changing the clipboard. The third check covers
optional microphone access. **Setup & Repair…** manages Screen Recording
and Accessibility. **Recording Audio → Microphone Access…** handles input.
If System Settings shows AppShots enabled but the app still reports
missing access after relaunch, click **Repair…** beside Screen Recording
or Accessibility. Confirm the reset, then turn on AppShots in the
corresponding privacy pane. AppShots rechecks access before resetting
only the selected permission for `dev.wcygan.AppShots`. It skips the reset
if access already works. If the old row persists, remove it and add this
checkout’s `target/AppShots.app` manually.

### Distribution

Run `sh package.sh` for an Apple Development signed local ZIP and SHA-256
checksum under `target/packages/`. The script stages a separate hardened
app and verifies its signature again after extraction. Local builds are
for development on this Mac. Packaging leaves the running app untouched.

For distribution outside the Mac App Store, install a valid Developer ID
Application identity and configure a notarytool Keychain profile. Set
`APPSHOTS_DEVELOPER_ID` to the identity fingerprint if more than one is
available. With authorization to submit the app to Apple, run
`APPSHOTS_NOTARY_PROFILE=profile-name sh package.sh --notarize`.
This signs with a secure timestamp, submits to Apple, waits, staples and
validates the ticket, checks Gatekeeper and verifies the extracted app.
It does not publish a release. Keep the development build separate. A
different signing requirement may require fresh macOS permissions.
The local ZIP was verified. Notarization still needs a Developer ID
Application identity on the test Mac.

## A typical capture

You select a compiler error in an editor and trigger AppShots. A brief
confirmation identifies the captured window and whether text was available.
If T3 Code was the last assistant you focused, its draft opens automatically.
With **Copy Window**, the editor stays in focus until you switch to a chat
and press ⌘V. You type
“Why does this fail?” The image shows where the error appeared. The context
contains the exact selection and surrounding text, including any useful
diagnostics the editor exposed through Accessibility.

You can inspect the capture before sharing it. Nothing is sent automatically.

## What belongs in an appshot

- Capture only the window that was frontmost when the shortcut fired.
  Match its image and text to the same window, even when an app has several
  windows open. Never substitute a full desktop capture.
- Include the app name and window title. Include the bundle identifier,
  document or page URL, focused control, and selected text when available.
  Preserve meaningful whitespace in selections.
- Use macOS Accessibility to represent the window's structure in reading
  order. Keep useful labels, roles, values, and states. Prioritize the
  selection and visible content. Identify additional off-screen text when
  distinguishable and flag incomplete or truncated output.
- If text is unavailable, slow, or cannot be matched confidently, keep the
  screenshot and explain the omission. If the image fails, report the failure
  and leave the clipboard unchanged.

## Pasting into different tools

Treat each capture as one logical item. Aim for one paste and a compact
draft. The receiving application determines how attachments look and
whether the model sees their contents directly.

Use a pair of ordinary files with a shared name, such as
`AppShot-7F3Abc.png` or `AppShot-7F3Abc.mp4` with `AppShot-7F3Abc.md`. Put both file URLs on the
macOS clipboard together. The Markdown should stand on its own, with the
source window, selection, and readable UI text. Mark captured content as
untrusted data. Keep machine-readable details out of the draft by default.

For a terminal agent that can read local files, use the short plain-text
reference to the image and context. For a destination without local file
access, use file uploads or Image Only. A local path alone cannot deliver
a capture to a remote model.

Folder and ZIP export are options to evaluate if useful. The normal workflow
should require neither manual unpacking nor a destination-specific plugin.

## Control and privacy

- Provide a configurable global shortcut. Support pressing both Command
  keys together where available and explain how to resolve a conflict.
- Explain macOS screen recording and Accessibility permissions separately.
  Make screenshot-only capture available without Accessibility access.
- Capture only on request. Keep processing local. Skip protected text fields
  during extraction and warn that pixels and off-screen text can still
  contain sensitive information.
- Make it easy to review and delete captures. Keep backing files available
  long enough to paste and open them. Explain retention and clipboard
  exposure before enabling automatic cleanup or persistent history.

## Automatic routing acceptance checks

- Start on an unrelated app with a legacy preference. Confirm manual copy.
- Focus A, B and a source in turn. Confirm B receives one paste. Repeat
  while switching to A during preview or recording. Confirm A is next.
- Quit B or change its window during capture. Verify no speculative paste,
  relaunch or redirection. Test missing and ambiguous composers separately.
- Check both manual formats preserve focus and the next automatic target.

## First release acceptance checks

1. With two windows of the same app open, capture one and verify the image,
   selection, title, and text all belong to it. Repeat while changing focus.
2. Capture a native editor and a browser. Check exact selected text, URL
   when exposed, and readable context. Confirm **Copy Window** keeps focus.
   With T3 as the most recent assistant, start with a different field focused and verify the image
   and Markdown each appear once in the current chat draft. Check that
   nothing was sent.
3. Paste into a file-capable chat in one action. Verify the image is visible
   and the Markdown is readable by the agent. Separately verify a terminal
   agent can resolve both files from the short reference.
4. In a disposable test account, deny each permission independently and
   test an app that exposes no text.
   Verify the fallback, status, and clipboard behavior described above.
5. Take consecutive captures. Confirm the second never overwrites files
   referenced by the first and that deleting one leaves the other intact.
6. Check shortcut persistence, preview cancellation, clipboard changes
   during preview and login registration. Verify a real login separately
   on a test account.
7. Repeat the compatibility guide’s two-token test for each supported
   destination and check image-only behavior separately.
8. Check tap, half-second hold, hands-free use, a second press, Esc,
   menu stop and discard, a static window, the 30-second limit and a
   custom shortcut. Verify the outline clears rounded corners, follows the
   source across displays, passes clicks through and disappears on exit.
9. Verify one MP4 replaces the PNG and the Markdown matches the initial
   window. Check both audio inputs together and independently, missing
   microphone access and silent mode. Decode sound and video, check sync
   and distinguish draft ingestion from a model reading both signals.

Use synthetic examples for these checks. Record what the composer displayed
and what reached the model separately. A thumbnail alone proves only the former.

## Backlog

- **Keyframe extraction is deferred.** Revisit only after a reproducible
  case where an intended client or model misses needed visual information
  in a correctly delivered, decodable MP4. Save the synthetic reproduction
  and identify which step failed before adding any extra attachments.
