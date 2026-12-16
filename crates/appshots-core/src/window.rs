//! Pure window-identity matching and overlay filtering.
//!
//! Coordinates are fixed-point tenths of a point (`1.0 pt = 10` units) so all
//! geometry checks are exact `i64` integer arithmetic with zero NaN/IEEE-754
//! ambiguity and direct Lean 4 verification.

use crate::effect::bytes_eq;
use alloc::vec::Vec;

pub const FRAME_TOLERANCE_TENTHS: i64 = 20;
pub const MIN_DOC_DIM_TENTHS: i64 = 400;
pub const MIN_UNTITLED_DIM_TENTHS: i64 = 640;

#[derive(Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "debug", derive(Debug))]
pub struct Rect {
    pub x: i64,
    pub y: i64,
    pub w: i64,
    pub h: i64,
}

#[cfg_attr(test, derive(Clone, Debug, PartialEq, Eq))]
pub struct WindowInfo {
    pub pid: i32,
    pub id: u32,
    pub frame: Rect,
    pub title: Vec<u8>,
    pub has_title: bool,
}

/// Overflow-safe check `|a - b| <= tol` for non-negative `tol`.
pub fn within_tol(a: i64, b: i64, tol: i64) -> bool {
    if tol < 0 {
        return false;
    }
    let lo = if b > i64::MIN + tol {
        b - tol
    } else {
        i64::MIN
    };
    let hi = if b < i64::MAX - tol {
        b + tol
    } else {
        i64::MAX
    };
    a >= lo && a <= hi
}

/// Returns true iff two window frames agree within 2.0 points on all four edges.
pub fn same_frame(a: Rect, b: Rect) -> bool {
    within_tol(a.x, b.x, FRAME_TOLERANCE_TENTHS)
        && within_tol(a.y, b.y, FRAME_TOLERANCE_TENTHS)
        && within_tol(a.w, b.w, FRAME_TOLERANCE_TENTHS)
        && within_tol(a.h, b.h, FRAME_TOLERANCE_TENTHS)
}

/// Rejects strips (`w >= 16 * h`) and overlays (`w <= 40pt` or `h <= 40pt`).
pub fn document_size(w: i64, h: i64) -> bool {
    if w <= MIN_DOC_DIM_TENTHS || h <= MIN_DOC_DIM_TENTHS {
        return false;
    }
    if h > i64::MAX / 16 {
        return true;
    }
    w < h * 16
}

/// Rejects strips, tiny overlays, and untitled `<= 64 x 64 pt` selection badges.
pub fn is_document_rect(rect: Rect, has_title: bool) -> bool {
    document_size(rect.w, rect.h)
        && (rect.w > MIN_UNTITLED_DIM_TENTHS || rect.h > MIN_UNTITLED_DIM_TENTHS || has_title)
}

pub fn is_document(win: &WindowInfo) -> bool {
    is_document_rect(win.frame, win.has_title)
}

pub fn strip_chrome_suffix_eq(ax_title: &[u8], cg_title: &[u8]) -> bool {
    let suffix = b" - Google Chrome";
    if ax_title.len() < suffix.len() {
        return false;
    }
    let prefix_len = ax_title.len() - suffix.len();
    if prefix_len != cg_title.len() {
        return false;
    }
    let mut ok = true;
    let mut i = 0;
    while i < suffix.len() {
        if ax_title[prefix_len + i] != suffix[i] {
            ok = false;
        }
        i += 1;
    }
    let mut j = 0;
    while j < prefix_len {
        if ax_title[j] != cg_title[j] {
            ok = false;
        }
        j += 1;
    }
    ok
}

pub fn window_matches(
    win: &WindowInfo,
    expected_pid: i32,
    ax_id: Option<u32>,
    ax_frame: Rect,
    ax_title: &[u8],
) -> bool {
    if win.pid != expected_pid {
        return false;
    }
    let id_ok = match ax_id {
        Some(n) => n == win.id,
        None => true,
    };
    if !id_ok {
        return false;
    }
    if !same_frame(win.frame, ax_frame) {
        return false;
    }
    if !win.has_title {
        return true;
    }
    let has_id = ax_id.is_some();
    has_id
        || ax_title.is_empty()
        || bytes_eq(&win.title, ax_title)
        || strip_chrome_suffix_eq(ax_title, &win.title)
}

#[allow(clippy::too_many_arguments)]
fn identify_window_rec(
    windows: &[WindowInfo],
    expected_pid: i32,
    ax_id: Option<u32>,
    ax_frame: Rect,
    ax_title: &[u8],
    i: usize,
    found: usize,
    count: usize,
) -> Option<usize> {
    if i >= windows.len() {
        if count == 1 { Some(found) } else { None }
    } else {
        let matched = window_matches(&windows[i], expected_pid, ax_id, ax_frame, ax_title);
        let next_found = if matched && count == 0 { i } else { found };
        let next_count = if matched && count < 2 {
            count + 1
        } else {
            count
        };
        identify_window_rec(
            windows,
            expected_pid,
            ax_id,
            ax_frame,
            ax_title,
            i + 1,
            next_found,
            next_count,
        )
    }
}

/// Match an Accessibility window against a frozen CG window snapshot for one
/// PID. Returns `Some(index)` only when **strictly one** window matches.
pub fn identify_window(
    windows: &[WindowInfo],
    expected_pid: i32,
    ax_id: Option<u32>,
    ax_frame: Rect,
    ax_title: &[u8],
) -> Option<usize> {
    identify_window_rec(windows, expected_pid, ax_id, ax_frame, ax_title, 0, 0, 0)
}

/// Verify that the front-to-back order of eligible documents (plus `target_id`)
/// did not change between the shortcut snapshot and AX resolution.
pub fn same_document_order(
    original: &[WindowInfo],
    current: &[WindowInfo],
    target_id: u32,
) -> bool {
    let mut orig_ids = Vec::new();
    let mut i = 0;
    while i < original.len() {
        if original[i].id == target_id || is_document(&original[i]) {
            orig_ids.push(original[i].id);
        }
        i += 1;
    }
    let mut curr_ids = Vec::new();
    let mut j = 0;
    while j < current.len() {
        if current[j].id == target_id || is_document(&current[j]) {
            curr_ids.push(current[j].id);
        }
        j += 1;
    }
    if orig_ids.len() != curr_ids.len() {
        return false;
    }
    let mut ok = true;
    let mut k = 0;
    while k < orig_ids.len() {
        if orig_ids[k] != curr_ids[k] {
            ok = false;
        }
        k += 1;
    }
    ok
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_strips_overlays_and_untitled_badges() {
        assert!(!document_size(20000, 630));
        assert!(!document_size(10000, 315));
        assert!(!document_size(660, 200));
        assert!(document_size(1600, 1000));
        assert!(document_size(20000, 12530));

        let badge = Rect {
            x: 900,
            y: 1200,
            w: 530,
            h: 480,
        };
        assert!(!is_document_rect(badge, false));
        assert!(is_document_rect(badge, true));
    }

    #[test]
    fn identify_requires_unique_match_and_matching_pid() {
        let f = Rect {
            x: 100,
            y: 200,
            w: 8000,
            h: 6000,
        };
        let wins = alloc::vec![
            WindowInfo {
                pid: 42,
                id: 1,
                frame: f,
                title: b"Example".to_vec(),
                has_title: true,
            },
            WindowInfo {
                pid: 42,
                id: 2,
                frame: f,
                title: b"Other".to_vec(),
                has_title: true,
            },
            WindowInfo {
                pid: 99,
                id: 3,
                frame: f,
                title: b"Foreign".to_vec(),
                has_title: true,
            },
        ];
        assert_eq!(
            identify_window(&wins, 42, None, f, b"Example - Google Chrome"),
            Some(0)
        );
        assert_eq!(identify_window(&wins, 42, None, f, b""), None);
        assert_eq!(identify_window(&wins, 42, Some(3), f, b"Foreign"), None);
    }
}
