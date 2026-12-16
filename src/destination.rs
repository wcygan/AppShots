//! Persist stable identifiers independently of labels or menu order.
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

    pub fn key(self) -> &'static str {
        match self {
            Self::OtherApps => "copy",
            Self::Terminal => "terminal",
            _ => self.bundle().unwrap(),
        }
    }
}

#[test]
fn destinations_keep_distinct_keys_and_correct_transports() {
    let mut keys = std::collections::HashSet::new();
    for destination in Destination::ALL {
        assert!(keys.insert(destination.key()));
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
    assert_eq!(Destination::T3Code.key(), "com.t3tools.t3code");
    assert_eq!(Destination::OtherApps.key(), "copy");
}
