//! Spot's state: configuration sources, cameras, and status reporting.

use std::collections::{BTreeMap, HashMap};
use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use axum::body::Bytes;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use tokio::sync::watch;
use utoipa::ToSchema;

use crate::calibration::{self, Board, Charuco, Coverage, Solution, View};
use crate::camera::{self, Device, Discovery};
use crate::clock::monotonic_us;
use crate::config::{CameraConfig, FieldLayout, FieldView, RobotConfig};
use crate::health::{
    self, CameraSnapshot, CameraState, CameraStatus, Frames, SpotSnapshot, SpotState,
};
use crate::nt::{self, Nt, NtValue};
use crate::overrides;
use crate::pipeline::{Camera, FrameResult, Sink, Target};
use crate::processor::Processing;
use crate::recording::Recorder;
use crate::structs;

/// Where this build came from.
pub struct Build {
    /// Release version, for stable releases.
    pub version: Option<&'static str>,
    /// Short commit, with `-dirty` when built from uncommitted changes.
    pub revision: Option<String>,
    /// Unix time of the commit.
    pub commit_time: Option<i64>,
}

/// Jetson-local settings, kept out of the robot config.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, ToSchema)]
pub struct Settings {
    pub team: Option<u16>,
    /// NetworkTables server host, overriding the team number's robot address.
    pub nt_server: Option<String>,
    /// The printed calibration board.
    #[serde(default)]
    #[schema(required = true)]
    pub calibration_board: Board,
}

impl Settings {
    fn servers(&self) -> Vec<String> {
        if let Some(server) = self.nt_server.as_ref().filter(|s| !s.is_empty()) {
            return vec![server.clone()];
        }
        match self.team {
            Some(team) => vec![
                format!("10.{}.{}.2", team / 100, team % 100),
                format!("roboRIO-{team}-FRC.local"),
            ],
            None => Vec::new(),
        }
    }
}

/// The configuration that cameras run with.
#[derive(Clone)]
struct Effective {
    config: RobotConfig,
    layout: Option<Arc<FieldLayout>>,
}

struct Inner {
    settings: Settings,
    robot_config: Option<String>,
    valid_robot_config: Option<String>,
    robot_config_live: bool,
    field_layout: Option<String>,
    valid_field_layout: Option<String>,
    overrides: Map<String, Value>,
    merged: String,
    /// The last valid configuration keeps running while a newer one is invalid.
    effective: Option<Effective>,
    config_error: Option<String>,
    devices: Vec<Device>,
    cameras: BTreeMap<String, Camera>,
    previews: HashMap<String, watch::Sender<Option<Bytes>>>,
    statuses: Vec<CameraStatus>,
    health: health::Cameras,
    sessions: HashMap<String, Session>,
    /// The device whose serial is being written; no camera captures from it meanwhile.
    writing_serial: Option<String>,
}

impl Inner {
    fn assigned_camera(&self, device: &Device) -> Option<&str> {
        self.effective.as_ref()?.config.cameras.iter().find_map(|(name, config)| {
            (resolve(&self.devices, config).ok().as_ref() == Some(device)).then_some(name.as_str())
        })
    }

    fn can_preview(&self, device: &Device) -> bool {
        self.writing_serial.as_ref() != Some(&device.path) && self.assigned_camera(device).is_none()
    }
}

/// A camera calibration in progress.
struct Session {
    board: Board,
    /// Detects the board in the camera's frames.
    charuco: Arc<Mutex<Charuco>>,
    size: Option<(u32, u32)>,
    latest: View,
    frames: Vec<View>,
    coverage: Coverage,
    /// Whether views are captured automatically as the board moves.
    capturing: bool,
    /// Why the latest view wasn't captured.
    reason: String,
    solution: Option<Solution>,
}

impl Session {
    /// Captures the latest view when it adds coverage.
    fn auto_capture(&mut self) {
        let Some(size) = self.size else { return };
        match self.coverage.skip_reason(&self.latest, &self.frames, size) {
            Some(reason) => self.reason = reason,
            None => {
                self.frames.push(self.latest.clone());
                self.coverage = Coverage::new(&self.frames, &self.board, size);
                self.solution = None;
                self.reason = "Captured a view".into();
            }
        }
    }
}

pub struct App {
    state_dir: PathBuf,
    system: crate::system::System,
    build: Build,
    recorder: Arc<Recorder>,
    discovery: Discovery,
    nt: OnceLock<Arc<Nt>>,
    servers: watch::Sender<Vec<String>>,
    tokio_heartbeat_us: AtomicI64,
    inner: Mutex<Inner>,
}

const SETTINGS: &str = "settings.json";
const ROBOT_CONFIG: &str = "robot-config.toml";
const FIELD_LAYOUT: &str = "field-layout.json";
const OVERRIDES: &str = "overrides.json";

fn evaluate(
    robot_config: Option<&str>,
    field_layout: Option<&str>,
    overrides: &Map<String, Value>,
) -> Result<(String, Effective), String> {
    let robot = robot_config.unwrap_or("");
    let merged = overrides::merge(robot, overrides)?;
    let config = RobotConfig::parse(&merged)?;
    let layout = field_layout.map(FieldLayout::parse).transpose()?;
    Ok((merged, Effective { config, layout: layout.map(Arc::new) }))
}

fn write_atomic(path: &Path, contents: &[u8]) -> std::io::Result<()> {
    let temporary = path.with_extension("tmp");
    let mut file = File::create(&temporary)?;
    file.write_all(contents)?;
    file.sync_all()?;
    drop(file);
    std::fs::rename(&temporary, path)?;
    #[cfg(unix)]
    if let Some(dir) = path.parent()
        && let Ok(dir) = File::open(dir)
    {
        let _ = dir.sync_all();
    }
    Ok(())
}

fn save_atomic(path: &Path, contents: &[u8]) {
    if let Err(error) = write_atomic(path, contents) {
        tracing::error!(path = %path.display(), %error, "could not save");
    }
}

impl App {
    pub fn new(
        state_dir: &Path,
        replay: Option<&Path>,
        default_team: Option<u16>,
        build: Build,
        recorder: Arc<Recorder>,
    ) -> Arc<App> {
        let read = |name: &str| std::fs::read_to_string(state_dir.join(name)).ok();
        let settings = read(SETTINGS)
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or(Settings { team: default_team, ..Default::default() });
        let overrides =
            read(OVERRIDES).and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        let cached_config = read(ROBOT_CONFIG);
        let cached_layout = read(FIELD_LAYOUT);
        let valid_robot_config =
            cached_config.as_ref().filter(|c| RobotConfig::parse(c).is_ok()).cloned();
        let valid_field_layout =
            cached_layout.as_ref().filter(|l| FieldLayout::parse(l).is_ok()).cloned();
        let app = Arc::new(App {
            state_dir: state_dir.to_path_buf(),
            system: Default::default(),
            build,
            recorder,
            discovery: Discovery::new(replay),
            nt: OnceLock::new(),
            servers: watch::Sender::new(settings.servers()),
            tokio_heartbeat_us: AtomicI64::new(monotonic_us()),
            inner: Mutex::new(Inner {
                settings,
                robot_config: cached_config,
                valid_robot_config,
                robot_config_live: false,
                field_layout: cached_layout,
                valid_field_layout,
                overrides,
                merged: String::new(),
                effective: None,
                config_error: None,
                devices: Vec::new(),
                cameras: BTreeMap::new(),
                previews: HashMap::new(),
                statuses: Vec::new(),
                health: health::Cameras::default(),
                sessions: HashMap::new(),
                writing_serial: None,
            }),
        });
        let mut inner = app.inner.lock().unwrap();
        app.recompute(&mut inner);
        drop(inner);
        app
    }

    pub fn start(self: &Arc<Self>) {
        let nt = Nt::spawn(self.servers.subscribe(), Arc::new(self.clone()));
        self.recorder.set_clock(nt.clone());
        let _ = self.nt.set(nt);
        let recorder = self.recorder.clone();
        tokio::spawn(async move {
            if let Err(error) = recorder.serve().await {
                tracing::error!(%error, "could not start the Foxglove server");
            }
        });
        let app = self.clone();
        std::thread::Builder::new()
            .name("supervisor".into())
            .spawn(move || {
                loop {
                    app.tick();
                    std::thread::sleep(Duration::from_millis(500));
                }
            })
            .unwrap();
        self.tokio_heartbeat_us.store(monotonic_us(), Ordering::Relaxed);
        let app = self.clone();
        tokio::spawn(async move {
            let mut interval = tokio::time::interval(Duration::from_millis(250));
            loop {
                interval.tick().await;
                app.tokio_heartbeat_us.store(monotonic_us(), Ordering::Relaxed);
                app.publish_status();
                app.recorder.status(&app.status());
            }
        });
    }

    fn nt(&self) -> &Nt {
        self.nt.get().expect("started")
    }

    /// Rebuilds the effective config from its sources and applies it to cameras.
    fn recompute(self: &Arc<Self>, inner: &mut Inner) {
        if let Some(robot) =
            inner.valid_robot_config.as_deref().and_then(|t| overrides::toml_to_json(t).ok())
        {
            let before = inner.overrides.clone();
            overrides::prune(&robot, &mut inner.overrides);
            if inner.overrides != before {
                save_atomic(
                    &self.state_dir.join(OVERRIDES),
                    &serde_json::to_vec_pretty(&inner.overrides).unwrap(),
                );
            }
        }
        let result = evaluate(
            inner.robot_config.as_deref(),
            inner.field_layout.as_deref(),
            &inner.overrides,
        );
        let error = match result {
            Ok((merged, effective)) => {
                self.recorder.set_config(&effective.config, effective.layout.clone());
                inner.merged = merged;
                inner.effective = Some(effective);
                None
            }
            Err(error) => {
                if let Ok((merged, effective)) = evaluate(
                    inner.valid_robot_config.as_deref(),
                    inner.valid_field_layout.as_deref(),
                    &inner.overrides,
                ) && inner
                    .effective
                    .as_ref()
                    .is_none_or(|e| merged != inner.merged || e.layout != effective.layout)
                {
                    self.recorder.set_config(&effective.config, effective.layout.clone());
                    inner.merged = merged;
                    inner.effective = Some(effective);
                }
                Some(error)
            }
        };
        if error != inner.config_error {
            match &error {
                Some(error) => {
                    tracing::warn!(%error, "config rejected; keeping the last valid config")
                }
                None => tracing::info!("config applied"),
            }
            inner.config_error = error;
        }
        self.reconcile(inner);
    }

    /// Starts, stops, and retargets cameras to match the effective config and devices.
    fn reconcile(self: &Arc<Self>, inner: &mut Inner) {
        let Some(effective) = inner.effective.clone() else { return };
        let config = &effective.config;
        inner.cameras.retain(|name, _| config.cameras.contains_key(name));
        for (name, camera) in &config.cameras {
            let target = Target {
                device: resolve(&inner.devices, camera)
                    .ok()
                    // The preview worker will reconcile after closing its source.
                    .filter(|d| !inner.previews.contains_key(&d.path))
                    .filter(|d| inner.writing_serial.as_ref() != Some(&d.path)),
                mode: camera.mode,
                controls: camera.controls.clone(),
            };
            let processing = Processing {
                charuco: inner.sessions.get(name).map(|s| s.charuco.clone()),
                ..Processing::new(camera, config, effective.layout.clone())
            };
            match inner.cameras.get(name) {
                Some(running) => running.configure(target, processing),
                None => {
                    let sink: Arc<dyn Sink> = self.clone();
                    inner
                        .cameras
                        .insert(name.clone(), Camera::start(name, target, processing, sink));
                }
            }
        }
        Self::refresh_statuses(inner);
    }

    fn refresh_statuses(inner: &mut Inner) {
        let mut snapshots = Vec::new();
        if let Some(effective) = &inner.effective {
            for (name, config) in &effective.config.cameras {
                let Some(camera) = inner.cameras.get(name) else { continue };
                let counters = camera.counters();
                let load = |c: &AtomicU64| c.load(Ordering::Relaxed);
                snapshots.push(CameraSnapshot {
                    name,
                    config,
                    device: resolve(&inner.devices, config),
                    streaming: camera.streaming(),
                    error: camera.error(),
                    frames: Frames {
                        captured: load(&counters.captured),
                        processed: load(&counters.processed),
                        dropped: load(&counters.dropped),
                    },
                });
            }
        }
        inner.statuses = inner.health.statuses(Instant::now(), snapshots);
    }

    fn tick(self: &Arc<Self>) {
        let devices = self.discovery.devices();
        let mut inner = self.inner.lock().unwrap();
        if devices != inner.devices {
            inner.devices = devices;
            self.reconcile(&mut inner);
        } else {
            Self::refresh_statuses(&mut inner);
        }
        if monotonic_us().saturating_sub(self.tokio_heartbeat_us.load(Ordering::Relaxed))
            < 5_000_000
        {
            let _ = sd_notify::notify(&[sd_notify::NotifyState::Watchdog]);
        }
    }

    fn state(&self, inner: &Inner) -> (SpotState, String) {
        health::spot_state(&SpotSnapshot {
            synced: self.nt().synced(),
            servers: &self.servers.borrow(),
            has_config: inner.robot_config.is_some(),
            has_field_layout: inner.field_layout.is_some(),
            config_error: inner.config_error.as_deref(),
            cameras: &inner.statuses,
        })
    }

    fn publish_status(&self) {
        let nt = self.nt();
        let now = monotonic_us();
        let inner = self.inner.lock().unwrap();
        let (state, error) = self.state(&inner);
        self.recorder.tick();
        let status = structs::spot_status(
            self.build.version.or(self.build.revision.as_deref()).unwrap_or_default(),
            state,
            !inner.overrides.is_empty(),
        );
        nt.publish("/Spot/outputs/status", "struct:SpotStatus", NtValue::Raw(status), now);
        nt.publish("/Spot/outputs/error", "string", NtValue::String(error), now);
        for camera in &inner.statuses {
            let status = structs::spot_camera_status(camera);
            let topic = format!("/Spot/outputs/cameras/{}/status", camera.name);
            nt.publish(&topic, "struct:SpotCameraStatus", NtValue::Raw(status), now);
        }
    }

    /// Replaces a robot-provided input and caches it for bench use without a robot.
    fn set_input(self: &Arc<Self>, file: &str, value: String) {
        let mut inner = self.inner.lock().unwrap();
        let is_config = file == ROBOT_CONFIG;
        let current = if is_config { &inner.robot_config } else { &inner.field_layout };
        if current.as_ref() == Some(&value) {
            inner.robot_config_live |= is_config;
            return;
        }
        let valid = if is_config {
            RobotConfig::parse(&value).is_ok()
        } else {
            FieldLayout::parse(&value).is_ok()
        };
        if valid {
            save_atomic(&self.state_dir.join(file), value.as_bytes());
            if is_config {
                inner.valid_robot_config = Some(value.clone());
            } else {
                inner.valid_field_layout = Some(value.clone());
            }
        }
        *if is_config { &mut inner.robot_config } else { &mut inner.field_layout } = Some(value);
        inner.robot_config_live |= is_config;
        self.recompute(&mut inner);
    }

    pub fn status(&self) -> Status {
        let inner = self.inner.lock().unwrap();
        let (state, error) = self.state(&inner);
        let nt = self.nt();
        Status {
            version: self.build.version.map(str::to_owned),
            revision: self.build.revision.clone(),
            commit_time: self.build.commit_time,
            state,
            error,
            overrides_active: !inner.overrides.is_empty(),
            nt: NtStatus { server: nt.server(), time_synced: nt.synced() },
            cameras: inner.statuses.clone(),
        }
    }

    pub fn devices(&self) -> Vec<DeviceStatus> {
        let inner = self.inner.lock().unwrap();
        inner
            .devices
            .iter()
            .map(|device| DeviceStatus {
                camera: inner.assigned_camera(device).map(str::to_owned),
                device: device.clone(),
            })
            .collect()
    }

    /// Shares one preview capture per device, only while a viewer is connected.
    pub fn preview(self: &Arc<Self>, path: &str) -> Result<watch::Receiver<Option<Bytes>>, String> {
        let mut inner = self.inner.lock().unwrap();
        let device = inner.devices.iter().find(|d| d.path == path).ok_or("Camera not connected")?;
        if !inner.can_preview(device) {
            return Err("Camera is assigned or its serial is being written".into());
        }
        if let Some(frames) = inner.previews.get(path) {
            return Ok(frames.subscribe());
        }
        // Minimize USB bandwidth, independently of how often frames are sent to the browser.
        let mode = device
            .modes
            .iter()
            .min_by_key(|m| u64::from(m.width) * u64::from(m.height) * u64::from(m.fps))
            .copied()
            .ok_or("Camera has no MJPEG modes")?;
        let device = device.clone();
        let (frames, receiver) = watch::channel(None);
        let app = self.clone();
        let capture = frames.clone();
        std::thread::Builder::new()
            .name("device-preview".into())
            .spawn(move || {
                let run = || -> anyhow::Result<()> {
                    let mut source = camera::open(&device, mode, &Default::default())?;
                    let interval = Duration::from_millis(100);
                    let mut next = Instant::now();
                    loop {
                        let frame = source.next()?;
                        let now = Instant::now();
                        if now < next {
                            continue;
                        }
                        let inner = app.inner.lock().unwrap();
                        if capture.is_closed()
                            || !inner.devices.contains(&device)
                            || !inner.can_preview(&device)
                        {
                            return Ok(());
                        }
                        capture.send_replace(Some(Bytes::from(frame.jpeg)));
                        next = now + interval;
                    }
                };
                if let Err(error) = run() {
                    tracing::warn!(path = device.path, %error, "camera preview stopped");
                }
                // The source is closed before a configured camera or serial write may take over.
                let mut inner = app.inner.lock().unwrap();
                inner.previews.remove(&device.path);
                app.reconcile(&mut inner);
            })
            .map_err(|error| error.to_string())?;
        inner.previews.insert(path.to_string(), frames);
        Ok(receiver)
    }

    /// Rewrites a SWYFT camera's serial, pausing any camera capturing from it. The new serial
    /// takes effect when the camera is replugged.
    pub fn set_serial(self: &Arc<Self>, path: &str, serial: &str) -> Result<(), String> {
        let users: Vec<String> = {
            let mut inner = self.inner.lock().unwrap();
            let Some(device) = inner.devices.iter().find(|d| d.path == path) else {
                return Err(format!("No camera at {path}"));
            };
            if !device.serial_writable {
                return Err("Spot can only set the serial of SWYFT cameras".into());
            }
            if inner.writing_serial.is_some() {
                return Err("Another camera's serial is being written".into());
            }
            let users = match &inner.effective {
                Some(e) => e
                    .config
                    .cameras
                    .iter()
                    .filter(|(_, c)| resolve(&inner.devices, c).ok().as_ref() == Some(device))
                    .map(|(name, _)| name.clone())
                    .collect(),
                None => Vec::new(),
            };
            inner.writing_serial = Some(path.to_string());
            self.reconcile(&mut inner);
            users
        };
        // A camera that was failing to open retries within 5 seconds, then sees it has no device.
        let deadline = Instant::now() + Duration::from_secs(6);
        let released = loop {
            let inner = self.inner.lock().unwrap();
            if !inner.previews.contains_key(path)
                && users.iter().all(|name| inner.cameras.get(name).is_none_or(Camera::idle))
            {
                break true;
            }
            drop(inner);
            if Instant::now() > deadline {
                break false;
            }
            std::thread::sleep(Duration::from_millis(50));
        };
        let result = if released {
            camera::swyft::set_serial(path, serial).map_err(|e| format!("{e:#}"))
        } else {
            Err(format!("Capture didn't stop on {path}"))
        };
        let mut inner = self.inner.lock().unwrap();
        inner.writing_serial = None;
        self.reconcile(&mut inner);
        result
    }

    pub fn config(&self) -> ConfigView {
        let inner = self.inner.lock().unwrap();
        ConfigView {
            robot_config: inner.robot_config.clone(),
            robot_config_live: inner.robot_config_live,
            field_layout: inner
                .effective
                .as_ref()
                .and_then(|e| e.layout.as_ref())
                .map(|l| l.view()),
            overrides: inner.overrides.clone(),
            merged: inner.merged.clone(),
            config: inner.effective.as_ref().map(|e| e.config.clone()),
            error: inner.config_error.clone(),
        }
    }

    /// Replaces the dashboard overrides. Rejected overrides are not saved.
    pub fn set_overrides(
        self: &Arc<Self>,
        overrides: Map<String, Value>,
    ) -> Result<ConfigView, String> {
        let mut inner = self.inner.lock().unwrap();
        let robot = if inner.robot_config.as_deref().is_some_and(|t| {
            overrides::merge(t, &overrides).and_then(|m| RobotConfig::parse(&m)).is_ok()
        }) {
            inner.robot_config.as_deref().unwrap_or("")
        } else {
            inner.valid_robot_config.as_deref().unwrap_or("")
        };
        RobotConfig::parse(&overrides::merge(robot, &overrides)?)?;
        write_atomic(
            &self.state_dir.join(OVERRIDES),
            &serde_json::to_vec_pretty(&overrides).unwrap(),
        )
        .map_err(|e| format!("Could not save overrides: {e}"))?;
        inner.overrides = overrides;
        self.recompute(&mut inner);
        drop(inner);
        Ok(self.config())
    }

    pub fn settings(&self) -> Settings {
        self.inner.lock().unwrap().settings.clone()
    }

    pub fn set_settings(&self, settings: Settings) -> Result<(), String> {
        if let Some(team) = settings.team
            && !(1..=25599).contains(&team)
        {
            return Err(format!("Team number must be between 1 and 25599, got {team}"));
        }
        Charuco::new(&settings.calibration_board)?;
        let mut inner = self.inner.lock().unwrap();
        write_atomic(
            &self.state_dir.join(SETTINGS),
            &serde_json::to_vec_pretty(&settings).unwrap(),
        )
        .map_err(|e| format!("Could not save settings: {e}"))?;
        self.servers.send_replace(settings.servers());
        inner.settings = settings;
        Ok(())
    }

    pub fn system(&self) -> crate::system::SystemStatus {
        self.system.read(&self.state_dir)
    }

    /// Starts calibrating a camera, discarding any previous session.
    pub fn start_calibration(self: &Arc<Self>, camera: &str) -> Result<CalibrationView, String> {
        let mut inner = self.inner.lock().unwrap();
        if !inner.cameras.contains_key(camera) {
            return Err(format!("No camera named {camera:?}"));
        }
        let board = inner.settings.calibration_board.clone();
        let session = Session {
            charuco: Arc::new(Mutex::new(Charuco::new(&board)?)),
            board,
            size: None,
            latest: View::default(),
            frames: Vec::new(),
            coverage: Coverage::default(),
            capturing: true,
            reason: String::new(),
            solution: None,
        };
        inner.sessions.insert(camera.to_string(), session);
        self.reconcile(&mut inner);
        drop(inner);
        self.calibration(camera)
    }

    pub fn calibration(&self, camera: &str) -> Result<CalibrationView, String> {
        let inner = self.inner.lock().unwrap();
        let session = inner.sessions.get(camera).ok_or("This camera is not being calibrated")?;
        Ok(CalibrationView {
            camera: camera.to_string(),
            board: session.board.clone(),
            width: session.size.map(|s| s.0),
            height: session.size.map(|s| s.1),
            frames: session.frames.clone(),
            latest: session.latest.clone(),
            coverage: session.coverage.clone(),
            capturing: session.capturing,
            reason: session.reason.clone(),
            solution: session.solution.clone(),
            min_frames: calibration::MIN_FRAMES as u32,
            max_rms: calibration::MAX_RMS,
        })
    }

    /// Pauses or resumes capturing views automatically.
    pub fn set_capturing(&self, camera: &str, capturing: bool) -> Result<CalibrationView, String> {
        {
            let mut inner = self.inner.lock().unwrap();
            let session =
                inner.sessions.get_mut(camera).ok_or("This camera is not being calibrated")?;
            session.capturing = capturing;
        }
        self.calibration(camera)
    }

    pub fn solve_calibration(&self, camera: &str) -> Result<CalibrationView, String> {
        let (board, frames, size) = {
            let mut inner = self.inner.lock().unwrap();
            let session =
                inner.sessions.get_mut(camera).ok_or("This camera is not being calibrated")?;
            // New views would discard the solution before it can be applied.
            session.capturing = false;
            (session.board.clone(), session.frames.clone(), session.size.ok_or("No frames yet")?)
        };
        // A separate board, so the camera keeps detecting while this solves.
        let solution = Charuco::new(&board)?.solve(&frames, size)?;
        if let Some(session) = self.inner.lock().unwrap().sessions.get_mut(camera) {
            session.solution = Some(solution);
        }
        self.calibration(camera)
    }

    pub fn stop_calibration(self: &Arc<Self>, camera: &str) {
        let mut inner = self.inner.lock().unwrap();
        if inner.sessions.remove(camera).is_some() {
            self.reconcile(&mut inner);
        }
    }

    pub fn recorder(&self) -> &Recorder {
        &self.recorder
    }
}

/// Finds a camera's device by serial, using the port only to tell apart devices that share
/// the serial.
fn resolve(devices: &[Device], camera: &CameraConfig) -> Result<Device, (CameraState, String)> {
    let serial = &camera.serial;
    let matching: Vec<&Device> =
        devices.iter().filter(|d| d.serial.as_ref() == Some(serial)).collect();
    match (matching.as_slice(), &camera.port) {
        ([device], _) => Ok((*device).clone()),
        ([], _) => Err((CameraState::Disconnected, format!("No camera with serial {serial:?}"))),
        (shared, Some(port)) => match shared.iter().find(|d| d.port.as_ref() == Some(port)) {
            Some(device) => Ok((*device).clone()),
            None => Err((
                CameraState::Disconnected,
                format!("No camera with serial {serial:?} on port {port:?}"),
            )),
        },
        (shared, None) => Err((
            CameraState::DuplicateSerial,
            format!("{} cameras share serial {serial:?}; set a port", shared.len()),
        )),
    }
}

impl Sink for App {
    fn frame(&self, result: FrameResult) {
        if let Some(view) = &result.charuco
            && let Some(session) =
                self.inner.lock().unwrap().sessions.get_mut(result.camera.as_ref())
        {
            session.size = Some((result.width, result.height));
            session.latest = view.clone();
            if session.capturing {
                session.auto_capture();
            }
        }
        if let Some(estimate) = &result.estimate {
            let topic = format!("/Spot/outputs/cameras/{}/estimate", result.camera);
            let value = NtValue::Raw(structs::spot_estimate(estimate));
            self.nt().publish(&topic, "struct:SpotEstimate", value, result.monotonic_us);
        }
        self.recorder.frame(result);
    }
}

impl nt::Handler for Arc<App> {
    fn value(&self, topic: &str, value: rmpv::Value) {
        match topic {
            "/Spot/inputs/config" => {
                if let Some(toml) = value.as_str() {
                    self.set_input(ROBOT_CONFIG, toml.to_string());
                }
            }
            "/Spot/inputs/fieldLayout" => {
                if let Some(json) = value.as_str() {
                    self.set_input(FIELD_LAYOUT, json.to_string());
                }
            }
            _ => {
                if let Some(key) = topic.strip_prefix("/FMSInfo/") {
                    self.recorder.set_fms(key, &value);
                }
            }
        }
    }

    fn connection_changed(&self) {
        let mut inner = self.inner.lock().unwrap();
        if self.nt().server().is_none() {
            inner.robot_config_live = false;
        }
    }
}

#[derive(Serialize, ToSchema)]
pub struct Status {
    /// Release version, for stable releases.
    pub version: Option<String>,
    /// Short Git commit Spot was built from, with `-dirty` for uncommitted changes.
    pub revision: Option<String>,
    /// Unix time of that commit.
    pub commit_time: Option<i64>,
    pub state: SpotState,
    /// Details for a non-ready state.
    pub error: String,
    pub overrides_active: bool,
    pub nt: NtStatus,
    pub cameras: Vec<CameraStatus>,
}

#[derive(Serialize, ToSchema)]
pub struct NtStatus {
    pub server: Option<String>,
    pub time_synced: bool,
}

#[derive(Serialize, ToSchema)]
pub struct DeviceStatus {
    #[serde(flatten)]
    pub device: Device,
    /// The configured camera using this device.
    pub camera: Option<String>,
}

#[derive(Serialize, ToSchema)]
pub struct ConfigView {
    /// The robot's TOML, live or cached from the last connection.
    pub robot_config: Option<String>,
    /// Whether the robot config came from the robot during this connection.
    pub robot_config_live: bool,
    /// The running field layout.
    pub field_layout: Option<FieldView>,
    /// Dashboard overrides: a deep-partial config where `null` removes a key.
    #[schema(value_type = HashMap<String, serde_json::Value>)]
    pub overrides: Map<String, Value>,
    /// Robot TOML with overrides applied, ready to copy into robot code.
    pub merged: String,
    /// The running config.
    pub config: Option<RobotConfig>,
    /// Why the latest config was rejected.
    pub error: Option<String>,
}

#[derive(Serialize, ToSchema)]
pub struct CalibrationView {
    pub camera: String,
    pub board: Board,
    /// Image size, once a frame has been seen.
    pub width: Option<u32>,
    pub height: Option<u32>,
    /// Captured views.
    pub frames: Vec<View>,
    /// Board corners in the most recent frame.
    pub latest: View,
    pub coverage: Coverage,
    /// Whether views are captured automatically as the board moves.
    pub capturing: bool,
    /// Why the latest view wasn't captured.
    pub reason: String,
    pub solution: Option<Solution>,
    pub min_frames: u32,
    /// RMS error in pixels above which a solution is not accepted.
    pub max_rms: f64,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn device(serial: &str, port: &str) -> Device {
        Device {
            path: format!("/dev/{port}"),
            serial: Some(serial.into()),
            port: Some(port.into()),
            product: String::new(),
            serial_writable: false,
            modes: Vec::new(),
            controls: Vec::new(),
        }
    }

    fn camera(serial: &str, port: Option<&str>) -> CameraConfig {
        let port = port.map_or(String::new(), |p| format!("port = \"{p}\"\n"));
        let config =
            RobotConfig::parse(&format!("[cameras.a]\nserial = \"{serial}\"\n{port}")).unwrap();
        config.cameras["a"].clone()
    }

    #[test]
    fn resolves_by_serial_and_falls_back_to_port_for_shared_serials() {
        let devices = [device("U", "1-2.1"), device("S", "1-2.2"), device("S", "1-2.3")];
        // A unique serial wins even if the camera moved ports.
        assert_eq!(resolve(&devices, &camera("U", Some("1-2.4"))).unwrap().path, "/dev/1-2.1");
        assert_eq!(resolve(&devices, &camera("S", Some("1-2.3"))).unwrap().path, "/dev/1-2.3");
        assert_eq!(
            resolve(&devices, &camera("S", None)).unwrap_err().0,
            CameraState::DuplicateSerial
        );
        assert_eq!(
            resolve(&devices, &camera("S", Some("1-2.4"))).unwrap_err().0,
            CameraState::Disconnected
        );
    }

    #[tokio::test]
    async fn previews_an_unassigned_device_until_it_is_assigned() {
        let state = std::env::temp_dir().join(format!("spot-preview-{}", std::process::id()));
        let replay = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/regression");
        let app = App::new(
            &state,
            Some(&replay),
            None,
            Build { version: None, revision: None, commit_time: None },
            Recorder::new(&state),
        );
        app.tick();

        let path = replay.join("periphery.jpg");
        let mut frames = app.preview(path.to_str().unwrap()).unwrap();
        let jpeg = tokio::time::timeout(Duration::from_secs(2), frames.wait_for(Option::is_some))
            .await
            .unwrap()
            .unwrap()
            .clone()
            .unwrap();
        assert_eq!(jpeg.as_ref(), std::fs::read(&path).unwrap());
        assert!(app.config().config.unwrap().cameras.is_empty());
        assert!(app.config().overrides.is_empty());

        let mode = app
            .devices()
            .into_iter()
            .find(|d| Path::new(&d.device.path) == path)
            .unwrap()
            .device
            .modes[0];
        let overrides =
            serde_json::json!({ "cameras": { "side": { "serial": "periphery", "mode": mode } } });
        app.set_overrides(overrides.as_object().unwrap().clone()).unwrap();
        assert!(app.preview(path.to_str().unwrap()).is_err());
        tokio::time::timeout(Duration::from_secs(2), async {
            while frames.changed().await.is_ok() {}
        })
        .await
        .expect("assigning the device should end the preview");
        app.set_overrides(Map::new()).unwrap();
        std::fs::remove_dir_all(state).unwrap();
    }

    #[test]
    fn validates_team_number_and_persists_settings() {
        let state = std::env::temp_dir().join(format!("spot-settings-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&state);
        std::fs::create_dir_all(&state).unwrap();
        let app = App::new(
            &state,
            None,
            None,
            Build { version: None, revision: None, commit_time: None },
            Recorder::new(&state),
        );

        assert!(app.set_settings(Settings { team: Some(0), ..Default::default() }).is_err());
        assert!(app.set_settings(Settings { team: Some(25600), ..Default::default() }).is_err());
        assert!(app.settings().team.is_none());

        app.set_settings(Settings { team: Some(581), ..Default::default() }).unwrap();
        assert_eq!(app.settings().team, Some(581));
        let saved: Settings =
            serde_json::from_str(&std::fs::read_to_string(state.join(SETTINGS)).unwrap()).unwrap();
        assert_eq!(saved.team, Some(581));

        let _ = std::fs::remove_dir_all(&state);
    }

    #[test]
    fn invalid_robot_config_keeps_valid_disk_cache_and_allows_clearing_overrides() {
        let state = std::env::temp_dir().join(format!("spot-cache-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&state);
        std::fs::create_dir_all(&state).unwrap();
        let build = || Build { version: None, revision: None, commit_time: None };
        let app = App::new(&state, None, None, build(), Recorder::new(&state));

        let valid = "[cameras.front]\nserial = \"ABC\"\n";
        app.set_input(ROBOT_CONFIG, valid.into());
        assert!(app.config().error.is_none());
        assert_eq!(app.config().config.unwrap().cameras["front"].serial, "ABC");

        let overrides =
            serde_json::json!({ "cameras": { "front": { "controls": { "gain": 20 } } } });
        app.set_overrides(overrides.as_object().unwrap().clone()).unwrap();
        assert_eq!(app.config().config.unwrap().cameras["front"].controls.gain, Some(20));

        let invalid = "[cameras.front\nbad syntax";
        app.set_input(ROBOT_CONFIG, invalid.into());
        assert!(app.config().error.is_some());
        assert_eq!(app.config().robot_config.as_deref(), Some(invalid));
        // On-disk cache still has the last valid config, and overrides can still be cleared.
        assert_eq!(std::fs::read_to_string(state.join(ROBOT_CONFIG)).unwrap(), valid);
        app.set_overrides(Map::new()).unwrap();
        assert!(app.config().overrides.is_empty());
        assert_eq!(app.config().config.unwrap().cameras["front"].controls.gain, None);

        // Sending the previously valid config again clears the error.
        app.set_input(ROBOT_CONFIG, valid.into());
        assert!(app.config().error.is_none());

        // Sending a bad config does not break rebooting from the valid disk cache.
        app.set_input(ROBOT_CONFIG, invalid.into());
        assert!(app.config().error.is_some());

        // A valid field layout arriving while config is invalid still takes effect and persists,
        // while an invalid field layout preserves the valid disk cache.
        let layout_one = serde_json::json!({
            "tags": [{
                "ID": 1,
                "pose": {
                    "translation": { "x": 1.0, "y": 2.0, "z": 0.5 },
                    "rotation": { "quaternion": { "W": 1.0, "X": 0.0, "Y": 0.0, "Z": 0.0 } }
                }
            }],
            "field": { "length": 16.5, "width": 8.2 }
        })
        .to_string();
        app.set_input(FIELD_LAYOUT, layout_one.clone());
        assert!(app.config().error.is_some());
        assert_eq!(app.config().field_layout.as_ref().unwrap().tags.len(), 1);
        assert_eq!(std::fs::read_to_string(state.join(FIELD_LAYOUT)).unwrap(), layout_one);

        app.set_input(FIELD_LAYOUT, "{not json".into());
        assert!(app.config().error.is_some());
        assert_eq!(app.config().field_layout.as_ref().unwrap().tags.len(), 1);
        assert_eq!(std::fs::read_to_string(state.join(FIELD_LAYOUT)).unwrap(), layout_one);

        drop(app);
        let rebooted = App::new(&state, None, None, build(), Recorder::new(&state));
        assert!(rebooted.config().error.is_none());
        assert_eq!(rebooted.config().config.unwrap().cameras["front"].serial, "ABC");
        assert_eq!(rebooted.config().field_layout.as_ref().unwrap().tags.len(), 1);

        let _ = std::fs::remove_dir_all(&state);
    }

    #[test]
    fn reconcile_updates_camera_statuses_immediately() {
        let state = std::env::temp_dir().join(format!("spot-status-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&state);
        std::fs::create_dir_all(&state).unwrap();
        let app = App::new(
            &state,
            None,
            None,
            Build { version: None, revision: None, commit_time: None },
            Recorder::new(&state),
        );
        app.set_input(
            ROBOT_CONFIG,
            "[cameras.front]\nserial = \"MISSING\"\nrequired = true\n".into(),
        );
        let inner = app.inner.lock().unwrap();
        assert_eq!(inner.statuses.len(), 1);
        assert_eq!(inner.statuses[0].name, "front");
        assert_eq!(inner.statuses[0].state, CameraState::Disconnected);
        drop(inner);

        let _ = std::fs::remove_dir_all(&state);
    }
}
