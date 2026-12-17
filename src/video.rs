//! Window-only video with selectable app audio and microphone narration. ScreenCaptureKit produces frames on its
//! own queue. One worker owns the encoder, file and recording lifetime.
mod audio;
mod microphone;
use crate::{
    capture::{Target, WindowConfig},
    files,
};
use audio::{Audio, Packet, Source};
pub use audio::{AudioReport, AudioSources};
use block2::RcBlock;
use dispatch2::DispatchQueue;
use microphone::Microphone;
pub use microphone::{microphone_access, request_microphone};
use objc2::{
    AnyThread, DefinedClass, define_class, msg_send,
    rc::Retained,
    runtime::{AnyObject, ProtocolObject},
};
use objc2_av_foundation::*;
use objc2_core_foundation::CFRetained;
use objc2_core_media::{CMClock, CMSampleBuffer, CMSampleTimingInfo, CMTime, kCMTimeInvalid};
use objc2_foundation::{
    NSArray, NSDictionary, NSError, NSNumber, NSObject, NSObjectProtocol, NSString, NSURL,
};
use objc2_screen_capture_kit::*;
use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    ptr::NonNull,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, SyncSender},
    },
    time::{Duration, Instant},
};

pub const DEFAULT_LIMIT: Duration = Duration::from_secs(30);
pub const MAX_LIMIT_SECONDS: u16 = 300;
pub const MAX_LIMIT: Duration = Duration::from_secs(MAX_LIMIT_SECONDS as u64);
const START: &str = "Couldn’t start window recording";
const SHORT: &str = "Recording too short · Try again";
const ENCODE: &str = "Couldn’t encode window recording";
const LOST: &str = "Recording interrupted · Clipboard unchanged";
pub const CANCELLED: &str = "Cancelled · Clipboard unchanged";
type Result<T> = std::result::Result<T, &'static str>;

/// User-selectable maximum recording duration presets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RecordingLimit {
    #[default]
    Seconds30,
    Minutes1,
    Minutes2,
    Minutes3,
    Minutes5,
}

impl RecordingLimit {
    pub const ALL: [Self; 5] = [
        Self::Seconds30,
        Self::Minutes1,
        Self::Minutes2,
        Self::Minutes3,
        Self::Minutes5,
    ];

    pub const fn seconds(self) -> u64 {
        match self {
            Self::Seconds30 => 30,
            Self::Minutes1 => 60,
            Self::Minutes2 => 120,
            Self::Minutes3 => 180,
            Self::Minutes5 => 300,
        }
    }

    pub const fn duration(self) -> Duration {
        Duration::from_secs(self.seconds())
    }

    pub const fn preference(self) -> isize {
        self.seconds() as isize
    }

    pub const fn from_preference(value: isize) -> Self {
        match value {
            30 => Self::Seconds30,
            60 => Self::Minutes1,
            120 => Self::Minutes2,
            180 => Self::Minutes3,
            300 => Self::Minutes5,
            _ => Self::Seconds30,
        }
    }

    pub const fn menu_label(self) -> &'static str {
        match self {
            Self::Seconds30 => "30s",
            Self::Minutes1 => "1m",
            Self::Minutes2 => "2m",
            Self::Minutes3 => "3m",
            Self::Minutes5 => "5m",
        }
    }

    pub const fn limit_phrase(self) -> &'static str {
        match self {
            Self::Seconds30 => "30 seconds",
            Self::Minutes1 => "1 minute",
            Self::Minutes2 => "2 minutes",
            Self::Minutes3 => "3 minutes",
            Self::Minutes5 => "5 minutes",
        }
    }
}

/// Video encoding preset. Audio quality is always kept at full clarity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RecordingQuality {
    #[default]
    Standard,
    Compact,
}

impl RecordingQuality {
    pub const ALL: [Self; 2] = [Self::Standard, Self::Compact];

    pub const fn fps(self) -> i32 {
        match self {
            Self::Standard => 24,
            Self::Compact => 4,
        }
    }

    pub const fn keyframe_interval(self) -> i32 {
        match self {
            Self::Standard => 24 * 2,
            Self::Compact => 4 * 4,
        }
    }

    pub fn bitrate(self, w: usize, h: usize) -> usize {
        match self {
            Self::Standard => (w * h * 2).clamp(500_000, 4_500_000),
            // Lower bitrate ceiling with 4 fps gives more bits per frame for
            // crisp UI text while keeping 2–5 minute clips attachment-friendly.
            Self::Compact => (w * h / 2).clamp(250_000, 900_000),
        }
    }

    pub const fn preference(self) -> isize {
        match self {
            Self::Standard => 0,
            Self::Compact => 1,
        }
    }

    pub const fn from_preference(value: isize) -> Self {
        match value {
            1 => Self::Compact,
            _ => Self::Standard,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Standard => "standard",
            Self::Compact => "compact",
        }
    }

    pub const fn menu_label(self) -> &'static str {
        match self {
            Self::Standard => "Standard (24 fps)",
            Self::Compact => "Compact (Low FPS)",
        }
    }

    pub const fn tooltip(self) -> &'static str {
        match self {
            Self::Standard => {
                "Default 24 fps H.264 recording for short everyday clips. Audio stays at full clarity."
            }
            Self::Compact => {
                "4 fps H.264 with a bitrate cap to keep 2–5 minute clips small and UI text crisp. Audio stays at full clarity."
            }
        }
    }
}

/// Recording settings snapshotted when a capture begins.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RecordingOptions {
    pub limit: Duration,
    pub quality: RecordingQuality,
}

impl Default for RecordingOptions {
    fn default() -> Self {
        Self {
            limit: DEFAULT_LIMIT,
            quality: RecordingQuality::Standard,
        }
    }
}

/// Format seconds as `m:ss` (e.g. `0:05`, `0:30`, `2:00`, `5:00`).
pub fn format_clock(seconds: u64) -> String {
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

/// Format the live recording status line for the menu bar and tooltip.
pub fn format_recording_status(
    source: &str,
    elapsed_seconds: u64,
    limit: Duration,
    audio_label: &str,
) -> String {
    let limit_seconds = limit.as_secs();
    let elapsed = format_clock(elapsed_seconds.min(limit_seconds));
    let total = format_clock(limit_seconds);
    format!("Recording {source} · {elapsed} / {total} · {audio_label} · Esc to discard")
}

/// Format the limit-reached banner message for any active recording limit.
pub fn format_limit_reached(limit: Duration) -> String {
    let secs = limit.as_secs();
    let label = if secs >= 60 && secs.is_multiple_of(60) {
        format!("{}-minute", secs / 60)
    } else {
        format!("{secs}-second")
    };
    format!("{label} limit reached · Release to finish or Esc to discard")
}

pub struct Clip {
    pub(crate) dir: tempfile::TempDir,
    pub duration: Duration,
    pub bytes: u64,
    pub audio: AudioReport,
}

impl Clip {
    pub fn path(&self) -> PathBuf {
        files::attachment_path(&self.dir, "mp4")
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    Still,
    Record,
    Stop,
    Cancel,
}

fn dimensions(w: usize, h: usize) -> (usize, usize) {
    let scale = (1920. / w as f64).min(1200. / h as f64).min(1.);
    let even = |n: usize| ((n as f64 * scale / 2.).round() as usize * 2).max(2);
    (even(w), even(h))
}

// SAFETY: Only the receiving worker accesses these newly created filter and
// configuration objects after the shareable-content callback transfers them.
struct Settings(WindowConfig);
unsafe impl Send for Settings {}

// SAFETY: Retained screen and audio samples are read-only. The callback never
// accesses the sample again after passing ownership to the encoder worker.
struct Frame(CFRetained<CMSampleBuffer>);
unsafe impl Send for Frame {}

struct Sink {
    frames: SyncSender<Frame>,
    audio: SyncSender<Packet>,
    failed: AtomicBool,
}

define_class!(
    // SAFETY: The delegate shares only a bounded channel and an atomic flag.
    #[unsafe(super = NSObject)]
    #[ivars = Sink]
    struct Output;

    unsafe impl NSObjectProtocol for Output {}
    unsafe impl SCStreamDelegate for Output {
        #[unsafe(method(stream:didStopWithError:))]
        fn stopped(&self, _: &SCStream, _: &NSError) {
            self.ivars().failed.store(true, Ordering::Release);
        }
    }
    unsafe impl AVCaptureAudioDataOutputSampleBufferDelegate for Output {
        #[unsafe(method(captureOutput:didOutputSampleBuffer:fromConnection:))]
        fn microphone(
            &self,
            _: &AVCaptureOutput,
            buffer: &CMSampleBuffer,
            _: &AVCaptureConnection,
        ) {
            self.audio(buffer, Source::Mic);
        }
    }
    unsafe impl SCStreamOutput for Output {
        #[unsafe(method(stream:didOutputSampleBuffer:ofType:))]
        fn sample(&self, _: &SCStream, buffer: &CMSampleBuffer, kind: SCStreamOutputType) {
            if kind == SCStreamOutputType::Screen
                && let Some(frame) = complete_frame(buffer)
            {
                // Drop late frames instead of starving the WindowServer surface pool.
                let _ = self.ivars().frames.try_send(frame);
            } else if kind == SCStreamOutputType::Audio {
                self.audio(buffer, Source::App);
            }
        }
    }
);

impl Output {
    fn audio(&self, buffer: &CMSampleBuffer, source: Source) {
        // SAFETY: Hold a valid audio sample until the worker copies its PCM.
        unsafe {
            if buffer.is_valid() && buffer.data_is_ready() {
                let frame = Frame(CFRetained::retain(NonNull::from(buffer)));
                let _ = self.ivars().audio.try_send(Packet(source, frame));
            }
        }
    }
}

fn complete_frame(buffer: &CMSampleBuffer) -> Option<Frame> {
    // SAFETY: ScreenCaptureKit supplies one CFDictionary of frame properties
    // per screen sample. The array bridges to NSArray and stays alive here.
    unsafe {
        if !buffer.is_valid() || !buffer.data_is_ready() {
            return None;
        }
        let attachments = buffer.sample_attachments_array(false)?;
        let array = &*std::ptr::from_ref(&*attachments)
            .cast::<NSArray<NSDictionary<NSString, AnyObject>>>();
        let status = array
            .firstObject()?
            .objectForKey(SCStreamFrameInfoStatus)?
            .downcast::<NSNumber>()
            .ok()?;
        if status.as_isize() != SCFrameStatus::Complete.0 || buffer.image_buffer().is_none() {
            return None;
        }
        Some(Frame(CFRetained::retain(NonNull::from(buffer))))
    }
}

struct Stream {
    stream: Retained<SCStream>,
    output: Retained<Output>,
    frames: Receiver<Frame>,
    audio: Receiver<Packet>,
}

impl Stream {
    fn start(
        (filter, config): WindowConfig,
        w: usize,
        h: usize,
        app_audio: bool,
        fps: i32,
    ) -> Result<Self> {
        let (packets, audio) = mpsc::sync_channel(128);
        let (send, frames) = mpsc::sync_channel(2);
        let sink = Output::alloc().set_ivars(Sink {
            frames: send,
            audio: packets,
            failed: AtomicBool::new(false),
        });
        let queue = DispatchQueue::new("dev.wcygan.AppShots.frames", None);
        // SAFETY: Retain both delegates until capture stops. The serial queue
        // only forwards samples. The stream retains the queue and settings.
        unsafe {
            let output: Retained<Output> = msg_send![super(sink), init];
            config.setWidth(w);
            config.setHeight(h);
            config.setQueueDepth(5);
            config.setShowsCursor(true);
            config.setCapturesAudio(app_audio);
            if app_audio {
                config.setSampleRate(audio::RATE as isize);
                config.setChannelCount(1);
            }
            config.setScalesToFit(true);
            config.setMinimumFrameInterval(CMTime::new(1, fps));
            config.setPixelFormat(u32::from_be_bytes(*b"420v"));
            let stream = SCStream::initWithFilter_configuration_delegate(
                SCStream::alloc(),
                &filter,
                &config,
                Some(ProtocolObject::from_ref(&*output)),
            );
            stream
                .addStreamOutput_type_sampleHandlerQueue_error(
                    ProtocolObject::from_ref(&*output),
                    SCStreamOutputType::Screen,
                    Some(&queue),
                )
                .map_err(|_| START)?;
            if app_audio {
                stream
                    .addStreamOutput_type_sampleHandlerQueue_error(
                        ProtocolObject::from_ref(&*output),
                        SCStreamOutputType::Audio,
                        Some(&queue),
                    )
                    .map_err(|_| START)?;
            }
            let (tx, rx) = mpsc::channel();
            let callback = RcBlock::new(move |error: *mut NSError| {
                let _ = tx.send(error.is_null());
            });
            let active = Self {
                stream,
                output,
                frames,
                audio,
            };
            active
                .stream
                .startCaptureWithCompletionHandler(Some(&callback));
            if rx.recv_timeout(Duration::from_secs(3)) != Ok(true) {
                return Err(START);
            }
            Ok(active)
        }
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        // SAFETY: All exit paths stop this one stream. Further callbacks
        // can only drop frames into a disconnected channel.
        unsafe { self.stream.stopCaptureWithCompletionHandler(None) }
    }
}

struct Encoder {
    writer: Retained<AVAssetWriter>,
    input: Retained<AVAssetWriterInput>,
    audio: Option<Audio>,
    fps: i32,
}

impl Drop for Encoder {
    fn drop(&mut self) {
        // SAFETY: A cancelled or failed recording must release its partial
        // output before the private directory goes away.
        unsafe {
            if self.writer.status() == AVAssetWriterStatus::Writing {
                self.writer.cancelWriting();
            }
        }
    }
}

impl Encoder {
    fn new(
        path: &Path,
        w: usize,
        h: usize,
        with_audio: bool,
        quality: RecordingQuality,
    ) -> Result<Self> {
        let url = NSURL::fileURLWithPath(&NSString::from_str(path.to_str().ok_or(ENCODE)?));
        // SAFETY: Public AVFoundation keys on macOS 14.4+. Check compatibility
        // before adding the real-time inputs to a fresh MP4 writer.
        unsafe {
            let writer = AVAssetWriter::assetWriterWithURL_fileType_error(
                &url,
                AVFileTypeMPEG4.ok_or(ENCODE)?,
            )
            .map_err(|_| ENCODE)?;
            let fps = quality.fps();
            let bitrate = quality.bitrate(w, h);
            // ScreenCaptureKit can pause for seconds between updates.
            // Keep decode and presentation order aligned across those gaps.
            let compression = NSDictionary::from_slices(
                &[
                    AVVideoAverageBitRateKey.ok_or(ENCODE)?,
                    AVVideoMaxKeyFrameIntervalKey.ok_or(ENCODE)?,
                    AVVideoExpectedSourceFrameRateKey.ok_or(ENCODE)?,
                    AVVideoAllowFrameReorderingKey.ok_or(ENCODE)?,
                ],
                &[
                    &*NSNumber::new_usize(bitrate),
                    &*NSNumber::new_i32(quality.keyframe_interval()),
                    &*NSNumber::new_i32(fps),
                    &*NSNumber::new_bool(false),
                ],
            );
            let settings = NSDictionary::<NSString, AnyObject>::from_slices(
                &[
                    AVVideoCodecKey.ok_or(ENCODE)?,
                    AVVideoWidthKey.ok_or(ENCODE)?,
                    AVVideoHeightKey.ok_or(ENCODE)?,
                    AVVideoCompressionPropertiesKey.ok_or(ENCODE)?,
                ],
                &[
                    AVVideoCodecTypeH264.ok_or(ENCODE)?,
                    &*NSNumber::new_usize(w),
                    &*NSNumber::new_usize(h),
                    &*compression,
                ],
            );
            let media = AVMediaTypeVideo.ok_or(ENCODE)?;
            if !writer.canApplyOutputSettings_forMediaType(Some(&settings), media) {
                return Err(ENCODE);
            }
            let input = AVAssetWriterInput::assetWriterInputWithMediaType_outputSettings(
                media,
                Some(&settings),
            );
            input.setExpectsMediaDataInRealTime(true);
            if !writer.canAddInput(&input) {
                return Err(ENCODE);
            }
            writer.addInput(&input);
            let audio = with_audio.then(|| Audio::new(&writer)).transpose()?;
            if !writer.startWriting() {
                return Err(ENCODE);
            }
            Ok(Self {
                writer,
                input,
                audio,
                fps,
            })
        }
    }

    fn finish(self, last: Frame, end: CMTime) -> Result<AudioSources> {
        // SAFETY: Copy only the timing of the last complete screen sample.
        // A sample at the session end can be marked discardable. Put the
        // repeat one frame inside playback so a seek into an idle tail
        // still has a frame to decode. Keep at least one interval between
        // samples and leave the audio timeline unchanged.
        unsafe {
            let time = last.0.presentation_time_stamp();
            let interval = CMTime::new(1, self.fps);
            if end.subtract(time).seconds() > 2.0 / f64::from(self.fps) {
                let timing = CMSampleTimingInfo {
                    presentationTimeStamp: end.subtract(interval),
                    duration: interval,
                    decodeTimeStamp: kCMTimeInvalid,
                };
                let mut ptr = std::ptr::null_mut();
                if CMSampleBuffer::create_copy_with_new_timing(
                    None,
                    &last.0,
                    1,
                    &timing,
                    NonNull::from(&mut ptr),
                ) != 0
                {
                    return Err(ENCODE);
                }
                let tail = CFRetained::from_raw(NonNull::new(ptr).ok_or(ENCODE)?);
                if !self.input.appendSampleBuffer(&tail) {
                    return Err(ENCODE);
                }
            }
            self.writer.endSessionAtSourceTime(end);
            self.input.markAsFinished();
            let received = self
                .audio
                .as_ref()
                .map_or(AudioSources::NONE, Audio::finish);
            let (tx, rx) = mpsc::channel();
            let done = RcBlock::new(move || {
                let _ = tx.send(());
            });
            self.writer.finishWritingWithCompletionHandler(&done);
            rx.recv_timeout(Duration::from_secs(8))
                .map_err(|_| ENCODE)?;
            if self.writer.status() != AVAssetWriterStatus::Completed {
                return Err(ENCODE);
            }
            Ok(received)
        }
    }
}

fn check_start(commands: &Receiver<Command>) -> Result<()> {
    match commands.try_recv() {
        Ok(Command::Stop) => Err(SHORT),
        Ok(Command::Cancel) | Err(mpsc::TryRecvError::Disconnected) => Err(CANCELLED),
        _ => Ok(()),
    }
}

pub fn record(
    target: Target,
    commands: &Receiver<Command>,
    requested: AudioSources,
    options: RecordingOptions,
) -> Result<Clip> {
    record_inner(
        target,
        commands,
        requested,
        RecordingOptions {
            limit: options.limit.min(MAX_LIMIT),
            quality: options.quality,
        },
        None,
    )
}

/// Signal readiness only after the first frame was accepted by the encoder.
pub fn record_silent(
    target: Target,
    commands: &Receiver<Command>,
    options: RecordingOptions,
    ready: mpsc::Sender<()>,
) -> Result<Clip> {
    record_inner(
        target,
        commands,
        AudioSources::NONE,
        RecordingOptions {
            limit: options.limit.min(MAX_LIMIT),
            quality: options.quality,
        },
        Some(ready),
    )
}

fn record_inner(
    target: Target,
    commands: &Receiver<Command>,
    requested: AudioSources,
    options: RecordingOptions,
    mut ready: Option<mpsc::Sender<()>>,
) -> Result<Clip> {
    let limit = options.limit;
    let quality = options.quality;
    let (tx, rx) = mpsc::channel();
    target.with_window(move |result| {
        let _ = tx.send(result.map(Settings));
    });
    let Settings(settings) = rx
        .recv_timeout(Duration::from_secs(3))
        .map_err(|_| START)??;
    // SAFETY: The target supplied a private configuration with native pixel size.
    let (w, h) = unsafe { dimensions(settings.1.width(), settings.1.height()) };
    let dir = files::private_dir()?;
    let path = files::attachment_path(&dir, "mp4");
    check_start(commands)?;
    let stream = Stream::start(settings, w, h, requested.app, quality.fps())?;
    let start = Instant::now();
    check_start(commands)?;
    // Open only the requested device, after validating the pinned window.
    let microphone = requested
        .mic
        .then(|| Microphone::start(&stream.output))
        .flatten();
    let mic_clock = microphone.as_ref().and_then(Microphone::clock);
    let mut encoder = Encoder::new(&path, w, h, requested.app || mic_clock.is_some(), quality)?;
    let mut last = None;
    let mut first = None;
    // SAFETY: ScreenCaptureKit timestamps use the monotonic host clock.
    let clock = unsafe { CMClock::host_time_clock() };
    let elapsed = |first| unsafe {
        clock
            .time()
            .subtract(first)
            .seconds()
            .clamp(0., limit.as_secs_f64())
    };

    loop {
        match commands.try_recv() {
            Ok(Command::Cancel) | Err(mpsc::TryRecvError::Disconnected) => return Err(CANCELLED),
            Ok(Command::Stop) => break,
            _ => {}
        }
        if stream.output.ivars().failed.load(Ordering::Acquire) {
            return Err(LOST);
        }
        if start.elapsed() >= limit {
            break;
        }
        if let (Some(first), Some(audio)) = (first, &mut encoder.audio) {
            audio.receive(first, &stream.audio, mic_clock.as_deref());
            audio.write(first, elapsed(first), false)?;
        }
        if let Ok(frame) = stream.frames.recv_timeout(Duration::from_millis(10)) {
            // SAFETY: The writer has started. Only this worker appends samples
            // in serial presentation order, respecting encoder backpressure.
            unsafe {
                if encoder.writer.status() == AVAssetWriterStatus::Failed {
                    return Err(ENCODE);
                }
                if !encoder.input.isReadyForMoreMediaData() {
                    continue;
                }
                let time = frame.0.presentation_time_stamp();
                if !time.seconds().is_finite() {
                    return Err(ENCODE);
                }
                first.get_or_insert_with(|| {
                    encoder.writer.startSessionAtSourceTime(time);
                    time
                });
                if !encoder.input.appendSampleBuffer(&frame.0) {
                    return Err(ENCODE);
                }
                if let Some(sender) = ready.take() {
                    sender.send(()).map_err(|_| CANCELLED)?;
                }
                last = Some(frame);
            }
        } else if last.is_none() && start.elapsed() > Duration::from_secs(2) {
            return Err(START);
        }
    }
    let first = first.ok_or(SHORT)?;
    let duration = Duration::from_secs_f64(elapsed(first).max(0.1));
    if let Some(audio) = &mut encoder.audio {
        audio.receive(first, &stream.audio, mic_clock.as_deref());
    }
    drop(microphone);
    drop(stream);
    if let Some(audio) = &mut encoder.audio {
        audio.write(first, duration.as_secs_f64(), true)?;
    }
    // SAFETY: Use the first sample's media clock, independent of wall time.
    let end = unsafe { first.add(CMTime::with_seconds(duration.as_secs_f64(), audio::RATE)) };
    let received = encoder.finish(last.ok_or(START)?, end)?;
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).map_err(|_| ENCODE)?;
    let bytes = fs::metadata(&path).map_err(|_| ENCODE)?.len();
    if bytes == 0 {
        return Err(ENCODE);
    }
    Ok(Clip {
        dir,
        duration,
        bytes,
        audio: AudioReport {
            requested,
            received,
        },
    })
}

#[test]
fn encoder_fits_even_dimensions_without_stretching() {
    assert_eq!(dimensions(2000, 1253), (1916, 1200));
    assert_eq!(dimensions(3840, 2160), (1920, 1080));
    assert_eq!(dimensions(900, 1800), (600, 1200));
    assert_eq!(dimensions(800, 600), (800, 600));
}

#[test]
fn recording_limit_presets_round_trip_and_default_safely() {
    assert_eq!(RecordingLimit::default(), RecordingLimit::Seconds30);
    assert_eq!(RecordingLimit::default().duration(), DEFAULT_LIMIT);
    for (preset, secs, label) in [
        (RecordingLimit::Seconds30, 30, "30s"),
        (RecordingLimit::Minutes1, 60, "1m"),
        (RecordingLimit::Minutes2, 120, "2m"),
        (RecordingLimit::Minutes3, 180, "3m"),
        (RecordingLimit::Minutes5, 300, "5m"),
    ] {
        assert_eq!(preset.seconds(), secs);
        assert_eq!(preset.duration(), Duration::from_secs(secs));
        assert_eq!(preset.menu_label(), label);
        assert_eq!(RecordingLimit::from_preference(preset.preference()), preset);
    }
    for invalid in [isize::MIN, -30, 0, 15, 45, 90, 600, isize::MAX] {
        assert_eq!(
            RecordingLimit::from_preference(invalid),
            RecordingLimit::Seconds30
        );
    }
}

#[test]
fn recording_quality_presets_and_bitrates_behave_as_expected() {
    assert_eq!(RecordingQuality::default(), RecordingQuality::Standard);
    assert_eq!(RecordingOptions::default().limit, DEFAULT_LIMIT);
    assert_eq!(
        RecordingOptions::default().quality,
        RecordingQuality::Standard
    );
    for preset in RecordingQuality::ALL {
        assert_eq!(
            RecordingQuality::from_preference(preset.preference()),
            preset
        );
    }
    for invalid in [isize::MIN, -1, 2, 99, isize::MAX] {
        assert_eq!(
            RecordingQuality::from_preference(invalid),
            RecordingQuality::Standard
        );
    }
    // Standard preserves the original 24 fps / 0.5–4.5 Mbps behavior.
    assert_eq!(RecordingQuality::Standard.fps(), 24);
    assert_eq!(RecordingQuality::Standard.keyframe_interval(), 48);
    assert_eq!(RecordingQuality::Standard.bitrate(400, 300), 500_000);
    assert_eq!(RecordingQuality::Standard.bitrate(1920, 1200), 4_500_000);

    // Compact reduces frame rate and bitrate ceiling while staying above floor.
    assert_eq!(RecordingQuality::Compact.fps(), 4);
    assert_eq!(RecordingQuality::Compact.keyframe_interval(), 16);
    assert_eq!(RecordingQuality::Compact.bitrate(400, 300), 250_000);
    assert_eq!(RecordingQuality::Compact.bitrate(1920, 1080), 900_000);
    assert!(
        RecordingQuality::Compact.bitrate(1920, 1080)
            < RecordingQuality::Standard.bitrate(1920, 1080)
    );
}

#[test]
fn duration_clock_status_and_limit_banner_format_dynamically() {
    assert_eq!(format_clock(0), "0:00");
    assert_eq!(format_clock(5), "0:05");
    assert_eq!(format_clock(30), "0:30");
    assert_eq!(format_clock(60), "1:00");
    assert_eq!(format_clock(125), "2:05");
    assert_eq!(format_clock(300), "5:00");

    assert_eq!(
        format_recording_status("TextEdit", 5, Duration::from_secs(30), "Mic"),
        "Recording TextEdit · 0:05 / 0:30 · Mic · Esc to discard"
    );
    assert_eq!(
        format_recording_status("Safari", 65, Duration::from_secs(180), "App + Mic"),
        "Recording Safari · 1:05 / 3:00 · App + Mic · Esc to discard"
    );
    // Elapsed display never exceeds the active limit.
    assert_eq!(
        format_recording_status("Safari", 305, Duration::from_secs(300), "Silent"),
        "Recording Safari · 5:00 / 5:00 · Silent · Esc to discard"
    );

    assert_eq!(
        format_limit_reached(Duration::from_secs(30)),
        "30-second limit reached · Release to finish or Esc to discard"
    );
    assert_eq!(
        format_limit_reached(Duration::from_secs(60)),
        "1-minute limit reached · Release to finish or Esc to discard"
    );
    assert_eq!(
        format_limit_reached(Duration::from_secs(120)),
        "2-minute limit reached · Release to finish or Esc to discard"
    );
    assert_eq!(
        format_limit_reached(Duration::from_secs(300)),
        "5-minute limit reached · Release to finish or Esc to discard"
    );
}
