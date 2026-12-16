//! Test helper for tests/ghostty_http.py. Only act on the dedicated fixture.
use appshots::ax::Element;
use objc2_app_kit::{NSRunningApplication, NSWorkspace};

fn main() {
    let front = NSWorkspace::sharedWorkspace().frontmostApplication();
    let Some(arg) = std::env::args().nth(1) else {
        println!("{}", front.unwrap().processIdentifier());
        return;
    };
    let pid = arg.parse::<i32>().unwrap();
    let app = NSRunningApplication::runningApplicationWithProcessIdentifier(pid).unwrap();
    assert_eq!(
        app.bundleIdentifier().unwrap().to_string(),
        "com.mitchellh.ghostty"
    );
    let action = std::env::args()
        .nth(2)
        .unwrap_or_else(|| "Split Right".into());
    if let Ok(restore) = action.parse::<i32>() {
        if front.is_some_and(|a| a.processIdentifier() == pid)
            && let Some(old) =
                NSRunningApplication::runningApplicationWithProcessIdentifier(restore)
        {
            old.activateWithOptions(objc2_app_kit::NSApplicationActivationOptions::empty());
        }
        return;
    }
    let root = Element::application(pid).unwrap();
    let window = root.element("AXFocusedWindow").expect("No test window");
    assert!(
        window.string("AXTitle").as_deref() == Some("AppShots HTTP demo"),
        "Unexpected test window"
    );
    let bar = root.element("AXMenuBar").unwrap();
    let mut items = bar
        .children()
        .take(32)
        .filter_map(|item| item.children().next())
        .flat_map(|menu| menu.children())
        .take(300);
    assert!(matches!(
        &*action,
        "Split Right" | "Split Down" | "Zoom Split" | "Show Previous Tab" | "New Tab"
    ));
    let item = items
        .find(|item| item.string("AXTitle").as_deref() == Some(&action))
        .expect("Missing Ghostty menu item");
    assert!(item.press(), "Could not perform Ghostty menu action");
}
