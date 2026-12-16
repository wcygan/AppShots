//! Closed capability/effect algebra for the verified AppShots core.
//!
//! Network I/O, arbitrary URLs, arbitrary subprocess execution, and synthetic
//! Return/Submit keystrokes are unrepresentable in this type.

use alloc::vec::Vec;

#[derive(Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "debug", derive(Debug))]
pub enum SettingsPane {
    ScreenRecording,
    Accessibility,
    Microphone,
}

impl SettingsPane {
    pub fn url(self) -> &'static str {
        match self {
            Self::ScreenRecording => {
                "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture"
            }
            Self::Accessibility => {
                "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility"
            }
            Self::Microphone => {
                "x-apple.systempreferences:com.apple.preference.security?Privacy_Microphone"
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "debug", derive(Debug))]
pub enum Destination {
    T3Code,
    Codex,
    Claude,
    Antigravity,
    GitHubCopilot,
    OtherApps,
    Terminal,
}

impl Destination {
    pub const ALL: [Self; 7] = [
        Self::T3Code,
        Self::Codex,
        Self::Claude,
        Self::Antigravity,
        Self::GitHubCopilot,
        Self::OtherApps,
        Self::Terminal,
    ];

    pub fn uses_paths(self, requires_files: bool) -> bool {
        match self {
            Self::Terminal => true,
            Self::Antigravity => requires_files,
            Self::T3Code | Self::Codex | Self::Claude | Self::GitHubCopilot | Self::OtherApps => {
                false
            }
        }
    }

    pub fn is_auto_paste_target(self) -> bool {
        match self {
            Self::T3Code | Self::Codex | Self::Claude | Self::Antigravity | Self::GitHubCopilot => {
                true
            }
            Self::OtherApps | Self::Terminal => false,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::T3Code => "T3 Code",
            Self::Codex => "Codex / ChatGPT",
            Self::Claude => "Claude",
            Self::Antigravity => "Antigravity",
            Self::GitHubCopilot => "GitHub Copilot",
            Self::OtherApps => "Other Apps",
            Self::Terminal => "Terminal Agent",
        }
    }

    pub fn bundle(self) -> Option<&'static str> {
        match self {
            Self::T3Code => Some("com.t3tools.t3code"),
            Self::Codex => Some("com.openai.codex"),
            Self::Claude => Some("com.anthropic.claudefordesktop"),
            Self::Antigravity => Some("com.google.antigravity"),
            Self::GitHubCopilot => Some("com.github.githubapp"),
            Self::OtherApps | Self::Terminal => None,
        }
    }

    pub fn from_bundle_bytes(bundle: &[u8]) -> Option<Self> {
        if bytes_eq(bundle, b"com.t3tools.t3code") {
            Some(Self::T3Code)
        } else if bytes_eq(bundle, b"com.openai.codex") {
            Some(Self::Codex)
        } else if bytes_eq(bundle, b"com.anthropic.claudefordesktop") {
            Some(Self::Claude)
        } else if bytes_eq(bundle, b"com.google.antigravity") {
            Some(Self::Antigravity)
        } else if bytes_eq(bundle, b"com.github.githubapp") {
            Some(Self::GitHubCopilot)
        } else {
            None
        }
    }
}

pub(crate) fn bytes_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut ok = true;
    let mut i = 0;
    while i < a.len() {
        if a[i] != b[i] {
            ok = false;
        }
        i += 1;
    }
    ok
}

#[cfg_attr(test, derive(Clone, Debug, PartialEq, Eq))]
pub enum Effect {
    CaptureStill {
        window_id: u32,
        pid: i32,
    },
    StartRecording {
        window_id: u32,
        pid: i32,
        app_audio: bool,
        mic: bool,
    },
    StopRecording,
    DiscardRecording,
    WritePasteboardImage {
        destination: Destination,
    },
    WritePasteboardFiles {
        reference_line: bool,
    },
    RequestPaste {
        target_pid: i32,
        use_menu_press: bool,
    },
    OpenSettings(SettingsPane),
    DeleteExpiredArtifact {
        dir_name: Vec<u8>,
    },
}

impl Effect {
    pub fn is_local_only(&self) -> bool {
        match self {
            Self::CaptureStill { .. }
            | Self::StartRecording { .. }
            | Self::StopRecording
            | Self::DiscardRecording
            | Self::WritePasteboardImage { .. }
            | Self::WritePasteboardFiles { .. }
            | Self::RequestPaste { .. }
            | Self::OpenSettings(_)
            | Self::DeleteExpiredArtifact { .. } => true,
        }
    }
}
