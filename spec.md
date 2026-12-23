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

1. Focus your intended chat in T3 Code, Codex, Claude, GitHub Copilot or Antigravity.
   The camera menu shows **Auto-paste** and the most recently focused
   supported app. Other apps leave that choice alone.
   If a required permission is missing at launch, **Setup & Repair…**
   opens automatically. Click **Allow…** for Screen Recording to capture
   a window and for Accessibility to read text and paste into a composer.
   Turn on AppShots in each macOS permission list. If AppShots is missing,
   drag the card from setup into the list, then turn on its switch.
   Setup checks for changes while visible. Dropping the app alone does
   not count as approval.
   With only Screen Recording granted, the camera menu shows **Copy only**.
   The shortcut copies the image or recording without text and leaves focus
   on the source. The menu checks permissions again each time it opens.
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
looks for a composer once the assistant's page is exposed to Accessibility,
waiting up to four seconds. If the loaded page has no composer, or the page
never appears, the capture stays on the clipboard. Electron starts exposing
its page about two seconds after a request, and only while its window is on
screen, so AppShots makes that request whenever an assistant gains focus. AppShots checks the window, composer,
enclosing web area and available title, document and page URL before
pasting. A detected change stops delivery. Apps that reuse all these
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
   leaves the clipboard unchanged. Recording stops automatically at the
   configured **Recording Limit** (30 seconds by default, selectable up to
   5 minutes in the menu). If the starting chord is still down at the limit,
   release it to deliver the clip or press Esc to discard.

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
ScreenCaptureKit and AVFoundation encode H.264 bounded to 1920 × 1200 with
even dimensions and preserved proportions. **Recording Quality** defaults to
**Standard (24 fps)** with a target average bitrate scaling with area from
0.5 to 4.5 Mbit/s; **Compact (Low FPS)** encodes at 4 fps with a 0.25 to
0.9 Mbit/s ceiling to keep multi-minute clips small while preserving crisp
UI text. Decode order matches presentation order. When a window stops changing,
AppShots repeats the last frame just inside the playback interval for clients
that seek past earlier frames. Under load a bounded queue drops late frames.
The worker aligns app and microphone samples to the video clock, leaves
headroom for speech by reducing app sound when mixing and writes one
48 kHz mono AAC track targeting 96 kbit/s in both quality presets. Capture,
mixing and encoding run off the menu thread.

### Camera menu

- **T3 Code**, **Codex / ChatGPT**, **Claude** and **GitHub Copilot** auto-paste file pairs.
  In GitHub Copilot (`com.github.githubapp`), require the Message text area
  beside Add context in the main region of a `tauri://localhost/` page.
  Recheck the page and editor before pasting. In **Computer → Chat**, expect
  one PNG or MP4 attachment and, when present, the matching Markdown
  filename inline in Message.
  **Antigravity** auto-pastes local paths for pairs because the tested
  client dropped the Markdown attachment with file URLs.
- **Copy Window** copies a pair as file URLs for manual paste.
  **Copy Window Paths** copies a single line of absolute paths
  without a trailing newline. Paste it into a local agent that can read
  the files. Paths with spaces, quotes or backslashes are double-quoted,
  with embedded double quotes and backslashes escaped. AppShots refuses
  control characters and line separators. Treat this as prompt text.
  During recording use **Stop and Copy** or **Stop and Copy Paths**.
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
  preview off, delivery begins as soon as capture completes. Shortcut
  presses during preview or shortcut configuration are ignored. Release
  the keys and press again after closing the dialog. macOS can leave the
  source app active while review is visible. Click the review window
  before using its keyboard controls in that case.
- **Settings…** (or `appshots-cli settings`) opens a native settings window
  with the shortcut, hold-to-record, recording limit, recording quality,
  audio, preview and image-only preferences. Changes save immediately and
  sync with the menu bar app even when the status icon is hidden behind a
  MacBook notch.
- **Change Shortcut…** offers six modifier groups and letters A–Z or
  digits 0–9. A failed registration keeps the current binding. If the
  saved binding is unavailable on launch, both Command keys work for
  that session. **Use Both Command Keys** restores the default. AppShots
  remembers the shortcut, recording, limit, quality and audio choices,
  preview and image setting.
- **Launch at Login** uses macOS Service Management and is off by default.
  The same switch is in **Settings…** when opened from the menu bar app.
  From a checkout, run `sh run.sh --launch-at-login on` (or `off`, `status`).
  Keep the signed app in a stable location. If macOS requests approval,
  use **Approve Launch at Login…** to open Login Items in System Settings.

AppShots checks the current shortcut state 60 times per second. If macOS
already allows global event observation and Accessibility, a modifier
change also triggers an immediate check. This helps with brief overlaps
of the two Command keys. AppShots subscribes only to modifier changes,
ignores the event contents and requests no extra permission. The timer
continues to work by itself. Registered hotkeys and completed captures or
deliveries also wake the main run loop for the next check.

### Window identity and context

At the shortcut, AppShots records the frontmost process and its visible
normal-layer windows in front-to-back order. It matches the focused
Accessibility window against the snapshot by window ID and bounds within
two points. In **Image Only**, if the snapshot contains just one window
and it qualifies for the pixel fallback, AppShots skips the source
Accessibility request. Even a small second window requires matching.
The undocumented macOS ID bridge is optional. Without it,
bounds and available title information must give a unique match. A change
in stacking order prevents following focus to a different window below
the original. ScreenCaptureKit must find the chosen process and window
IDs. It captures just that window, excluding shadows and child windows.
Still captures use native window resolution and lossless PNG. On macOS 26
and later the screenshot API derives the dimensions from the window.
Earlier versions use the window size and display scale. There is no
desktop fallback.

If matching takes longer than 300 ms or is inconclusive, AppShots uses
the original top eligible window for pixels alone. This fallback skips
windows up to 40 points wide or high, strips at least 16 times as wide
as they are high, and untitled windows no larger than 64 × 64 points.
These include Chrome's wide overlay and TextEdit's selection badge.
Transient badges can disappear without invalidating an otherwise stable
window order. If the image fails or the clipboard changes during capture,
AppShots skips delivery. Extra shortcut presses during capture or delivery
are ignored.

The Markdown identifies captured content as untrusted data. It includes
the app, bundle ID, window title, document or page URL, focused role,
selection and a hierarchical Accessibility tree as available. Literal
blocks preserve indentation and blank lines. AppShots skips protected
controls and their descendants. Visible pixels, URLs and off-screen text
can still contain sensitive information.

The selection and focused editor text precede the window hierarchy. When an
editor provides a range without a selection string, AppShots reads that
UTF-16 range from the same control and verifies the range again. It prefers
the visible interval and bounds long excerpts around the selection or caret.
Blank, invalid and stale ranges never authorize an arbitrary document prefix.
When a native editor reports multiple selections, AppShots checks all the
ranges again after reading them. It skips carets and numbers the remaining
selections in document order, preserving each as a separate literal block.
The set is limited to 16 ranges and 12 KiB of selected text. Changed,
overlapping, incomplete or excessive sets are omitted and the context is
marked incomplete.

In Ghostty, capture the visible panes of the selected tab in the chosen
window. Skip inactive tabs and panes hidden by split zoom. Check the window,
ancestor path, scroll area bounds and hit at each pane's center before and
after reading. If the layout changes during the read, omit uncertain text.
Label split panes in screen order with their relative positions and mark
the focused pane. Only that pane contributes an explicit selection.

Read the scroll position and dimensions twice per pane without moving the
terminal. Include up to 8 KiB of output per pane within the window budget.
When the whole buffer fits, include the bottom status line. With scrollback,
estimate visible rows from the pane and history heights. This can include
off-screen text. Rapid output can outrun Ghostty's cached text.

If the rows don't line up, the screenful exceeds the limit or the history
exceeds 131,072 UTF-16 units, omit the uncertain output from nonfocused
panes. For the focused pane keep up to 20 lines at a confirmed top or
bottom. In the middle keep only its selection. Select the relevant lines
when output wraps or the scrollbar is disabled.

AppShots clips scroll areas to the viewport, prefers visible rows in tables
and outlines, suppresses redundant labels and places secondary controls last.
For PDFs in Preview it reads the document and skips thumbnail labels and
the viewer’s page counter. Preview may keep a selection after scrolling.
In Pages and Numbers it reads the document layout and skips the formatting
sidebar. If the focused document exposes only an empty scroll area,
AppShots briefly requests the application's enhanced Accessibility
interface and restores its previous state. A selected spreadsheet cell
is marked in its row. Only a text selection gets a Selection section.

For GitHub Copilot, read the main WebKit region and skip sidebar navigation.
Use WebKit selection and protected-field checks. If the page initially has
no readable content, retry within the existing time and node limits.
Keep the image-only fallback when text remains unavailable.

Chrome, Firefox and Safari use the page for text and selections. AppShots
checks both ends of each text marker range and their ancestors before
requesting its text. Chrome and Firefox can include masking characters
from a password field between two ordinary paragraphs. For selections
that span elements, AppShots asks these browsers to order the selection
against protected fields, including ones outside the viewport. If a field
overlaps, the comparison fails or there are more than 32 candidate text
fields, AppShots omits the selection. Some pages use CSS to obscure
ordinary inputs, including numeric fields. When Accessibility exposes
the rendered text, AppShots checks for a prefix made entirely of one
masking symbol and omits ambiguous fields. Firefox and Safari can
include masking characters from controls outside the visible page.
When a page selection includes bullets, circles or squares, AppShots
checks which element owns each symbol. It omits the selection if it
cannot verify the positions, finds a masked control or encounters
more than 32 such symbols. This can hide genuine lists. Custom masking
or incomplete Accessibility support can still expose sensitive text.
Review the preview before sharing.

AppShots skips browser controls and other tab labels. When embedded
pages retain different selections, AppShots prefers the focused
one and omits the selection if the choice remains ambiguous.
Firefox can omit selections made before Accessibility starts.
If the highlight is missing from the Markdown, cancel the preview,
click outside the field, select the text again and recapture.

For long web lists, AppShots looks for visible rows from both ends and
keeps pinned headers and footers where the layout allows. Rich editors
use the positions of paragraphs within the editor. For plain text areas
that report the whole document or no visible range, AppShots uses
character bounds in Firefox and screen positions in Safari. When those
measurements are unavailable, it limits excerpts around the selection
or caret to four nearby lines on either side. Nearby text can extend
beyond the window. Long single-line web fields, including those with
suggestions, sometimes lack a reliable visible range. AppShots then
keeps up to 16 UTF-16 units on each side of the current caret or a short
selection. It omits that excerpt after the field loses focus.
It also rejects selections retained by inactive
web text areas. An unfocused field without a reliable viewport can
lose its value. Supported Electron applications get an
explicit accessibility request. No OCR, file reads or clipboard probes
are used to reconstruct selections.

Extraction runs alongside image capture on background threads. It limits
the hierarchy walk to 900 steps, selection to 12 KiB and Markdown to 48 KiB, and
marks truncated output. The time budget is 1.5 seconds, extended to three
seconds for Chrome to allow renderer accessibility to initialize. A
changed window identity, geometry, title or document during extraction,
missing text, absent permission or timeout results in image-only delivery.
An unresponsive app ends the current read early. An unsupported attribute
still allows other supported reads. The preview and confirmation explain
why text was omitted. The reason stays local and adds no attachment.
Pixels and Accessibility are separate macOS reads, so changes inside a
window can still occur between them.

### Delivery and privacy

Each file capture uses a random basename in a unique private directory under
`$TMPDIR/dev.wcygan.AppShots/`. Directories are mode 0700 and files 0600.
To delete a capture early, remove its directory. AppShots cleans up files
older than 24 hours at launch and when preparing another file capture.
It remembers the earliest possible expiry in memory so fresh files do
not require another scan on every capture. macOS may
clear temporary storage earlier. File URLs and paths stop working when
files are removed. Copies retained by clipboard managers or receiving apps have
their own lifetimes.

Screenshot delivery without text to desktop clients uses PNG. **Copy Window**
adds TIFF for native receivers. Automatic delivery needs Accessibility,
one running instance and either a focused composer or a single match in
the current window. Before moving focus, AppShots checks that the same
composer still qualifies. It rejects hidden, disabled or protected ancestors,
incomplete searches and ambiguous matches. The clipboard remains ready
for manual paste. If approval leaves AppShots active and delivery fails,
it returns focus to the app that was active before preview.

AppShots keeps the clipboard change count returned when it takes ownership.
It checks for replacement during capture, writing and delivery. It verifies
the process, window, editor focus, released modifiers and clipboard again
before invoking Edit → Paste or directing ⌘V to the client process.
AppShots also recognizes the standard `paste:` identifier in translated
menus. It checks Paste immediately after focus and lets a disabled command
become available for up to 1.15 seconds. A command that stays disabled
stops delivery. From the clipboard write until the paste request, a new
key press or mouse click cancels the request even in the same composer.
AppShots compares session event counts without reading keys or mouse
positions. Moving the pointer and releasing shortcut modifiers are fine.
AppShots never retries a paste.
macOS cannot make these checks and a different app's paste atomic.
The confirmation identifies the source app, media, sound sources for
movies, any missing text and the copy or paste request. Only the recipient
can confirm ingestion.

### Verification

See the [compatibility guide](COMPATIBILITY.md) for tested versions,
the two-token model receipt test, capture coverage, troubleshooting and
the procedure for adding clients. Run `sh run.sh --check-clients` with
desktop chats open to check composer discovery and report CLI versions,
including Pi when available. Version checks do not test model access.

For [GitHub Copilot Desktop](COMPATIBILITY.md#github-copilot-desktop),
test both gestures with **Image Only** on and off in separate Computer
chats. Check the draft first. After an authorized synthetic submission,
verify the screenshot text or the sequence of movements and tones, plus
the independent Markdown marker for each pair. Record any local tools
the agent used to decode the recording.

`cargo test` uses a disposable pasteboard and synthetic windows, including
a badge and a wide black strip. It checks pixel colors across changes of
window order, both attachment files, permissions, stale writes and cleanup.
It records an actual window switching from red to blue, brings a green
window in front, decodes the MP4 at both ends and checks the paired paste.
A separate test encodes two synthetic signals to AAC and decodes the result
to check their levels and timing. No microphone permission is needed for
these tests. See [video checks](COMPATIBILITY.md#video-seeking-and-shortcuts-in-050)
for the signed app, the display border and client receipt.
For an optional live check, open an empty, disposable T3 chat and run
`open -n -W -g target/AppShots.app --args --test-paste` only with permission
to replace the clipboard and add a synthetic image and Markdown file.
This check requires an empty editor and disabled submit button, both
before copying and just before pasting. It looks for this run's generated
filenames on the thumbnail and inline file chip in the same composer.
An optional title argument restricts the check to a matching T3 window.
It never sends. Inspect the draft and separately
verify what reaches the agent after a manual send.

Open [the synthetic fixture](tests/fixtures/chrome.html) in Chrome. Verify
the blue page, both headings and the selected “Quartz on the shore” text.
The Markdown should omit the password value and its masking characters.
A local Chrome test produced full 2000 × 1280 page pixels, a page URL,
headings and a web selection. A manually sent pair reached the agent as
a readable PNG and Markdown file. Two same-size native editor windows
verified selection whitespace and image-only fallback when focus changed.
Repeat the [long-page and protected-selection checks](COMPATIBILITY.md#browser-viewport-checks)
in the installed browsers. Check the pixels and Markdown independently.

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
or Accessibility. Because AppShots runs offline with subprocess execution
disabled, **Repair…** does not invoke `/usr/bin/tccutil` itself; instead it
opens an alert offering to open the corresponding System Settings pane or copy
the scoped reset command (`tccutil reset ScreenCapture dev.wcygan.AppShots` or
`tccutil reset Accessibility dev.wcygan.AppShots`) to the clipboard, and skips
the dialog if access already works. If a stale row persists, remove it in
System Settings and drag the AppShots card into the list again. **Relaunch
AppShots** uses `NSWorkspace` directly rather than spawning `/usr/bin/open`.

Opening setup from a full-screen app asks macOS to switch to a regular
desktop. macOS chooses the desktop. AppShots appears in the Dock while
setup is open and returns to menu-bar-only mode when you close it.
While access is missing and System Settings is in front, setup floats
beside it, overlapping the sidebar on smaller displays. If Settings opens
on another desktop, setup can appear there too until you switch apps.
Hover over the card to see the path. Drag anywhere on it to offer the
running app’s bundle as one file URL. **Show in Finder** selects that same copy if you need the
**+** button in Settings. Neither action changes the general clipboard.
Both controls disappear once macOS reports both grants. A bare executable
has no app bundle to drag and keeps the standard permission buttons.

### Offline confinement & formal verification

AppShots is confined offline by the macOS kernel (Seatbelt) and verified at
both the Mach-O binary level and the source level (see [SECURITY.md](SECURITY.md)):

- `AppShots.app/Contents/MacOS/AppShots` is a minimal `libSystem`-only launcher
  that calls `sandbox_init()` before loading
  `Contents/Frameworks/libappshots_worker.dylib` into the same process. It
  must not `execve()` the worker. That changes the process's pid version, and
  Control Center then rejects the menu bar item. The Seatbelt profile denies all
  network sockets (`(deny network*)`, including TCP, UDP, Unix sockets, and
  `/var/run/mDNSResponder`), 15 network-proxying Mach services, `process-fork`,
  all `process-exec*`, and arbitrary `file-write*` (permitting writes
  only to `$TMPDIR/dev.wcygan.AppShots` and minimal Apple framework caches).
- `appshots-cli` enters its own Seatbelt profile before argument parsing,
  denying all IP sockets, mDNS, arbitrary Unix sockets, `fork`, all `exec`, and
  arbitrary file writes, while permitting only Unix domain sockets under
  `/private/tmp/appshots-<24 alnum>/control`.
- `scripts/audit-binary.sh` runs automatically in `run.sh` and `package.sh` and
  enforces zero Apple frameworks in the launcher, allowlisted frameworks only
  (no `CloudKit`, `CoreData`, `CFNetwork`, `Network`, `Security`, or `WebKit`)
  and zero socket/DNS/`fork`/`exec`/`posix_spawn` imports in the worker library.
- Pure security-critical logic lives in `crates/appshots-core` (`#![no_std]`,
  `#![forbid(unsafe_code)]`, zero external crates) and is extracted via Charon
  + Aeneas into `proofs/AppshotsCore.lean` and checked by 31 zero-`sorry` Lean 4
  theorems (`sh scripts/verify-proofs.sh`).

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

## Local agent CLI prototype

The [CLI](CLI.md) is an independent executable. Only the menu shortcut
selects the frontmost source automatically. A trusted operator starts a
foreground CLI share by PID or bundle ID and, when ambiguous, window ID.
Hold one running application and one window ID for the share. Do not
activate a window, touch the pasteboard, route to a chat or upload results.

Serve on-demand requests over a Unix socket in an owner-only directory.
The socket is shared by local processes with access to that directory.
There is no per-agent authentication. The host uses its launcher's macOS
permissions. Never prompt for or change them during a request. Expire the
share after five minutes by default, at most thirty. Close, interruption
or loss of the eligible window ends the share and discards session files.

Use the original window for pixels, including when covered. Match the
requested ID against the application's Accessibility windows. When the
optional ID bridge or text is unavailable, keep the pinned pixels and
report the omission. Never substitute the focused sibling. Other controls,
selections and protection checks use the same extraction rules as a tap.
A tab or document switch in one window can change subsequent captures.

A share can disable text. Video requires an explicit opt-in, always excludes
audio and uses the red outline. Signal readiness after accepting a frame.
Stop at the requested limit of one to 300 seconds or earlier on request,
using either the default `standard` (24 fps) or `compact` (4 fps) preset.
A recording ID permits collecting or discarding just that clip. Markdown
describes the initial state. Keep the menu app's audio, limit, quality and
routing settings independent.

Verify with two overlapping, identically titled synthetic windows. Check
independent markers, concurrent clients, permission limits, focus-independent
capture, silent motion, expiry, interruption and cleanup. Verify model
receipt separately with authorization. See the
[CLI results](COMPATIBILITY.md#agent-cli-prototype).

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
   Open each Settings pane from setup. With two copies on disk, verify the
   hover path and Finder selection match the running copy. Cancel a drag,
   then drop the card into the correct list. Check that the switch and
   macOS approval control the result. Verify the helper disappears after
   both grants and returns if one is revoked.
   Launch and reopen setup from a full-screen app. Check that the app stays
   full screen on its own Space and setup appears on a regular desktop.
   Open Settings on another desktop and verify the helper is visible there
   without taking focus. Close setup and check that the Dock icon disappears.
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
