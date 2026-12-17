//! The owner of a foreground share is the only process that captures.
//! Session clients need no AppKit initialization or macOS capture grants.
mod session;

use appshots::{ax, capture::Source, settings, video};
use clap::{Args, Parser, Subcommand, ValueEnum};
use objc2::{MainThreadMarker, rc::Retained};
use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy, NSRunningApplication};
use objc2_core_graphics::CGPreflightScreenCaptureAccess;
use objc2_foundation::NSString;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    io::{Read, Write},
    net::Shutdown,
    os::unix::net::UnixStream,
    path::PathBuf,
    process::ExitCode,
    time::Duration,
};

type Result<T> = std::result::Result<T, &'static str>;

#[derive(Parser)]
#[command(about = "Inspect a shared Mac window. Results are JSON. No clipboard or uploads.")]
struct Cli {
    /// Socket path printed by share. Required for snapshot, record and close.
    #[arg(long, global = true)]
    session: Option<PathBuf>,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Check this launcher's permissions without prompting.
    Doctor,
    /// Open the AppShots Settings window to configure recording and capture preferences.
    Settings,
    /// List eligible windows for one app. Titles are omitted for privacy.
    Windows(Owner),
    /// Keep one window available until Ctrl-C, close or expiry. Run in a trusted terminal.
    Share {
        #[command(flatten)]
        owner: Owner,
        /// Core Graphics window ID. Required if the app has multiple windows.
        #[arg(long)]
        window: Option<u32>,
        /// Disable Accessibility for this entire share.
        #[arg(long)]
        image_only: bool,
        /// Permit silent video recordings.
        #[arg(long)]
        allow_video: bool,
        /// Session lifetime in seconds.
        #[arg(long, default_value_t = 300, value_parser=clap::value_parser!(u64).range(1..=1800))]
        ttl: u64,
    },
    #[command(flatten)]
    Client(Request),
}

#[derive(Args)]
#[group(required = true, multiple = false)]
struct Owner {
    #[arg(long, value_parser=clap::value_parser!(i32).range(1..))]
    pid: Option<i32>,
    #[arg(long)]
    bundle: Option<String>,
}

impl Owner {
    fn resolve(&self) -> Result<Retained<NSRunningApplication>> {
        if let Some(pid) = self.pid {
            return NSRunningApplication::runningApplicationWithProcessIdentifier(pid)
                .ok_or("app_unavailable");
        }
        let bundle = self.bundle.as_deref().ok_or("missing_owner")?;
        if bundle.trim().is_empty() {
            return Err("missing_owner");
        }
        let apps = NSRunningApplication::runningApplicationsWithBundleIdentifier(
            &NSString::from_str(bundle),
        );
        match apps.len() {
            0 => Err("app_unavailable"),
            1 => Ok(apps.objectAtIndex(0)),
            _ => Err("ambiguous_app_use_pid"),
        }
    }
}

#[derive(Subcommand, Serialize, Deserialize)]
enum Request {
    /// Capture one PNG and any verified window text.
    Snapshot {
        #[arg(long)]
        image_only: bool,
    },
    /// Record a silent MP4. Stop returns the files even after automatic cutoff.
    #[command(subcommand)]
    Record(Recording),
    /// Revoke access and remove this session's temporary files.
    Close,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, ValueEnum, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum QualityArg {
    #[default]
    Standard,
    Compact,
}

impl From<QualityArg> for video::RecordingQuality {
    fn from(value: QualityArg) -> Self {
        match value {
            QualityArg::Standard => Self::Standard,
            QualityArg::Compact => Self::Compact,
        }
    }
}

#[derive(Subcommand, Serialize, Deserialize)]
enum Recording {
    /// Wait for the first encoded frame before returning a recording ID.
    Start {
        #[arg(
            long,
            alias = "max-seconds",
            default_value_t = 8,
            value_parser = clap::value_parser!(u16).range(1..=300)
        )]
        seconds: u16,
        /// Video encoding preset: standard (24 fps) or compact (4 fps).
        #[arg(long, value_enum, default_value_t = QualityArg::Standard)]
        #[serde(default)]
        quality: QualityArg,
    },
    /// Finish a recording and return its MP4 and optional initial Markdown.
    Stop {
        #[arg(long)]
        id: u64,
    },
    /// Delete an unfinished or uncollected recording.
    Discard {
        #[arg(long)]
        id: u64,
    },
}

fn call(path: PathBuf, request: Request) -> Result<Value> {
    let path = std::fs::canonicalize(&path).unwrap_or(path);
    let mut socket = UnixStream::connect(path).map_err(|err| match err.kind() {
        std::io::ErrorKind::PermissionDenied => "session_access_denied",
        _ => "session_unavailable",
    })?;
    let timeout = Some(Duration::from_secs(15));
    socket.set_read_timeout(timeout).map_err(|_| "session_io")?;
    socket
        .set_write_timeout(timeout)
        .map_err(|_| "session_io")?;
    serde_json::to_writer(&mut socket, &request).map_err(|_| "session_io")?;
    socket.shutdown(Shutdown::Write).map_err(|_| "session_io")?;
    serde_json::from_reader(socket.take(16384)).map_err(|_| "session_reply_failed")
}

fn run(cli: Cli) -> Result<Value> {
    if let Command::Client(request) = cli.command {
        return call(cli.session.ok_or("missing_session")?, request);
    }
    if cli.session.is_some() {
        return Err("unexpected_session");
    }
    let screen = CGPreflightScreenCaptureAccess();
    if matches!(cli.command, Command::Doctor) {
        return Ok(json!({"screen_recording":screen,"accessibility":ax::trusted(false)}));
    }
    if matches!(cli.command, Command::Settings) {
        let mtm = MainThreadMarker::new().unwrap();
        let prefs = settings::run_standalone(mtm);
        return Ok(json!({
            "shortcut": prefs.shortcut_label(),
            "hold_video": prefs.hold_video,
            "recording_limit_seconds": prefs.recording_limit.seconds(),
            "recording_quality": prefs.recording_quality.as_str(),
            "app_audio": prefs.app_audio,
            "microphone": prefs.microphone,
            "preview": prefs.preview,
            "image_only": prefs.image_only,
        }));
    }
    if !screen {
        return Err("screen_recording_required");
    }
    let mtm = MainThreadMarker::new().unwrap();
    let app = NSApplication::sharedApplication(mtm);
    app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
    app.finishLaunching();
    match cli.command {
        Command::Windows(owner) => {
            let app = owner.resolve()?;
            let source = Source::for_app(&app).ok_or("window_unavailable")?;
            let windows = source
                .documents()
                .map(|w| json!({"id":w.id(),"bounds":w.bounds()}))
                .collect::<Vec<_>>();
            Ok(json!({"pid":app.processIdentifier(),"windows":windows}))
        }
        Command::Share {
            owner,
            window,
            image_only,
            allow_video,
            ttl,
        } => session::serve(
            mtm,
            owner.resolve()?,
            window,
            image_only,
            allow_video,
            Duration::from_secs(ttl),
        ),
        _ => unreachable!(),
    }
}

fn response(result: Result<Value>) -> Value {
    result.unwrap_or_else(|error| json!({"error":error}))
}

fn main() -> ExitCode {
    if appshots_sandbox::enter_cli().is_err() {
        let _ = writeln!(std::io::stdout(), "{}", json!({"error": "sandbox_failed"}));
        return ExitCode::FAILURE;
    }
    let value = response(run(Cli::parse()));
    if writeln!(std::io::stdout(), "{value}").is_err() || value.get("error").is_some() {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sharing_requires_one_explicit_owner_and_a_bounded_lifetime() {
        for args in [
            "share",
            "share --pid 0",
            "share --pid 7 --bundle test",
            "share --pid 7 --ttl 0",
            "share --pid 7 --ttl 1801",
            "record start --seconds 301",
            "record start --max-seconds 301",
            "record start --seconds 0",
            "record start --max-seconds 0",
            "record start --quality invalid",
            "record stop",
        ] {
            assert!(
                Cli::try_parse_from(std::iter::once("appshots-cli").chain(args.split_whitespace()))
                    .is_err(),
                "expected failure for `{args}`"
            );
        }
        assert!(Cli::try_parse_from(["appshots-cli", "share", "--bundle", "test"]).is_ok());
        assert!(Cli::try_parse_from(["appshots-cli", "settings"]).is_ok());
    }

    #[test]
    fn record_start_accepts_extended_duration_bounds_and_quality_presets() {
        for (args, expected_seconds, expected_quality) in [
            (
                vec!["appshots-cli", "record", "start"],
                8u16,
                QualityArg::Standard,
            ),
            (
                vec!["appshots-cli", "record", "start", "--seconds", "1"],
                1u16,
                QualityArg::Standard,
            ),
            (
                vec!["appshots-cli", "record", "start", "--seconds", "300"],
                300u16,
                QualityArg::Standard,
            ),
            (
                vec![
                    "appshots-cli",
                    "record",
                    "start",
                    "--max-seconds",
                    "180",
                    "--quality",
                    "compact",
                ],
                180u16,
                QualityArg::Compact,
            ),
            (
                vec![
                    "appshots-cli",
                    "record",
                    "start",
                    "--seconds",
                    "120",
                    "--quality",
                    "standard",
                ],
                120u16,
                QualityArg::Standard,
            ),
        ] {
            let cli = Cli::try_parse_from(args).unwrap();
            let Command::Client(Request::Record(Recording::Start { seconds, quality })) =
                cli.command
            else {
                panic!("expected Record::Start");
            };
            assert_eq!(seconds, expected_seconds);
            assert_eq!(quality, expected_quality);
        }

        // Legacy JSON requests without `quality` default to `standard`.
        let legacy: Request = serde_json::from_value(json!({"Record":{"Start":{"seconds":45}}}))
            .expect("legacy payload should deserialize");
        let Request::Record(Recording::Start { seconds, quality }) = legacy else {
            panic!();
        };
        assert_eq!(seconds, 45);
        assert_eq!(quality, QualityArg::Standard);
    }

    #[test]
    fn client_requests_cannot_select_another_window() {
        let cli = Cli::try_parse_from([
            "appshots-cli",
            "snapshot",
            "--session",
            "example",
            "--image-only",
        ])
        .unwrap();
        let Command::Client(request) = cli.command else {
            panic!()
        };
        assert_eq!(
            serde_json::to_value(request).unwrap(),
            json!({"Snapshot":{"image_only":true}})
        );
        assert!(Cli::try_parse_from(["appshots-cli", "snapshot", "--window", "3"]).is_err());
        assert_eq!(
            run(Cli::try_parse_from(["appshots-cli", "snapshot"]).unwrap()),
            Err("missing_session")
        );
    }
}
