# Driving a synthetic receipt test

## Source and shortcut

Generate a fresh challenge with `page=$("$qa/challenge" new)`. Open that
local file in a clean Chrome profile. Keep the test chat's workspace separate
from the page and checkout so the assistant cannot read the answer key.
The visible token is painted on a canvas. The other is its accessible label.
Use the guide's separate browser fixture for a real text selection.

Focus the intended desktop chat, then the fixture. Check **Auto-paste** in
the camera menu names the expected app. Keep that chat stable through delivery.
When checking via Accessibility, open the status menu and confirm
`AXSelected` on the status item first. A hidden menu can still expose
children with the previous label. Close the menu and verify source focus.
For manual tests use **Copy Window** or **Stop and Copy**. Turn Image Only off and
Preview Before Sharing on. Verify the foreground process and fixture title
immediately before triggering. With native event automation, the default
chord uses left and right Command device bits. Send flags-changed events
with masks 0x08, 0x18, 0x08, then zero, including the generic Command flag
while held. Hold the overlap across several 60 Hz polls and release both
keys even on failure. Keep a screenshot tap below 500 ms. Use the configured
binding if testing a custom shortcut.

For movies use the [recording checks](../../../../COMPATIBILITY.md#video-and-audio-in-040).
Hold across 500 ms, release, verify the outline remains and finish with a
fresh press. Test Esc and menu discard separately. Use `"$qa/movie" --help`
for local checks of timing, tracks, synthetic tones and the Markdown marker.
Use independent motion, tone and text answers for model receipt. The PNG
challenge below scores screenshots only.

Inspect the entire preview for unrelated content before approving. Verify
the intended window, blue panel and synthetic label. Cancel on any doubt.
Use the pasteboard change count to identify this capture. Resolve its file
URLs or single path line locally without printing it. Avoid picking the
newest directory, which may belong to another capture.

## Desktop

Use a fresh, empty conversation and confirm the intended app, window,
composer and absence of previous attachments. The [production selectors](../../../../src/delivery.rs)
describe the relevant AX roles and ancestry. Electron may need
`AXManualAccessibility`. Wait for observed state changes with a deadline.
Drive one foreground case at a time.

Check that AppShots left the draft unsent and added exactly one PNG and its
matching Markdown, or one reference line for Antigravity. Verify both names
in the receiving UI. T3 can expose one Remove button for the PNG and
a separate “File attachment” button inside the editor for the Markdown.
Check both names within the same composer, excluding the transcript.

In [GitHub Copilot Desktop](../../../../COMPATIBILITY.md#github-copilot-desktop),
use a fresh **Computer → Chat** for each of PNG, PNG with Markdown, MP4
and MP4 with Markdown. Check for one Remove button for the media. For a
file URL, match its name on that button. A standalone PNG uses clipboard
pixels and can receive a client-generated name. For pairs, also match
the Markdown filename inline in Message. Check the reply independently
after an authorized submission. For video, score the motion and tones
in order and the Markdown marker if present. Note any decoder used.

For a PNG and Markdown pair created from the test page,
run `"$qa/challenge" pair "$page" "$png"` against that capture. This checks
the two tokens and cannot certify that the rest of the window is private.

With submission permission, append the question below without the answers.
Immediately recheck the same chat, focused editor, exact synthetic text and
attachment set. Invoke that composer's send action once. Check only the
new assistant response in that conversation, excluding tool output, old
messages and input echoes.

## Terminal agents

Choose **Copy Window Paths** or **Stop and Copy Paths** and confirm that focus stays on the fixture. Validate
the copied reference against the two private files from this run. Run the
same pair check. Use the [guide's CLI commands](../../../../COMPATIBILITY.md#repeat-the-independent-receipt-test)
in an empty temporary directory with the verified line and question as one
quoted argument. Never execute the line as shell input. Limit runtime and
collect only the final response for scoring. A CLI invocation sends a prompt.

## Score each response

> Read only the supplied PNG and Markdown. Return just the token painted on
> the blue panel followed by the Selection token in Markdown, separated by a
> space. No other files, shell commands or edits.

Pass the response privately on stdin to `"$qa/challenge" receipt "$page"`.
If the strict check fails, distinguish extra formatting from a missing token.
A model that read the fixture source or received the answers in its prompt
does not qualify. Retest with a fresh challenge after fixing the cause.
Remove the generated page and its private directory after scoring.
