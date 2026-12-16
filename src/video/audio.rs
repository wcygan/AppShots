//! One 48 kHz mono AAC track. ScreenCaptureKit supplies the window owner's
//! audio. AVFoundation converts the selected microphone to the same PCM format
//! on macOS 14.4 and later. No device is opened until a recording is requested.
use super::{ENCODE, Frame, Result};
use objc2::rc::Retained;
use objc2_av_foundation::*;
use objc2_avf_audio::*;
use objc2_core_audio_types::*;
use objc2_core_foundation::CFRetained;
use objc2_core_media::*;
use objc2_foundation::{NSDictionary, NSNumber, NSString};
use std::{
    collections::VecDeque,
    ptr::{self, NonNull},
    sync::mpsc::Receiver,
};

pub(super) const RATE: i32 = 48_000;
const BLOCK: usize = 1024;
// Leave room for the devices to deliver samples in different-sized packets.
const LATENCY: usize = RATE as usize / 5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AudioSources {
    pub app: bool,
    pub mic: bool,
}

impl AudioSources {
    pub const NONE: Self = Self {
        app: false,
        mic: false,
    };
    pub const BOTH: Self = Self {
        app: true,
        mic: true,
    };

    pub fn label(self) -> &'static str {
        match (self.app, self.mic) {
            (true, true) => "App audio + microphone",
            (true, false) => "App audio",
            (false, true) => "Microphone",
            (false, false) => "Video only",
        }
    }
}

pub struct AudioReport {
    pub requested: AudioSources,
    pub received: AudioSources,
}

impl AudioReport {
    pub fn description(&self) -> String {
        let label = self.received.label();
        let missing = match (
            self.requested.app && !self.received.app,
            self.requested.mic && !self.received.mic,
        ) {
            (true, true) => "audio unavailable",
            (true, false) => "app audio unavailable",
            (false, true) => "mic unavailable",
            (false, false) => return label.into(),
        };
        format!("{label} · {missing}")
    }
}

#[derive(Clone, Copy)]
pub(super) enum Source {
    App,
    Mic,
}

pub(super) struct Packet(pub Source, pub Frame);

// A rolling mix, indexed in samples relative to the first video frame. Gaps
// stay silent. Late packets can never slide forward or replay old speech.
#[derive(Default)]
struct Mix {
    pending: VecDeque<f32>,
    written: usize,
}

impl Mix {
    fn add(&mut self, offset: i64, pcm: &[f32], gain: f32) -> bool {
        let start = offset.saturating_sub(self.written as i64);
        let skip = start.saturating_neg().max(0) as usize;
        let start = start.max(0) as usize;
        if skip >= pcm.len() || start.saturating_add(pcm.len()) > RATE as usize * 2 {
            return false;
        }
        let data = &pcm[skip..];
        self.pending
            .resize(self.pending.len().max(start + data.len()), 0.);
        for (sample, value) in self.pending.iter_mut().skip(start).zip(data) {
            if value.is_finite() {
                *sample += gain * value;
            }
        }
        true
    }

    fn take(&mut self, count: usize) -> Vec<f32> {
        self.written += count;
        (0..count)
            .map(|_| self.pending.pop_front().unwrap_or_default().clamp(-1., 1.))
            .collect()
    }
}

pub(super) struct Audio {
    input: Retained<AVAssetWriterInput>,
    format: CFRetained<CMFormatDescription>,
    mix: Mix,
    received: AudioSources,
}

impl Audio {
    pub(super) fn new(writer: &AVAssetWriter) -> Result<Self> {
        let format = pcm_format()?;
        // SAFETY: Public AVFoundation AAC settings. The MP4 writer is still
        // being configured on its sole owning worker.
        unsafe {
            let settings = NSDictionary::<NSString>::from_slices(
                &[
                    AVFormatIDKey.ok_or(ENCODE)?,
                    AVSampleRateKey.ok_or(ENCODE)?,
                    AVNumberOfChannelsKey.ok_or(ENCODE)?,
                    AVEncoderBitRateKey.ok_or(ENCODE)?,
                ],
                &[
                    &*NSNumber::new_u32(kAudioFormatMPEG4AAC),
                    &*NSNumber::new_i32(RATE),
                    &*NSNumber::new_i32(1),
                    &*NSNumber::new_i32(96_000),
                ],
            );
            let media = AVMediaTypeAudio.ok_or(ENCODE)?;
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
            Ok(Self {
                input,
                format,
                mix: Mix::default(),
                received: AudioSources::NONE,
            })
        }
    }

    pub(super) fn receive(
        &mut self,
        first: CMTime,
        packets: &Receiver<Packet>,
        mic_clock: Option<&CMClock>,
    ) {
        for Packet(source, frame) in packets.try_iter() {
            let Some(pcm) = read_pcm(&frame.0) else {
                continue;
            };
            // SAFETY: The sample is retained until the PCM copy and PTS read complete.
            let mut time = unsafe { frame.0.presentation_time_stamp() };
            let (seen, gain) = match source {
                Source::App => (
                    &mut self.received.app,
                    if mic_clock.is_some() { 0.6 } else { 1. },
                ),
                Source::Mic => {
                    let Some(clock) = mic_clock else {
                        continue;
                    };
                    // SAFETY: AVFoundation uses the device synchronization clock.
                    // Convert to the host clock to account for drift and offset.
                    time = unsafe { CMSyncConvertTime(time, clock, &CMClock::host_time_clock()) };
                    (&mut self.received.mic, 1.)
                }
            };
            // SAFETY: Both timestamps now belong to the same media clock.
            let seconds = unsafe { time.subtract(first).seconds() };
            if seconds.is_finite() {
                *seen |= self
                    .mix
                    .add((seconds * f64::from(RATE)).round() as i64, &pcm, gain);
            }
        }
    }

    pub(super) fn write(&mut self, first: CMTime, seconds: f64, finish: bool) -> Result<()> {
        let mut end = (seconds * f64::from(RATE)).round() as usize;
        if !finish {
            end = end.saturating_sub(LATENCY);
        }
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
        while self.mix.written < end {
            let count = (end - self.mix.written).min(BLOCK);
            if !finish && count < BLOCK {
                break;
            }
            // SAFETY: All samples are appended in increasing time order by this
            // worker, including a final partial packet when stopping.
            unsafe {
                if !self.input.isReadyForMoreMediaData() {
                    if !finish {
                        break;
                    }
                    if std::time::Instant::now() >= deadline {
                        return Err(ENCODE);
                    }
                    std::thread::sleep(std::time::Duration::from_millis(2));
                    continue;
                }
                let pts = first.add(CMTime::new(self.mix.written as i64, RATE));
                let samples = self.mix.take(count);
                let buffer = pcm_buffer(&self.format, &samples, pts)?;
                if !self.input.appendSampleBuffer(&buffer) {
                    return Err(ENCODE);
                }
            }
        }
        Ok(())
    }

    pub(super) fn finish(&self) -> AudioSources {
        // SAFETY: Called once, on the writer's owner, after the last append.
        unsafe { self.input.markAsFinished() };
        self.received
    }
}

fn read_pcm(buffer: &CMSampleBuffer) -> Option<Vec<f32>> {
    // SAFETY: Both outputs request mono 48 kHz float PCM. Validate the actual
    // format and cap the frame count before passing a single writable buffer.
    unsafe {
        let format = buffer.format_description()?;
        let desc = CMAudioFormatDescriptionGetStreamBasicDescription(&format).as_ref()?;
        let frames = buffer.num_samples();
        if desc.mFormatID != kAudioFormatLinearPCM
            || desc.mChannelsPerFrame != 1
            || desc.mSampleRate != f64::from(RATE)
            || desc.mBytesPerFrame != 4
            || desc.mBitsPerChannel != 32
            || desc.mFormatFlags & (kAudioFormatFlagIsFloat | kAudioFormatFlagIsBigEndian)
                != kAudioFormatFlagIsFloat
            || !(1..=RATE as isize).contains(&frames)
        {
            return None;
        }
        let mut samples = vec![0f32; frames as usize];
        let mut list = AudioBufferList {
            mNumberBuffers: 1,
            mBuffers: [AudioBuffer {
                mNumberChannels: 1,
                mDataByteSize: (frames * 4) as u32,
                mData: samples.as_mut_ptr().cast(),
            }],
        };
        (buffer.copy_pcm_data_into_audio_buffer_list(0, frames as i32, NonNull::from(&mut list))
            == 0)
            .then_some(samples)
    }
}

fn pcm_format() -> Result<CFRetained<CMFormatDescription>> {
    let mut desc = AudioStreamBasicDescription {
        mSampleRate: f64::from(RATE),
        mFormatID: kAudioFormatLinearPCM,
        mFormatFlags: kAudioFormatFlagsNativeFloatPacked,
        mBytesPerPacket: 4,
        mFramesPerPacket: 1,
        mBytesPerFrame: 4,
        mChannelsPerFrame: 1,
        mBitsPerChannel: 32,
        mReserved: 0,
    };
    let mut raw = ptr::null();
    // SAFETY: A mono PCM description has no channel layout or magic cookie.
    // Core Media copies the description and returns a +1 format object.
    unsafe {
        if CMAudioFormatDescriptionCreate(
            None,
            NonNull::from(&mut desc),
            0,
            ptr::null(),
            0,
            ptr::null(),
            None,
            NonNull::from(&mut raw),
        ) != 0
        {
            return Err(ENCODE);
        }
        Ok(CFRetained::from_raw(
            NonNull::new(raw.cast_mut()).ok_or(ENCODE)?,
        ))
    }
}

fn pcm_buffer(
    format: &CMFormatDescription,
    pcm: &[f32],
    pts: CMTime,
) -> Result<CFRetained<CMSampleBuffer>> {
    let bytes = std::mem::size_of_val(pcm);
    let mut raw = ptr::null_mut();
    // SAFETY: Core Media owns the allocation and receives a copy of exactly
    // 'bytes' bytes. Each +1 result is adopted before any subsequent failure.
    unsafe {
        if CMBlockBuffer::create_with_memory_block(
            None,
            ptr::null_mut(),
            bytes,
            None,
            ptr::null(),
            0,
            bytes,
            0,
            NonNull::from(&mut raw),
        ) != 0
        {
            return Err(ENCODE);
        }
        let block = CFRetained::from_raw(NonNull::new(raw).ok_or(ENCODE)?);
        if CMBlockBuffer::replace_data_bytes(NonNull::from(pcm).cast(), &block, 0, bytes) != 0 {
            return Err(ENCODE);
        }
        let timing = CMSampleTimingInfo {
            presentationTimeStamp: pts,
            duration: CMTime::new(1, RATE),
            decodeTimeStamp: kCMTimeInvalid,
        };
        let mut sample = ptr::null_mut();
        if CMSampleBuffer::create_ready(
            None,
            Some(&block),
            Some(format),
            pcm.len() as isize,
            1,
            &timing,
            1,
            &size_of::<f32>(),
            NonNull::from(&mut sample),
        ) != 0
        {
            return Err(ENCODE);
        }
        Ok(CFRetained::from_raw(NonNull::new(sample).ok_or(ENCODE)?))
    }
}

#[cfg(test)]
mod tests;
