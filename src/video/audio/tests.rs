use super::*;
use block2::RcBlock;
use objc2::AnyThread;
use objc2_foundation::{NSString, NSURL};
use std::{f32::consts::TAU, sync::mpsc, time::Duration};

#[test]
fn mix_clips_overlaps_keeps_silence_and_rejects_stale_or_far_future_data() {
    let mut mix = Mix::default();
    assert!(mix.add(-1, &[0.8, -0.9, 0.25], 1.));
    assert!(mix.add(0, &[-0.5, 0.5, 1.5], 1.));
    assert_eq!(mix.take(4), [-1., 0.75, 1., 0.]);
    assert!(!mix.add(0, &[0.5], 1.));
    assert!(!mix.add(i64::MAX, &[0.5], 1.));
    assert!(mix.add(6, &[0.1, f32::NAN], 1.));
    assert_eq!(mix.take(4), [0., 0., 0.1, 0.]);
    assert!(mix.pending.is_empty());
}

#[test]
fn reports_available_sources_without_claiming_missing_narration() {
    let audio = AudioReport {
        requested: AudioSources::BOTH,
        received: AudioSources {
            app: true,
            mic: false,
        },
    };
    assert_eq!(audio.description(), "App audio · mic unavailable");
    let silent = AudioReport {
        requested: AudioSources::NONE,
        received: AudioSources::NONE,
    };
    assert_eq!(silent.description(), "Video only");
}

fn wave(hz: f32, n: usize) -> f32 {
    (TAU * hz * n as f32 / RATE as f32).sin()
}

fn amplitude(pcm: &[f32], hz: f32) -> f32 {
    let factor = TAU * hz / RATE as f32;
    let (mut s, mut c) = (0., 0.);
    for (n, value) in pcm.iter().enumerate() {
        let (sin, cos) = (factor * n as f32).sin_cos();
        s += value * sin;
        c += value * cos;
    }
    2. * s.hypot(c) / pcm.len() as f32
}

#[test]
fn decodes_both_sources_from_one_aac_track_at_their_original_offsets() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("tones.m4a");
    let url = NSURL::fileURLWithPath(&NSString::from_str(path.to_str().unwrap()));
    // SAFETY: The local file contains only two generated PCM signals. Its
    // decoded mono buffer remains alive while checking the samples.
    unsafe {
        let writer =
            AVAssetWriter::assetWriterWithURL_fileType_error(&url, AVFileTypeAppleM4A.unwrap())
                .unwrap();
        let mut audio = Audio::new(&writer).unwrap();
        let clock = CMClock::host_time_clock();
        let first = clock.time();
        let (tx, rx) = mpsc::channel();
        assert!(writer.startWriting());
        writer.startSessionAtSourceTime(first);
        // Each 10 ms app packet carries a 400 Hz tone. Narration starts at
        // 300 ms and ends at 700 ms. Deliver the second source first.
        for i in 0..100 {
            let pts = first.add(CMTime::new(i, 100));
            for (source, hz) in [(Source::Mic, 900.), (Source::App, 400.)] {
                if matches!(source, Source::Mic) && !(30..70).contains(&i) {
                    continue;
                }
                let pcm: Vec<_> = (0..480).map(|n| 0.4 * wave(hz, n)).collect();
                let sample = pcm_buffer(&audio.format, &pcm, pts).unwrap();
                tx.send(Packet(source, Frame(sample))).unwrap();
            }
            audio.receive(first, &rx, Some(&clock));
            audio.write(first, i as f64 / 100., false).unwrap();
        }
        audio.write(first, 1., true).unwrap();
        assert_eq!(audio.finish(), AudioSources::BOTH);
        let (tx, rx) = mpsc::channel();
        writer.finishWritingWithCompletionHandler(&RcBlock::new(move || {
            let _ = tx.send(());
        }));
        rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(writer.status() == AVAssetWriterStatus::Completed);

        let file = AVAudioFile::initForReading_error(AVAudioFile::alloc(), &url).unwrap();
        let format = file.processingFormat();
        assert_eq!(format.sampleRate(), RATE as f64);
        assert_eq!(format.channelCount(), 1);
        let buffer = AVAudioPCMBuffer::initWithPCMFormat_frameCapacity(
            AVAudioPCMBuffer::alloc(),
            &format,
            RATE as u32,
        )
        .unwrap();
        file.readIntoBuffer_error(&buffer).unwrap();
        assert!(buffer.frameLength() >= 46_000);
        let data = buffer.floatChannelData().as_ref().unwrap();
        let pcm = std::slice::from_raw_parts(data.as_ptr(), buffer.frameLength() as usize);
        for (start, narration) in [(4800, false), (19_200, true), (38_400, false)] {
            let segment = &pcm[start..start + 4800];
            assert!((0.20..0.28).contains(&amplitude(segment, 400.)));
            let mic = amplitude(segment, 900.);
            assert!(if narration {
                (0.35..0.45).contains(&mic)
            } else {
                mic < 0.01
            });
        }
    }
}
