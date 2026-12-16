//! Resolve supported desktop bundles and their clipboard formats.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Destination {
    T3Code,
    Codex,
    Claude,
    Antigravity,
    OtherApps,
    Terminal,
}

impl Destination {
    pub const ALL: [Self; 6] = [
        Self::T3Code,
        Self::Codex,
        Self::Claude,
        Self::Antigravity,
        Self::OtherApps,
        Self::Terminal,
    ];

    pub fn uses_paths(self, requires_files: bool) -> bool {
        self == Self::Terminal || (self == Self::Antigravity && requires_files)
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::T3Code => "T3 Code",
            Self::Codex => "Codex / ChatGPT",
            Self::Claude => "Claude",
            Self::Antigravity => "Antigravity",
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
            Self::OtherApps | Self::Terminal => None,
        }
    }

    pub fn from_bundle(bundle: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|dest| dest.bundle() == Some(bundle))
    }
}

#[test]
fn only_supported_desktop_apps_can_be_automatic_targets() {
    for destination in Destination::ALL {
        if let Some(bundle) = destination.bundle() {
            assert_eq!(Destination::from_bundle(bundle), Some(destination));
        }
        assert_eq!(
            destination.uses_paths(false),
            destination == Destination::Terminal
        );
        assert_eq!(
            destination.uses_paths(true),
            matches!(
                destination,
                Destination::Terminal | Destination::Antigravity
            )
        );
    }
    for other in [
        "com.apple.Terminal",
        "com.google.Chrome",
        "dev.wcygan.AppShots",
        "copy",
        "terminal",
        "",
    ] {
        assert_eq!(Destination::from_bundle(other), None);
    }
}
