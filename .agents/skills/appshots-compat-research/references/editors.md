# When the editor is visible but the text is missing

The recorded Zed 1.30.2 run produced correct pixels without usable editor
text. Recheck on the installed build. A title or tab label can survive
even when the document is absent.

## A repeatable experiment

From the checkout, run the helper with `--help` for its scoring contract.

```sh
probe=.agents/skills/appshots-compat-research/scripts/editor-case
case_dir=$("$probe" new)
zed --version
zed --user-data-dir "$case_dir/profile" -n "$case_dir/A/Example.txt"
zed --user-data-dir "$case_dir/profile" -n "$case_dir/B/Example.txt"
```

Check the installed CLI's options and confirm both windows are test windows.
The two documents share a filename and have different content. Use a matched
size and repeat in a working native editor such as TextEdit in plain text mode.

1. Focus A. Select lines 3–5 exactly, including the two leading spaces,
   blank line, tab and Unicode. Stop before the final newline. Capture with
   **Copy Window**, **Image Only** off. Inspect the PNG and use
   the file URLs from this capture to identify its Markdown.
2. Run `"$probe" score "$case_dir" A "$markdown"`. Record each result.
   If no Markdown exists, report image-only and locate the reason below.
   Never substitute another capture. The scorer checks Markdown only.
3. Change `SAVED` to `LIVE` on line 3 in the synthetic buffer. Leave it
   unsaved, confirm the on-disk line still says `SAVED`, reselect the same
   range and repeat with `--live`. If autosave interferes, use an isolated
   profile or an untitled buffer and report which case was tested.
4. Repeat for B, then switch focus just after triggering. Reject mixed
   windows even if the selection looks right. Check the distant marker
   with the viewport at the top. Its presence indicates extra exposure.
   Scroll to the bottom separately to check whether visible text follows.
5. In a native editor with multiple selections, select the two nonempty
   lines 3 and 5 separately, excluding the newlines. Keep the indentation.
   Confirm `AXSelectedTextRanges` reports two ranges. Repeat the score
   with `--disjoint`, adding `--live` when appropriate. A single block
   joining the two lines should fail. Also test an empty caret before
   a selection and a change to the last range during capture.
6. Close only your fixtures, discard only test edits, and remove the private
   case directory after the test profile has exited.

## Distinguish source limitations from AppShots regressions

- Check both the signed app's grants and the observer's own AX trust.
  A separate shell probe can lack access while AppShots is authorized.
  Use a trusted test observer or temporary diagnostic counters in the signed
  development build. Do not reset grants or impersonate the app.
- Check [window matching](../../../../src/context.rs) first. Determine
  whether AX resolved the same window before the identity deadline and
  whether the final title, bounds and document checks still held.
- On the matched synthetic window compare the focused element with its
  descendants. Record role, attribute support, AX errors, counts, timing
  and marker matches only. Skip secure controls before inspecting values.
  Check direct selected text, selected ranges with parameterized string
  access, text markers, visible ranges, values and visible children.
  A supported range can use UTF-16 offsets. Test Unicode and empty ranges.
- If the API has the text, trace [AX conversion](../../../../src/ax.rs),
  focus ownership, visibility filters, traversal budgets and Markdown
  deduplication. If only the title survives, verify the app's actual
  accessibility implementation and supported settings before changing
  filters. Electron-specific activation is a hypothesis for Electron apps.
- If the source exposes no usable text, evaluate a documented local editor
  integration only if it can bind to the same window, live buffer and
  selection. A saved file can miss unsaved edits. Reading a file by title,
  changing focus or issuing Copy risks returning another document.
  On-device OCR can help assess pixels during research. Shipping OCR would
  require a separate privacy and accuracy decision, clear labeling and
  tests for sensitive fields. Keep screenshot-only fallback when uncertain.

For each candidate compare exact selection, focus, nearby context, unrelated
markers, output size, time to preview or draft, extra user actions and any
new permissions. Use the same cases before and after. A local scoring pass
does not establish that a model received the result.
