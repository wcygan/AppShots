//! The default input only, with explicit consent. AVFoundation performs
//! conversion on the device side, including on macOS 14.4.
use super::{Output, audio::RATE};
use block2::RcBlock;
use dispatch2::DispatchQueue;
use objc2::{rc::Retained, runtime::ProtocolObject};
use objc2_av_foundation::*;
use objc2_avf_audio::*;
use objc2_core_audio_types::kAudioFormatLinearPCM;
use objc2_core_media::CMClock;
use objc2_foundation::{NSDictionary, NSNumber, NSString};

pub fn microphone_access() -> AVAuthorizationStatus {
    // SAFETY: This non-prompting query uses the audio media type exclusively.
    unsafe {
        AVMediaTypeAudio.map_or(AVAuthorizationStatus::Restricted, |audio| {
            AVCaptureDevice::authorizationStatusForMediaType(audio)
        })
    }
}

pub fn request_microphone() {
    // SAFETY: Called only on a microphone action. The app declares the usage
    // description. The OS copies the block and owns the authorization UI.
    unsafe {
        if let Some(audio) = AVMediaTypeAudio {
            AVCaptureDevice::requestAccessForMediaType_completionHandler(
                audio,
                &RcBlock::new(|_| {}),
            );
        }
    }
}

pub(super) struct Microphone {
    session: Retained<AVCaptureSession>,
    output: Retained<AVCaptureAudioDataOutput>,
}

impl Microphone {
    pub(super) fn start(delegate: &Output) -> Option<Self> {
        if microphone_access() != AVAuthorizationStatus::Authorized {
            return None;
        }
        // SAFETY: Session creation and teardown are serialized on the recording
        // worker. Stream owns the delegate until after the session is stopped.
        unsafe {
            let device = AVCaptureDevice::defaultDeviceWithMediaType(AVMediaTypeAudio?)?;
            let input = AVCaptureDeviceInput::deviceInputWithDevice_error(&device).ok()?;
            let session = AVCaptureSession::new();
            if !session.canAddInput(&input) {
                return None;
            }
            session.addInput(&input);
            let output = AVCaptureAudioDataOutput::new();
            if !session.canAddOutput(&output) {
                return None;
            }
            session.addOutput(&output);
            let settings = NSDictionary::<NSString>::from_slices(
                &[
                    AVFormatIDKey?,
                    AVSampleRateKey?,
                    AVNumberOfChannelsKey?,
                    AVLinearPCMBitDepthKey?,
                    AVLinearPCMIsFloatKey?,
                    AVLinearPCMIsBigEndianKey?,
                    AVLinearPCMIsNonInterleaved?,
                ],
                &[
                    &*NSNumber::new_u32(kAudioFormatLinearPCM),
                    &*NSNumber::new_i32(RATE),
                    &*NSNumber::new_i32(1),
                    &*NSNumber::new_i32(32),
                    &*NSNumber::new_bool(true),
                    &*NSNumber::new_bool(false),
                    &*NSNumber::new_bool(false),
                ],
            );
            output.setAudioSettings(Some(&settings));
            let queue = DispatchQueue::new("dev.wcygan.AppShots.microphone", None);
            output.setSampleBufferDelegate_queue(
                Some(ProtocolObject::from_ref(delegate)),
                Some(&queue),
            );
            let mic = Self { session, output };
            mic.session.startRunning();
            mic.session.isRunning().then_some(mic)
        }
    }

    pub(super) fn clock(&self) -> Option<Retained<CMClock>> {
        // SAFETY: Read only while this worker owns the running session.
        unsafe { self.session.synchronizationClock() }
    }
}

impl Drop for Microphone {
    fn drop(&mut self) {
        // SAFETY: This worker is the only owner managing the session.
        unsafe {
            self.output.setSampleBufferDelegate_queue(None, None);
            self.session.stopRunning();
        }
    }
}
