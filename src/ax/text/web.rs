//! Web controls can flatten a whole document into one Accessibility value.
//! Use actual viewport information when the browser supplies it.
use super::{
    Attributes, CONTEXT, Editor, Element, NOT_FOUND, WEB_LINES, WEB_RADIUS, range_reply,
    range_value, slice,
};
use crate::ax::{AXValueCreate, WEB_MASKS};
use objc2_core_foundation::{CFArray, CFAttributedString, CFNumber, CFRange, CFRetained, CFString};
use std::{
    ops::Range,
    ptr::NonNull,
    time::{Duration, Instant},
};

// A plain web textarea can report every character as visible. Firefox
// supplies glyph bounds, while WebKit maps screen positions to offsets.
// Chromium may supply neither, so keep only a short excerpt at the caret.
#[derive(Clone, Copy)]
pub(crate) enum TextView {
    Reported,
    SingleLine([f64; 4]),
    Nearby,
    Bounds([f64; 4]),
    Positions([f64; 4]),
}

const SHORT_FIELD: isize = 64;

fn masked_prefix(text: &str) -> bool {
    let mut chars = text.chars();
    matches!(chars.next(), Some(first) if WEB_MASKS.contains(&first) && chars.all(|ch| ch == first))
}

impl Element {
    /// CSS can mask an ordinary control without a protected AX role.
    /// WebKit can still return clear text for both AXValue and
    /// AXStringForRange. Inspect the attributed presentation first.
    pub(crate) fn masked_web_text(&self) -> bool {
        let presented = |len| {
            let range = range_value(CFRange::new(0, len))?;
            let value = self
                .parameterized("AXAttributedStringForRange", &range)
                .or_else(|| {
                    // Firefox exposes a number input as a spin button. Its
                    // rendered text is available only through text markers.
                    if self.string("AXRole").as_deref() != Some("AXIncrementor") {
                        return None;
                    }
                    let markers = self.parameterized("AXTextMarkerRangeForUIElement", &self.0)?;
                    self.parameterized("AXAttributedStringForTextMarkerRange", &markers)
                })?;
            let text = value.downcast_ref::<CFAttributedString>()?.string()?;
            slice(&text, 0..len.min(text.length()), false)
        };
        if !presented(1).is_some_and(|s| masked_prefix(&s)) {
            return false;
        }
        // A leading bullet can also be a list. Check a bounded prefix
        // before suppressing that field. Never request its raw value here.
        let count = self
            .attribute("AXNumberOfCharacters")
            .and_then(|n| n.downcast_ref::<CFNumber>()?.as_isize())
            .unwrap_or(0);
        count <= 1 || presented(count.min(32)).is_none_or(|s| masked_prefix(&s))
    }
}

// Single-line controls can report a whole horizontally scrolled buffer as
// visible. Keep only a small amount of text on each side of a verified
// selection or caret. Never use a retained caret in an unfocused field.
fn near_field(range: &Range<isize>, visible: Range<isize>) -> Option<Range<isize>> {
    if visible.is_empty()
        || range.start < visible.start
        || range.end > visible.end
        || range.end - range.start > SHORT_FIELD
    {
        return None;
    }
    Some((range.start - 16).max(visible.start)..range.end.saturating_add(16).min(visible.end))
}

impl Element {
    pub(super) fn field_span(
        &self,
        viewport: [f64; 4],
        count: isize,
        visible: Range<isize>,
        selected: Option<&Range<isize>>,
    ) -> Option<Range<isize>> {
        if count <= 0 || (visible != NOT_FOUND && visible.end > count) {
            return None;
        }
        if !visible.is_empty() && visible.end - visible.start <= SHORT_FIELD {
            return Some(visible);
        }
        // WebKit can report NSNotFound or zero even for short, fully
        // visible text. The field border can extend a point outside the
        // parent. Check the glyphs against both rectangles.
        if count <= SHORT_FIELD {
            let field = self.frame()?;
            let range = range_value(CFRange::new(0, count))?;
            let text = self.range_bounds(&range)?;
            return (contains(viewport, text) && contains(field, text)).then_some(0..count);
        }
        let visible = if visible == NOT_FOUND {
            0..count
        } else {
            visible
        };
        near_field(selected?, visible)
    }
}

impl TextView {
    pub(super) fn measured(
        self,
        node: &Element,
        count: isize,
        deadline: Instant,
    ) -> Option<Range<isize>> {
        let (Self::Bounds(view) | Self::Positions(view)) = self else {
            return None;
        };
        if count <= 0 || count > i32::MAX as isize || Instant::now() >= deadline {
            return None;
        }
        let field = node.frame()?;
        if !contains(view, field) {
            return None;
        }
        let [x, y, w, h] = field;
        if matches!(self, Self::Positions(_)) {
            if w <= 16. || h <= 16. {
                return None;
            }
            let at = |point: [f64; 2]| {
                // SAFETY: AXValueCreate copies the two doubles of a CGPoint.
                let value = unsafe {
                    CFRetained::from_raw(NonNull::new(AXValueCreate(1, point.as_ptr().cast()))?)
                };
                let offset = node.parameterized("AXRangeForPosition", &value)?;
                Some(range_reply(&offset).ok()??.start)
            };
            // Avoid the border and the vertical scroll bar. A point in the
            // scroll bar can report offset zero, even at the end of a field.
            let start = at([x + 7., y + 7.])?;
            let end = at([x + w - 24_f64.min(w / 2.), y + h - 7.])?;
            return (start < end && end <= count).then_some(start..end);
        }
        // In a plain textarea character rows are ordered top to bottom.
        // Bound the cost by searching only when the endpoint is off screen.
        visible_characters(count, y, y + h, |i| {
            if Instant::now() >= deadline {
                return None;
            }
            let value = range_value(CFRange::new(i, 1))?;
            let mut rect = node.range_bounds(&value)?;
            // Gecko's first character-bounds query starts loading a remote
            // cache and can return an empty rectangle. Retry only this initial
            // miss. A zero-width glyph with a line height is already valid.
            if i == 0 {
                for micros in [500, 2000, 5000] {
                    let wait = Duration::from_micros(micros);
                    if rect[2] != 0. || rect[3] != 0. || Instant::now() + wait >= deadline {
                        break;
                    }
                    std::thread::sleep(wait);
                    rect = node.range_bounds(&value)?;
                }
            }
            let [_, top, _, height] = rect;
            (height > 0. && top.is_finite() && height.is_finite()).then_some(top + height / 2.)
        })
    }
}

fn visible_characters(
    n: isize,
    top: f64,
    bottom: f64,
    at: impl Fn(isize) -> Option<f64>,
) -> Option<Range<isize>> {
    if n <= 0 || !top.is_finite() || !bottom.is_finite() || top >= bottom {
        return None;
    }
    let center = |i| at(i).filter(|y| y.is_finite());
    let boundary = |edge| {
        let (mut low, mut high) = (0, n);
        while low < high {
            let mid = low + (high - low) / 2;
            if center(mid)? < edge {
                low = mid + 1;
            } else {
                high = mid;
            }
        }
        Some(low)
    };
    let start = if center(0)? < top { boundary(top)? } else { 0 };
    let end = if center(n - 1)? >= bottom {
        boundary(bottom)?
    } else {
        n
    };
    // A scroll during the search can invalidate either endpoint.
    (start < end
        && (top..bottom).contains(&center(start)?)
        && (top..bottom).contains(&center(end - 1)?))
    .then_some(start..end)
}

fn contains([x, y, w, h]: [f64; 4], [a, b, c, d]: [f64; 4]) -> bool {
    [x, y, x + w, y + h, a, b, a + c, b + d]
        .into_iter()
        .all(f64::is_finite)
        && w > 0.
        && h > 0.
        && c > 0.
        && d > 0.
        && a >= x
        && b >= y
        && a + c <= x + w
        && b + d <= y + h
}

impl Attributes {
    /// An unfocused textarea has no current caret to anchor an excerpt.
    /// Keep a short value or the measured visible portion, never a retained
    /// selection from a previous field.
    pub(crate) fn web_value(
        &self,
        [value, range]: [usize; 2],
        node: &Element,
        view: TextView,
        deadline: Instant,
        truncated: &mut bool,
    ) -> Option<String> {
        let value_ref = self.0.get(value)?;
        let text = value_ref.downcast_ref::<CFString>()?;
        let len = text.length();
        if len == 0 {
            return None;
        }
        if let TextView::SingleLine(bounds) = view {
            let visible = self.span(range).ok()?.unwrap_or(0..len);
            let span = node.field_span(bounds, len, visible, None);
            *truncated |= span.as_ref() != Some(&(0..len));
            return slice(text, span?, false);
        }
        let empty = match self.span(range) {
            Ok(None) => false,
            Ok(Some(r)) if r == (0..len) || r == NOT_FOUND => false,
            // Safari returns zero for an unfocused field. Its screen
            // positions can still identify a range in the same control.
            Ok(Some(r)) if r == (0..0) && matches!(view, TextView::Positions(_)) => true,
            _ => return self.visible_text(value, range, truncated),
        };
        if let Some(span) = view.measured(node, len, deadline)
            && span.end - span.start <= CONTEXT
            && let Some(s) = slice(text, span, false)
        {
            return Some(s);
        }
        if !empty
            && len <= WEB_RADIUS
            && let Some(s) = slice(text, 0..len, false)
            && s.lines().count() <= WEB_LINES
        {
            return Some(s);
        }
        *truncated = true;
        None
    }
}

impl Element {
    /// The walk reads the visible paragraphs. Avoid asking for a flattened
    /// value or a visible range, both of which can span the entire document.
    pub(crate) fn rich_editor(&self, deadline: Instant, webkit: bool) -> Editor {
        let keys = CFArray::from_retained_objects(
            &["AXTitle", "AXDescription", "AXPlaceholderValue"].map(CFString::from_str),
        );
        let name = self
            .read(&keys)
            .and_then(|data| (0..3).find_map(|i| data.text(i).filter(|s| !s.trim().is_empty())));
        // WebKit can count paragraph breaks differently in AXSelectedText
        // and AXValue. Its text markers identify the actual highlighted run.
        let selection = self.marker_selection(deadline, !webkit);
        Editor {
            name,
            selections: selection.into_iter().collect(),
            ..Editor::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::nearby;
    use super::*;

    #[test]
    fn masked_controls_and_bulleted_text_are_distinct() {
        for mask in ["•", "◦", "■"] {
            assert!(masked_prefix(mask));
            assert!(masked_prefix(&mask.repeat(32)));
            assert!(!masked_prefix(&format!("{mask} Readings")));
        }
        assert!(!masked_prefix(""));
        assert!(!masked_prefix("◦■•"));
        assert!(!masked_prefix("Setting •••••• end"));
    }

    #[test]
    fn single_line_context_stays_within_the_reported_interval() {
        assert_eq!(near_field(&(500..519), 0..4000), Some(484..535));
        assert_eq!(near_field(&(500..519), 490..530), Some(490..530));
        assert_eq!(near_field(&(0..0), 0..1000), Some(0..16));
        assert_eq!(near_field(&(1000..1000), 0..1000), Some(984..1000));
        assert_eq!(near_field(&(25..89), 0..100), Some(9..100));
        assert!(near_field(&(25..90), 0..100).is_none());
        assert!(near_field(&(25..25), 25..25).is_none());
        assert!(near_field(&(24..30), 25..125).is_none());
        assert!(near_field(&(100..126), 25..125).is_none());
        assert!(near_field(&NOT_FOUND, 0..125).is_none());
    }

    #[test]
    fn glyph_bounds_isolate_only_visible_rows_with_logarithmic_work() {
        for first in [0, 1870, 9990] {
            let reads = std::cell::Cell::new(0);
            let span = visible_characters(1_000_000, -100., 100., |i| {
                assert!((0..1_000_000).contains(&i));
                reads.set(reads.get() + 1);
                Some(-90. + (i / 100 - first) as f64 * 20.)
            });
            assert_eq!(span, Some(first * 100..(first + 10) * 100));
            assert!(reads.get() <= 44);
        }
        for y in [None, Some(f64::NAN), Some(-1.), Some(15.)] {
            assert!(visible_characters(100, 0., 15., |_| y).is_none());
        }
        assert_eq!(visible_characters(1, 0., 15., |_| Some(0.)), Some(0..1));
        let moved = std::cell::Cell::new(false);
        assert!(
            visible_characters(10, 0., 15., |_| {
                Some(if moved.replace(true) { 90. } else { 1. })
            })
            .is_none()
        );
    }

    #[test]
    fn browser_context_limits_both_sides_even_with_a_short_buffer() {
        let text = "first\n1\n2\n3\n4\n🧩\n6\n7\n8\n9\nlast";
        let anchor = text.find('🧩').unwrap() as isize;
        assert_eq!(
            nearby(text.into(), Some(anchor), WEB_LINES),
            "1\n2\n3\n4\n🧩\n6\n7\n8\n9"
        );
        assert_eq!(
            nearby("a\nb\nc\nd\ne\nf".into(), Some(0), WEB_LINES),
            "a\nb\nc\nd\ne"
        );
    }

    #[test]
    fn whole_field_requires_positive_bounds_inside_the_visible_page() {
        let page = [-900., 50., 800., 500.];
        assert!(contains(page, page));
        assert!(contains(page, [-370., 50., 270., 37.]));
        for invalid in [
            [-901., 50., 120., 48.],
            [-900., 49., 120., 48.],
            [-370., 50., 271., 37.],
            [-370., 500., 270., 51.],
            [-370., 50., 0., 37.],
            [-370., 50., 270., -1.],
            [f64::NAN, 50., 270., 37.],
            [-370., 50., f64::INFINITY, 37.],
        ] {
            assert!(!contains(page, invalid));
            assert!(!contains(invalid, page));
        }
        let overflow = [f64::MAX, 0., f64::MAX, 1.];
        assert!(!contains(overflow, overflow));
    }
}
