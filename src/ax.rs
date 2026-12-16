//! Owned macOS Accessibility wrappers. Capture reads content only from a
//! matched source window. Destination discovery only reads control metadata.
use objc2_core_foundation::{
    CFArray, CFBoolean, CFDictionary, CFGetTypeID, CFRange, CFRetained, CFString, CFType, CFURL,
};
use std::ptr::{self, NonNull};

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    static kAXTrustedCheckOptionPrompt: &'static CFString;
    fn AXIsProcessTrustedWithOptions(options: *const CFDictionary) -> u8;
    fn AXUIElementCreateApplication(pid: i32) -> *mut CFType;
    fn AXUIElementGetTypeID() -> usize;
    fn AXValueGetTypeID() -> usize;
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

#[derive(PartialEq)]
pub struct Element(CFRetained<CFType>);

impl Element {
    pub fn application(pid: i32) -> Option<Self> {
        // SAFETY: Create returns a +1 AXUIElement, a CFType. Only bound
        // messaging time for our own reference to the target process.
        unsafe {
            let app = CFRetained::from_raw(NonNull::new(AXUIElementCreateApplication(pid))?);
            AXUIElementSetMessagingTimeout(&app, 0.2);
            Some(Self(app))
        }
    }

    fn from_value(value: CFRetained<CFType>) -> Option<Self> {
        // SAFETY: The constant type ID distinguishes AX elements from other CF values.
        if CFGetTypeID(Some(&value)) != unsafe { AXUIElementGetTypeID() } {
            return None;
        }
        // SAFETY: Timeout is per AX reference, not inherited from the app.
        unsafe { AXUIElementSetMessagingTimeout(&value, 0.2) };
        Some(Self(value))
    }

    fn attribute(&self, name: &str) -> Option<CFRetained<CFType>> {
        let mut out = ptr::null_mut();
        // SAFETY: self is an AXUIElement, and on success Copy transfers +1 ownership.
        unsafe {
            if AXUIElementCopyAttributeValue(&self.0, &CFString::from_str(name), &mut out) != 0 {
                return None;
            }
            Some(CFRetained::from_raw(NonNull::new(out)?))
        }
    }

    pub fn element(&self, name: &str) -> Option<Self> {
        Self::from_value(self.attribute(name)?)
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
            if symbol.is_null() {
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

    pub(crate) fn document(&self, key: &str) -> Option<String> {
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
            if AXUIElementCopyMultipleAttributeValues(&self.0, keys, 0, &mut out) != 0 {
                return None;
            }
            Some(Attributes(CFRetained::from_raw(NonNull::new(out)?)))
        }
    }

    pub fn flag(&self, name: &str) -> Option<bool> {
        Some(self.attribute(name)?.downcast_ref::<CFBoolean>()?.as_bool())
    }

    pub fn enable(&self, name: &str) -> bool {
        // SAFETY: Both AXFocused and Electron's AXManualAccessibility take CFBoolean.
        unsafe {
            AXUIElementSetAttributeValue(&self.0, &CFString::from_str(name), CFBoolean::new(true))
                == 0
        }
    }

    pub fn press(&self) -> bool {
        // SAFETY: AXPress takes a live AX element and the action name.
        unsafe { AXUIElementPerformAction(&self.0, &CFString::from_str("AXPress")) == 0 }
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

    pub fn children(&self) -> impl Iterator<Item = Self> {
        self.array("AXChildren")
            .into_iter()
            .filter_map(Self::from_value)
    }

    pub(crate) fn selected_text(&self) -> Option<String> {
        if let Some(text) = self.attribute("AXSelectedText")
            && let Some(value) = text.downcast_ref::<CFString>()
            && value.length() > 0
        {
            return Some(prefix(value));
        }
        // Chromium exposes ordinary page selections as opaque text markers.
        // Pass them back to the very same element, never between windows.
        let range = self.attribute("AXSelectedTextMarkerRange")?;
        let mut out = ptr::null_mut();
        // SAFETY: the AX parameter remains retained for the synchronous call.
        // Copy returns an owned CF object, checked before interpreting it.
        let text = unsafe {
            if AXUIElementCopyParameterizedAttributeValue(
                &self.0,
                &CFString::from_str("AXStringForTextMarkerRange"),
                &range,
                &mut out,
            ) != 0
            {
                return None;
            }
            CFRetained::from_raw(NonNull::new(out)?)
        };
        Some(prefix(text.downcast_ref::<CFString>()?))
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

pub(crate) struct Attributes(CFRetained<CFArray<CFType>>);

impl Attributes {
    pub fn frame(&self, position: usize, size: usize) -> Option<[f64; 4]> {
        let [x, y] = pair(&*self.0.get(position)?, 1)?;
        let [w, h] = pair(&*self.0.get(size)?, 2)?;
        Some([x, y, w, h])
    }
    /// Native text views report the visible portion in UTF-16 code units.
    pub fn visible_text(&self, value: usize, range: usize) -> Option<String> {
        let raw = self.0.get(value)?;
        let text = raw.downcast_ref::<CFString>()?;
        let r = self.0.get(range)?;
        let mut span = CFRange::new(0, 0);
        // SAFETY: AXValue type 4 is a CFRange. The output pointer is
        // correctly aligned and the actual value kind is checked by AX.
        unsafe {
            if CFGetTypeID(Some(&r)) != AXValueGetTypeID()
                || AXValueGetValue(&r, 4, std::ptr::from_mut(&mut span).cast()) == 0
            {
                return None;
            }
        }
        if span.location < 0
            || span.length <= 0
            || span.location.checked_add(span.length)? > text.length()
        {
            return None;
        }
        Some(substring(text, span.location, span.length.min(8193)))
    }

    pub fn text(&self, i: usize) -> Option<String> {
        Some(prefix(self.0.get(i)?.downcast_ref::<CFString>()?))
    }
    pub fn flag(&self, i: usize) -> Option<bool> {
        Some(self.0.get(i)?.downcast_ref::<CFBoolean>()?.as_bool())
    }
    pub fn children(&self, i: usize, limit: usize) -> Vec<Element> {
        let Some(value) = self.0.get(i) else {
            return vec![];
        };
        let Some(array) = value.downcast_ref::<CFArray>() else {
            return vec![];
        };
        // SAFETY: The children attribute is a CF array of AX elements.
        unsafe { array.cast_unchecked::<CFType>() }
            .iter()
            .take(limit)
            .filter_map(Element::from_value)
            .collect()
    }
}
