//! Logging for the dashboard: a live WebSocket server and MCAP recordings from a rolling buffer.
//!
//! Everything is logged to one Foxglove SDK context, whose WebSocket server feeds the
//! dashboard's live views. An MCAP writer on that context rotates every few seconds into a
//! buffer directory. Segments around robot enables are merged into a recording; the rest age
//! out. The dashboard replays recordings.

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::fs::File;
use std::io::BufWriter;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{SyncSender, TrySendError, sync_channel};
use std::sync::{Arc, Mutex, OnceLock};

use foxglove::messages::{CompressedImage, Log, Timestamp};
use foxglove::{
    Channel, Context, McapWriteOptions, McapWriter, McapWriterHandle, RawChannel, Schema,
};
use serde::Serialize;
use serde_json::json;
use utoipa::ToSchema;

use crate::clock::monotonic_us;
use crate::config::{FieldLayout, RobotConfig};
use crate::nt::Nt;
use crate::pipeline::FrameResult;
use crate::system::SystemStatus;

mod window;

pub use window::Fms;
use window::{Finish, Window};

const SEGMENT_US: i64 = 2_000_000;
/// Maximum rate of camera images stored per camera.
const IMAGE_FPS: f64 = 30.0;
/// Delete the oldest recordings once the disk is fuller than this percentage.
const MAX_DISK_USAGE_PERCENT: f64 = 80.0;
/// About half a second at four cameras and 120 FPS, well beyond normal disk stalls.
const QUEUE_CAPACITY: usize = 256;

pub const WEBSOCKET_PORT: u16 = 5801;

/// Messages queued per WebSocket client before the oldest are dropped.
const WEBSOCKET_BACKLOG: usize = 16;

struct Segment {
    path: PathBuf,
    start_us: i64,
    end_us: i64,
}

struct CameraChannels {
    image: Channel<CompressedImage>,
    detections: Arc<RawChannel>,
    charuco: Arc<RawChannel>,
    last_image_monotonic_us: Option<i64>,
}

struct State {
    writer: Option<(McapWriterHandle<BufWriter<File>>, PathBuf, i64)>,
    segments: VecDeque<Segment>,
    next_segment: u64,
    next_merge: u64,
    config: Option<(RobotConfig, Option<Arc<FieldLayout>>)>,
    fms: Fms,
    window: Window,
}

enum Work {
    Frame { result: Box<FrameResult>, time_us: i64 },
    Tick,
    Shutdown,
}

pub struct Recorder {
    /// Log times are NT server time once synced, like WPILOG.
    nt: OnceLock<Arc<Nt>>,
    context: Arc<Context>,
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
    status: Arc<RawChannel>,
    system: Arc<RawChannel>,
    config: Arc<RawChannel>,
    field: Arc<RawChannel>,
    log: Channel<Log>,
}

#[derive(Serialize, ToSchema)]
pub struct Recording {
    /// File name, downloadable from `/recordings/<name>`.
    pub name: String,
    pub bytes: u64,
    /// Unix time the recording was finished, in seconds.
    pub modified: u64,
}

fn json_channel(context: &Arc<Context>, topic: &str, name: &str) -> Arc<RawChannel> {
    context
        .channel_builder(topic)
        .message_encoding("json")
        .schema(Schema::new(name, "jsonschema", br#"{"type":"object"}"#.as_slice()))
        .build_raw()
        .expect("unique topic")
}

fn log_json(channel: &RawChannel, message: &[u8], time: u64) {
    channel.log_with_meta(message, foxglove::PartialMetadata { log_time: Some(time) });
}

fn timestamp(us: i64) -> Option<Timestamp> {
    let us = us.max(0) as u64;
    Some(Timestamp::new((us / 1_000_000) as u32, (us % 1_000_000 * 1_000) as u32))
}

fn nanos(us: i64) -> u64 {
    us.max(0) as u64 * 1_000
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
                    .is_some_and(|n| n.ends_with(".mcap.tmp"))
                {
                    let _ = std::fs::remove_file(path);
                }
            }
        }
        std::fs::create_dir_all(&dir).expect("recordings directory");
        std::fs::create_dir_all(&buffer).expect("recording buffer directory");
        prune(&dir);
        let context = Context::new();
        let (work, receiver) = sync_channel(QUEUE_CAPACITY);
        let recorder = Arc::new(Recorder {
            nt: OnceLock::new(),
            status: json_channel(&context, "/spot/status", "spot.Status"),
            system: json_channel(&context, "/spot/system", "spot.System"),
            config: json_channel(&context, "/spot/config", "spot.Config"),
            field: json_channel(&context, "/spot/field", "spot.Field"),
            log: context.channel_builder("/log").build(),
            context,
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
    pub fn log_time(&self, monotonic_us: i64) -> i64 {
        self.nt.get().and_then(|nt| nt.server_time_us(monotonic_us)).unwrap_or(monotonic_us)
    }

    fn now(&self) -> i64 {
        self.log_time(monotonic_us())
    }

    pub async fn serve(&self) -> anyhow::Result<()> {
        foxglove::WebSocketServer::new()
            .name("Spot")
            .context(&self.context)
            .message_backlog_size(WEBSOCKET_BACKLOG)
            .bind("[::]", WEBSOCKET_PORT)
            .start()
            .await?;
        Ok(())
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
        let time = nanos(now_us);
        log_json(&self.config, &serde_json::to_vec(config).unwrap(), time);
        if let Some(layout) = layout {
            log_json(&self.field, &serde_json::to_vec(&layout.view()).unwrap(), time);
        }
    }

    fn camera<'a>(
        &self,
        cameras: &'a mut HashMap<String, CameraChannels>,
        name: &str,
    ) -> &'a mut CameraChannels {
        cameras.entry(name.to_string()).or_insert_with(|| CameraChannels {
            image: self.context.channel_builder(format!("/{name}/image")).build(),
            detections: json_channel(
                &self.context,
                &format!("/{name}/detections"),
                "spot.Detections",
            ),
            charuco: json_channel(&self.context, &format!("/{name}/charuco"), "spot.Charuco"),
            last_image_monotonic_us: None,
        })
    }

    /// Queues frame data without making the camera wait for recording I/O.
    pub fn frame(&self, result: FrameResult) {
        if self.stopped.load(Ordering::Acquire) {
            return;
        }
        let time_us = self.log_time(result.monotonic_us);
        if self.work.try_send(Work::Frame { result: Box::new(result), time_us }).is_err() {
            self.dropped.fetch_add(1, Ordering::Relaxed);
        }
    }

    /// Logs detections every frame and images at up to `IMAGE_FPS`.
    fn write_frame(
        &self,
        cameras: &mut HashMap<String, CameraChannels>,
        result: FrameResult,
        time_us: i64,
    ) {
        let channels = self.camera(cameras, &result.camera);
        let time = nanos(time_us);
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
        log_json(&channels.detections, &serde_json::to_vec(&message).unwrap(), time);

        let due = channels
            .last_image_monotonic_us
            .is_none_or(|last| (result.monotonic_us - last) as f64 >= 1e6 / IMAGE_FPS * 0.9);
        if due {
            channels.last_image_monotonic_us = Some(result.monotonic_us);
            channels.image.log_with_time(
                &CompressedImage {
                    timestamp: timestamp(time_us),
                    frame_id: result.camera.to_string(),
                    data: result.jpeg.into(),
                    format: "jpeg".into(),
                },
                time,
            );
        }

        if let Some(view) = &result.charuco {
            let message = json!({
                "width": result.width,
                "height": result.height,
                "ids": view.ids,
                "corners": view.corners,
            });
            log_json(&channels.charuco, &serde_json::to_vec(&message).unwrap(), time);
        }
    }

    pub fn status<T: Serialize>(&self, status: &T) {
        log_json(&self.status, &serde_json::to_vec(status).unwrap(), nanos(self.now()));
    }

    /// Logs temperatures, power rails, fan speed, and load.
    pub fn system(&self, system: &SystemStatus) {
        let message = serde_json::to_vec(system).expect("system status serializes to JSON");
        log_json(&self.system, &message, nanos(self.now()));
    }

    pub fn log(&self, mut log: Log) {
        let now = self.now();
        log.timestamp = timestamp(now);
        self.log.log_with_time(&log, nanos(now));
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
        if !recording {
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
                Ok(_) => state.segments.push_back(Segment { path, start_us, end_us: now_us }),
                Err(error) => tracing::error!(%error, "could not finish recording segment"),
            }
        }
    }

    fn rotate(&self, state: &mut State, now_us: i64) {
        self.close_segment(state, now_us);
        prune(&self.dir);
        let path = self.buffer.join(format!("{:08}.mcap", state.next_segment));
        state.next_segment += 1;
        // JPEGs dominate and do not compress.
        let writer = McapWriter::with_options(McapWriteOptions::new().compression(None));
        match writer.context(&self.context).create_new_buffered_file(&path) {
            Ok(writer) => {
                state.writer = Some((writer, path, now_us));
                self.log_latched(state, now_us);
            }
            Err(error) => tracing::error!(%error, "could not start recording segment"),
        }
    }

    fn reserve_output(&self, name: &str) -> PathBuf {
        let mut in_flight = self.in_flight.lock().unwrap();
        let mut output = self.dir.join(format!("{name}.mcap"));
        for n in 2.. {
            if !output.exists() && !in_flight.contains(&output) {
                break;
            }
            output = self.dir.join(format!("{name}_{n}.mcap"));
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
        let inputs: Vec<PathBuf> = state
            .segments
            .iter()
            .filter(|s| s.end_us >= start_us && s.start_us <= end_us)
            .filter_map(|s| {
                let link = staging.join(s.path.file_name()?);
                std::fs::hard_link(&s.path, &link).ok().map(|()| link)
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
            let temporary = staging.join("recording.mcap.tmp");
            match merge(&inputs, &temporary, &output, nanos(start_us), nanos(end_us)) {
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
                (name.ends_with(".mcap") && metadata.is_file()).then(|| Recording {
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

/// Topics that are logged at the start of each segment and needed from the start of a recording.
const LATCHED: &[&str] = &["/spot/config", "/spot/field"];

/// Writes everything but images first, so a replay can load those small chunks without reading
/// the images. Latched messages from before `start` are kept.
fn merge(
    inputs: &[PathBuf],
    temporary: &Path,
    output: &Path,
    start: u64,
    end: u64,
) -> anyhow::Result<()> {
    let mut writer = mcap::WriteOptions::new()
        .compression(None)
        .create(BufWriter::new(File::create(temporary)?))?;
    let mut schemas: HashMap<(String, Vec<u8>), u16> = HashMap::new();
    let mut channels: HashMap<(String, u16), u16> = HashMap::new();
    let mut sequence = 0;
    for images in [false, true] {
        for path in inputs {
            let bytes = std::fs::read(path)?;
            for message in mcap::MessageStream::new(&bytes)? {
                let Ok(message) = message else { break };
                let image = message.channel.topic.ends_with("/image");
                let wanted = (start..=end).contains(&message.log_time)
                    || (message.log_time < start && LATCHED.contains(&&*message.channel.topic));
                if image != images || !wanted {
                    continue;
                }
                let schema_id = match &message.channel.schema {
                    Some(schema) => {
                        let key = (schema.name.clone(), schema.data.to_vec());
                        match schemas.get(&key) {
                            Some(id) => *id,
                            None => {
                                let id = writer.add_schema(
                                    &schema.name,
                                    &schema.encoding,
                                    &schema.data,
                                )?;
                                schemas.insert(key, id);
                                id
                            }
                        }
                    }
                    None => 0,
                };
                let key = (message.channel.topic.clone(), schema_id);
                let channel_id = match channels.get(&key) {
                    Some(id) => *id,
                    None => {
                        let id = writer.add_channel(
                            schema_id,
                            &message.channel.topic,
                            &message.channel.message_encoding,
                            &BTreeMap::new(),
                        )?;
                        channels.insert(key, id);
                        id
                    }
                };
                sequence += 1;
                writer.write_to_known_channel(
                    &mcap::records::MessageHeader {
                        channel_id,
                        sequence,
                        log_time: message.log_time,
                        publish_time: message.publish_time,
                    },
                    &message.data,
                )?;
            }
        }
        // Ends the chunk so images start in their own.
        writer.flush()?;
    }
    writer.finish()?;
    drop(writer);
    std::fs::rename(temporary, output)?;
    Ok(())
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
            (path.extension()? == "mcap").then_some(())?;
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
        self.0.log(Log {
            timestamp: None,
            level,
            message: fields.0,
            name: metadata.target().to_string(),
            file: metadata.file().unwrap_or_default().to_string(),
            line: metadata.line().unwrap_or_default(),
        });
        LOGGING.set(false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn segment(path: &Path, messages: &[(&str, u64)]) {
        let mut writer = mcap::Writer::new(BufWriter::new(File::create(path).unwrap())).unwrap();
        let mut channels = HashMap::new();
        for (topic, time) in messages {
            let channel = *channels
                .entry(*topic)
                .or_insert_with(|| writer.add_channel(0, topic, "json", &BTreeMap::new()).unwrap());
            let header = mcap::records::MessageHeader {
                channel_id: channel,
                sequence: 0,
                log_time: *time,
                publish_time: *time,
            };
            writer.write_to_known_channel(&header, b"{}").unwrap();
        }
        writer.finish().unwrap();
    }

    #[test]
    fn merge_keeps_latched_messages_and_writes_images_last() {
        let dir = std::env::temp_dir().join(format!("spot-merge-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (a, b, temporary, output) = (
            dir.join("a.mcap"),
            dir.join("b.mcap"),
            dir.join("out.mcap.tmp"),
            dir.join("out.mcap"),
        );
        segment(
            &a,
            &[("/spot/config", 0), ("/c/image", 5), ("/c/detections", 5), ("/c/detections", 15)],
        );
        segment(
            &b,
            &[("/spot/config", 20), ("/c/image", 25), ("/c/detections", 25), ("/c/detections", 40)],
        );

        merge(&[a, b], &temporary, &output, 10, 30).unwrap();

        let bytes = std::fs::read(&output).unwrap();
        let messages: Vec<_> = mcap::MessageStream::new(&bytes)
            .unwrap()
            .map(|m| m.map(|m| (m.channel.topic.clone(), m.log_time)).unwrap())
            .collect();
        let expected = [
            ("/spot/config", 0),
            ("/c/detections", 15),
            ("/spot/config", 20),
            ("/c/detections", 25),
            ("/c/image", 25),
        ];
        assert_eq!(messages, expected.map(|(topic, time)| (topic.to_string(), time)));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn images_keep_logging_after_backward_nt_time_jump() {
        let dir = std::env::temp_dir().join(format!("spot-img-throttle-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let recorder = Recorder::new(&dir);
        let mut cameras = HashMap::new();
        let frame = |monotonic_us| FrameResult {
            camera: "front".into(),
            monotonic_us,
            jpeg: vec![0xff, 0xd8, 0xff, 0xd9],
            width: 1280,
            height: 800,
            detections: Vec::new(),
            used_tags: Vec::new(),
            estimate: None,
            charuco: None,
        };

        // Pre-sync frame at 1 hour Jetson monotonic uptime.
        recorder.write_frame(&mut cameras, frame(3_600_000_000), 3_600_000_000);
        assert_eq!(cameras["front"].last_image_monotonic_us, Some(3_600_000_000));

        // 10 ms later, NT sync shifts log time backwards to roboRIO uptime (10 s).
        // Too soon for next 30 FPS image, so monotonic timestamp stays unchanged.
        recorder.write_frame(&mut cameras, frame(3_600_010_000), 10_010_000);
        assert_eq!(cameras["front"].last_image_monotonic_us, Some(3_600_000_000));

        // 40 ms after first frame, image logs despite negative NT time delta vs pre-sync.
        recorder.write_frame(&mut cameras, frame(3_600_040_000), 10_040_000);
        assert_eq!(cameras["front"].last_image_monotonic_us, Some(3_600_040_000));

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
        assert!(first.ends_with("CAVAL_Q12.mcap"));
        assert!(second.ends_with("CAVAL_Q12_2.mcap"));

        recorder.shutdown();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn recorder_isolates_buffer_dir_and_cleans_legacy_temp_files() {
        let state = std::env::temp_dir().join(format!("spot-cleanup-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&state);
        let legacy = state.join("recordings/.buffer");
        std::fs::create_dir_all(&legacy).unwrap();
        std::fs::write(legacy.join("00000000.mcap"), b"old").unwrap();
        let stale_buffer = state.join("recording-buffer/00000000.mcap");
        std::fs::create_dir_all(stale_buffer.parent().unwrap()).unwrap();
        std::fs::write(&stale_buffer, b"old").unwrap();
        let stale_tmp = state.join("recordings/match.mcap.tmp");
        std::fs::write(&stale_tmp, b"partial").unwrap();
        let keep = state.join("recordings/keep.mcap");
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
