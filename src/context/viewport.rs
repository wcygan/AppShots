//! Keep the visible part of a long web document within the AX visit budget.
pub(super) fn text_point(frame: [f64; 4], bounds: [f64; 4]) -> Option<[f32; 2]> {
    if !frame.into_iter().all(f64::is_finite) {
        return None;
    }
    let [x, y, w, h] = intersection(frame, bounds)?;
    let point = [(x + w / 2.) as f32, (y + h / 2.) as f32];
    (w > 1. && h > 1. && point.into_iter().all(f32::is_finite)).then_some(point)
}

pub(super) fn intersection([x, y, w, h]: [f64; 4], [a, b, c, d]: [f64; 4]) -> Option<[f64; 4]> {
    let left = x.max(a);
    let top = y.max(b);
    let width = (x + w).min(a + c) - left;
    let height = (y + h).min(b + d) - top;
    (width > 0. && height > 0.).then_some([left, top, width, height])
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Edge {
    Top,
    Bottom,
}

// Chromium can list thousands of scrolled-out rows in AXVisibleChildren,
// clamped to one point at the top or zero height at the bottom.
pub(super) fn outside(
    [_, y, _, height]: [f64; 4],
    [_, top, _, h]: [f64; 4],
    chromium: bool,
) -> Option<Edge> {
    if chromium && height == 0. && h > 2. && (y - top - h).abs() <= 0.5 {
        return Some(Edge::Bottom);
    }
    if height <= 0. || h <= 2. {
        return None;
    }
    let pinned = chromium && height <= 1.;
    if y + height <= top || (pinned && (y - top).abs() <= 0.5) {
        Some(Edge::Top)
    } else if y >= top + h || (pinned && (y + height - top - h).abs() <= 0.5) {
        Some(Edge::Bottom)
    } else {
        None
    }
}

/// Skip runs of rows clipped to either edge. Fixed headers and footers
/// can precede those runs in the AX tree. Preserve those items and the
/// provider's reading order, even for a bottom-to-top layout.
pub(super) fn visible_rows(
    count: usize,
    web: bool,
    mut at: impl FnMut(usize) -> Option<Edge>,
) -> [std::ops::Range<usize>; 3] {
    let mut leading = 0..0;
    let mut middle = 0..count;
    let mut trailing = count..count;
    if web && count >= 64 {
        for reverse in [false, true] {
            let index = |i| {
                if reverse {
                    middle.end - 1 - i
                } else {
                    middle.start + i
                }
            };
            // Probe a bounded number of siblings. Missing geometry never
            // counts as evidence that a row is off screen.
            let Some((first, edge)) =
                (0..middle.len().min(8)).find_map(|i| at(index(i)).map(|edge| (i, edge)))
            else {
                continue;
            };
            let (mut low, mut high) = (first + 1, middle.len());
            while low < high {
                let mid = low + (high - low) / 2;
                if at(index(mid)) == Some(edge) {
                    low = mid + 1;
                } else {
                    high = mid;
                }
            }
            if reverse {
                trailing.start = middle.end - first;
                middle.end -= low;
            } else {
                leading.end = first;
                middle.start += low;
            }
        }
    }
    [leading, middle, trailing]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checks_only_real_text_within_the_page() {
        let page = [-120., 40., 600., 400.];
        assert_eq!(text_point([-220., 20., 200., 40.], page), Some([-70., 50.]));
        for frame in [
            [-50., 439., 230., 35.],
            [-50., 440., 230., 35.],
            [0., 40., 300., 1.],
            [f64::INFINITY, 40., 300., 20.],
            [0., f64::NAN, 300., 20.],
        ] {
            assert_eq!(text_point(frame, page), None);
        }
    }

    #[test]
    fn finds_visible_rows_without_spending_the_budget_on_a_long_prefix() {
        use Edge::*;
        for (count, expected) in [
            (0, 0..0),
            (1, 0..1),
            (2300, 0..13),
            (2300, 1140..1156),
            (2300, 2286..2300),
            (2300, 2300..2300),
            (2300, 0..0),
            (1_000_000, 123_456..123_457),
        ] {
            let mut reads = 0;
            let rows = visible_rows(count, true, |i| {
                reads += 1;
                assert!(i < count);
                if i < expected.start {
                    Some(Top)
                } else if i >= expected.end {
                    Some(Bottom)
                } else {
                    None
                }
            });
            assert!(rows.into_iter().flatten().eq(expected));
            assert!(reads <= 42);
        }
        assert!(
            visible_rows(1000, true, |_| None)
                .into_iter()
                .flatten()
                .eq(0..1000)
        );
    }

    #[test]
    fn handles_both_scrolled_frames_and_chromium_edge_clipping() {
        let view = [-900., -300., 700., 600.];
        for (y, height, expected) in [
            (-1000., 700., Some(Edge::Top)),
            (-301., 20., None),
            (-200., 1., None),
            (299., 3., None),
            (300., 10., Some(Edge::Bottom)),
            (400., 0., None),
        ] {
            assert_eq!(outside([-850., y, 100., height], view, false), expected);
        }
        for (y, edge) in [(-300., Edge::Top), (299., Edge::Bottom)] {
            let pinned = [-800., y, 100., 1.];
            assert_eq!(outside(pinned, view, true), Some(edge));
            assert_eq!(outside(pinned, view, false), None);
        }
        assert_eq!(
            outside([-800., 300., 100., 0.], view, true),
            Some(Edge::Bottom)
        );
        assert_eq!(outside([-800., 200., 100., 0.], view, true), None);
    }

    #[test]
    fn clips_scroll_regions_on_displays_with_negative_origins() {
        let window = [-1200., -400., 900., 700.];
        assert_eq!(
            intersection(window, [-1250., -200., 150., 100.]),
            Some([-1200., -200., 100., 100.])
        );
        assert!(intersection(window, [0., 0., 400., 400.]).is_none());
        assert!(intersection(window, [-700., 100., 300., 0.]).is_none());
    }

    #[test]
    fn keeps_pinned_items_and_accepts_reversed_lists() {
        for (before, after) in [(Edge::Top, Edge::Bottom), (Edge::Bottom, Edge::Top)] {
            for (head, foot) in [(0, 0), (0, 1), (1, 0), (1, 1), (3, 4), (7, 7)] {
                let mut reads = 0;
                let count = 2_300;
                let rows = visible_rows(count, true, |i| {
                    reads += 1;
                    if i < head || i >= count - foot {
                        None
                    } else if i < 1100 {
                        Some(before)
                    } else if i >= 1120 {
                        Some(after)
                    } else {
                        None
                    }
                });
                assert!(
                    rows.into_iter()
                        .flatten()
                        .eq((0..head).chain(1100..1120).chain(count - foot..count))
                );
                assert!(reads < 42);
            }
        }
    }

    #[test]
    fn no_probes_for_small_or_native_lists() {
        assert!(
            visible_rows(63, true, |_| unreachable!())
                .into_iter()
                .flatten()
                .eq(0..63)
        );
        assert!(
            visible_rows(2000, false, |_| unreachable!())
                .into_iter()
                .flatten()
                .eq(0..2000)
        );
    }
}
