//! Owned macOS Accessibility wrappers. Capture reads content only from a
//! matched source window. Destination discovery only reads control metadata.
use objc2_core_foundation::{
    CFArray, CFBoolean, CFDictionary, CFGetTypeID, CFNumber, CFRange, CFRetained, CFString, CFType,
    CFURL,
};
use std::{
    cell::Cell,
    ptr::{self, NonNull},
    rc::Rc,
    time::Instant,
};

mod marker;
mod text;
pub(crate) use text::TextView;

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    static kAXTrustedCheckOptionPrompt: &'static CFString;
    fn AXIsProcessTrustedWithOptions(options: *const CFDictionary) -> u8;
    fn AXUIElementCreateApplication(pid: i32) -> *mut CFType;
    fn AXUIElementGetTypeID() -> usize;
    fn AXUIElementCopyElementAtPosition(
        application: &CFType,
        x: f32,
        y: f32,
        out: *mut *mut CFType,
    ) -> i32;
    fn AXValueGetTypeID() -> usize;
    fn AXTextMarkerRangeGetTypeID() -> usize;
    fn AXTextMarkerRangeCopyStartMarker(range: &CFType) -> *mut CFType;
    fn AXTextMarkerRangeCopyEndMarker(range: &CFType) -> *mut CFType;
    fn AXValueCreate(kind: u32, value: *const std::ffi::c_void) -> *mut CFType;
    fn AXValueGetValue(value: &CFType, kind: u32, out: *mut std::ffi::c_void) -> u8;
    fn AXUIElementCopyMultipleAttributeValues(
        element: &CFType,
        names: &CFArray<CFString>,
        options: u32,
        values: *mut *mut CFArray<CFType>,
    ) -> i32;
    fn AXUIElementSetMessagingTimeout(element: &CFType, seconds: f32) -> i32;
    fn AXUIElementCopyAttributeValue(
        element: &CFType,
        name: &CFString,
        out: *mut *mut CFType,
    ) -> i32;
    fn AXUIElementCopyParameterizedAttributeValue(
        element: &CFType,
        name: &CFString,
        parameter: &CFType,
        out: *mut *mut CFType,
    ) -> i32;
    fn AXUIElementSetAttributeValue(element: &CFType, name: &CFString, value: &CFType) -> i32;
    fn AXUIElementPerformAction(element: &CFType, action: &CFString) -> i32;
}

pub fn trusted(prompt: bool) -> bool {
    // SAFETY: The immutable key is exported by HIServices. The options live
    // through the call. A null dictionary checks silently.
    unsafe {
        if !prompt {
            return AXIsProcessTrustedWithOptions(ptr::null()) != 0;
        }
        let options =
            CFDictionary::from_slices(&[kAXTrustedCheckOptionPrompt], &[CFBoolean::new(true)]);
        AXIsProcessTrustedWithOptions(options.as_opaque()) != 0
    }
}

// Share a stop signal within one capture or one delivery. A missing
// response must not make an incomplete search look unambiguous.
#[derive(Clone, Default)]
struct Requests(Rc<Cell<bool>>);

impl Requests {
    fn stopped(&self) -> bool {
        self.0.get()
    }

    fn status(&self, call: impl FnOnce() -> i32) -> Option<i32> {
        if self.stopped() {
            return None;
        }
        let status = call();
        // kAXErrorCannotComplete indicates a communication failure. An
        // unsupported or missing attribute is ordinary and allows fallback.
        if status == -25204 {
            self.0.set(true);
        }
        Some(status)
    }

    fn run(&self, call: impl FnOnce() -> i32) -> bool {
        self.status(call) == Some(0)
    }
}

#[test]
fn communication_failure_only_stops_the_current_request() {
    let capture = Requests::default();
    let descendant = capture.clone();
    for unsupported in [-25205, -25208, -25213] {
        assert_eq!(descendant.status(|| unsupported), Some(unsupported));
        assert!(!capture.stopped());
    }
    assert!(capture.run(|| 0));
    assert_eq!(descendant.status(|| -25204), Some(-25204)); // kAXErrorCannotComplete
    assert!(capture.stopped());
    assert_eq!(
        capture.status(|| panic!("must not send more AX messages")),
        None
    );
    assert!(Requests::default().run(|| 0));
}

/// Result of querying a web area's text controls with a search predicate.
pub enum FieldSearch {
    Complete(Vec<Element>),
    Unsupported,
    Incomplete,
}

fn unsupported_search_status(status: Option<i32>) -> bool {
    // kAXErrorAttributeUnsupported, kAXErrorNotImplemented,
    // kAXErrorParameterizedAttributeUnsupported.
    matches!(status, Some(-25205 | -25208 | -25213))
}

#[test]
fn only_unsupported_search_statuses_allow_tree_walk_fallback() {
    for status in [-25205, -25208, -25213] {
        assert!(unsupported_search_status(Some(status)));
    }
    for status in [
        None,
        Some(-25200),
        Some(-25202),
        Some(-25204),
        Some(-25211),
        Some(-25212),
    ] {
        assert!(!unsupported_search_status(status));
    }
}

#[derive(Clone)]
pub struct Element(CFRetained<CFType>, Requests);

impl PartialEq for Element {
    fn eq(&self, other: &Self) -> bool {
        self.0 == other.0
    }
}

pub(crate) fn text_input(role: &str) -> bool {
    matches!(role, "AXTextField" | "AXTextArea" | "AXComboBox")
}

pub(crate) const WEB_MASKS: [char; 3] = ['•', '◦', '■'];

// Web number inputs can expose a plain AXValue and a masked attributed
// string. Native incrementors need not support text editing at all.
pub(crate) fn web_text_control(role: &str) -> bool {
    text_input(role) || role == "AXIncrementor"
}

#[test]
fn web_numeric_fields_get_mask_checks_without_assuming_a_native_editor() {
    for role in ["AXTextField", "AXTextArea", "AXComboBox", "AXIncrementor"] {
        assert!(web_text_control(role));
    }
    assert!(!text_input("AXIncrementor"));
    assert!(!web_text_control("AXStaticText"));
}

pub(crate) fn secure(role: &str, subrole: Option<&str>, protected: Option<bool>) -> bool {
    protected == Some(true)
        || matches!(role, "AXSecureTextField" | "AXPasswordField")
        || matches!(subrole, Some("AXSecureTextField" | "AXPasswordField"))
}

/// Direct focus and marker lookups bypass normal traversal. Check all
/// ancestors for protection before asking the element for text.
pub struct ControlPath {
    pub role: String,
    pub page: Option<Element>,
    /// A main landmark in this page, excluding any enclosing web views.
    pub in_main: bool,
    pub(crate) text_control: Option<Element>,
    /// Disabled content can still be readable, but must not receive a paste.
    pub disabled: bool,
}

impl Element {
    pub fn path_to(&self, ancestor: &Element, deadline: Instant) -> Option<ControlPath> {
        let keys = CFArray::from_retained_objects(
            &[
                "AXRole",
                "AXSubrole",
                "AXProtectedContent",
                "AXHidden",
                "AXParent",
                "AXEnabled",
            ]
            .map(CFString::from_str),
        );
        let mut current = self.clone();
        let mut focus = None;
        let mut page = None;
        let mut in_main = false;
        let mut text_control = None;
        let mut disabled = false;
        for _ in 0..64 {
            if &current == ancestor {
                return Some(ControlPath {
                    role: focus?,
                    page,
                    in_main,
                    text_control,
                    disabled,
                });
            }
            if Instant::now() >= deadline {
                break;
            }
            let info = current.read(&keys)?;
            let role = info.text(0)?;
            let subrole = info.text(1);
            if secure(&role, subrole.as_deref(), info.flag(2))
                || info.flag(3) == Some(true)
                || matches!(role.as_str(), "AXApplication" | "AXWindow")
            {
                break;
            }
            if page.is_none() && subrole.as_deref() == Some("AXLandmarkMain") {
                in_main = true;
            }
            if role == "AXWebArea" && page.is_none() {
                page = Some(current.clone());
            }
            if web_text_control(&role) && text_control.is_none() {
                text_control = Some(current.clone());
            }
            disabled |= info.flag(5) == Some(false);
            focus.get_or_insert(role);
            current = info.element(4)?;
        }
        None
    }

    pub fn application(pid: i32) -> Option<Self> {
        // SAFETY: Create returns a +1 AXUIElement, a CFType. Only bound
        // messaging time for our own reference to the target process.
        unsafe {
            let app = CFRetained::from_raw(NonNull::new(AXUIElementCreateApplication(pid))?);
            AXUIElementSetMessagingTimeout(&app, 0.2);
            Some(Self(app, Requests::default()))
        }
    }

    pub fn unresponsive(&self) -> bool {
        self.1.stopped()
    }

    fn from_value(value: CFRetained<CFType>, requests: &Requests) -> Option<Self> {
        // SAFETY: The constant type ID distinguishes AX elements from other CF values.
        if CFGetTypeID(Some(&value)) != unsafe { AXUIElementGetTypeID() } {
            return None;
        }
        // SAFETY: Timeout is per AX reference, not inherited from the app.
        unsafe { AXUIElementSetMessagingTimeout(&value, 0.2) };
        Some(Self(value, requests.clone()))
    }

    fn attribute(&self, name: &str) -> Option<CFRetained<CFType>> {
        let mut out = ptr::null_mut();
        // SAFETY: self is an AXUIElement, and on success Copy transfers +1 ownership.
        unsafe {
            if !self
                .1
                .run(|| AXUIElementCopyAttributeValue(&self.0, &CFString::from_str(name), &mut out))
            {
                return None;
            }
            Some(CFRetained::from_raw(NonNull::new(out)?))
        }
    }

    pub fn element(&self, name: &str) -> Option<Self> {
        Self::from_value(self.attribute(name)?, &self.1)
    }

    /// Confirm that the original app exposes this exact node at a screen
    /// point. Do not follow the hit into another window or read its value.
    pub(crate) fn hits(&self, node: &Self, [x, y]: [f32; 2]) -> bool {
        let mut out = ptr::null_mut();
        // SAFETY: self is the source AX application. A successful Copy
        // lends no references to the caller and returns one owned object.
        unsafe {
            if !self
                .1
                .run(|| AXUIElementCopyElementAtPosition(&self.0, x, y, &mut out))
            {
                return false;
            }
            NonNull::new(out).is_some_and(|hit| CFRetained::from_raw(hit) == node.0)
        }
    }

    /// macOS has no public AX attribute guaranteed to contain a CGWindowID.
    /// Look up the optional system bridge at runtime. Missing symbols and
    /// unsupported providers fall back to unambiguous public AX geometry.
    pub(crate) fn window_id(&self) -> Option<u32> {
        type GetWindow = unsafe extern "C" fn(&CFType, *mut u32) -> i32;
        let mut id = 0;
        // SAFETY: ApplicationServices is linked for the process lifetime.
        // The bridge takes an AXUIElementRef and writes one CGWindowID.
        unsafe {
            let symbol = libc::dlsym(libc::RTLD_DEFAULT, c"_AXUIElementGetWindow".as_ptr());
            if symbol.is_null() || self.unresponsive() {
                return None;
            }
            let get_window: GetWindow = std::mem::transmute(symbol);
            (get_window(&self.0, &mut id) == 0 && id != 0).then_some(id)
        }
    }

    pub(crate) fn frame(&self) -> Option<[f64; 4]> {
        let [x, y] = pair(&*self.attribute("AXPosition")?, 1)?;
        let [w, h] = pair(&*self.attribute("AXSize")?, 2)?;
        Some([x, y, w, h])
    }

    pub fn document(&self, key: &str) -> Option<String> {
        let value = self.attribute(key)?;
        if let Some(url) = value.downcast_ref::<CFURL>() {
            return Some(url.string().to_string());
        }
        Some(value.downcast_ref::<CFString>()?.to_string())
    }

    /// One round trip for a set of attributes, preserving gaps for missing values.
    pub(crate) fn read(&self, keys: &CFArray<CFString>) -> Option<Attributes> {
        let mut out = ptr::null_mut();
        // SAFETY: With options zero each entry is a CF object, including
        // error placeholders. Copy transfers an owned array on success.
        unsafe {
            if !self
                .1
                .run(|| AXUIElementCopyMultipleAttributeValues(&self.0, keys, 0, &mut out))
            {
                return None;
            }
            Some(Attributes(
                CFRetained::from_raw(NonNull::new(out)?),
                self.1.clone(),
            ))
        }
    }

    pub fn flag(&self, name: &str) -> Option<bool> {
        Some(self.attribute(name)?.downcast_ref::<CFBoolean>()?.as_bool())
    }

    pub fn enable(&self, name: &str) -> bool {
        self.set_flag(name, true)
    }

    fn set_flag(&self, name: &str, value: bool) -> bool {
        // SAFETY: The settable AX flags used here take a CFBoolean.
        self.1.run(|| unsafe {
            AXUIElementSetAttributeValue(&self.0, &CFString::from_str(name), CFBoolean::new(value))
        })
    }

    /// Pages and Numbers 14.4 keep the accessible document layout after
    /// restoring the app's flag. Both can report "not implemented" even
    /// when they changed it. Never turn off a previously enabled flag.
    pub(crate) fn request_layout(&self) {
        const KEY: &str = "AXEnhancedUserInterface";
        if self.flag(KEY) == Some(false) {
            self.enable(KEY);
            // Even if the request timed out, attempt restoration on the
            // very same AX application. Leave the capture cancelled.
            Self(self.0.clone(), Requests::default()).set_flag(KEY, false);
        }
    }

    pub fn press(&self) -> bool {
        // SAFETY: AXPress takes a live AX element and the action name.
        self.1
            .run(|| unsafe { AXUIElementPerformAction(&self.0, &CFString::from_str("AXPress")) })
    }

    fn array(&self, name: &str) -> Vec<CFRetained<CFType>> {
        let Some(value) = self.attribute(name) else {
            return Vec::new();
        };
        let Some(array) = value.downcast_ref::<CFArray>() else {
            return Vec::new();
        };
        // SAFETY: AXChildren and AXDOMClassList are arrays of CF objects.
        // The caller checks each concrete type before use.
        unsafe { array.cast_unchecked::<CFType>() }.to_vec()
    }

    pub fn children(&self) -> impl Iterator<Item = Self> + use<> {
        self.child_entries().into_iter().flatten().flatten()
    }

    /// Keep missing arrays and malformed entries distinct from empty arrays
    /// when verifying uniqueness or the absence of draft attachments.
    pub fn child_entries(&self) -> Option<impl ExactSizeIterator<Item = Option<Self>> + use<>> {
        let items = self.elements("AXChildren")?;
        Some((0..items.len()).map(move |i| items.get(i)))
    }

    pub(crate) fn elements(&self, key: &str) -> Option<Children> {
        Children::from_value(self.attribute(key)?, &self.1)
    }

    pub(crate) fn selected_text(&self, deadline: Instant) -> Option<String> {
        if let Some(text) = self.attribute("AXSelectedText")
            && let Some(value) = text.downcast_ref::<CFString>()
            && value.length() > 0
        {
            return Some(prefix(value));
        }
        self.marker_selection(deadline, false)
    }

    /// Query text controls inside an `AXWebArea` without walking read-only
    /// transcript nodes. Ask for `limit + 1` results so overflow stays
    /// distinguishable from an exact match.
    pub fn web_text_fields(&self, limit: usize) -> FieldSearch {
        let Some(cap) = limit.checked_add(1).and_then(|n| isize::try_from(n).ok()) else {
            return FieldSearch::Incomplete;
        };
        let keys = ["AXSearchKey", "AXResultsLimit", "AXDirection"].map(CFString::from_str);
        let controls = CFString::from_str("AXTextFieldSearchKey");
        let results_limit = CFNumber::new_isize(cap);
        let next = CFString::from_str("AXDirectionNext");
        let query = CFDictionary::from_slices(
            &keys.each_ref().map(|k| &**k),
            &[&*controls as &CFType, &results_limit, &next],
        );
        match self.parameterized_status("AXUIElementsForSearchPredicate", query.as_opaque()) {
            Ok(value) => {
                let Some(fields) = Children::from_value(value, &self.1) else {
                    return FieldSearch::Incomplete;
                };
                if fields.len() > limit {
                    return FieldSearch::Incomplete;
                }
                let mut items = Vec::with_capacity(fields.len());
                for i in 0..fields.len() {
                    let Some(field) = fields.get(i) else {
                        return FieldSearch::Incomplete;
                    };
                    items.push(field);
                }
                FieldSearch::Complete(items)
            }
            Err(status) if unsupported_search_status(status) => FieldSearch::Unsupported,
            Err(_) => FieldSearch::Incomplete,
        }
    }

    fn parameterized(&self, name: &str, parameter: &CFType) -> Option<CFRetained<CFType>> {
        self.parameterized_status(name, parameter).ok()
    }

    fn parameterized_status(
        &self,
        name: &str,
        parameter: &CFType,
    ) -> Result<CFRetained<CFType>, Option<i32>> {
        let mut out = ptr::null_mut();
        // SAFETY: the AX parameter remains retained for the synchronous call.
        // Copy returns an owned CF object, checked before interpreting it.
        unsafe {
            match self.1.status(|| {
                AXUIElementCopyParameterizedAttributeValue(
                    &self.0,
                    &CFString::from_str(name),
                    parameter,
                    &mut out,
                )
            }) {
                Some(0) => NonNull::new(out)
                    .map(|ptr| CFRetained::from_raw(ptr))
                    .ok_or(None),
                status => Err(status),
            }
        }
    }

    pub fn string(&self, name: &str) -> Option<String> {
        Some(
            self.attribute(name)?
                .downcast_ref::<CFString>()?
                .to_string(),
        )
    }

    pub fn has_class(&self, class: &str) -> bool {
        self.matches_class(|s| s == class)
    }

    pub fn matches_class(&self, matches: impl Fn(&str) -> bool) -> bool {
        self.array("AXDOMClassList").iter().any(|entry| {
            entry
                .downcast_ref::<CFString>()
                .is_some_and(|s| matches(&s.to_string()))
        })
    }
}

fn pair(value: &CFType, kind: u32) -> Option<[f64; 2]> {
    let mut out = [0.; 2];
    // SAFETY: CGPoint (1) and CGSize (2) each contain two doubles on
    // 64-bit macOS. The native API checks the requested AX value kind.
    unsafe {
        (CFGetTypeID(Some(value)) == AXValueGetTypeID()
            && AXValueGetValue(value, kind, std::ptr::from_mut(&mut out).cast()) != 0)
            .then_some(out)
    }
}

// Avoid converting an entire editor buffer to UTF-8 to use a short prefix.
// Keep one extra unit so the formatter can mark the truncation.
fn prefix(value: &CFString) -> String {
    substring(value, 0, value.length().min(12 * 1024 + 1))
}
fn substring(value: &CFString, start: isize, n: isize) -> String {
    let mut units = vec![0u16; n as usize];
    // SAFETY: range is within value and units holds n UTF-16 code units.
    unsafe { value.characters(CFRange::new(start, n), units.as_mut_ptr()) };
    String::from_utf16_lossy(&units)
}

pub(crate) struct Attributes(CFRetained<CFArray<CFType>>, Requests);

impl Attributes {
    pub fn frame(&self, position: usize, size: usize) -> Option<[f64; 4]> {
        let [x, y] = pair(&*self.0.get(position)?, 1)?;
        let [w, h] = pair(&*self.0.get(size)?, 2)?;
        Some([x, y, w, h])
    }

    pub fn text(&self, i: usize) -> Option<String> {
        Some(prefix(self.0.get(i)?.downcast_ref::<CFString>()?))
    }
    pub fn has_text(&self, i: usize) -> bool {
        self.0.get(i).is_some_and(|value| {
            value
                .downcast_ref::<CFString>()
                .is_some_and(|s| s.length() > 0)
        })
    }
    pub fn flag(&self, i: usize) -> Option<bool> {
        Some(self.0.get(i)?.downcast_ref::<CFBoolean>()?.as_bool())
    }
    pub fn element(&self, i: usize) -> Option<Element> {
        Element::from_value(self.0.get(i)?, &self.1)
    }
    pub fn children(&self, i: usize) -> Option<Children> {
        Children::from_value(self.0.get(i)?, &self.1)
    }
}

/// Keep the provider's array alive without materializing every descendant
/// of a long web page as an AX reference.
pub(crate) struct Children(CFRetained<CFArray<CFType>>, Requests);

impl Children {
    fn from_value(value: CFRetained<CFType>, requests: &Requests) -> Option<Self> {
        let array = value.downcast::<CFArray>().ok()?;
        // SAFETY: AX child arrays contain CF objects. Check the concrete
        // type of each child when accessed, even for a sparse lookup.
        Some(Self(
            unsafe { CFRetained::cast_unchecked(array) },
            requests.clone(),
        ))
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn get(&self, index: usize) -> Option<Element> {
        Element::from_value(self.0.get(index)?, &self.1)
    }
}
