//! Launch at login through macOS Service Management. The signed app bundle
//! registers itself, so only the menu bar app can change this setting.
use objc2_service_management::{SMAppService, SMAppServiceStatus};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Login {
    Off,
    On,
    /// Registered, but the user must allow it in System Settings.
    NeedsApproval,
}

pub fn status() -> Login {
    // SAFETY: the signed main bundle is its own login item on macOS 13+.
    match unsafe { SMAppService::mainAppService().status() } {
        SMAppServiceStatus::Enabled => Login::On,
        SMAppServiceStatus::RequiresApproval => Login::NeedsApproval,
        _ => Login::Off,
    }
}

/// Register or unregister the running app. Return whether macOS accepted it.
pub fn set(on: bool) -> bool {
    // SAFETY: only acts on the calling app, at the user's request.
    unsafe {
        let service = SMAppService::mainAppService();
        if on {
            service.registerAndReturnError().is_ok()
        } else {
            service.unregisterAndReturnError().is_ok()
        }
    }
}

/// Apply a click on the menu item or the Settings checkbox.
pub fn toggle() -> bool {
    match status() {
        Login::On => set(false),
        Login::Off => set(true),
        Login::NeedsApproval => {
            // SAFETY: opens the Login Items pane in System Settings.
            unsafe { SMAppService::openSystemSettingsLoginItems() };
            true
        }
    }
}
