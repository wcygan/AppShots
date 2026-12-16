//! Resolve terminal panes from the captured window's visible subtree. Ghostty
//! can retain an inactive tab, a zoomed-out sibling, or an old selection.
use super::{Element, Omission, Tree, block, same_frame, viewport::text_point};
use std::{fmt::Write, time::Instant};

pub(super) struct Pane {
    node: Element,
    bounds: [f64; 4],
    focused: bool,
    output: String,
}

impl Pane {
    fn visible(&self, app: &Element, window: &Element, deadline: Instant) -> bool {
        let node = &self.node;
        Instant::now() < deadline
            && node.element("AXWindow").as_ref() == Some(window)
            && node
                .path_to(window, deadline)
                .is_some_and(|p| p.role == "AXTextArea")
            && node
                .element("AXParent")
                .and_then(|scroll| scroll.frame())
                .is_some_and(|frame| same_frame(frame, self.bounds))
            && text_point(self.bounds, self.bounds).is_some_and(|point| app.hits(node, point))
    }
}

impl Tree {
    pub(super) fn add_pane(&mut self, node: Element, bounds: [f64; 4]) {
        if !self.panes.iter().any(|pane| pane.node == node) {
            self.panes.push(Pane {
                node,
                bounds,
                focused: false,
                output: String::new(),
            });
        }
    }

    pub(super) fn read_panes(
        &mut self,
        app: &Element,
        window: &Element,
        deadline: Instant,
    ) -> Result<(), Omission> {
        self.panes.sort_by(|a, b| {
            a.bounds[1]
                .total_cmp(&b.bounds[1])
                .then_with(|| a.bounds[0].total_cmp(&b.bounds[0]))
        });
        for pane in &mut self.panes {
            if !pane.visible(app, window, deadline) {
                self.truncated = true;
                continue;
            }
            pane.focused = !self.protected_focus
                && self.editor.as_ref().map_or_else(
                    || pane.node.flag("AXFocused") == Some(true),
                    |editor| editor == &pane.node,
                );
            let read = pane.node.ghostty(pane.focused);
            if pane.focused {
                self.focus = Some("AXTextArea".into());
                self.selections = read.selections;
            }
            self.truncated |= read.truncated;
            if let Some(text) = read.context {
                pane.output = text.trim_end_matches(['\n', '\r']).to_owned();
                self.has_text |= !pane.output.trim().is_empty();
            }
        }
        // The selected tab, zoom or split layout may have changed during AX reads.
        if self.panes.iter().any(|pane| {
            (!pane.output.is_empty() || pane.focused) && !pane.visible(app, window, deadline)
        }) {
            return Err(Omission::Changed);
        }
        Ok(())
    }

    pub(super) fn write_panes(&self, out: &mut String) {
        for (i, pane) in self.panes.iter().enumerate() {
            if pane.output.is_empty() {
                continue;
            }
            if self.panes.len() == 1 && pane.focused {
                out.push_str("\n## Focused terminal output (may include scrollback)\n\n");
            } else {
                let side = position(pane.bounds, self.panes.iter().map(|p| p.bounds));
                let focused = if pane.focused { " · focused" } else { "" };
                let _ = writeln!(out, "\n## Terminal pane {}{side}{focused}\n", i + 1);
            }
            block(out, &pane.output);
        }
    }
}

// Describe the layout relative to the panes, independent of display origin.
fn position([x, y, w, h]: [f64; 4], panes: impl Iterator<Item = [f64; 4]>) -> String {
    let (mut left, mut right, mut above, mut below) = (false, false, false, false);
    for [a, b, c, d] in panes {
        left |= a + c <= x;
        right |= a >= x + w;
        above |= b + d <= y;
        below |= b >= y + h;
    }
    let mut parts = vec![];
    if above != below {
        parts.push(if above { "bottom" } else { "top" });
    }
    if left != right {
        parts.push(if left { "right" } else { "left" });
    }
    if parts.is_empty() {
        String::new()
    } else {
        format!(" · {}", parts.join(" "))
    }
}

#[test]
fn nested_splits_keep_spatial_labels_on_secondary_displays() {
    let frames = [
        [-600., 50., 300., 400.],
        [-299., 50., 299., 199.],
        [-299., 250., 299., 200.],
    ];
    let labels = frames.map(|f| position(f, frames.into_iter()));
    assert_eq!(labels, [" · left", " · top right", " · bottom right"]);
}
