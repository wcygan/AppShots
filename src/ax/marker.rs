//! Text markers belong to the originating control. Never interpret their
//! bytes as offsets or pass them to a different document.
use super::{
    AXTextMarkerRangeCopyEndMarker, AXTextMarkerRangeCopyStartMarker, AXTextMarkerRangeGetTypeID,
    Element, prefix, secure,
};
use objc2_core_foundation::{
    CFArray, CFDictionary, CFGetTypeID, CFNumber, CFRetained, CFString, CFType,
};
use std::{ptr::NonNull, time::Instant};

fn endpoints(range: &CFType) -> Option<[CFRetained<CFType>; 2]> {
    // SAFETY: Check the opaque range type. Both Copy functions return
    // owned AXTextMarker objects, retained until the query completes.
    unsafe {
        if CFGetTypeID(Some(range)) != AXTextMarkerRangeGetTypeID() {
            return None;
        }
        Some([
            CFRetained::from_raw(NonNull::new(AXTextMarkerRangeCopyStartMarker(range))?),
            CFRetained::from_raw(NonNull::new(AXTextMarkerRangeCopyEndMarker(range))?),
        ])
    }
}

// Start and end follow the direction of selection. We can only keep the
// text if both are before the protected field or both are past it.
fn outside_field<T: Copy, U: Copy>(
    [a, b]: [T; 2],
    [left, right]: [U; 2],
    before: impl Fn(T, U) -> Option<bool>,
) -> Option<()> {
    if before(a, left)? && before(b, left)? {
        return Some(());
    }
    (!before(a, right)? && !before(b, right)?).then_some(())
}

impl Element {
    fn marker_owner(&self, marker: &CFType) -> Option<Element> {
        Self::from_value(
            self.parameterized("AXUIElementForTextMarker", marker)?,
            &self.1,
        )
    }

    pub(crate) fn marker_selection(&self, deadline: Instant, check_fields: bool) -> Option<String> {
        let range = self.attribute("AXSelectedTextMarkerRange")?;
        let [start, end] = endpoints(&range)?;
        if start == end {
            return None;
        }
        let first = self.marker_owner(&start)?;
        let last = self.marker_owner(&end)?;
        // A document can retain a text control's last selection after
        // focus has left it, even after the page clears its own ranges.
        let validate = |owner: &Element| {
            if owner != self {
                let path = owner.path_to(self, deadline)?;
                if path.text_control.is_some_and(|f| {
                    (check_fields && f.flag("AXFocused") != Some(true)) || f.masked_web_text()
                }) {
                    return None;
                }
            }
            Some(())
        };
        validate(&first)?;
        if first != last {
            validate(&last)?;
            if check_fields {
                self.check_fields([(&start, &first), (&end, &last)], deadline)?;
            }
        }
        let text = self.parameterized("AXStringForTextMarkerRange", &range)?;
        Some(prefix(text.downcast_ref::<CFString>()?)).filter(|s| !s.is_empty())
    }

    // A selection can begin and end in ordinary paragraphs yet include a
    // password field between them. Search the document, including scrolled
    // controls. Only request structure and markers from protected fields.
    fn check_fields(&self, selection: [(&CFType, &Element); 2], deadline: Instant) -> Option<()> {
        const LIMIT: usize = 32;
        let keys = ["AXSearchKey", "AXResultsLimit", "AXDirection"].map(CFString::from_str);
        let controls = CFString::from_str("AXTextFieldSearchKey");
        let limit = CFNumber::new_isize((LIMIT + 1) as isize);
        let next = CFString::from_str("AXDirectionNext");
        let query = CFDictionary::from_slices(
            &keys.each_ref().map(|k| &**k),
            &[&*controls as &CFType, &limit, &next],
        );
        let fields = super::Children::from_value(
            self.parameterized("AXUIElementsForSearchPredicate", query.as_opaque())?,
            &self.1,
        )?;
        if fields.len() > LIMIT {
            return None;
        }
        let keys = CFArray::from_retained_objects(
            &["AXRole", "AXSubrole", "AXProtectedContent"].map(CFString::from_str),
        );
        for i in 0..fields.len() {
            if Instant::now() >= deadline {
                return None;
            }
            let field = fields.get(i)?;
            let info = field.read(&keys)?;
            if !secure(&info.text(0)?, info.text(1).as_deref(), info.flag(2))
                && !field.masked_web_text()
            {
                continue;
            }
            self.check_field(selection, &field)?;
        }
        Some(())
    }

    fn check_field(&self, selection: [(&CFType, &Element); 2], field: &Element) -> Option<()> {
        let protected = self.parameterized("AXTextMarkerRangeForUIElement", &field.0)?;
        let [left, right] = endpoints(&protected)?;
        outside_field(selection, [&*left, &*right], |point, edge| {
            self.before(point, edge)
        })
    }

    // Firefox's field search can miss steppers, combo boxes and rich
    // editors. WebKit can include masked text embedded in a selection.
    // Locate the actual characters, even in controls far off screen.
    pub(crate) fn check_masks(&self, text: &str, deadline: Instant) -> Option<()> {
        if !text.contains(super::WEB_MASKS) {
            return Some(());
        }
        let range = self.attribute("AXSelectedTextMarkerRange")?;
        let [a, b] = endpoints(&range)?;
        let index = |marker: &CFType| {
            self.parameterized("AXIndexForTextMarker", marker)?
                .downcast_ref::<CFNumber>()?
                .as_isize()
        };
        let positions = mask_positions(text, index(&a)?, index(&b)?)?;
        let current = self.parameterized("AXStringForTextMarkerRange", &range)?;
        let current = current.downcast_ref::<CFString>()?;
        if current.length() > 12 * 1024 || prefix(current) != text {
            return None;
        }

        let mut previous = None;
        for position in positions {
            if Instant::now() >= deadline {
                return None;
            }
            let marker =
                self.parameterized("AXTextMarkerForIndex", &CFNumber::new_isize(position))?;
            if index(&marker)? != position {
                return None;
            }
            let owner = self.marker_owner(&marker)?;
            if previous.as_ref() == Some(&owner) {
                continue;
            }
            let path = owner.path_to(self, deadline)?;
            if path
                .text_control
                .is_some_and(|field| field.masked_web_text())
            {
                return None;
            }
            previous = Some(owner);
        }
        Some(())
    }

    // Chromium indices can be relative to different controls. Ask the
    // provider to order the pair. Firefox can recreate the markers, so
    // compare the owning text elements instead of the opaque bytes.
    fn before(&self, (point, owner): (&CFType, &Element), other: &CFType) -> Option<bool> {
        let pair = CFArray::from_objects(&[point, other]);
        let range =
            self.parameterized("AXTextMarkerRangeForUnorderedTextMarkers", pair.as_opaque())?;
        let [a, b] = endpoints(&range)?;
        let left = self.marker_owner(&a)? == *owner;
        let right = self.marker_owner(&b)? == *owner;
        (left != right).then_some(left)
    }
}

// Gecko associates a boundary with the preceding text leaf. Ask for
// the end of each symbol. Reject offsets in different coordinate systems
// (e.g. a paragraph break counted only in the string).
fn mask_positions(text: &str, start: isize, end: isize) -> Option<Vec<isize>> {
    let mut offset = start.min(end);
    if offset < 0 {
        return None;
    }
    let mut positions = Vec::new();
    for ch in text.chars() {
        offset = offset.checked_add(ch.len_utf16() as isize)?;
        if super::WEB_MASKS.contains(&ch) {
            if positions.len() == 32 {
                return None;
            }
            positions.push(offset);
        }
    }
    (offset == start.max(end)).then_some(positions)
}

#[test]
fn mask_checks_use_verified_utf16_positions_in_both_directions() {
    for (start, end) in [(24, 31), (31, 24)] {
        assert_eq!(
            mask_positions("• 🦀◦ ■", start, end),
            Some(vec![25, 29, 31])
        );
    }
    assert_eq!(mask_positions("•", -1, 0), None);
    assert_eq!(mask_positions("•", isize::MAX, isize::MAX), None);
    assert_eq!(mask_positions("a\n•", 2, 4), None);
    assert_eq!(mask_positions(&"•".repeat(33), 0, 33), None);
}

#[test]
fn protected_fields_inside_a_selection_are_excluded_in_both_directions() {
    let field = [5, 9];
    for (points, safe) in [
        ([1, 4], true),
        ([10, 15], true),
        ([1, 15], false),
        ([1, 6], false),
        ([6, 8], false),
        ([8, 12], false),
    ] {
        let [first, last] = points;
        for selection in [points, [last, first]] {
            assert_eq!(
                outside_field(selection, field, |a, b| Some(a < b)).is_some(),
                safe
            );
            assert!(outside_field(selection, field, |_, _| None).is_none());
        }
    }
}
