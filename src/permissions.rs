//! Non-prompting checks are separate from user-initiated requests and repairs.
//! AppShots never spawns external subprocesses (`tccutil`, `open`, etc.) and
//! restricts System Settings navigation to the closed `SettingsPane` enum.
use crate::ax;
use appshots_core::effect::SettingsPane;
use objc2_app_kit::NSWorkspace;
use objc2_core_graphics::{CGPreflightScreenCaptureAccess, CGRequestScreenCaptureAccess};
use objc2_foundation::{NSString, NSURL};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Permission {
    Screen,
    Accessibility,
}

impl Permission {
    pub fn name(self) -> &'static str {
        match self {
            Self::Screen => "Screen Recording",
            Self::Accessibility => "Accessibility",
        }
    }

    pub fn granted(self) -> bool {
        match self {
            Self::Screen => CGPreflightScreenCaptureAccess(),
            Self::Accessibility => ax::trusted(false),
        }
    }

    pub fn request(self) -> bool {
        match self {
            Self::Screen => CGRequestScreenCaptureAccess(),
            Self::Accessibility => ax::trusted(true),
        }
    }

    pub fn settings_pane(self) -> SettingsPane {
        match self {
            Self::Screen => SettingsPane::ScreenRecording,
            Self::Accessibility => SettingsPane::Accessibility,
        }
    }

    /// Exact command scoped solely to this app's bundle ID, shown for manual
    /// Terminal execution if System Settings holds a stale TCC entry.
    /// Never omit the bundle ID: without it, `tccutil` resets every app.
    pub fn reset_command_text(self) -> &'static str {
        match self {
            Self::Screen => "tccutil reset ScreenCapture dev.wcygan.AppShots",
            Self::Accessibility => "tccutil reset Accessibility dev.wcygan.AppShots",
        }
    }
}

/// The single URL-opening boundary in AppShots: accepts only the closed
/// `SettingsPane` enum so dynamic strings can never reach Launch Services.
pub fn open_settings(pane: SettingsPane) {
    if let Some(url) = NSURL::URLWithString(&NSString::from_str(pane.url())) {
        NSWorkspace::sharedWorkspace().openURL(&url);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Grants {
    pub screen: bool,
    pub accessibility: bool,
}

impl Grants {
    pub fn current() -> Self {
        Self {
            screen: Permission::Screen.granted(),
            accessibility: Permission::Accessibility.granted(),
        }
    }

    pub fn ready(self) -> bool {
        self.screen && self.accessibility
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reset_command_is_limited_to_the_selected_service_and_this_app() {
        assert_eq!(
            Permission::Screen.reset_command_text(),
            "tccutil reset ScreenCapture dev.wcygan.AppShots"
        );
        assert_eq!(
            Permission::Accessibility.reset_command_text(),
            "tccutil reset Accessibility dev.wcygan.AppShots"
        );
        assert!(include_str!("../Info.plist").contains("<string>dev.wcygan.AppShots</string>"));
    }

    #[test]
    fn settings_panes_stay_on_system_preferences_scheme() {
        for pane in [
            SettingsPane::ScreenRecording,
            SettingsPane::Accessibility,
            SettingsPane::Microphone,
        ] {
            assert!(
                pane.url().starts_with(
                    "x-apple.systempreferences:com.apple.preference.security?Privacy_"
                )
            );
        }
    }

    #[test]
    fn auto_paste_needs_both_grants() {
        for screen in [false, true] {
            for accessibility in [false, true] {
                assert_eq!(
                    Grants {
                        screen,
                        accessibility
                    }
                    .ready(),
                    screen && accessibility
                );
            }
        }
    }
}
