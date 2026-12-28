//! Per-camera capture and processing threads. Capture always replaces the pending frame,
//! so a slow processor drops frames (counted) instead of adding latency.

use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use axum::body::Bytes;
use tokio::sync::watch;

use crate::apriltag::Tag;
use crate::calibration::View;
use crate::camera::{self, Device, Frame};
use crate::config::{Controls, FieldLayout, Mode};
use crate::pose::Estimate;
use crate::processor::{Processing, Processor};

/// What to capture.
#[derive(Clone, PartialEq)]
pub struct Target {
    pub device: Option<Device>,
    pub mode: Mode,
    pub controls: Controls,
}

pub struct FrameResult {
    pub camera: Arc<str>,
    pub monotonic_us: i64,
    pub jpeg: Vec<u8>,
    pub gray: Vec<u8>,
    pub width: u32,
    pub height: u32,
    pub detections: Vec<Tag>,
    /// Tags used for the estimate.
    pub used_tags: Vec<u32>,
    pub estimate: Option<Estimate>,
    pub charuco: Option<View>,
}

pub trait Sink: Send + Sync + 'static {
    fn frame(&self, result: FrameResult, layout: Option<&FieldLayout>);
}

#[derive(Default)]
pub struct Counters {
    pub captured: AtomicU64,
    pub processed: AtomicU64,
    pub dropped: AtomicU64,
}

struct Shared {
    name: Arc<str>,
    target: Mutex<Target>,
    capture_wake: Condvar,
    processing: Mutex<Arc<Processing>>,
    slot: Mutex<Option<Frame>>,
    wake: Condvar,
    stop: AtomicBool,
    counters: Counters,
    stream: watch::Sender<Option<Bytes>>,
    last_processed_us: AtomicI64,
    /// `Ok(true)` while streaming; the last capture error otherwise.
    capture: Mutex<Result<bool, String>>,
    process_error: Mutex<Option<String>>,
    /// When the latest frame needing at least `USB_WARNING` of its USB stream arrived, and its share.
    usb_heavy: Mutex<Option<(Instant, f64)>>,
}

/// Share of a camera's USB stream a frame can need before Spot warns.
const USB_WARNING: f64 = 0.9;
/// How long the warning lasts after the latest frame that needed it.
const USB_WARNING_FOR: Duration = Duration::from_secs(10);

/// A running camera. Dropping it stops its threads.
pub struct Camera(Arc<Shared>);

impl Camera {
    pub fn start(name: &str, target: Target, processing: Processing, sink: Arc<dyn Sink>) -> Self {
        let shared = Arc::new(Shared {
            name: name.into(),
            target: Mutex::new(target),
            capture_wake: Condvar::new(),
            processing: Mutex::new(Arc::new(processing)),
            slot: Mutex::new(None),
            wake: Condvar::new(),
            stop: AtomicBool::new(false),
            counters: Counters::default(),
            stream: watch::Sender::new(None),
            last_processed_us: AtomicI64::new(0),
            capture: Mutex::new(Ok(false)),
            process_error: Mutex::new(None),
            usb_heavy: Mutex::new(None),
        });
        let capture = shared.clone();
        std::thread::Builder::new()
            .name(format!("capture-{name}"))
            .spawn(move || capture_loop(&capture))
            .unwrap();
        let process = shared.clone();
        std::thread::Builder::new()
            .name(format!("process-{name}"))
            .spawn(move || process_loop(&process, &*sink))
            .unwrap();
        Camera(shared)
    }

    pub fn configure(&self, target: Target, processing: Processing) {
        *self.0.target.lock().unwrap() = target;
        *self.0.processing.lock().unwrap() = Arc::new(processing);
        self.0.capture_wake.notify_all();
    }

    pub fn counters(&self) -> &Counters {
        &self.0.counters
    }

    pub fn subscribe(&self) -> watch::Receiver<Option<Bytes>> {
        self.0.stream.subscribe()
    }

    /// Clear field overlays if capture or processing stops delivering frames.
    pub fn stale(&self, now_us: i64) -> bool {
        now_us - self.0.last_processed_us.load(Ordering::Relaxed) >= 250_000
    }

    pub fn streaming(&self) -> bool {
        matches!(*self.0.capture.lock().unwrap(), Ok(true))
    }

    /// Whether capture has let go of its device, after a change of target.
    pub fn idle(&self) -> bool {
        matches!(*self.0.capture.lock().unwrap(), Ok(false))
    }

    /// The latest capture or processing problem.
    pub fn error(&self) -> Option<String> {
        if let Err(error) = &*self.0.capture.lock().unwrap() {
            return Some(error.clone());
        }
        let error = self.0.process_error.lock().unwrap().clone();
        let heavy = *self.0.usb_heavy.lock().unwrap();
        let warning = heavy.filter(|(at, _)| at.elapsed() < USB_WARNING_FOR).map(|(_, load)| {
            format!(
                "Frames need {:.0}% of the camera's USB bandwidth, and busier scenes can corrupt them. Lower gain or exposure, or use a smaller mode",
                load * 100.0
            )
        });
        match (error, warning) {
            (Some(error), Some(warning)) => Some(format!("{error}. {warning}")),
            (error, warning) => error.or(warning),
        }
    }
}

impl Drop for Camera {
    fn drop(&mut self) {
        {
            let _slot = self.0.slot.lock().unwrap();
            self.0.stop.store(true, Ordering::Relaxed);
            self.0.wake.notify_all();
        }
        let _target = self.0.target.lock().unwrap();
        self.0.capture_wake.notify_all();
    }
}

fn wait_backoff(shared: &Shared, backoff: &mut Duration, prev: &Target) {
    let target = shared.target.lock().unwrap();
    let changed = |t: &Target| t.device != prev.device || t.mode != prev.mode;
    if shared.stop.load(Ordering::Relaxed) || changed(&target) {
        *backoff = Duration::from_millis(250);
        return;
    }
    let (target, _) = shared.capture_wake.wait_timeout(target, *backoff).unwrap();
    if changed(&target) {
        *backoff = Duration::from_millis(250);
    } else {
        *backoff = (*backoff * 2).min(Duration::from_secs(5));
    }
}

fn capture_loop(shared: &Shared) {
    let mut backoff = Duration::from_millis(250);
    while !shared.stop.load(Ordering::Relaxed) {
        let target = shared.target.lock().unwrap().clone();
        let Some(device) = &target.device else {
            backoff = Duration::from_millis(250);
            *shared.capture.lock().unwrap() = Ok(false);
            let guard = shared.target.lock().unwrap();
            if !shared.stop.load(Ordering::Relaxed) && guard.device.is_none() {
                let _ =
                    shared.capture_wake.wait_timeout(guard, Duration::from_millis(250)).unwrap();
            }
            continue;
        };
        let mut source = match camera::open(device, target.mode, &target.controls) {
            Ok(source) => source,
            Err(error) => {
                tracing::warn!(camera = %shared.name, %error, "could not open camera");
                *shared.capture.lock().unwrap() = Err(format!("{error:#}"));
                wait_backoff(shared, &mut backoff, &target);
                continue;
            }
        };
        tracing::info!(camera = %shared.name, device = device.path, mode = %target.mode, "streaming");
        let mut controls = target.controls.clone();
        let result = loop {
            if shared.stop.load(Ordering::Relaxed) {
                return;
            }
            let updated_controls = {
                let current = shared.target.lock().unwrap();
                if current.device != target.device || current.mode != target.mode {
                    break Ok(());
                }
                (current.controls != controls).then(|| {
                    controls = current.controls.clone();
                    controls.clone()
                })
            };
            if let Some(controls) = updated_controls
                && let Err(error) = source.apply(&controls)
            {
                tracing::warn!(camera = %shared.name, %error, "could not set controls");
            }
            match source.next() {
                Ok(frame) => {
                    if let Some(load) = frame.usb_load.filter(|&load| load >= USB_WARNING) {
                        let mut heavy = shared.usb_heavy.lock().unwrap();
                        if heavy.is_none_or(|(at, _)| at.elapsed() >= USB_WARNING_FOR) {
                            tracing::warn!(camera = %shared.name, load = format!("{:.0}%", load * 100.0), "frames near USB bandwidth limit");
                        }
                        *heavy = Some((Instant::now(), load));
                    }
                    backoff = Duration::from_millis(250);
                    *shared.capture.lock().unwrap() = Ok(true);
                    shared.counters.captured.fetch_add(1, Ordering::Relaxed);
                    if shared.slot.lock().unwrap().replace(frame).is_some() {
                        shared.counters.dropped.fetch_add(1, Ordering::Relaxed);
                    }
                    shared.wake.notify_one();
                }
                Err(error) => break Err(error),
            }
        };
        // Close the device before reporting idle, so nothing else touches it while it's open.
        drop(source);
        match result {
            Ok(()) => {
                backoff = Duration::from_millis(250);
                *shared.capture.lock().unwrap() = Ok(false);
            }
            Err(error) => {
                tracing::warn!(camera = %shared.name, %error, "capture stopped");
                *shared.capture.lock().unwrap() = Err(format!("{error:#}"));
                wait_backoff(shared, &mut backoff, &target);
            }
        }
    }
}

fn process_loop(shared: &Shared, sink: &dyn Sink) {
    let mut processor = Processor::default();
    let mut last_image = None;
    while !shared.stop.load(Ordering::Relaxed) {
        let frame = {
            let mut slot = shared.slot.lock().unwrap();
            loop {
                if let Some(frame) = slot.take() {
                    break frame;
                }
                if shared.stop.load(Ordering::Relaxed) {
                    return;
                }
                slot = shared.wake.wait_timeout(slot, Duration::from_millis(250)).unwrap().0;
            }
        };
        // Share the captured JPEG across viewers without queuing frames for slow clients.
        if shared.stream.receiver_count() > 0
            && last_image.is_none_or(|t: Instant| t.elapsed() >= Duration::from_millis(100))
        {
            last_image = Some(Instant::now());
            let _ = shared.stream.send(Some(Bytes::copy_from_slice(&frame.jpeg)));
        }
        let processing = shared.processing.lock().unwrap().clone();
        let result = processor.process(&frame.jpeg, &processing).map(|processed| {
            if shared.stop.load(Ordering::Relaxed) {
                return;
            }
            shared.last_processed_us.store(frame.monotonic_us, Ordering::Relaxed);
            sink.frame(
                FrameResult {
                    camera: shared.name.clone(),
                    monotonic_us: frame.monotonic_us,
                    jpeg: frame.jpeg,
                    gray: processed.gray,
                    width: processed.width,
                    height: processed.height,
                    detections: processed.detections,
                    used_tags: processed.used_tags,
                    estimate: processed.estimate,
                    charuco: processed.charuco,
                },
                processing.layout.as_deref(),
            );
        });
        shared.counters.processed.fetch_add(1, Ordering::Relaxed);
        let error = result.err().map(|e| format!("{e:#}"));
        let mut last = shared.process_error.lock().unwrap();
        if error != *last {
            if let Some(error) = &error {
                tracing::warn!(camera = %shared.name, %error, "could not process frames");
            }
            *last = error;
        }
    }
}
