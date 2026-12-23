//! Pure declarative model of AppShots's macOS Seatbelt confinement policy.
//!
//! Both the formal Lean 4 proofs (`SandboxPolicy.lean`) and the runtime SBPL
//! generator in `appshots-sandbox` use this single source of truth.

#[derive(Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "debug", derive(Debug))]
pub enum ProfileKind {
    GuiLauncher,
    CliSession,
}

#[derive(Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "debug", derive(Debug))]
pub enum SandboxOp {
    IpOutbound,
    IpInbound,
    IpBind,
    MdnsUnixSocket,
    CliControlUnixSocket,
    OtherUnixSocket,
    NetworkMachLookup,
    LocalUiMachLookup,
    ProcessFork,
    ProcessExecWorker,
    ProcessExecOther,
    FileWriteAppTemp,
    FileWriteCliControl,
    FileWriteAppCache,
    FileWriteUserArbitrary,
    FileRead,
}

#[derive(Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "debug", derive(Debug))]
pub enum Decision {
    Allow,
    Deny,
}

/// Evaluate the confinement policy for a given profile and OS operation.
pub fn evaluate(profile: ProfileKind, op: SandboxOp) -> Decision {
    match profile {
        ProfileKind::GuiLauncher => match op {
            SandboxOp::IpOutbound
            | SandboxOp::IpInbound
            | SandboxOp::IpBind
            | SandboxOp::MdnsUnixSocket
            | SandboxOp::CliControlUnixSocket
            | SandboxOp::OtherUnixSocket
            | SandboxOp::NetworkMachLookup
            | SandboxOp::ProcessFork
            | SandboxOp::ProcessExecWorker
            | SandboxOp::ProcessExecOther
            | SandboxOp::FileWriteCliControl
            | SandboxOp::FileWriteUserArbitrary => Decision::Deny,
            SandboxOp::LocalUiMachLookup
            | SandboxOp::FileWriteAppTemp
            | SandboxOp::FileWriteAppCache
            | SandboxOp::FileRead => Decision::Allow,
        },
        ProfileKind::CliSession => match op {
            SandboxOp::IpOutbound
            | SandboxOp::IpInbound
            | SandboxOp::IpBind
            | SandboxOp::MdnsUnixSocket
            | SandboxOp::OtherUnixSocket
            | SandboxOp::NetworkMachLookup
            | SandboxOp::ProcessFork
            | SandboxOp::ProcessExecWorker
            | SandboxOp::ProcessExecOther
            | SandboxOp::FileWriteUserArbitrary => Decision::Deny,
            SandboxOp::CliControlUnixSocket
            | SandboxOp::LocalUiMachLookup
            | SandboxOp::FileWriteAppTemp
            | SandboxOp::FileWriteCliControl
            | SandboxOp::FileWriteAppCache
            | SandboxOp::FileRead => Decision::Allow,
        },
    }
}

fn is_path_boundary(path: &[u8], j: usize) -> bool {
    if j == path.len() {
        return true;
    }
    path[j] == b'/'
}

/// Validate that a canonical filesystem path can be interpolated inside an SBPL
/// quoted string literal without any syntax injection or traversal risk.
pub fn is_safe_sbpl_path(path: &[u8]) -> bool {
    if path.is_empty() || path[0] != b'/' {
        return false;
    }
    let mut ok = true;
    let mut i = 0;
    while i < path.len() {
        let b = path[i];
        if b < 0x20 || b == 0x7F || b == b'"' || b == b'\\' || b == b'(' || b == b')' {
            ok = false;
        }
        i += 1;
    }
    if !ok {
        return false;
    }
    // Reject any `..` path segment (`/../`, trailing `/..`).
    let mut seg_start = 1;
    let mut j = 1;
    while j <= path.len() {
        if is_path_boundary(path, j) {
            let seg_len = j - seg_start;
            if seg_len == 2 && path[seg_start] == b'.' && path[seg_start + 1] == b'.' {
                ok = false;
            }
            seg_start = j + 1;
        }
        j += 1;
    }
    ok
}

/// Network-proxying Apple Mach/XPC daemons denied in both profiles so even an
/// indirect XPC request cannot initiate network traffic on the app's behalf.
pub const DENIED_NETWORK_MACH_SERVICES: [&str; 15] = [
    "com.apple.nsurlsessiond",
    "com.apple.nsurlstorage-cache",
    "com.apple.networkd",
    "com.apple.dnssd.service",
    "com.apple.cloudd",
    "com.apple.bird",
    "com.apple.CFNetwork.AuthBrokerAgent",
    "com.apple.cfnetwork.cfnetworkagent",
    "com.apple.WebKit.Networking",
    "com.apple.nehelper",
    "com.apple.SystemConfiguration.DNSConfiguration",
    "com.apple.SystemConfiguration.NetworkInformation",
    "com.apple.SystemConfiguration.PPPController",
    "com.apple.SystemConfiguration.SCNetworkReachability",
    "com.apple.symptomsd",
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gui_profile_denies_all_network_and_fork_and_arbitrary_writes() {
        for op in [
            SandboxOp::IpOutbound,
            SandboxOp::IpInbound,
            SandboxOp::IpBind,
            SandboxOp::MdnsUnixSocket,
            SandboxOp::CliControlUnixSocket,
            SandboxOp::OtherUnixSocket,
            SandboxOp::NetworkMachLookup,
            SandboxOp::ProcessFork,
            SandboxOp::ProcessExecWorker,
            SandboxOp::ProcessExecOther,
            SandboxOp::FileWriteCliControl,
            SandboxOp::FileWriteUserArbitrary,
        ] {
            assert_eq!(evaluate(ProfileKind::GuiLauncher, op), Decision::Deny);
        }
    }

    #[test]
    fn cli_profile_allows_only_cli_control_socket_and_denies_ip_and_mdns() {
        assert_eq!(
            evaluate(ProfileKind::CliSession, SandboxOp::CliControlUnixSocket),
            Decision::Allow
        );
        for op in [
            SandboxOp::IpOutbound,
            SandboxOp::IpInbound,
            SandboxOp::IpBind,
            SandboxOp::MdnsUnixSocket,
            SandboxOp::OtherUnixSocket,
            SandboxOp::NetworkMachLookup,
            SandboxOp::ProcessFork,
            SandboxOp::ProcessExecWorker,
            SandboxOp::ProcessExecOther,
            SandboxOp::FileWriteUserArbitrary,
        ] {
            assert_eq!(evaluate(ProfileKind::CliSession, op), Decision::Deny);
        }
    }

    #[test]
    fn sbpl_path_validator_blocks_injection_and_traversal() {
        assert!(is_safe_sbpl_path(
            b"/Applications/AppShots.app/Contents/MacOS/AppShots"
        ));
        assert!(is_safe_sbpl_path(
            b"/private/var/folders/ab/cd/T/dev.wcygan.AppShots"
        ));
        for bad in [
            &b""[..],
            b"relative/path",
            b"/tmp/foo\"bar",
            b"/tmp/foo\\bar",
            b"/tmp/foo(bar)",
            b"/tmp/foo\nbar",
            b"/tmp/foo\0bar",
            b"/tmp/../etc",
            b"/tmp/..",
        ] {
            assert!(!is_safe_sbpl_path(bad));
        }
    }
}
