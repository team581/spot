//! Live camera feeds and rolling WPILOG recordings around robot enables.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{SyncSender, TrySendError, sync_channel};
use std::sync::{Arc, Mutex, OnceLock};

use serde::Serialize;
use serde_json::json;
use utoipa::ToSchema;

use crate::clock::monotonic_us;
use crate::config::{FieldLayout, RobotConfig};
use crate::nt::Nt;
use crate::pipeline::FrameResult;
use crate::system::SystemStatus;

mod live;
mod video;
mod window;
mod wpilog;
use wpilog::{Spool, merge};

pub use window::Fms;
use window::{Finish, Window};

const SEGMENT_US: i64 = 2_000_000;
/// Maximum rate of camera images stored per camera.
const IMAGE_FPS: f64 = 30.0;
/// Delete the oldest recordings once the disk is fuller than this percentage.
const MAX_DISK_USAGE_PERCENT: f64 = 80.0;
/// About half a second at four cameras and 120 FPS, well beyond normal disk stalls.
const QUEUE_CAPACITY: usize = 256;

struct Segment {
    index: Arc<wpilog::Index>,
    path: PathBuf,
    start_us: i64,
    end_us: i64,
}

#[derive(Default)]
struct CameraChannels {
    encoder: Option<video::Encoder>,
    segment: u64,
    last_image_monotonic_us: Option<i64>,
}

struct State {
    writer: Option<(Spool, PathBuf, i64)>,
    segments: VecDeque<Segment>,
    next_segment: u64,
    next_merge: u64,
    config: Option<(RobotConfig, Option<Arc<FieldLayout>>)>,
    fms: Fms,
    window: Window,
}

enum Work {
    Frame { result: Box<FrameResult>, time_us: Option<i64> },
    Log(Vec<u8>, i64),
    Tick,
    Shutdown,
}

pub struct Recorder {
    /// Log times are NT server time once synced, like WPILOG.
    nt: OnceLock<Arc<Nt>>,
    live: live::Feed,
    dir: PathBuf,
    buffer: PathBuf,
    state: Mutex<State>,
    work: SyncSender<Work>,
    tick_due: AtomicBool,
    stopped: AtomicBool,
    thread: Mutex<Option<std::thread::JoinHandle<()>>>,
    merges: Mutex<Vec<std::thread::JoinHandle<()>>>,
    in_flight: Arc<Mutex<HashSet<PathBuf>>>,
    dropped: AtomicU64,
}

#[derive(Serialize, ToSchema)]
pub struct Recording {
    /// File name, downloadable from `/recordings/<name>`.
    pub name: String,
    pub bytes: u64,
    /// Unix time the recording was finished, in seconds.
    pub modified: u64,
}

impl State {
    fn write(&mut self, name: &str, time: i64, data: &[u8], key: Option<bool>) {
        if let Some((writer, _, _)) = &mut self.writer
            && let Err(error) = writer.push(name, time, data, key)
        {
            let (_, path, _) = self.writer.take().unwrap();
            let _ = std::fs::remove_file(path);
            tracing::error!(%error, "could not write recording segment");
        }
    }
}

impl Recorder {
    pub fn new(state_dir: &Path) -> Arc<Self> {
        let dir = state_dir.join("recordings");
        let buffer = state_dir.join("recording-buffer");
        // Segments from a previous run have no usable index of times.
        let _ = std::fs::remove_dir_all(&buffer);
        let _ = std::fs::remove_dir_all(dir.join(".buffer"));
        if let Ok(entries) = std::fs::read_dir(&dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.ends_with(".wpilog.tmp"))
                {
                    let _ = std::fs::remove_file(path);
                }
            }
        }
        std::fs::create_dir_all(&dir).expect("recordings directory");
        std::fs::create_dir_all(&buffer).expect("recording buffer directory");
        prune(&dir);
        let (work, receiver) = sync_channel(QUEUE_CAPACITY);
        let recorder = Arc::new(Recorder {
            nt: OnceLock::new(),
            live: tokio::sync::broadcast::channel(64).0,
            dir,
            buffer,
            state: Mutex::new(State {
                writer: None,
                segments: VecDeque::new(),
                next_segment: 0,
                next_merge: 0,
                config: None,
                fms: Fms::default(),
                window: Window::default(),
            }),
            work,
            tick_due: AtomicBool::new(false),
            stopped: AtomicBool::new(false),
            thread: Mutex::new(None),
            merges: Mutex::new(Vec::new()),
            in_flight: Arc::new(Mutex::new(HashSet::new())),
            dropped: AtomicU64::new(0),
        });
        let weak = Arc::downgrade(&recorder);
        let handle = std::thread::Builder::new()
            .name("recorder".into())
            .spawn(move || {
                let mut cameras = HashMap::new();
                while let Ok(work) = receiver.recv() {
                    let Some(recorder) = weak.upgrade() else { break };
                    match work {
                        Work::Frame { result, time_us } => {
                            recorder.write_frame(&mut cameras, *result, time_us);
                        }
                        Work::Log(data, time) => {
                            recorder.state.lock().unwrap().write("/log", time, &data, None)
                        }
                        Work::Tick => recorder.run_tick(),
                        Work::Shutdown => {
                            recorder.flush_on_shutdown();
                            break;
                        }
                    }
                    if recorder.tick_due.swap(false, Ordering::AcqRel) {
                        recorder.run_tick();
                    }
                }
            })
            .unwrap();
        *recorder.thread.lock().unwrap() = Some(handle);
        recorder
    }

    /// Flushes any active enable recording and waits for background merges to finish.
    pub fn shutdown(&self) {
        self.stopped.store(true, Ordering::Release);
        let _ = self.work.send(Work::Shutdown);
        let thread = self.thread.lock().unwrap().take();
        if let Some(thread) = thread {
            let _ = thread.join();
        }
        let merges = std::mem::take(&mut *self.merges.lock().unwrap());
        for handle in merges {
            let _ = handle.join();
        }
    }

    fn flush_on_shutdown(&self) {
        let nt_now_us = self.nt.get().and_then(|nt| nt.server_time_us(monotonic_us()));
        let mut state = self.state.lock().unwrap();
        if let Some(finish) = state.window.finish_active(nt_now_us) {
            let end_us = finish.end_us;
            self.finish(&mut state, finish);
            self.close_segment(&mut state, end_us);
        } else {
            self.close_segment(&mut state, nt_now_us.unwrap_or_else(monotonic_us));
        }
    }

    pub fn set_clock(&self, nt: Arc<Nt>) {
        let _ = self.nt.set(nt);
    }

    /// NT server time when synced, otherwise local monotonic time.
    fn log_time(&self, monotonic_us: i64) -> i64 {
        self.nt.get().and_then(|nt| nt.server_time_us(monotonic_us)).unwrap_or(monotonic_us)
    }

    fn now(&self) -> i64 {
        self.log_time(monotonic_us())
    }

    pub async fn serve(&self) -> anyhow::Result<()> {
        live::serve(&self.live).await
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Records the effective config and field layout.
    pub fn set_config(&self, config: &RobotConfig, layout: Option<Arc<FieldLayout>>) {
        let mut state = self.state.lock().unwrap();
        state.config = Some((config.clone(), layout));
        self.log_latched(&mut state, self.now());
    }

    /// Logs messages that every segment must start with.
    fn log_latched(&self, state: &mut State, now_us: i64) {
        let Some((config, layout)) = &state.config else { return };
        let config = serde_json::to_vec(config).unwrap();
        let field = layout.as_ref().map(|layout| serde_json::to_vec(&layout.view()).unwrap());
        state.write("/spot/config", now_us, &config, None);
        if let Some(data) = field {
            state.write("/spot/field", now_us, &data, None);
        }
    }

    fn publish(&self, name: String, message: serde_json::Value, time: Option<i64>) {
        let data = serde_json::to_vec(&message).unwrap();
        if let Some(time) = time {
            self.state.lock().unwrap().write(&format!("/spot/cameras{name}"), time, &data, None);
        }
        let _ = self.live.send((name, data.into()));
    }

    /// Queues frame data without making the camera wait for recording I/O.
    pub fn frame(&self, result: FrameResult) {
        if self.stopped.load(Ordering::Acquire) {
            return;
        }
        let time_us = self.nt.get().and_then(|nt| nt.server_time_us(result.monotonic_us));
        if self.work.try_send(Work::Frame { result: Box::new(result), time_us }).is_err() {
            self.dropped.fetch_add(1, Ordering::Relaxed);
        }
    }

    /// Logs detections every frame and images at up to `IMAGE_FPS`.
    fn write_frame(
        &self,
        cameras: &mut HashMap<String, CameraChannels>,
        result: FrameResult,
        time_us: Option<i64>,
    ) {
        let channels = cameras.entry(result.camera.to_string()).or_default();
        let tags: Vec<_> = result
            .detections
            .iter()
            .map(|d| {
                json!({
                    "id": d.id,
                    "corners": d.corners,
                    "hamming": d.hamming,
                    "decision_margin": d.decision_margin,
                    "used": result.used_tags.contains(&d.id),
                })
            })
            .collect();
        let candidate = |c: &crate::pose::Candidate| {
            let t = c.pose.translation.vector;
            let (roll, pitch, yaw) = c.pose.rotation.euler_angles();
            json!({
                "x": t.x,
                "y": t.y,
                "z": t.z,
                "roll": roll.to_degrees(),
                "pitch": pitch.to_degrees(),
                "yaw": yaw.to_degrees(),
                "error": c.error,
            })
        };
        let estimate = result.estimate.as_ref().map(|e| {
            json!({
                "primary": candidate(&e.primary),
                "alternate": e.alternate.as_ref().map(candidate),
                "average_tag_distance": e.average_tag_distance,
                "tag_area": e.tag_area,
            })
        });
        let message = json!({ "width": result.width, "height": result.height, "tags": tags, "estimate": estimate });
        self.publish(format!("/{}/detections", result.camera), message, time_us);

        let due = channels
            .last_image_monotonic_us
            .is_none_or(|last| (result.monotonic_us - last) as f64 >= 1e6 / IMAGE_FPS * 0.9);
        if due {
            channels.last_image_monotonic_us = Some(result.monotonic_us);
            let _ = self.live.send((format!("/{}/image", result.camera), result.jpeg.into()));
            if let Some(time) = time_us {
                let segment = self.state.lock().unwrap().next_segment;
                let size = (result.width, result.height);
                if channels.encoder.as_ref().is_none_or(|e| e.size != size) {
                    channels.encoder = match video::Encoder::new(size) {
                        Ok(encoder) => Some(encoder),
                        Err(error) => {
                            tracing::error!(%error, "could not start video encoder");
                            None
                        }
                    };
                }
                if let Some(encoder) = &mut channels.encoder {
                    // Each segment must decode independently after a clock change or trim.
                    let new_segment = channels.segment != segment;
                    channels.segment = segment;
                    match encoder.encode(&result.gray, result.monotonic_us, new_segment) {
                        Ok((frame, key)) => self.state.lock().unwrap().write(
                            &format!("/Cameras/{}", result.camera),
                            time,
                            frame,
                            Some(key),
                        ),
                        Err(error) => {
                            channels.encoder = None;
                            tracing::error!(%error, "could not encode video frame");
                        }
                    }
                }
            }
        }

        if let Some(view) = &result.charuco {
            let message = json!({
                "width": result.width,
                "height": result.height,
                "ids": view.ids,
                "corners": view.corners,
            });
            self.publish(format!("/{}/charuco", result.camera), message, time_us);
        }
    }

    pub fn status<T: Serialize>(&self, status: &T) {
        self.state.lock().unwrap().write(
            "/spot/status",
            self.now(),
            &serde_json::to_vec(status).unwrap(),
            None,
        );
    }

    pub fn system(&self, system: &SystemStatus) {
        self.state.lock().unwrap().write(
            "/spot/system",
            self.now(),
            &serde_json::to_vec(system).unwrap(),
            None,
        );
    }

    /// Updates from an `/FMSInfo/<key>` value.
    pub fn set_fms(&self, key: &str, value: &rmpv::Value) {
        self.state.lock().unwrap().fms.set(key, value);
    }

    /// Schedules rotation behind the frames already queued for recording.
    pub fn tick(&self) {
        if self.stopped.load(Ordering::Acquire) {
            return;
        }
        if let Err(TrySendError::Full(_)) = self.work.try_send(Work::Tick) {
            self.tick_due.store(true, Ordering::Release);
        }
    }

    fn run_tick(&self) {
        self.rotate_if_due();
        let dropped = self.dropped.swap(0, Ordering::Relaxed);
        if dropped != 0 {
            tracing::warn!(dropped, "recording fell behind; skipped frames");
        }
    }

    /// Rotates segments and starts or finishes enable-triggered recordings.
    fn rotate_if_due(&self) {
        let synced = self.nt.get().is_some_and(|nt| nt.synced());
        let now_us = self.now();
        let mut state = self.state.lock().unwrap();
        let state = &mut *state;
        let recording = state.config.is_some();
        let decision = state.window.tick(now_us, synced, recording, &state.fms);
        if let Some(restart) = decision.restart {
            if let Some(finish) = restart.finish {
                self.finish(state, finish);
            }
            self.close_segment(state, restart.end_us);
            for segment in state.segments.drain(..) {
                let _ = std::fs::remove_file(segment.path);
            }
        }
        if !recording || !synced {
            self.close_segment(state, now_us);
        } else if state.writer.as_ref().is_none_or(|(_, _, start)| now_us - start >= SEGMENT_US) {
            self.rotate(state, now_us);
        }
        if let Some(finish) = decision.finish {
            self.finish(state, finish);
        }
        while state.segments.front().is_some_and(|s| s.end_us < decision.keep_from_us) {
            let segment = state.segments.pop_front().unwrap();
            let _ = std::fs::remove_file(segment.path);
        }
    }

    fn close_segment(&self, state: &mut State, now_us: i64) {
        if let Some((writer, path, start_us)) = state.writer.take() {
            match writer.close() {
                Ok(index) => {
                    state.segments.push_back(Segment { index, path, start_us, end_us: now_us })
                }
                Err(error) => tracing::error!(%error, "could not finish recording segment"),
            }
        }
    }

    fn rotate(&self, state: &mut State, now_us: i64) {
        self.close_segment(state, now_us);
        prune(&self.dir);
        let path = self.buffer.join(format!("{:08}.spool", state.next_segment));
        state.next_segment += 1;
        match Spool::new(&path) {
            Ok(writer) => {
                state.writer = Some((writer, path, now_us));
                self.log_latched(state, now_us);
            }
            Err(error) => tracing::error!(%error, "could not start recording segment"),
        }
    }

    fn reserve_output(&self, name: &str) -> PathBuf {
        let mut in_flight = self.in_flight.lock().unwrap();
        let mut output = self.dir.join(format!("{name}.wpilog"));
        for n in 2.. {
            if !output.exists() && !in_flight.contains(&output) {
                break;
            }
            output = self.dir.join(format!("{name}_{n}.wpilog"));
        }
        in_flight.insert(output.clone());
        output
    }

    /// Merges the segments overlapping `start_us..end_us` into a recording in the background.
    fn finish(&self, state: &mut State, Finish { start_us, end_us, name }: Finish) {
        self.close_segment(state, end_us);
        let seq = state.next_merge;
        state.next_merge += 1;
        let staging = self.buffer.join(format!("merge-{seq}-{name}"));
        let _ = std::fs::create_dir_all(&staging);
        // Hard links keep segments alive while the buffer moves on.
        let inputs: Vec<_> = state
            .segments
            .iter()
            .filter(|s| s.end_us >= start_us && s.start_us <= end_us)
            .filter_map(|s| {
                let link = staging.join(s.path.file_name()?);
                std::fs::hard_link(&s.path, &link).ok().map(|()| (link, s.index.clone()))
            })
            .collect();
        if inputs.is_empty() {
            let _ = std::fs::remove_dir_all(staging);
            return;
        }
        let output = self.reserve_output(&name);
        let dir = self.dir.clone();
        let in_flight = self.in_flight.clone();
        let handle = std::thread::spawn(move || {
            let temporary = staging.join("recording.wpilog.tmp");
            match merge(&inputs, &temporary, &output, start_us, end_us) {
                Ok(()) => tracing::info!(recording = %output.display(), "saved recording"),
                Err(error) => tracing::error!(%error, "could not save recording"),
            }
            in_flight.lock().unwrap().remove(&output);
            let _ = std::fs::remove_dir_all(staging);
            prune(&dir);
        });
        let mut merges = self.merges.lock().unwrap();
        merges.retain(|h| !h.is_finished());
        merges.push(handle);
        self.rotate(state, end_us);
    }

    pub fn recordings(&self) -> Vec<Recording> {
        let mut recordings: Vec<Recording> = std::fs::read_dir(&self.dir)
            .into_iter()
            .flatten()
            .filter_map(|entry| {
                let entry = entry.ok()?;
                let name = entry.file_name().into_string().ok()?;
                let metadata = entry.metadata().ok()?;
                (name.ends_with(".wpilog") && metadata.is_file()).then(|| Recording {
                    name,
                    bytes: metadata.len(),
                    modified: metadata
                        .modified()
                        .ok()
                        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                        .map_or(0, |d| d.as_secs()),
                })
            })
            .collect();
        recordings.sort_by_key(|r| std::cmp::Reverse(r.modified));
        recordings
    }
}

/// Deletes the oldest recordings while the disk is fuller than `MAX_DISK_USAGE_PERCENT`.
fn prune(dir: &Path) {
    let usage = || crate::system::disk_percent(dir);
    if usage().is_none_or(|u| u <= MAX_DISK_USAGE_PERCENT) {
        return;
    }
    let mut files: Vec<(std::time::SystemTime, PathBuf)> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .filter_map(|e| {
            let e = e.ok()?;
            let path = e.path();
            (path.extension()? == "wpilog").then_some(())?;
            Some((e.metadata().ok()?.modified().ok()?, path))
        })
        .collect();
    files.sort();
    for (_, path) in files {
        if usage().is_none_or(|u| u <= MAX_DISK_USAGE_PERCENT) {
            break;
        }
        tracing::info!(recording = %path.display(), "deleting old recording to free space");
        let _ = std::fs::remove_file(path);
    }
}

/// Forwards service logs to the `/log` channel.
pub struct LogLayer(pub Arc<Recorder>);

impl<S: tracing::Subscriber> tracing_subscriber::Layer<S> for LogLayer {
    fn on_event(&self, event: &tracing::Event<'_>, _: tracing_subscriber::layer::Context<'_, S>) {
        thread_local!(static LOGGING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) });
        // Logging can itself emit events; never recurse.
        if LOGGING.replace(true) {
            return;
        }
        struct Fields(String);
        impl tracing::field::Visit for Fields {
            fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
                use std::fmt::Write;
                let separator = if self.0.is_empty() { "" } else { " " };
                let _ = match field.name() {
                    "message" => write!(self.0, "{separator}{value:?}"),
                    name => write!(self.0, "{separator}{name}={value:?}"),
                };
            }
        }
        let mut fields = Fields(String::new());
        event.record(&mut fields);
        let metadata = event.metadata();
        let level = match *metadata.level() {
            tracing::Level::ERROR => 4,
            tracing::Level::WARN => 3,
            tracing::Level::INFO => 2,
            _ => 1,
        };
        // Events can originate while the recorder holds its state lock.
        let data = serde_json::to_vec(&json!({
            "level": level,
            "message": fields.0,
            "name": metadata.target(),
            "file": metadata.file(),
            "line": metadata.line(),
        }))
        .unwrap();
        let _ = self.0.work.try_send(Work::Log(data, self.0.now()));
        LOGGING.set(false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn live_images_are_throttled_while_unsynced() {
        let dir = std::env::temp_dir().join(format!("spot-img-throttle-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let recorder = Recorder::new(&dir);
        let mut cameras = HashMap::new();
        let mut live = recorder.live.subscribe();
        let frame = |monotonic_us| FrameResult {
            camera: "front".into(),
            monotonic_us,
            gray: vec![],
            jpeg: vec![0xff, 0xd8, 0xff, 0xd9],
            width: 1280,
            height: 800,
            detections: Vec::new(),
            used_tags: Vec::new(),
            estimate: None,
            charuco: None,
        };

        for time in [0, 10_000, 40_000] {
            recorder.write_frame(&mut cameras, frame(time), None);
        }

        let topics: Vec<_> =
            std::iter::from_fn(|| live.try_recv().ok()).map(|(name, _)| name).collect();
        assert_eq!(
            topics,
            [
                "/front/detections",
                "/front/image",
                "/front/detections",
                "/front/detections",
                "/front/image"
            ]
        );
        recorder.shutdown();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn concurrent_merges_reserve_distinct_output_paths() {
        let dir = std::env::temp_dir().join(format!("spot-reserve-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let recorder = Recorder::new(&dir);

        let first = recorder.reserve_output("CAVAL_Q12");
        let second = recorder.reserve_output("CAVAL_Q12");
        assert_ne!(first, second);
        assert!(first.ends_with("CAVAL_Q12.wpilog"));
        assert!(second.ends_with("CAVAL_Q12_2.wpilog"));

        recorder.shutdown();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn recorder_isolates_buffer_dir_and_cleans_legacy_temp_files() {
        let state = std::env::temp_dir().join(format!("spot-cleanup-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&state);
        let legacy = state.join("recordings/.buffer");
        std::fs::create_dir_all(&legacy).unwrap();
        std::fs::write(legacy.join("00000000.wpilog"), b"old").unwrap();
        let stale_buffer = state.join("recording-buffer/00000000.spool");
        std::fs::create_dir_all(stale_buffer.parent().unwrap()).unwrap();
        std::fs::write(&stale_buffer, b"old").unwrap();
        let stale_tmp = state.join("recordings/match.wpilog.tmp");
        std::fs::write(&stale_tmp, b"partial").unwrap();
        let keep = state.join("recordings/keep.wpilog");
        std::fs::write(&keep, b"good").unwrap();

        let recorder = Recorder::new(&state);
        assert_eq!(recorder.buffer, state.join("recording-buffer"));
        assert!(recorder.buffer.is_dir());
        assert!(!legacy.exists());
        assert!(!stale_buffer.exists());
        assert!(!stale_tmp.exists());
        if crate::system::disk_percent(&state).is_none_or(|u| u <= MAX_DISK_USAGE_PERCENT) {
            assert!(keep.exists());
        }

        recorder.shutdown();
        let _ = std::fs::remove_dir_all(&state);
    }
}
