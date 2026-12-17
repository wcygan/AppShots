use super::*;
use appshots::{
    context::{Media, Shot},
    files::Files,
    indicator, video,
};
use objc2::rc::autoreleasepool;
use objc2_foundation::{NSDate, NSRunLoop};
use std::{
    io::ErrorKind,
    os::unix::net::UnixListener,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread::{self, JoinHandle},
    time::Instant,
};

static STOP: AtomicBool = AtomicBool::new(false);

struct Session {
    app: Retained<NSRunningApplication>,
    window: u32,
    image_only: bool,
    allow_video: bool,
    expires: Instant,
    files: Vec<Files>,
    recording: Option<Movie>,
    next_id: u64,
}

struct Movie {
    id: u64,
    control: mpsc::Sender<video::Command>,
    worker: JoinHandle<Result<Shot>>,
    outline: Option<indicator::Indicator>,
}

impl Movie {
    fn finish(self, action: video::Command) -> Result<Shot> {
        // A recording at its time limit is already finalized and still collectible.
        let _ = self.control.send(action);
        self.worker.join().map_err(|_| "recording_failed")?
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.revoke();
    }
}

impl Session {
    fn revoke(&mut self) {
        self.files.clear();
        if let Some(movie) = self.recording.take() {
            let _ = movie.finish(video::Command::Cancel);
        }
    }

    fn source(&self) -> Result<Source> {
        if STOP.load(Ordering::Relaxed) || Instant::now() >= self.expires {
            return Err("session_closed");
        }
        if self.app.isTerminated() {
            return Err("app_unavailable");
        }
        let source = Source::for_app(&self.app).ok_or("window_unavailable")?;
        if !source.documents().any(|w| w.id() == self.window) {
            return Err("window_unavailable");
        }
        Ok(source)
    }

    fn save(&mut self, shot: Shot) -> Result<Value> {
        let text = shot.markdown.as_deref().ok();
        let (files, duration) = match shot.media {
            Media::Still(image) => (Files::still(&image, text)?, None),
            Media::Video(clip) => {
                let duration = clip.duration.as_secs_f64();
                (Files::video(clip, text)?, Some(duration))
            }
        };
        self.source()?;
        let reply = json!({
            "window": self.window,
            "media": files.media,
            "markdown": files.markdown,
            "omission": shot.markdown.err().map(|reason| reason.message()),
            "duration_seconds": duration,
            "untrusted": true,
        });
        self.files.push(files);
        Ok(reply)
    }

    fn start(
        &mut self,
        mtm: MainThreadMarker,
        seconds: u16,
        quality: video::RecordingQuality,
    ) -> Result<Value> {
        if !self.allow_video {
            return Err("video_not_allowed");
        }
        if !(1..=video::MAX_LIMIT_SECONDS).contains(&seconds) {
            return Err("invalid_duration");
        }
        if self.recording.is_some() {
            return Err("recording_pending");
        }
        let prepared = self
            .source()?
            .prepare_window(self.window, self.image_only)?;
        let limit = Duration::from_secs(seconds.into());
        if self.expires.saturating_duration_since(Instant::now()) <= limit {
            return Err("insufficient_session_time");
        }
        let outline = indicator::Indicator::new(mtm);
        outline.update(Some(&prepared.target));
        let (control, commands) = mpsc::channel();
        let (ready, first) = mpsc::channel();
        let options = video::RecordingOptions { limit, quality };
        let worker = thread::spawn(move || {
            autoreleasepool(|_| {
                let clip =
                    video::record_silent(prepared.target.clone(), &commands, options, ready)?;
                Ok(prepared.finish(Media::Video(clip)))
            })
        });
        self.next_id += 1;
        let id = self.next_id;
        let movie = Movie {
            id,
            control,
            worker,
            outline: Some(outline),
        };
        if first.recv_timeout(Duration::from_secs(9)).is_err() {
            let _ = movie.finish(video::Command::Cancel);
            return Err("recording_failed");
        }
        self.recording = Some(movie);
        self.source()?;
        Ok(json!({
            "id": id,
            "ready": true,
            "max_seconds": seconds,
            "quality": quality.as_str(),
            "audio": false
        }))
    }

    fn take(&mut self, id: u64) -> Result<Movie> {
        self.recording
            .take_if(|movie| movie.id == id)
            .ok_or("unknown_recording")
    }

    fn handle(&mut self, mtm: MainThreadMarker, request: Request) -> Result<Value> {
        match request {
            Request::Snapshot { image_only } => {
                let prepared = self
                    .source()?
                    .prepare_window(self.window, image_only || self.image_only)?;
                let image = prepared
                    .target
                    .clone()
                    .capture()
                    .recv_timeout(Duration::from_secs(8))
                    .map_err(|err| match err {
                        mpsc::RecvTimeoutError::Timeout => "capture_timeout",
                        mpsc::RecvTimeoutError::Disconnected => "capture_interrupted",
                    })?
                    .map_err(|_| "capture_failed")?;
                self.save(prepared.finish(Media::Still(image)))
            }
            Request::Record(Recording::Start { seconds, quality }) => {
                self.start(mtm, seconds, quality.into())
            }
            Request::Record(Recording::Stop { id }) => {
                let shot = self
                    .take(id)?
                    .finish(video::Command::Stop)
                    .map_err(|_| "recording_failed")?;
                self.save(shot)
            }
            Request::Record(Recording::Discard { id }) => {
                let _ = self.take(id)?.finish(video::Command::Cancel);
                Ok(json!({"discarded":true}))
            }
            Request::Close => {
                STOP.store(true, Ordering::Relaxed);
                self.revoke();
                Ok(json!({"closed":true}))
            }
        }
    }
}

fn receive(stream: &mut UnixStream) -> Result<Request> {
    let timeout = Some(Duration::from_millis(500));
    stream.set_read_timeout(timeout).map_err(|_| "session_io")?;
    stream
        .set_write_timeout(timeout)
        .map_err(|_| "session_io")?;
    let mut bytes = Vec::new();
    stream
        .take(513)
        .read_to_end(&mut bytes)
        .map_err(|_| "invalid_request")?;
    if bytes.len() > 512 {
        return Err("invalid_request");
    }
    serde_json::from_slice(&bytes).map_err(|_| "invalid_request")
}

pub(super) fn serve(
    mtm: MainThreadMarker,
    app: Retained<NSRunningApplication>,
    window: Option<u32>,
    image_only: bool,
    allow_video: bool,
    ttl: Duration,
) -> Result<Value> {
    let source = Source::for_app(&app).ok_or("window_unavailable")?;
    let mut candidates = source
        .documents()
        .filter(|w| window.is_none_or(|id| w.id() == id));
    let window = candidates.next().ok_or("window_unavailable")?.id();
    if candidates.next().is_some() {
        return Err("ambiguous_window_use_id");
    }
    ctrlc::set_handler(|| STOP.store(true, Ordering::Relaxed)).map_err(|_| "interrupt_handler")?;
    // macOS socket paths have a small fixed limit. An owner-only directory
    // under /private/tmp keeps paths short and matches Seatbelt's canonical path.
    let dir = tempfile::Builder::new()
        .prefix("appshots-")
        .rand_bytes(24)
        .permissions(std::os::unix::fs::PermissionsExt::from_mode(0o700))
        .tempdir_in("/private/tmp")
        .map_err(|_| "session_directory")?;
    let path = dir.path().join("control");
    let listener = UnixListener::bind(&path).map_err(|_| "session_socket")?;
    listener
        .set_nonblocking(true)
        .map_err(|_| "session_socket")?;
    let mut session = Session {
        app,
        window,
        image_only,
        allow_video,
        expires: Instant::now() + ttl,
        recording: None,
        files: vec![],
        next_id: 0,
    };
    let info = json!({
        "session": path, "pid": session.app.processIdentifier(), "window": window,
        "image_only": image_only, "allow_video": allow_video, "ttl": ttl.as_secs()
    });
    writeln!(std::io::stdout(), "{info}").map_err(|_| "session_io")?;
    let mut check = Instant::now();
    loop {
        let done = autoreleasepool(|_| -> Result<bool> {
            if STOP.load(Ordering::Relaxed) || Instant::now() >= session.expires {
                return Ok(true);
            }
            // A disappeared window ends the share even between requests.
            if Instant::now() >= check {
                let Ok(source) = session.source() else {
                    return Ok(true);
                };
                if let Some(movie) = &mut session.recording {
                    if movie.worker.is_finished() {
                        movie.outline = None;
                    } else if let Some(outline) = &movie.outline {
                        outline.update(source.documents().find(|w| w.id() == window));
                    }
                }
                check = Instant::now() + Duration::from_millis(250);
            }
            match listener.accept() {
                Ok((mut stream, _)) => {
                    let result = receive(&mut stream).and_then(|r| session.handle(mtm, r));
                    let _ = serde_json::to_writer(stream, &response(result));
                }
                Err(e) if e.kind() == ErrorKind::WouldBlock => {}
                Err(_) => return Err("session_io"),
            }
            NSRunLoop::currentRunLoop().runUntilDate(&NSDate::dateWithTimeIntervalSinceNow(0.025));
            Ok(false)
        })?;
        if done {
            break;
        }
    }
    Ok(json!({"closed":true}))
}
