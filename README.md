# AppShots

[![A Python server starts in Ghostty. A right split opens and curl gets 503 from /busy, 200 from /health and 404 from /missing. The server logs each request on the left.](assets/ghostty-http.gif)](assets/ghostty-http.mp4)

**Show your teammates what you ran locally.** This automated test starts a
Python server, splits a Ghostty window and runs three real curl requests.
AppShots records both panes together so reviewers can match each response
to the server log. The test checks all three status codes, including the
two expected errors. AppShots itself is a **kernel-enforced offline** macOS
app—the macOS Seatbelt sandbox blocks all network sockets, DNS, and
subprocesses before AppKit loads, and its core policy and redaction logic
is formally verified in Lean 4 ([verification strategy & caveats](SECURITY.md)).

[Watch the full-resolution MP4](assets/ghostty-http.mp4) ·
[Run the demo on macOS](CLI.md#reproduce-the-demo) ·
[See the test](tests/fixtures/ghostty_http.py) ·
[Offline verification & caveats](SECURITY.md)

## Give a coding agent one window

Point your agent to the [AppShots skill](.agents/skills/appshots/SKILL.md)
and tell it which window it can inspect. Try a request like this one.

> Use AppShots to record the local API test in a dedicated Ghostty window.
> Check that each curl response matches the server log. Save the video
> locally and tell me which checks passed.

The [experimental CLI](CLI.md) lets an agent request screenshots and, if
you allow it, short silent recordings of that window. AppShots pairs
each capture with readable Markdown from macOS Accessibility when available.
In Ghostty, it labels visible panes and skips inactive tabs. Video Markdown
describes the start of the clip.

## Capture a window

Press **left ⌘ + right ⌘** to paste the frontmost Mac window into your last
active AI assistant. The Markdown can include selected text, the page URL
and nearby content. You decide when to send.

<p align="center">
  <img src="assets/preview.png" width="440" alt="AppShots preview showing a sample API latency chart, its Markdown context, and buttons to paste into T3 Code or cancel">
</p>

1. Focus a chat in **T3 Code**, **Codex**, **Claude**, **GitHub Copilot** or **Antigravity**.
2. Switch to the window you want to share. Tap both Command keys for a screenshot.
3. Review the draft and add your question. AppShots never presses Send.

For a **video**, hold both keys for half a second. Release when the red border
appears, then press both keys again to stop. **Esc** discards the recording.
Clips run up to 30 seconds and include microphone and app audio by default.

[GitHub Copilot Desktop](COMPATIBILITY.md#github-copilot-desktop) supports
screenshots and recordings with or without Markdown in **Computer → Chat**.
Look for one PNG or MP4 attachment and, when included, the `.md` filename
inside the message. Copilot used local FFmpeg and Python tools to read
motion and sound in our tests. To share Copilot’s own window with another
assistant, use **Copy Window** and paste there manually.

Turn on **Launch at Login** in the camera menu to start AppShots with your Mac.

The camera menu shows the next recipient. Use **Copy Window** for other apps
or **Copy Window Paths** for a local terminal agent. Antigravity receives
file paths for paired captures. If AppShots can’t identify a safe destination,
it leaves the capture on the clipboard.

For a terminal agent, paste the path line into its prompt. The agent needs
permission to read local files. [Tested clients](COMPATIBILITY.md#tested-destinations)
include Codex CLI, Claude Code, Antigravity CLI and Pi with an image-capable model.

When an app exposes no readable text, AppShots shares the image or video
alone and explains why in the preview. If the first Firefox capture misses
a selection, cancel the preview, click outside the field, select the text
again and repeat the shortcut.

## Build on macOS

This is a source release. You’ll need macOS 14.4 or later, a recent stable
[Rust toolchain](https://rustup.rs/), Xcode command line tools and an
**Apple Development** signing identity in Keychain.

```sh
git clone https://github.com/wcygan/AppShots.git
cd AppShots
sh run.sh
```

The script signs and launches `target/AppShots.app`. In **Setup & Repair**,
click **Allow…** for Screen Recording, then Accessibility. Turn on AppShots
in each list. If it’s missing, drag the AppShots card from setup into the
list in System Settings. The card uses the copy you’re running.
With only Screen Recording, you can copy a window manually. Microphone access is optional.
See [signing and upgrades](spec.md#local-upgrades) if you have multiple identities.

## Before sharing

Turn on **Preview Before Sharing** to inspect captures before they reach the
clipboard or a draft. Some clients upload attachments immediately. Markdown
can include off-screen text, and app audio can include other tabs or windows.
Use **Image Only** to omit Markdown and **Recording Audio** to mute either source.

AppShots runs locally. It cleans up temporary capture files older than 24 hours
on launch or the next file capture. Clipboard managers and receiving apps may
keep their own copies.

[Offline security & Lean 4 proofs](SECURITY.md) · [Compatibility and testing](COMPATIBILITY.md) · [How it works](spec.md) · [MIT license](LICENSE)
