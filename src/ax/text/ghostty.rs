//! Ghostty 1.4 exposes the entire history as visible. Its selection range
//! counts terminal cells, so only use the selection string itself.
use super::{CONTEXT, Editor, Element, slice};
use crate::ax::{pair, prefix};
use objc2_core_foundation::{CFNumber, CFString};

// Limit the local scan even when AX hands us a multi-megabyte history.
const MAX_HISTORY_UNITS: isize = 128 * 1024;

#[derive(Clone, Copy, PartialEq)]
struct Scroll {
    position: f64,
    size: Option<([f64; 2], [f64; 2])>,
}

impl Element {
    fn ghostty_scroll(&self) -> Option<Scroll> {
        let area = self.element("AXParent")?;
        let position = area
            .element("AXVerticalScrollBar")?
            .attribute("AXValue")?
            .downcast_ref::<CFNumber>()?
            .as_f64()?;
        let size = |name| pair(&*area.attribute(name)?, 2);
        Some(Scroll {
            position,
            size: size("AXSize").zip(size("AXContentSize")),
        })
    }

    pub(crate) fn ghostty(&self, focused: bool) -> Editor {
        let selection = focused
            .then(|| self.attribute("AXSelectedText"))
            .flatten()
            .and_then(|v| Some(prefix(v.downcast_ref::<CFString>()?)))
            .filter(|s| !s.is_empty());
        let mut result = Editor {
            selections: selection.into_iter().collect(),
            truncated: true,
            ..Editor::default()
        };
        if let Some(scroll) = self.ghostty_scroll()
            && let Some(raw) = self.attribute("AXValue")
            && let Some(value) = raw.downcast_ref::<CFString>()
            && self.ghostty_scroll() == Some(scroll)
            && let Some((text, cut)) = scroll.output(value, focused)
            && result.selections.iter().all(|s| text.contains(s))
        {
            result.context = Some(text);
            result.truncated = cut;
        }
        result
    }
}

impl Scroll {
    fn output(self, value: &CFString, focused: bool) -> Option<(String, bool)> {
        if self.size.is_some()
            && value.length() <= MAX_HISTORY_UNITS
            && let Some(text) = slice(value, 0..value.length(), false)
            && let Some(output) = self.viewport(&text)
            && output.len() <= CONTEXT as usize
        {
            return Some((output.to_owned(), output.len() != text.len()));
        }
        // An endpoint excerpt may contain offscreen lines. Reserve that
        // fallback for the focused terminal, never an adjacent split.
        if !focused {
            return None;
        }
        match self.position {
            0. | 1. => endpoint(value, self.position == 1.),
            _ => None,
        }
    }

    // SurfaceScrollView uses the same padding for the document and
    // viewport. Their height difference is exactly the hidden row count
    // times the cell height. AX omits soft breaks, so reject layouts that
    // don't agree with a grid of one physical row per logical line.
    fn viewport(self, text: &str) -> Option<&str> {
        let ([width, height], [doc_width, total]) = self.size?;
        if width != doc_width
            || !width.is_finite()
            || !height.is_finite()
            || !total.is_finite()
            || width <= 0.
            || height <= 0.
            || total < height
            || !(0.0..=1.0).contains(&self.position)
        {
            return None;
        }
        if total == height {
            // A native tab bar resize can leave the scrollbar at 1
            // even though the document still fits the whole pane.
            return matches!(self.position, 0. | 1.).then_some(text);
        }
        let lines = text.split('\n').count();
        // At 1x and 2x a cell spans whole or half points. Allow the
        // default padding and a partial row left over after a resize.
        let pitch = (2. * total / lines as f64).floor() / 2.;
        let hidden = (total - height) / pitch;
        let offset = self.position * hidden;
        // Extra vertical padding can look like a missing soft break.
        // At an endpoint the first or last row anchors the excerpt, so
        // allow one extra row of padding. In the middle that ambiguity
        // can shift the entire viewport.
        let padding_limit = if matches!(self.position, 0. | 1.) {
            2. * pitch + 4.
        } else {
            pitch + 4.
        };
        if pitch < 1.
            || total - pitch * lines as f64 >= padding_limit
            || hidden.fract() != 0.
            || hidden >= lines as f64
            || (offset - offset.round()).abs() > 1e-6
        {
            return None;
        }
        // Reject likely soft wraps even when their combined height happens
        // to fit a coarser grid. Half a row height per unit is a heuristic,
        // not a measurement of the user's font.
        if text
            .split('\n')
            .any(|line| line.encode_utf16().count() as f64 * pitch > 2. * width)
        {
            return None;
        }
        let start = offset.round() as usize;
        let end = start + (lines - hidden as usize);
        let boundary = |row| text.match_indices('\n').nth(row).map(|(i, _)| i);
        let left = if start == 0 {
            0
        } else {
            boundary(start - 1)? + 1
        };
        let right = if end == lines {
            text.len()
        } else {
            boundary(end - 1)?
        };
        text.get(left..right)
    }
}

fn endpoint(value: &CFString, bottom: bool) -> Option<(String, bool)> {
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

#[cfg(test)]
mod tests {
    use super::*;

    fn scroll(position: f64) -> Scroll {
        // 241 rows, 34 visible, 18.5 points per row and 8 points of padding.
        Scroll {
            position,
            size: Some(([858., 637.], [858., 4466.5])),
        }
    }

    #[test]
    fn every_scroll_position_keeps_exact_rows_including_blank_and_unicode_lines() {
        let mut lines: Vec<_> = (1..=241).map(|i| format!("  frame {i} 🦀")).collect();
        lines[109].clear();
        lines[110] = "\t例 café  ".into();
        let buffer = CFString::from_str(&lines.join("\n"));
        for start in 0..=207 {
            let view = scroll(start as f64 / 207.);
            assert_eq!(
                view.output(&buffer, true),
                Some((lines[start..start + 34].join("\n"), true))
            );
        }
    }

    #[test]
    fn unscrolled_screen_includes_status_line_and_short_windows_exclude_history() {
        let screen = format!("{}status", "text\n".repeat(33));
        let full = Scroll {
            size: Some(([858., 637.], [858., 637.])),
            ..scroll(0.)
        };
        assert_eq!(
            full.output(&CFString::from_str(&screen), true),
            Some((screen.clone(), false))
        );
        let restored = Scroll {
            position: 1.,
            ..full
        };
        assert_eq!(
            restored.output(&CFString::from_str(&screen), false),
            Some((screen, false))
        );
        let short = Scroll {
            size: Some(([858., 230.], [858., 4466.5])),
            ..scroll(1.)
        };
        let history = format!("{}last", "line\n".repeat(240));
        assert_eq!(short.viewport(&history).unwrap().lines().count(), 12);
    }

    #[test]
    fn padded_unfocused_split_reads_only_the_last_screenful() {
        let lines: Vec<_> = (1..=243).map(|i| format!("row {i}")).collect();
        let buffer = CFString::from_str(&lines.join("\n"));
        // 21 point cells with custom padding, before and after a tab bar appears.
        for (height, count) in [(397., 17), (361., 16)] {
            let pane = Scroll {
                position: 1.,
                size: Some(([540., height], [540., height + (243 - count) as f64 * 21.])),
            };
            assert_eq!(
                pane.output(&buffer, false),
                Some((lines[243 - count..].join("\n"), true))
            );
        }
    }

    #[test]
    fn ambiguous_history_never_substitutes_a_prefix_for_a_middle_page() {
        let view = scroll(107. / 207.);
        let text = format!("{}end", "line\n".repeat(240));
        let buffer = CFString::from_str(&text);
        assert_eq!(scroll(0.5).output(&buffer, true), None); // Between two rows.
        assert_eq!(Scroll { size: None, ..view }.output(&buffer, true), None);
        let wrapped = text.replacen("line", &"x".repeat(110), 1);
        assert_eq!(view.output(&CFString::from_str(&wrapped), true), None);
        let inconsistent = text.replacen('\n', "", 1);
        assert_eq!(view.output(&CFString::from_str(&inconsistent), true), None);
        let large = CFString::from_str(&"line\n".repeat(30_000));
        assert_eq!(view.output(&large, true), None);
        assert_eq!(scroll(1.).output(&large, false), None);
        assert_eq!(scroll(0.).output(&large, false), None);
        assert_eq!(
            scroll(1.).output(&large, true).unwrap().0.lines().count(),
            20
        );
    }

    #[test]
    fn endpoint_keeps_the_requested_end_and_unicode_tail() {
        let history = format!(
            "old output\n{}\n\t🧩 café\n  last 🦀",
            "earlier\n".repeat(4000)
        );
        let buffer = CFString::from_str(&history);
        let (bottom, cut) = endpoint(&buffer, true).unwrap();
        assert!(cut && !bottom.contains("old output"));
        assert!(bottom.ends_with("\t🧩 café\n  last 🦀"));
        assert_eq!(bottom.lines().count(), 20);
        let (top, cut) = endpoint(&buffer, false).unwrap();
        assert!(cut && top.starts_with("old output"));
        assert!(!top.contains("last"));
        let long = CFString::from_str(&format!("{}end", "🦀".repeat(10_000)));
        let (bottom, cut) = endpoint(&long, true).unwrap();
        assert!(cut && bottom.len() <= CONTEXT as usize && bottom.ends_with("end"));
        assert!(!bottom.contains('�'));
        let short = CFString::from_str("🧩 café\nfinal 🦀");
        assert_eq!(endpoint(&short, true), Some((short.to_string(), false)));
    }
}
