//! AX text ranges are UTF-16 offsets into one live control, never byte
//! offsets or positions in a saved file. Prefer a bounded range request.
use super::{AXValueCreate, AXValueGetTypeID, AXValueGetValue, Attributes, Element};
use objc2_core_foundation::{
    CFArray, CFGetTypeID, CFNull, CFNumber, CFRange, CFRetained, CFString, CFType,
};
use std::{cell::OnceCell, ops::Range, ptr::NonNull, time::Instant};

mod web;
pub(crate) use web::TextView;

const RANGE: u32 = 4; // kAXValueTypeCFRange
const ERROR: u32 = 5; // kAXValueTypeAXError
const CONTEXT: isize = 8192;
const SELECTION: isize = 12 * 1024;
const MAX_RANGES: usize = 16;
const LINES_EACH_SIDE: usize = 32;
const WEB_RADIUS: isize = 512;
const WEB_LINES: usize = 4;
const NOT_FOUND: Range<isize> = isize::MAX..isize::MAX; // WebKit's NSNotFound

#[derive(Default)]
pub(crate) struct Editor {
    pub name: Option<String>,
    pub selections: Vec<String>,
    pub context: Option<String>,
    pub truncated: bool,
}

fn range_reply(value: &CFType) -> Result<Option<Range<isize>>, ()> {
    // CopyMultipleAttributeValues represents unavailable attributes
    // with CFNull or an AX error in the corresponding slot.
    if value.downcast_ref::<CFNull>().is_some() {
        return Ok(None);
    }
    let mut span = CFRange::new(0, 0);
    // SAFETY: Check the CF type. AX checks the requested kind before
    // writing either a CFRange or a 32-bit AXError into matching storage.
    unsafe {
        if CFGetTypeID(Some(value)) != AXValueGetTypeID() {
            return Err(());
        }
        if AXValueGetValue(value, RANGE, std::ptr::from_mut(&mut span).cast()) == 0 {
            let mut error = 0_i32;
            if AXValueGetValue(value, ERROR, std::ptr::from_mut(&mut error).cast()) != 0
                && matches!(error, -25205 | -25208 | -25212)
            // unsupported, unimplemented, no value
            {
                return Ok(None);
            }
            return Err(());
        }
    }
    let end = span.location.checked_add(span.length).ok_or(())?;
    if span.location < 0 || span.length < 0 {
        return Err(());
    }
    Ok(Some(span.location..end))
}

impl Attributes {
    /// A missing range allows a bounded value fallback. An explicitly empty
    /// or malformed viewport must not expose the beginning of the document.
    fn span(&self, index: usize) -> Result<Option<Range<isize>>, ()> {
        range_reply(&*self.0.get(index).ok_or(())?)
    }

    pub fn visible_text(&self, value: usize, range: usize, truncated: &mut bool) -> Option<String> {
        let raw = self.0.get(value)?;
        let text = raw.downcast_ref::<CFString>()?;
        let Ok(span) = self.span(range) else {
            *truncated = true;
            return None;
        };
        let span = span.unwrap_or(0..text.length());
        // An unfocused text area can expose the entire buffer as "visible".
        // Without a caret there is no trustworthy anchor for a long excerpt.
        if span.end > text.length() || span.end - span.start > CONTEXT {
            *truncated = true;
            return None;
        }
        slice(text, span, false)
    }

    /// Pages reports a whole page as visible even when only its empty
    /// margin intersects the window. Ask about the bounds of the text.
    pub fn text_bounds(&self, node: &Element, index: usize) -> Option<[f64; 4]> {
        let span = self.span(index).ok()??;
        if span.is_empty() || span.end - span.start > CONTEXT {
            return None;
        }
        node.range_bounds(&*self.0.get(index)?)
    }
}

impl Element {
    fn range_bounds(&self, range: &CFType) -> Option<[f64; 4]> {
        let rect = self.parameterized("AXBoundsForRange", range)?;
        let mut bounds = [0.0_f64; 4];
        // SAFETY: AX checks the value kind. A CGRect (3) contains four
        // consecutive doubles on 64-bit macOS.
        unsafe {
            (CFGetTypeID(Some(&rect)) == AXValueGetTypeID()
                && AXValueGetValue(&rect, 3, bounds.as_mut_ptr().cast()) != 0)
                .then_some(bounds)
        }
    }

    /// Ghostty 1.4 reports the whole scrollback as its visible range. Its
    /// selected range is in terminal cells, not offsets into that string.
    /// Only the direct selection is authoritative. At a stable scroll
    /// endpoint we can also include a bounded excerpt from that end.
    pub(crate) fn ghostty(&self) -> Editor {
        let selection = self
            .attribute("AXSelectedText")
            .and_then(|v| Some(super::prefix(v.downcast_ref::<CFString>()?)))
            .filter(|s| !s.is_empty());
        let position = || {
            self.element("AXParent")?
                .element("AXVerticalScrollBar")?
                .attribute("AXValue")?
                .downcast_ref::<CFNumber>()?
                .as_f64()
        };
        let mut result = Editor {
            selections: selection.into_iter().collect(),
            truncated: true,
            ..Editor::default()
        };
        let Some(edge @ (0. | 1.)) = position() else {
            return result;
        };
        if let Some(raw) = self.attribute("AXValue")
            && let Some(value) = raw.downcast_ref::<CFString>()
            && position() == Some(edge)
            && let Some((text, cut)) = terminal_output(value, edge == 1.)
            && result.selections.iter().all(|s| text.contains(s))
        {
            result.context = Some(text);
            result.truncated = cut;
        }
        result
    }

    fn string_for(&self, span: &Range<isize>) -> Option<CFRetained<CFString>> {
        let value = range_value(CFRange::new(span.start, span.end - span.start))?;
        self.parameterized("AXStringForRange", &value)?
            .downcast()
            .ok()
    }

    /// Read the active editor before walking the rest of the window. Avoid
    /// asking the app to serialize its entire buffer for a small viewport.
    pub(crate) fn editor(&self, deadline: Instant, view: TextView) -> Editor {
        let keys = [
            "AXSelectedText",
            "AXSelectedTextRange",
            "AXVisibleCharacterRange",
            "AXNumberOfCharacters",
            "AXTitle",
            "AXDescription",
            "AXPlaceholderValue",
            "AXSelectedTextRanges",
        ]
        .map(CFString::from_str);
        let keys = CFArray::from_retained_objects(if matches!(view, TextView::Reported) {
            &keys[..]
        } else {
            &keys[..7]
        });
        let Some(data) = self.read(&keys) else {
            return Editor {
                selections: self.selected_text(deadline).into_iter().collect(),
                truncated: true,
                ..Editor::default()
            };
        };
        let value = OnceCell::new();
        let buffer = || {
            value
                .get_or_init(|| self.attribute("AXValue"))
                .as_ref()?
                .downcast_ref::<CFString>()
        };
        let count = data
            .0
            .get(3)
            .and_then(|v| v.downcast_ref::<CFNumber>()?.as_isize())
            .filter(|n| *n >= 0);
        let read = |range: Range<isize>, clipped| {
            if range.is_empty() || count.is_some_and(|n| range.end > n) {
                return None;
            }
            if let Some(text) = self.string_for(&range) {
                if text.length() != range.end - range.start {
                    return None;
                }
                return slice(&text, 0..text.length(), clipped);
            }
            let text = buffer()?;
            if count.is_some_and(|n| n != text.length()) {
                return None;
            }
            slice(text, range, clipped)
        };
        let mut result = Editor {
            name: (4..7).find_map(|i| data.text(i).filter(|s| !s.trim().is_empty())),
            ..Editor::default()
        };
        let direct = data.text(0).filter(|s| !s.is_empty());
        let selected = data.span(1).ok().flatten();
        let current_range = || {
            let check =
                CFArray::from_retained_objects(&[CFString::from_str("AXSelectedTextRange")]);
            self.read(&check)?.span(0).ok()?
        };
        if let Some(value) = data.0.get(7)
            && let Some(array) = value.downcast_ref::<CFArray>()
            && array.len() > 1
        {
            let selections = read_selections(
                array,
                selected.as_ref(),
                direct.as_deref(),
                count,
                |range| {
                    (Instant::now() < deadline)
                        .then(|| read(range, false))
                        .flatten()
                },
                || self.attribute("AXSelectedTextRanges"),
            );
            result.truncated = selections.is_none();
            result.selections = selections.unwrap_or_default();
        } else {
            result.selections = direct
                .or_else(|| match selected.as_ref() {
                    Some(r) if !r.is_empty() => range_selection(r, read, current_range),
                    Some(_) => None,
                    None => self.marker_selection(deadline, false),
                })
                .into_iter()
                .collect();
        }
        let mut visible = match data.span(2) {
            Ok(Some(r)) if r == NOT_FOUND => r,
            Ok(Some(r)) if count.is_none_or(|n| r.end <= n) => r,
            Ok(None) => {
                0..count
                    .or_else(|| buffer().map(CFString::length))
                    .unwrap_or(0)
            }
            _ => {
                result.truncated = true;
                return result;
            }
        };
        if let TextView::SingleLine(bounds) = view {
            let n = count
                .or_else(|| buffer().map(CFString::length))
                .unwrap_or(0);
            let span = self.field_span(bounds, n, visible, selected.as_ref());
            if let Some(span) = span {
                let cut = span != (0..n);
                result.context = read(span, cut);
                if cut && current_range() != selected {
                    result.context = None;
                }
                result.truncated |= cut || result.context.is_none();
            } else {
                result.truncated |= n > 0;
            }
            return result;
        }
        let mut near = false;
        if let Some(n) = count
            && n > 0
            && !matches!(view, TextView::Reported)
            && (visible == NOT_FOUND || visible == (0..n))
        {
            if let Some(span) = view.measured(self, n, deadline) {
                visible = span;
            } else {
                near = true;
            }
        }
        // WebKit sometimes has no viewport. Chromium can report just a
        // short prefix in the value, count and viewport. Both can still
        // serve exact ranges relative to the selection in the full text.
        if visible == NOT_FOUND
            || selected
                .as_ref()
                .is_some_and(|r| count.is_some_and(|n| r.end > n && visible == (0..n)))
        {
            result.truncated = true;
            if let Some(r) = &selected
                && let [exact] = result.selections.as_slice()
                && let Some(text) = around_selection(r, exact, |range| self.string_for(range))
                && current_range().as_ref() == Some(r)
            {
                result.context = Some(text);
            }
            return result;
        }
        let anchor = selected
            .as_ref()
            .map(|r| r.start)
            .filter(|i| (visible.start..=visible.end).contains(i));
        let range = match (anchor, near) {
            (None, _) if near || visible.end - visible.start > CONTEXT => {
                result.truncated = true;
                return result;
            }
            (Some(at), true) => {
                at.saturating_sub(WEB_RADIUS).max(visible.start)
                    ..at.saturating_add(WEB_RADIUS).min(visible.end)
            }
            _ => excerpt(&visible, anchor),
        };
        result.truncated |= range != visible;
        if let Some(text) = read(range.clone(), result.truncated) {
            let len = text.len();
            let text = nearby(
                text,
                anchor.map(|i| i - range.start),
                if near { WEB_LINES } else { LINES_EACH_SIDE },
            );
            result.truncated |= text.len() < len;
            result.context = Some(text);
        } else if !range.is_empty() {
            result.truncated = true;
        }
        result
    }
}

fn terminal_output(value: &CFString, bottom: bool) -> Option<(String, bool)> {
    const ROWS: usize = 20;
    let len = value.length();
    let units = len.min(CONTEXT);
    let from = if bottom { len - units } else { 0 };
    let text = slice(value, from..from + units, units < len)?;
    let lines = text.trim_end_matches('\n');
    let excerpt = if bottom {
        let start = lines
            .rmatch_indices('\n')
            .nth(ROWS - 1)
            .map_or(0, |(i, _)| i + 1);
        &lines[start.max(lines.ceil_char_boundary(lines.len().saturating_sub(CONTEXT as usize)))..]
    } else {
        let end = lines
            .match_indices('\n')
            .nth(ROWS - 1)
            .map_or(lines.len(), |(i, _)| i);
        &lines[..end.min(lines.floor_char_boundary(CONTEXT as usize))]
    };
    Some((
        excerpt.to_owned(),
        units < len || excerpt.len() != lines.len(),
    ))
}

fn around_selection(
    range: &Range<isize>,
    exact: &str,
    query: impl Fn(&Range<isize>) -> Option<CFRetained<CFString>>,
) -> Option<String> {
    let len = range.end - range.start;
    if len <= 0 || len > CONTEXT / 2 || exact.encode_utf16().count() as isize != len {
        return None;
    }
    let before = range.start.min(WEB_RADIUS);
    // Near the end of the buffer a provider can reject any trailing
    // context. Verify the selected substring before using either result.
    for after in [WEB_RADIUS, 128, 32, 0] {
        let span = range.start - before..range.end.checked_add(after)?;
        let Some(text) = query(&span) else { continue };
        if text.length() != span.end - span.start
            || slice(&text, before..before + len, false)? != exact
        {
            return None;
        }
        let text = slice(&text, 0..text.length(), true)?;
        return Some(nearby(text, Some(before), WEB_LINES));
    }
    None
}

fn range_value(range: CFRange) -> Option<CFRetained<CFType>> {
    // SAFETY: AXValueCreate copies this CFRange and returns a +1 CF object.
    unsafe {
        Some(CFRetained::from_raw(NonNull::new(AXValueCreate(
            RANGE,
            std::ptr::from_ref(&range).cast(),
        ))?))
    }
}

fn range_selection(
    range: &Range<isize>,
    read: impl FnOnce(Range<isize>, bool) -> Option<String>,
    current: impl FnOnce() -> Option<Range<isize>>,
) -> Option<String> {
    // A changing range no longer describes the text just read. One extra
    // unit lets the Markdown formatter detect a clipped selection.
    let end = range.start + (range.end - range.start).min(SELECTION + 1);
    let text = read(range.start..end, end < range.end)?;
    (current()? == *range).then_some(text)
}

fn selection_ranges(array: &CFArray) -> Option<Vec<Range<isize>>> {
    // SAFETY: AXSelectedTextRanges contains CF objects. Verify the AX type
    // and range kind of each entry before reading any text.
    let values = unsafe { array.cast_unchecked::<CFType>() };
    if !(2..=MAX_RANGES).contains(&values.len()) {
        return None;
    }
    (0..values.len())
        .map(|i| range_reply(&*values.get(i)?).ok()?)
        .collect()
}

// NSTextView reports only its first selection through AXSelectedText, even
// when that first range is just a caret. Keep separate spans separate and
// verify the complete set after the last read, including any empty carets.
fn read_selections(
    array: &CFArray,
    first: Option<&Range<isize>>,
    direct: Option<&str>,
    count: Option<isize>,
    read: impl Fn(Range<isize>) -> Option<String>,
    current: impl FnOnce() -> Option<CFRetained<CFType>>,
) -> Option<Vec<String>> {
    let ranges = selection_ranges(array)?;
    if ranges.first() != first
        || ranges.windows(2).any(|rs| rs[0].end > rs[1].start)
        || count.is_some_and(|n| ranges.last().unwrap().end > n)
    {
        return None;
    }
    let mut remaining = SELECTION as usize;
    let mut texts = Vec::new();
    for range in &ranges {
        if range.is_empty() {
            continue;
        }
        if (range.end - range.start) as usize > remaining {
            return None;
        }
        let text = read(range.clone())?;
        remaining = remaining.checked_sub(text.len())?;
        texts.push(text);
    }
    if direct.is_some_and(|s| ranges[0].is_empty() || texts.first().is_none_or(|t| t != s))
        || selection_ranges(current()?.downcast_ref::<CFArray>()?)? != ranges
    {
        return None;
    }
    Some(texts)
}

/// Restrict both the amount requested across AX and the subsequent UTF-8
/// conversion. Keep the cursor in view even in a very large document.
fn excerpt(visible: &Range<isize>, anchor: Option<isize>) -> Range<isize> {
    let len = (visible.end - visible.start).min(CONTEXT);
    let start = anchor.map_or(visible.start, |at| {
        (at - len / 2).clamp(visible.start, visible.end - len)
    });
    start..start + len
}

fn nearby(text: String, anchor: Option<isize>, lines: usize) -> String {
    let Some(at) = anchor else { return text };
    if text.len() <= CONTEXT as usize && text.lines().count() <= lines + 1 {
        return text;
    }
    let mut offset = 0;
    let at = text
        .char_indices()
        .find_map(|(i, ch)| {
            let here = offset;
            offset += ch.len_utf16() as isize;
            (here >= at).then_some(i)
        })
        .unwrap_or(text.len());
    let start = text.ceil_char_boundary(at.saturating_sub(CONTEXT as usize / 2));
    let left = text[start..at]
        .rmatch_indices('\n')
        .nth(lines)
        .map_or(start, |(i, _)| start + i + 1);
    let end = text.floor_char_boundary(left + CONTEXT as usize);
    let right = text[at..end]
        .match_indices('\n')
        .nth(lines)
        .map_or(end, |(i, _)| at + i);
    text[left..right].to_owned()
}

fn slice(text: &CFString, range: Range<isize>, clipped: bool) -> Option<String> {
    if range.start < 0 || range.is_empty() || range.end > text.length() {
        return None;
    }
    let n = range.end - range.start;
    let mut units = vec![0u16; n as usize];
    // SAFETY: Both offsets are checked against the CFString above.
    unsafe { text.characters(CFRange::new(range.start, n), units.as_mut_ptr()) };
    // Only our own clipping may discard half a surrogate at a boundary.
    // Never turn a malformed selection into apparently exact text.
    let mut units = units.as_slice();
    if clipped {
        if matches!(units.first(), Some(0xdc00..=0xdfff)) {
            units = &units[1..];
        }
        if matches!(units.last(), Some(0xd800..=0xdbff)) {
            units = &units[..units.len() - 1];
        }
    }
    String::from_utf16(units).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uses_utf16_ranges_and_preserves_exact_live_selection() {
        let prefix = "🧩 café\n";
        let selected = "  🦀 diagnostic\n\n\treturn  ";
        let full = CFString::from_str(&format!("{prefix}{selected}\nnext"));
        let start = prefix.encode_utf16().count() as isize;
        let len = selected.encode_utf16().count() as isize;
        let range = range_value(CFRange::new(start, len)).unwrap();
        let data = Attributes(
            CFArray::from_objects(&[&*full, &*range]),
            Default::default(),
        );
        let span = data.span(1).unwrap().unwrap();
        assert_eq!(span, start..start + len);
        let mut cut = false;
        assert_eq!(data.visible_text(0, 1, &mut cut).as_deref(), Some(selected));
        assert!(!cut);
        let read = |r, clipped| slice(&full, r, clipped);
        assert_eq!(
            range_selection(&span, read, || Some(span.clone())).as_deref(),
            Some(selected)
        );
        assert!(range_selection(&span, read, || Some(1..1)).is_none());
        assert!(range_selection(&span, read, || None).is_none());
    }

    fn spans(ranges: &[(isize, isize)]) -> CFRetained<CFArray> {
        use objc2_core_foundation::Type;
        let values = ranges
            .iter()
            .map(|&(start, len)| range_value(CFRange::new(start, len)).unwrap())
            .collect::<Vec<_>>();
        CFArray::from_retained_objects(&values).as_opaque().retain()
    }

    #[test]
    fn disjoint_selections_keep_whitespace_skip_carets_and_recheck_all_ranges() {
        let text = CFString::from_str("  gap🦀\t");
        let selections = spans(&[(0, 2), (4, 0), (5, 3)]);
        let read = |r| slice(&text, r, false);
        let probe = |first, direct, current: CFRetained<CFArray>| {
            read_selections(
                &selections,
                Some(&first),
                direct,
                Some(text.length()),
                read,
                || Some(current.into()),
            )
        };
        assert_eq!(
            probe(0..2, Some("  "), selections.clone()).unwrap(),
            ["  ", "🦀\t"]
        );
        assert!(probe(0..2, None, spans(&[(0, 2), (4, 0), (5, 2)])).is_none());
        assert!(probe(0..2, Some("ab"), selections.clone()).is_none());
        assert!(probe(5..8, None, selections.clone()).is_none());
        let mixed = spans(&[(0, 0), (5, 2)]);
        let texts = read_selections(&mixed, Some(&(0..0)), None, None, read, || {
            Some(mixed.clone().into())
        });
        assert_eq!(texts.unwrap(), ["🦀"]);
    }

    #[test]
    fn invalid_or_excessive_range_sets_are_omitted_together() {
        for spans in [
            spans(&[(0, 2), (1, 3)]),
            spans(&[(0, 2), (-1, 1)]),
            spans(&[(0, 2), (isize::MAX, 3)]),
            spans(&[(0, 2), (9, 1)]),
            spans(&[(0, 2); MAX_RANGES + 1]),
        ] {
            assert!(
                read_selections(
                    &spans,
                    Some(&(0..2)),
                    None,
                    Some(9),
                    |_| panic!("invalid ranges should not be read"),
                    || None
                )
                .is_none()
            );
        }
        let values = spans(&[(0, 2), (4, SELECTION - 2)]);
        assert!(
            read_selections(
                &values,
                Some(&(0..2)),
                None,
                None,
                |r| Some("a".repeat(r.len())),
                || Some(values.clone().into())
            )
            .is_some()
        );
        assert!(
            read_selections(
                &values,
                Some(&(0..2)),
                None,
                None,
                |r| Some("é".repeat(r.len())),
                || Some(values.clone().into())
            )
            .is_none()
        );
    }

    #[test]
    fn distinguishes_missing_viewports_from_bad_replies() {
        let text = CFString::from_str("small document");
        let read = |span: &CFType| {
            let attrs = Attributes(CFArray::from_objects(&[&*text, span]), Default::default());
            let mut cut = false;
            (attrs.visible_text(0, 1, &mut cut), cut)
        };
        let expected = (Some("small document".to_owned()), false);
        // SAFETY: Core Foundation exports this immutable singleton.
        assert_eq!(
            read(unsafe { objc2_core_foundation::kCFNull.unwrap() }),
            expected
        );
        assert_eq!(read(&text), (None, true));
        for status in [-25205_i32, -25208, -25212, -25204, -25202] {
            // SAFETY: AXValueCreate copies a 32-bit AXError into an owned object.
            let value = unsafe {
                CFRetained::from_raw(
                    NonNull::new(AXValueCreate(ERROR, std::ptr::from_ref(&status).cast())).unwrap(),
                )
            };
            if matches!(status, -25204 | -25202) {
                assert_eq!(read(&value), (None, true));
            } else {
                assert_eq!(read(&value), expected);
            }
        }
    }

    #[test]
    fn explicit_empty_invalid_or_stale_viewports_do_not_fall_back_to_a_prefix() {
        let text = CFString::from_str("not in view");
        for (start, len) in [(0, 0), (-1, 2), (1, -1), (isize::MAX, 8), (56, 1)] {
            let range = range_value(CFRange::new(start, len)).unwrap();
            let data = Attributes(
                CFArray::from_objects(&[&*text, &*range]),
                Default::default(),
            );
            assert!(data.visible_text(0, 1, &mut false).is_none());
        }
    }

    #[test]
    fn does_not_emit_an_unfocused_buffers_unrelated_prefix() {
        let value = CFString::from_str(&"distant ".repeat(5000));
        let all = range_value(CFRange::new(0, value.length())).unwrap();
        let data = Attributes(CFArray::from_objects(&[&*value, &*all]), Default::default());
        let mut cut = false;
        assert!(data.visible_text(0, 1, &mut cut).is_none());
        assert!(cut);
    }

    #[test]
    fn terminal_output_keeps_the_requested_end_and_unicode_tail() {
        let history = format!(
            "old output\n{}\n\t🧩 café\n  last 🦀",
            "earlier\n".repeat(4000)
        );
        let buffer = CFString::from_str(&history);
        let (bottom, cut) = terminal_output(&buffer, true).unwrap();
        assert!(cut && !bottom.contains("old output"));
        assert!(bottom.ends_with("\t🧩 café\n  last 🦀"));
        assert_eq!(bottom.lines().count(), 20);
        let (top, cut) = terminal_output(&buffer, false).unwrap();
        assert!(cut && top.starts_with("old output"));
        assert!(!top.contains("last"));
        let long = CFString::from_str(&format!("{}end", "🦀".repeat(10_000)));
        let (bottom, cut) = terminal_output(&long, true).unwrap();
        assert!(cut && bottom.len() <= CONTEXT as usize && bottom.ends_with("end"));
        assert!(!bottom.contains('�'));
        let short = CFString::from_str("🧩 café\nfinal 🦀");
        assert_eq!(
            terminal_output(&short, true),
            Some((short.to_string(), false))
        );
    }

    #[test]
    fn validates_the_selection_inside_each_requested_excerpt() {
        let selection = "  café\n\n\t🦀";
        let end = 32_000 + selection.encode_utf16().count() as isize;
        let range = 32_000..end;
        let before = format!("{}nearby\n", "x\n".repeat(252)) + " ";
        assert_eq!(before.len(), 512);
        let response = format!("{before}{selection}{}", "\n".repeat(512));
        let actual = around_selection(&range, selection, |span| {
            assert_eq!(*span, range.start - 512..end + 512);
            Some(CFString::from_str(&response))
        })
        .unwrap();
        assert!(actual.contains("nearby") && actual.contains(selection));
        assert!(actual.lines().count() <= 65);
        // A provider near EOF may only accept the shorter request.
        let actual = around_selection(&range, selection, |span| {
            (span.end == end).then(|| CFString::from_str(&format!("{before}{selection}")))
        })
        .unwrap();
        assert!(actual.ends_with(selection));
        // Neither a shifted range nor the right length with stale content is a match.
        for stale in [response[1..].to_owned(), response.replace("café", "cote")] {
            assert!(
                around_selection(&range, selection, |_| Some(CFString::from_str(&stale))).is_none()
            );
        }
        assert!(around_selection(&(0..0), "", |_| unreachable!()).is_none());
        assert!(around_selection(&(0..2), "abc", |_| unreachable!()).is_none());
    }

    #[test]
    fn keeps_context_at_the_caret_within_its_viewport_and_utf8_budget() {
        let visible = 100_000..170_000;
        for caret in [100_000, 123_456, 170_000] {
            let part = excerpt(&visible, Some(caret));
            assert!(part.start >= visible.start && part.end <= visible.end);
            assert!(part.start <= caret && caret <= part.end);
            assert_eq!(part.end - part.start, CONTEXT);
        }
        let before = format!("unrelated\n{}\n", "🧩".repeat(3500));
        let text = format!("{before}  live selection\n{}distant", "\n".repeat(200));
        let part = nearby(
            text,
            Some(before.encode_utf16().count() as isize),
            LINES_EACH_SIDE,
        );
        assert!(part.len() <= CONTEXT as usize);
        assert!(part.contains("  live selection"));
        assert!(!part.contains("unrelated") && !part.contains("distant"));
    }

    #[test]
    fn bounded_reads_do_not_introduce_replacement_characters() {
        let value = CFString::from_str("🧩live🦀");
        assert!(slice(&value, 1..7, false).is_none());
        assert_eq!(slice(&value, 1..7, true).as_deref(), Some("live"));
        let selection = 7..isize::MAX;
        range_selection(
            &selection,
            |r, cut| {
                assert!(cut);
                assert_eq!(r, 7..7 + SELECTION + 1);
                Some(String::new())
            },
            || Some(selection.clone()),
        )
        .unwrap();
    }
}
