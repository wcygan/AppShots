//! Traverse structure before fetching any text. Keep window matching and
//! output formatting independent of provider-specific accessibility trees.
use super::{
    MAX_BYTES, Provider, Tree, clipped,
    viewport::{intersection, outside, visible_rows},
};
use crate::ax::{Attributes, Children, Element, secure, text_input, web_text_control};
use objc2_core_foundation::{CFArray, CFRetained, CFString};
use std::time::Instant;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Scope {
    Window,
    Web,
    Copilot,
    Pdf,
    Layout,
}

impl Scope {
    fn for_tree(tree: &Tree) -> Self {
        if tree.provider == Provider::Copilot {
            Self::Copilot
        } else if tree.provider.web() {
            Self::Web
        } else if tree.preview_pdf() {
            Self::Pdf
        } else if tree.provider == Provider::IWork {
            Self::Layout
        } else {
            Self::Window
        }
    }

    fn starts_at(self, role: &str, subrole: Option<&str>) -> bool {
        match self {
            Self::Window => true,
            Self::Web => role == "AXWebArea",
            Self::Copilot => subrole == Some("AXLandmarkMain"),
            Self::Pdf => role == "AXPage" || subrole == Some("AXSharedDocumentContainer"),
            Self::Layout => role == "AXLayoutArea",
        }
    }

    fn web(self) -> bool {
        matches!(self, Self::Web | Self::Copilot)
    }

    fn read_label(self, role: &str) -> bool {
        // Pages summarizes the entire body here, including off-screen text.
        self != Self::Layout || !matches!(role, "AXLayoutArea" | "AXPage")
    }
}

#[derive(Clone, Copy)]
struct Position {
    depth: usize,
    viewport: [f64; 4],
    // The containing scroll area or page, before generic group bounds.
    page_bounds: [f64; 4],
    in_content: bool,
    // Consecutive Chromium edge-clamped AXGroups traversed on this path.
    // Lets unclipped wrappers (e.g. a scrolled `height: 100%` app root or
    // bottom `height: 0` overlay) reach visible children without walking
    // deep scrolled-out rows.
    clamped: u8,
}

fn allow_clamped_group(clamped: u8, children: usize) -> bool {
    (children == 1 && clamped < 8) || ((2..=8).contains(&children) && clamped < 4)
}

// Safari can give the address bar keyboard focus and still expose a
// selection on the page. Two embedded documents can have separate retained
// selections. Without focus there is no way to choose between those.
#[derive(Default)]
enum PageSelection {
    #[default]
    Empty,
    One(String),
    Ambiguous,
}

impl PageSelection {
    fn offer(&mut self, text: String) {
        match self {
            Self::Empty => *self = Self::One(text),
            Self::One(first) if first != &text => *self = Self::Ambiguous,
            _ => {}
        }
    }

    fn finish(self, tree: &mut Tree) {
        if let Self::One(text) = self
            && tree.focus.is_none()
            && tree.selections.is_empty()
            && !tree.protected_focus
            && !tree.truncated
        {
            tree.selections.push(text);
        }
    }
}

struct Walk<'a> {
    tree: &'a mut Tree,
    app: &'a Element,
    scope: Scope,
    deadline: Instant,
    budget: &'a mut usize,
    stack: Vec<(Element, Position)>,
    structure: CFRetained<CFArray<CFString>>,
    content: CFRetained<CFArray<CFString>>,
    text_content: CFRetained<CFArray<CFString>>,
    pending: PageSelection,
}

impl Tree {
    pub(super) fn walk(
        &mut self,
        app: &Element,
        window: &Element,
        viewport: [f64; 4],
        deadline: Instant,
        budget: &mut usize,
    ) {
        let names = ["AXChildren", "AXTitleUIElement", "AXProxy"].map(CFString::from_str);
        let Some(root) = window.read(&CFArray::from_retained_objects(&names)) else {
            return;
        };
        let Some(roots) = root.children(0) else {
            return;
        };
        // The title bar and proxy repeat window metadata. Neither establishes
        // that a document actually exposed readable text.
        let title = root.element(1);
        let proxy = root.element(2);
        let scope = Scope::for_tree(self);
        let start = Position {
            depth: 0,
            viewport,
            page_bounds: viewport,
            in_content: scope == Scope::Window,
            clamped: 0,
        };
        let stack = (0..roots.len().min(*budget + 1))
            .rev()
            .filter_map(|i| roots.get(i))
            .filter(|node| title.as_ref() != Some(node) && proxy.as_ref() != Some(node))
            .map(|node| (node, start))
            .collect();

        let structure = [
            "AXRole",
            "AXSubrole",
            "AXProtectedContent",
            "AXChildren",
            "AXHidden",
            "AXVisible",
            "AXPosition",
            "AXSize",
            "AXVisibleChildren",
        ]
        .map(CFString::from_str);
        // Asking WebKit for a visible character range can lay out the entire
        // document. Only ask for it on text controls.
        let fields = [
            "AXTitle",
            "AXDescription",
            "AXValue",
            "AXFocused",
            "AXSelected",
            "AXExpanded",
            "AXEnabled",
            "AXVisibleCharacterRange",
        ]
        .map(CFString::from_str);
        let mut walk = Walk {
            tree: self,
            app,
            scope,
            deadline,
            budget,
            stack,
            structure: CFArray::from_retained_objects(&structure),
            content: CFArray::from_retained_objects(&fields[..7]),
            text_content: CFArray::from_retained_objects(&fields),
            pending: PageSelection::default(),
        };
        while let Some((node, position)) = walk.stack.pop() {
            if window.unresponsive()
                || Instant::now() >= deadline
                || *walk.budget == 0
                || walk.tree.visible.len() >= MAX_BYTES
            {
                walk.tree.truncated = true;
                break;
            }
            *walk.budget -= 1;
            walk.visit(node, position);
        }
        walk.pending.finish(walk.tree);
    }
}

impl Walk<'_> {
    fn skip(&self, node: &Element, role: &str, subrole: Option<&str>, in_content: bool) -> bool {
        let provider = self.tree.provider;
        if matches!(
            role,
            "AXMenuBar" | "AXMenu" | "AXToolbar" | "AXScrollBar" | "AXListMarker" | "AXSplitter"
        ) {
            return true;
        }
        if (self.scope.web() || provider == Provider::Electron)
            && matches!(subrole, Some("AXLandmarkNavigation" | "AXSectionHeader"))
        {
            return true;
        }
        // Copilot exposes the session list beside the main chat and
        // duplicates each message in screen-reader-only headings.
        if self.scope == Scope::Copilot
            && ((!in_content && subrole == Some("AXLandmarkRegion"))
                || (role == "AXHeading" && node.has_class("sr-only")))
        {
            return true;
        }
        // Safari's active page is inside its tab group. Chromium exposes
        // only the tab strip under that role.
        (!in_content && provider == Provider::Chrome && role == "AXTabGroup")
            || (!in_content && self.scope == Scope::Pdf && subrole == Some("AXCollectionList"))
            || (provider == Provider::Finder
                && role == "AXOutline"
                && node.flag("AXFocused") != Some(true)
                && node
                    .string("AXDescription")
                    .is_some_and(|s| s.eq_ignore_ascii_case("sidebar")))
    }

    fn visit(&mut self, node: Element, mut pos: Position) {
        let Some(info) = node.read(&self.structure) else {
            self.tree.truncated = true;
            return;
        };
        let Some(role) = info.text(0) else { return };
        let subrole = info.text(1);
        if self.tree.provider == Provider::Ghostty
            && (role == "AXTabGroup" || info.flag(5) == Some(false))
        {
            return;
        }
        if info.flag(4) == Some(true) || self.skip(&node, &role, subrole.as_deref(), pos.in_content)
        {
            return;
        }
        let web_content =
            pos.in_content && (self.scope.web() || self.tree.provider == Provider::Electron);
        let protected = secure(&role, subrole.as_deref(), info.flag(2));
        if protected || (web_content && web_text_control(&role) && node.masked_web_text()) {
            self.tree.skipped_protected = true;
            if node.flag("AXFocused") == Some(true) {
                self.tree.protected_focus = true;
                self.tree.selections.clear();
                self.tree.focused_text = None;
            }
            return;
        }

        pos.in_content |= self.scope.starts_at(&role, subrole.as_deref());
        let chromium =
            pos.in_content && matches!(self.tree.provider, Provider::Chrome | Provider::Electron);
        let web = chromium || (pos.in_content && self.scope.web());
        let frame = info.frame(6, 7);
        if chromium && frame.is_some_and(|f| f[3] <= 1. && outside(f, pos.viewport, true).is_some())
        {
            // Chromium clamps both scrolled-out rows and scrolled `height: 100%`
            // unclipped wrappers (`overflow: visible`, e.g. `#react-root`) to a
            // 0- or 1-point strip at the viewport edge. Descend boundedly through
            // generic AXGroup wrappers without reading labels or shrinking the
            // viewport; clamped leaves and non-group controls still stop immediately.
            if role == "AXGroup"
                && let Some(children) = info
                    .children(8)
                    .filter(|c| c.len() != 0)
                    .or_else(|| info.children(3))
                && allow_clamped_group(pos.clamped, children.len())
            {
                pos.clamped += 1;
                self.enqueue(children, pos, web, chromium);
            }
            return;
        }
        pos.clamped = 0;
        let visible = info.flag(5) != Some(false)
            && frame.is_none_or(|f| {
                intersection(pos.viewport, f).is_some()
                    || (web && role == "AXStaticText" && self.overflow_visible(&node, pos, f))
            });
        if role == "AXWebArea" {
            // Firefox may list thousands of descendants before the page
            // has dimensions. Let the bounded renderer retry handle it.
            if !visible {
                return;
            }
            if pos.in_content || self.scope == Scope::Copilot {
                self.visit_page(&node);
            }
        }
        let Some(viewport) =
            self.scope
                .clip(&role, pos.viewport, pos.page_bounds, frame, web, chromium)
        else {
            return;
        };
        pos.viewport = viewport;
        if matches!(role.as_str(), "AXScrollArea" | "AXWebArea") {
            pos.page_bounds = viewport;
        }

        // Never use AXValue directly for a terminal. Ghostty exposes the
        // entire history, even when a single screenful is showing.
        if self.tree.provider == Provider::Ghostty && role == "AXTextArea" {
            if visible && let Some(bounds) = frame.and_then(|f| intersection(pos.viewport, f)) {
                self.tree.add_pane(node, bounds);
            }
            return;
        }
        if role == "AXTextArea"
            && pos.in_content
            && self.scope.web()
            && let Some(children) = info.children(3)
            && self.tree.provider.has_paragraphs(children.len())
        {
            // Browser editors scroll independently of the page. Use their
            // own bounds for row skipping and hit tests, even without focus.
            if visible && let Some(bounds) = frame.and_then(|f| intersection(pos.viewport, f)) {
                if self.tree.focus.is_none()
                    && !self.tree.protected_focus
                    && node.flag("AXFocused") == Some(true)
                {
                    self.tree.read_focus(&node, &role, bounds, self.deadline);
                }
                pos.viewport = bounds;
                pos.page_bounds = bounds;
                self.enqueue(children, pos, web, chromium);
            }
            return;
        }
        let field = (web_content && text_input(&role))
            || matches!(role.as_str(), "AXTextArea" | "AXTextField");
        if self.tree.editor.as_ref() == Some(&node) {
            // WebKit repeats the whole editor as a static-text descendant.
            if field {
                return;
            }
        } else if pos.in_content && visible && self.scope.read_label(&role) {
            let Some(depth) = self.read_label(&node, &role, pos, field) else {
                return;
            };
            pos.depth = depth;
        }
        if matches!(
            role.as_str(),
            "AXButton" | "AXPopUpButton" | "AXRadioButton" | "AXCheckBox"
        ) {
            return;
        }
        // Native outlines can list every row twice, once by column.
        let rows = matches!(role.as_str(), "AXOutline" | "AXTable")
            .then(|| node.elements("AXVisibleRows"))
            .flatten();
        if let Some(children) = rows
            .or_else(|| info.children(8).filter(|c| c.len() != 0))
            .or_else(|| info.children(3))
        {
            self.enqueue(children, pos, web, chromium);
        }
    }

    fn overflow_visible(&mut self, node: &Element, pos: Position, frame: [f64; 4]) -> bool {
        // A CSS group need not clip its contents. Check only a text leaf
        // inside the page but outside such a group. Never click or move focus.
        let Some(point) = super::viewport::text_point(frame, pos.page_bounds) else {
            return false;
        };
        let chromium = matches!(self.tree.provider, Provider::Chrome | Provider::Electron);
        // Chromium initially returns an approximation. Firefox can miss
        // the first text hit on a fresh page. Recheck the original frame
        // after a repeated probe so we never accept a different position.
        let probes = match self.tree.provider {
            Provider::Chrome | Provider::Electron => 5,
            Provider::Firefox => 2,
            _ => 1,
        };
        for i in 0..probes {
            if *self.budget == 0 || Instant::now() >= self.deadline {
                self.tree.truncated = true;
                return false;
            }
            *self.budget -= 1;
            if self.app.hits(node, point) && (!chromium || i > 0) {
                return i == 0 || node.frame() == Some(frame);
            }
        }
        false
    }

    fn visit_page(&mut self, node: &Element) {
        if self.tree.page.is_none() {
            let url = node.document("AXURL");
            if self.tree.document.is_none() || (self.scope.web() && url.is_some()) {
                self.tree.document.clone_from(&url);
            }
            self.tree.page = Some((node.clone(), url));
        }
        if !self.scope.web() && self.tree.editor.is_none() {
            self.tree.select(node, "AXWebArea", self.deadline);
        }
    }

    // Return the depth of the children, or None to skip this subtree.
    fn read_label(
        &mut self,
        node: &Element,
        role: &str,
        pos: Position,
        field: bool,
    ) -> Option<usize> {
        let Some(data) = node.read(if field {
            &self.text_content
        } else {
            &self.content
        }) else {
            return Some(pos.depth);
        };
        let tree = &mut self.tree;
        // Pages marks all text areas AXFocused. Only AXFocusedUIElement
        // identifies the active page. Empty page margins can still be visible
        // after the last line of text has scrolled away.
        let focused = if self.scope == Scope::Layout {
            if field
                && data
                    .text_bounds(node, 7)
                    .is_some_and(|bounds| intersection(pos.viewport, bounds).is_none())
            {
                return None;
            }
            tree.layout_focus.as_ref() == Some(node)
        } else {
            data.flag(3) == Some(true)
        };
        if focused && tree.focus.is_none() && !tree.protected_focus {
            tree.read_focus(node, role, pos.viewport, self.deadline);
            if field {
                return None;
            }
        } else if self.scope.web()
            && role == "AXWebArea"
            && tree.editor.is_none()
            && tree.selections.is_empty()
            && !tree.protected_focus
        {
            if focused {
                tree.select(node, role, self.deadline);
            } else if tree.focus.is_none()
                && !matches!(self.pending, PageSelection::Ambiguous)
                && let Some(text) = tree.selected_text(node, role, self.deadline)
            {
                self.pending.offer(text);
            }
        }
        let value = if self.scope.web() && field {
            data.web_value(
                [2, 7],
                node,
                tree.provider.text_view(role, pos.viewport),
                self.deadline,
                &mut tree.truncated,
            )
        } else if field {
            data.visible_text(2, 7, &mut tree.truncated)
        } else {
            data.text(2)
        };
        let printed = tree.record_label(role, pos.depth, &data, focused, value);
        if field && data.has_text(2) {
            return None;
        }
        Some(pos.depth + usize::from(printed))
    }

    fn enqueue(&mut self, children: Children, pos: Position, web: bool, chromium: bool) {
        let rows = visible_rows(children.len(), web, |i| {
            if *self.budget == 0 || Instant::now() >= self.deadline {
                return None;
            }
            *self.budget -= 1;
            outside(children.get(i)?.frame()?, pos.viewport, chromium)
        });
        let remaining = *self.budget + 1;
        let start = self.stack.len();
        self.stack.extend(
            rows.into_iter()
                .flatten()
                .take(remaining)
                .filter_map(|i| children.get(i))
                .map(|child| (child, pos)),
        );
        self.stack[start..].reverse();
        if self.stack.len() > remaining {
            self.tree.truncated = true;
            self.stack.drain(..self.stack.len() - remaining);
        }
    }
}

impl Scope {
    fn clip(
        self,
        role: &str,
        viewport: [f64; 4],
        page_bounds: [f64; 4],
        frame: Option<[f64; 4]>,
        web: bool,
        chromium: bool,
    ) -> Option<[f64; 4]> {
        let Some(f) = frame.filter(|f| f[2] > 0. && f[3] > 0.) else {
            // Layout groups can have empty bounds despite visible children.
            return Some(viewport);
        };
        if matches!(role, "AXScrollArea" | "AXWebArea")
            || (matches!(self, Self::Layout | Self::Pdf) && role == "AXPage")
        {
            return intersection(viewport, f);
        }
        // Web overflow containers often have the generic group role.
        if web && role == "AXGroup" {
            // Chromium's AXTree already applies ancestor CSS clips to child
            // bounds. A group that intersects the current viewport yet extends
            // past it inside page_bounds came from an unclipped wrapper (such
            // as a scrolled `height: 100%` app root); restore against page_bounds
            // instead of keeping the viewport shrunk to the wrapper's top strip.
            if chromium && intersection(viewport, f).is_some() {
                return intersection(page_bounds, f).or(Some(viewport));
            }
            return intersection(viewport, f).or(Some(viewport));
        }
        Some(viewport)
    }
}

impl Tree {
    fn record_label(
        &mut self,
        role: &str,
        depth: usize,
        data: &Attributes,
        focused: bool,
        value: Option<String>,
    ) -> bool {
        let mut parts = Vec::new();
        for (i, value) in [data.text(0), data.text(1), value].into_iter().enumerate() {
            if let Some(value) = value.filter(|s| !s.trim().is_empty()) {
                if i == 2
                    && focused
                    && (self.focused_text.is_some()
                        || self.selections.iter().any(|s| s.trim() == value.trim()))
                {
                    continue;
                }
                let value = clipped(&value, 8192, &mut self.truncated);
                if !parts.contains(&value) {
                    parts.push(value);
                }
            }
        }
        let mut states = Vec::new();
        if focused {
            states.push("focused");
        }
        if data.flag(4) == Some(true) {
            states.push("selected");
        }
        if data.flag(5) == Some(true) {
            states.push("expanded");
        }
        if data.flag(6) == Some(false) {
            states.push("disabled");
        }
        self.record(role, depth, &parts.join(" — "), &states)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copilot_reads_the_webkit_chat_instead_of_the_session_list() {
        let tree = Tree {
            provider: Provider::for_bundle("com.github.githubapp"),
            ..Tree::default()
        };
        let scope = Scope::for_tree(&tree);
        assert!(tree.provider.webkit() && scope.web());
        assert!(!scope.starts_at("AXWebArea", None));
        assert!(!scope.starts_at("AXGroup", Some("AXLandmarkRegion")));
        assert!(scope.starts_at("AXGroup", Some("AXLandmarkMain")));
        assert_eq!(
            Provider::for_bundle("com.github.GitHubClient"),
            Provider::Native
        );
    }

    #[test]
    fn distinguish_paragraphs_from_browsers_plain_textarea_wrappers() {
        for provider in [Provider::Chrome, Provider::Firefox] {
            assert!(!provider.has_paragraphs(0));
            assert!(provider.has_paragraphs(1));
        }
        assert!(!Provider::Safari.has_paragraphs(1));
        assert!(Provider::Safari.has_paragraphs(2));
        assert!(!Provider::Native.has_paragraphs(10));
    }

    #[test]
    fn an_unfocused_frame_must_not_win_over_a_different_selection() {
        for (candidates, expected) in [
            (vec!["one"], Some("one")),
            (vec!["one", "one"], Some("one")),
            (vec!["one", "two", "one"], None),
        ] {
            let mut tree = Tree::default();
            let mut pages = PageSelection::default();
            for choice in candidates {
                pages.offer(choice.to_owned());
            }
            pages.finish(&mut tree);
            assert_eq!(tree.selections.first().map(String::as_str), expected);
        }
        for mut tree in [
            Tree {
                focus: Some("AXTextArea".into()),
                ..Tree::default()
            },
            Tree {
                selections: vec!["active".into()],
                ..Tree::default()
            },
            Tree {
                protected_focus: true,
                ..Tree::default()
            },
            Tree {
                truncated: true,
                ..Tree::default()
            },
        ] {
            let original = tree.selections.clone();
            PageSelection::One("stale".into()).finish(&mut tree);
            assert_eq!(tree.selections, original);
        }
    }

    #[test]
    fn document_layout_excludes_formatting_controls_and_page_summaries() {
        for bundle in ["com.apple.iWork.Pages", "com.apple.iWork.Numbers"] {
            let tree = Tree {
                provider: Provider::for_bundle(bundle),
                ..Tree::default()
            };
            let scope = Scope::for_tree(&tree);
            assert_eq!(scope, Scope::Layout);
            assert!(!scope.starts_at("AXScrollArea", None));
            assert!(!scope.starts_at("AXTextField", None));
            assert!(scope.starts_at("AXLayoutArea", None));
            assert!(!scope.read_label("AXLayoutArea"));
            assert!(!scope.read_label("AXPage"));
            assert!(scope.read_label("AXTextArea"));
            assert!(scope.read_label("AXCell"));
        }
        assert_eq!(
            Provider::for_bundle("com.apple.iWork.Keynote"),
            Provider::Native
        );
        let window = [20., 50., 500., 300.];
        let margin = [20., -644., 500., 700.];
        let viewport = Scope::Layout
            .clip("AXPage", window, window, Some(margin), false, false)
            .unwrap();
        assert_eq!(viewport, [20., 50., 500., 6.]);
        assert!(intersection(viewport, [40., -600., 420., 400.]).is_none());
        assert!(
            Scope::Layout
                .clip(
                    "AXPage",
                    window,
                    window,
                    Some([20., 350., 500., 700.]),
                    false,
                    false
                )
                .is_none()
        );
    }

    #[test]
    fn nested_regions_clip_without_hiding_zero_sized_layout_groups() {
        let window = [0., 0., 800., 600.];
        let region = [30., 120., 500., 400.];
        assert_eq!(
            Scope::Web.clip("AXGroup", window, window, Some(region), true, false),
            Some(region)
        );
        assert_eq!(
            Scope::Web.clip("AXGroup", window, window, Some([0.; 4]), true, false),
            Some(window)
        );
        assert_eq!(
            Scope::Window.clip("AXGroup", window, window, Some(region), false, false),
            Some(window)
        );
        assert!(Scope::Web.starts_at("AXWebArea", None));
        assert!(!Scope::Web.starts_at("AXTextField", None));
        assert!(Scope::Pdf.starts_at("AXGroup", Some("AXSharedDocumentContainer")));
        assert!(Scope::Pdf.starts_at("AXPage", None));
        assert!(!Scope::Pdf.starts_at("AXGroup", Some("AXCollectionList")));
    }

    #[test]
    fn chromium_scrolled_unclipped_wrappers_preserve_full_page_viewport() {
        let page = [0., 148., 1312., 700.];
        // Scrolled halfway: `#react-root` narrows viewport to the top strip,
        // then full-height `<main>` inside it restores the page bounds.
        let wrapper = [0., 148., 1312., 120.];
        let narrowed = Scope::Web
            .clip("AXGroup", page, page, Some(wrapper), true, true)
            .unwrap();
        assert_eq!(narrowed, wrapper);
        assert_eq!(
            Scope::Web.clip("AXGroup", narrowed, page, Some(page), true, true),
            Some(page)
        );
        // A truly disjoint element outside a clipping scroll container must
        // not widen the narrowed viewport.
        let scroll_box = [24., 200., 952., 280.];
        let above_clip = [24., 136., 952., 24.];
        assert_eq!(
            Scope::Web.clip("AXGroup", scroll_box, page, Some(above_clip), true, true),
            Some(scroll_box)
        );
        // Bounded clamped-wrapper pass-through lets deep single-child SPA
        // wrappers pass while keeping branching scrolled-out rows bounded.
        assert!(allow_clamped_group(0, 1));
        assert!(allow_clamped_group(7, 1));
        assert!(!allow_clamped_group(8, 1));
        assert!(allow_clamped_group(2, 3));
        assert!(!allow_clamped_group(4, 3));
        assert!(!allow_clamped_group(0, 0));
        assert!(!allow_clamped_group(0, 9));
    }
}
