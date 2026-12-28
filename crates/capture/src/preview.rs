//! A live picture of what the recording shows, for the Sources page: at the
//! recording's resolution and frame rate.
//!
//! While the replay buffer or a recording runs, the picture comes from the
//! running capture itself, so it's exactly what's being recorded. While nothing
//! runs, a [`VideoPreview`] captures just for the preview, with the same
//! settings. Frames are only made while someone [`request`]s them — the Sources
//! page, every UI frame — and only once the last one has been taken, so the
//! preview costs nothing the rest of the time and never makes frames nobody
//! sees.
//!
//! Producers overlap for a moment when one takes over from another (a stopping
//! recording still finishing as the preview capture starts), so each has a
//! generation and only the newest may publish: the picture never flips back to
//! what the old one shows. One can also start over another that keeps
//! running (all of the screen, to crop on, while clipping): once it stops, the
//! one under it is shown again.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::VideoSource;

/// Whether this platform can show a preview.
pub const AVAILABLE: bool = cfg!(any(target_os = "windows", target_os = "macos", target_os = "linux"));

/// One preview picture: RGBA on Linux; on macOS the recording's own NV12 frame on
/// the GPU (`surface`, drawn without a copy) and `rgba` empty; on Windows RGBA on the
/// GPU the same way where the view can draw it ([`share_frames_on`]), else in memory.
pub struct PreviewFrame {
    pub width: u32,
    pub height: u32,
    /// The size being recorded: the picture's own, except on Linux and
    /// Windows past 1440p (a 4K recording's is shrunk to 1440p).
    pub recorded: (u32, u32),
    pub rgba: Vec<u8>,
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    pub surface: Option<crate::decode::Surface>,
    /// Increases with every new frame, to notice changes cheaply.
    pub seq: u64,
    /// No app is being shown: none of the recorded apps is open, or you've
    /// tabbed out — the picture (and the recording) is the away screen.
    pub waiting: bool,
    /// When recording games and apps: the one being recorded (its executable).
    pub app: Option<String>,
}

/// The newest frame, and the producers running, oldest first: only the
/// newest one's frames are shown.
static SHOWN: Mutex<Shown> = Mutex::new(Shown { frame: None, producers: Vec::new() });
static SEQ: AtomicU64 = AtomicU64::new(0);
pub type Wake = Arc<dyn Fn() + Send + Sync>;
static REQUESTED: Mutex<Request> = Mutex::new(Request { at: None, wake: None, last_wake: None });
static WAKE_ENABLED: AtomicBool = AtomicBool::new(false);
/// The newest frame has been taken by the UI: time for another.
static TAKEN: AtomicBool = AtomicBool::new(true);
/// The last generation handed out.
static GENERATION: AtomicU64 = AtomicU64::new(0);

/// The graphics card (its LUID) the view can draw shared frames on, 0 for none.
#[cfg(target_os = "windows")]
static SHARE_ON: AtomicU64 = AtomicU64::new(0);

/// Have frames captured on this graphics card (its LUID) handed over on it, as
/// `surface`; `None`: every frame comes through memory, as `rgba`.
#[cfg(target_os = "windows")]
pub fn share_frames_on(luid: Option<u64>) {
    SHARE_ON.store(luid.unwrap_or(0), Ordering::Relaxed);
}

/// See [`share_frames_on`].
#[cfg(target_os = "windows")]
pub(crate) fn shares_frames_on(luid: u64) -> bool {
    luid != 0 && SHARE_ON.load(Ordering::Relaxed) == luid
}

struct Shown {
    frame: Option<Arc<PreviewFrame>>,
    producers: Vec<u64>,
}

struct Request {
    at: Option<Instant>,
    wake: Option<Wake>,
    last_wake: Option<Instant>,
}

/// Ask for preview frames. Call every UI frame while the preview is on screen;
/// producers stop shortly after the calls stop.
pub fn request() {
    let mut req = REQUESTED.lock().unwrap();
    req.at = Some(Instant::now());
    req.wake = None;
    WAKE_ENABLED.store(false, Ordering::Relaxed);
}

/// Ask the producer to wake the view when there is a new image.
pub fn request_with_wake(wake: &Wake) {
    let mut req = REQUESTED.lock().unwrap();
    req.at = Some(Instant::now());
    req.wake = Some(wake.clone());
    WAKE_ENABLED.store(true, Ordering::Relaxed);
}

fn wake_view(audio: bool) {
    let wake = {
        let mut req = REQUESTED.lock().unwrap();
        let now = Instant::now();
        if req.at.is_none_or(|t| now.duration_since(t) >= Duration::from_secs(1)) {
            req.wake = None;
            WAKE_ENABLED.store(false, Ordering::Relaxed);
            return;
        }
        if audio && req.last_wake.is_some_and(|t| now.duration_since(t) < Duration::from_millis(20)) {
            return;
        }
        let Some(wake) = req.wake.clone() else { return };
        req.last_wake = Some(now);
        wake
    };
    wake();
}

pub(crate) fn wake_meters() {
    if WAKE_ENABLED.load(Ordering::Relaxed) {
        wake_view(true);
    }
}

/// The newest preview frame, if there is one. Taking it lets the next one be
/// made.
pub fn latest() -> Option<Arc<PreviewFrame>> {
    TAKEN.store(true, Ordering::Release);
    SHOWN.lock().unwrap().frame.clone()
}

/// Whether to make a frame now: someone looked at the preview recently, and
/// has taken the last frame.
#[cfg_attr(not(any(target_os = "windows", target_os = "macos", target_os = "linux")), allow(dead_code))]
pub(crate) fn wants_frame() -> bool {
    TAKEN.load(Ordering::Acquire) && REQUESTED.lock().unwrap().at.is_some_and(|t| t.elapsed() < Duration::from_secs(1))
}

#[cfg_attr(not(any(target_os = "windows", target_os = "macos", target_os = "linux")), allow(dead_code))]
/// Register a new producer, which from now on is the only one whose frames are
/// shown, until it stops ([`clear`]). Returns its generation.
#[cfg_attr(not(any(target_os = "windows", target_os = "macos", target_os = "linux")), allow(dead_code))]
pub(crate) fn new_producer() -> u64 {
    let generation = GENERATION.fetch_add(1, Ordering::AcqRel) + 1;
    let mut shown = SHOWN.lock().unwrap();
    shown.producers.push(generation);
    shown.frame = None; // the old picture isn't what's captured anymore
    TAKEN.store(true, Ordering::Release);
    generation
}

/// Make `rgba` the newest frame, if `generation` is still the newest producer.
/// Returns it either way, so the producer can reuse its buffer once nobody
/// else holds it.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub(crate) fn publish(generation: u64, (width, height): (u32, u32), recorded: (u32, u32), rgba: Vec<u8>, waiting: bool, app: Option<String>) -> Arc<PreviewFrame> {
    publish_frame(generation, PreviewFrame {
        width,
        height,
        recorded,
        rgba,
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        surface: None,
        seq: 0,
        waiting,
        app,
    })
}

/// Make `frame` the newest (its `seq` is set here), if `generation` is still
/// the newest producer.
#[cfg_attr(not(any(target_os = "windows", target_os = "macos", target_os = "linux")), allow(dead_code))]
pub(crate) fn publish_frame(generation: u64, mut frame: PreviewFrame) -> Arc<PreviewFrame> {
    // Sources identifies the recorded program by its ordinary app id.
    if let Some(app) = &mut frame.app {
        let (pid, name) = crate::running::split(app);
        if pid.is_some() {
            *app = name.to_owned();
        }
    }
    frame.seq = SEQ.fetch_add(1, Ordering::Relaxed) + 1;
    let frame = Arc::new(frame);
    let mut shown = SHOWN.lock().unwrap();
    if shown.producers.last() == Some(&generation) {
        TAKEN.store(false, Ordering::Release);
        shown.frame = Some(frame.clone());
        drop(shown);
        wake_view(false);
    }
    frame
}

/// A producer stopped: forget its last frame, unless a newer one took over.
/// One that started before it and runs on is shown again (from its next
/// frame).
#[cfg_attr(not(any(target_os = "windows", target_os = "macos", target_os = "linux")), allow(dead_code))]
pub(crate) fn clear(generation: u64) {
    let mut shown = SHOWN.lock().unwrap();
    if shown.producers.last() == Some(&generation) {
        shown.frame = None;
        TAKEN.store(true, Ordering::Release);
    }
    shown.producers.retain(|g| *g != generation);
}

/// A capture made only for the preview, for while nothing records: what a
/// recording with these settings would show, at its size and frame rate.
///
/// Starting and stopping happen in the background — opening a capture takes a
/// moment — so neither ever holds up the UI. Stops when dropped.
pub struct VideoPreview {
    #[cfg(target_os = "windows")]
    inner: crate::win::PreviewCapture,
    #[cfg(target_os = "macos")]
    inner: crate::mac::preview::PreviewCapture,
    #[cfg(target_os = "linux")]
    inner: crate::linux::PreviewCapture,
}

impl VideoPreview {
    /// `size`, `fps`, `away_screen`, `webcam`, `layers` and `screen` as in
    /// [`crate::EncodeSettings`].
    #[allow(clippy::too_many_arguments)]
    pub fn start(
        source: &VideoSource,
        size: crate::VideoSize,
        fps: u32,
        away_screen: Option<std::sync::Arc<crate::StillImage>>,
        webcam: Option<crate::webcam::Webcam>,
        layers: crate::SharedLayers,
        screen: crate::SharedScreen,
    ) -> Self {
        #[cfg(target_os = "windows")]
        {
            let _ = webcam;
            Self { inner: crate::win::PreviewCapture::start(source.clone(), size, fps, away_screen, layers, screen) }
        }
        #[cfg(target_os = "macos")]
        {
            let _ = webcam;
            Self { inner: crate::mac::preview::PreviewCapture::start(source.clone(), size, fps, away_screen, layers, screen) }
        }
        #[cfg(target_os = "linux")]
        {
            let _ = webcam;
            Self { inner: crate::linux::PreviewCapture::start(source.clone(), size, fps, away_screen, layers, screen) }
        }
        #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
        {
            let _ = (source, size, fps, away_screen, webcam, layers, screen);
            Self {}
        }
    }

    /// Change what the preview shows without restarting it, if the change
    /// allows (a different list of games and apps; on Linux, anything it
    /// shows). Returns whether it did.
    pub fn update(&self, source: &VideoSource) -> bool {
        #[cfg(any(target_os = "windows", target_os = "macos", target_os = "linux"))]
        {
            self.inner.update(source)
        }
        #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
        {
            let _ = source;
            false
        }
    }

    /// Why the preview couldn't start, if it couldn't.
    pub fn error(&self) -> Option<String> {
        #[cfg(any(target_os = "windows", target_os = "macos", target_os = "linux"))]
        {
            self.inner.error()
        }
        #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
        {
            Some("the preview isn't available on this platform yet".into())
        }
    }
}
