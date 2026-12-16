//! Resolve supported desktop bundles and their clipboard formats.
pub use appshots_core::effect::Destination;

pub fn from_bundle(bundle: &str) -> Option<Destination> {
    Destination::from_bundle_bytes(bundle.as_bytes())
}

#[test]
fn only_supported_desktop_apps_can_be_automatic_targets() {
    assert_eq!(
        from_bundle("com.github.githubapp"),
        Some(Destination::GitHubCopilot)
    );
    for destination in Destination::ALL {
        if let Some(bundle) = destination.bundle() {
            assert_eq!(from_bundle(bundle), Some(destination));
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
        "com.github.GitHubClient",
        "com.github.githubapp.helper",
        "dev.wcygan.AppShots",
        "copy",
        "terminal",
        "",
    ] {
        assert_eq!(from_bundle(other), None);
    }
}
