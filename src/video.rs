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

pub const LIMIT: Duration = Duration::from_secs(30);
const FPS: i32 = 24;
const START: &str = "Couldn’t start window recording";
const SHORT: &str = "Recording too short · Try again";
const ENCODE: &str = "Couldn’t encode window recording";
const LOST: &str = "Recording interrupted · Clipboard unchanged";
pub const CANCELLED: &str = "Cancelled · Clipboard unchanged";
type Result<T> = std::result::Result<T, &'static str>;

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
    fn start((filter, config): WindowConfig, w: usize, h: usize, app_audio: bool) -> Result<Self> {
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
            config.setMinimumFrameInterval(CMTime::new(1, FPS));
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
    fn new(path: &Path, w: usize, h: usize, with_audio: bool) -> Result<Self> {
        let url = NSURL::fileURLWithPath(&NSString::from_str(path.to_str().ok_or(ENCODE)?));
        // SAFETY: Public AVFoundation keys on macOS 14.4+. Check compatibility
        // before adding the real-time inputs to a fresh MP4 writer.
        unsafe {
            let writer = AVAssetWriter::assetWriterWithURL_fileType_error(
                &url,
                AVFileTypeMPEG4.ok_or(ENCODE)?,
            )
            .map_err(|_| ENCODE)?;
            let bitrate = (w * h * 2).clamp(500_000, 4_500_000);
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
                    &*NSNumber::new_i32(FPS * 2),
                    &*NSNumber::new_i32(FPS),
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
            let interval = CMTime::new(1, FPS);
            if end.subtract(time).seconds() > 2.0 / f64::from(FPS) {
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
) -> Result<Clip> {
    record_inner(target, commands, requested, LIMIT, None)
}

/// Signal readiness only after the first frame was accepted by the encoder.
pub fn record_silent(
    target: Target,
    commands: &Receiver<Command>,
    limit: Duration,
    ready: mpsc::Sender<()>,
) -> Result<Clip> {
    record_inner(
        target,
        commands,
        AudioSources::NONE,
        limit.min(LIMIT),
        Some(ready),
    )
}

fn record_inner(
    target: Target,
    commands: &Receiver<Command>,
    requested: AudioSources,
    limit: Duration,
    mut ready: Option<mpsc::Sender<()>>,
) -> Result<Clip> {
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
    let stream = Stream::start(settings, w, h, requested.app)?;
    let start = Instant::now();
    check_start(commands)?;
    // Open only the requested device, after validating the pinned window.
    let microphone = requested
        .mic
        .then(|| Microphone::start(&stream.output))
        .flatten();
    let mic_clock = microphone.as_ref().and_then(Microphone::clock);
    let mut encoder = Encoder::new(&path, w, h, requested.app || mic_clock.is_some())?;
    let mut last = None;
    let mut first = None;
    // SAFETY: ScreenCaptureKit timestamps use the monotonic host clock.
    let clock = unsafe { CMClock::host_time_clock() };
    let elapsed = |first| unsafe {
        clock
            .time()
            .subtract(first)
            .seconds()
            .clamp(0., LIMIT.as_secs_f64())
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
