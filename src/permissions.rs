//! Non-prompting checks are separate from user-initiated requests and repairs.
use crate::ax;
use appshots::clipboard::Destination;
use objc2_core_graphics::{CGPreflightScreenCaptureAccess, CGRequestScreenCaptureAccess};
use std::process::Command;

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

    pub fn settings_url(self) -> &'static str {
        match self {
            Self::Screen => {
                "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture"
            }
            Self::Accessibility => {
                "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility"
            }
        }
    }

    // Never omit the bundle ID. Without it, tccutil resets every app.
    fn reset_command(self) -> Command {
        let service = match self {
            Self::Screen => "ScreenCapture",
            Self::Accessibility => "Accessibility",
        };
        let mut command = Command::new("/usr/bin/tccutil");
        command.args(["reset", service, "dev.wcygan.AppShots"]);
        command
    }

    /// Recheck after the confirmation dialog in case Settings has caught up.
    pub fn reset_if_missing(self) -> bool {
        self.granted()
            || self
                .reset_command()
                .output()
                .is_ok_and(|output| output.status.success())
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

    pub fn ready(self, destination: Destination) -> bool {
        self.screen && (self.accessibility || destination.bundle().is_none())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reset_is_limited_to_the_selected_service_and_this_app() {
        for (permission, service) in [
            (Permission::Screen, "ScreenCapture"),
            (Permission::Accessibility, "Accessibility"),
        ] {
            let command = permission.reset_command();
            assert_eq!(command.get_program(), "/usr/bin/tccutil");
            let args: Vec<_> = command.get_args().collect();
            assert_eq!(args, ["reset", service, "dev.wcygan.AppShots"]);
        }
        assert!(include_str!("../Info.plist").contains("<string>dev.wcygan.AppShots</string>"));
    }

    #[test]
    fn copy_only_never_requires_accessibility() {
        for screen in [false, true] {
            for accessibility in [false, true] {
                let grants = Grants {
                    screen,
                    accessibility,
                };
                for destination in Destination::ALL {
                    let copy_only =
                        matches!(destination, Destination::OtherApps | Destination::Terminal);
                    assert_eq!(
                        grants.ready(destination),
                        screen && (copy_only || accessibility)
                    );
                }
            }
        }
    }
}
