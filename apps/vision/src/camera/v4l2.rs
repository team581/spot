//! UVC cameras through V4L2.

use std::cell::OnceCell;
use std::collections::HashMap;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use anyhow::Context;
use v4l::FourCC;
use v4l::buffer::{Flags, Type};
use v4l::control::{Control, Value};
use v4l::frameinterval::FrameIntervalEnum;
use v4l::framesize::FrameSizeEnum;
use v4l::io::mmap::Stream;
use v4l::io::traits::CaptureStream;
use v4l::video::Capture;
use v4l::video::capture::Parameters;

use super::{ControlRange, Device, Frame, Source};
use crate::config::{AutoExposure, Controls, Mode};

const MJPG: FourCC = FourCC { repr: *b"MJPG" };
/// How long to wait for a frame before reopening the camera.
const TIMEOUT: Duration = Duration::from_secs(1);
const AUTO_EXPOSURE: u32 = 0x009a_0901;
const EXPOSURE_TIME_ABSOLUTE: u32 = 0x009a_0902;
const GAIN: u32 = 0x0098_0913;
const CONTROLS: [(&str, u32); 3] = [
    ("auto_exposure", AUTO_EXPOSURE),
    ("exposure_time_absolute", EXPOSURE_TIME_ABSOLUTE),
    ("gain", GAIN),
];

/// Modes and controls by device node and USB path, which only change on replug.
pub type Cache = HashMap<(String, PathBuf), (Vec<Mode>, Vec<ControlRange>)>;

fn read(path: &Path) -> Option<String> {
    Some(std::fs::read_to_string(path).ok()?.trim().to_string())
}

pub fn devices(cache: &mut Cache) -> Vec<Device> {
    let Ok(entries) = std::fs::read_dir("/sys/class/video4linux") else { return Vec::new() };
    let mut devices = Vec::new();
    let mut seen = Vec::new();
    for entry in entries.flatten() {
        let sys = entry.path();
        // UVC cameras expose metadata nodes too; index 0 is the capture node.
        if read(&sys.join("index")).as_deref() != Some("0") {
            continue;
        }
        let Some(usb) =
            sys.join("device").canonicalize().ok().and_then(|i| Some(i.parent()?.to_path_buf()))
        else {
            continue;
        };
        let path = format!("/dev/{}", entry.file_name().to_string_lossy());
        let key = (path.clone(), usb.clone());
        seen.push(key.clone());
        if !cache.contains_key(&key) {
            match probe(&path) {
                Ok(probed) => {
                    cache.insert(key.clone(), probed);
                }
                Err(error) => {
                    tracing::debug!(%path, %error, "skipping video device");
                    continue;
                }
            }
        }
        let (modes, controls) = cache[&key].clone();
        devices.push(Device {
            // The sysfs USB device name, such as `1-2.2`, names the physical port.
            port: usb.file_name().map(|n| n.to_string_lossy().into_owned()),
            serial: read(&usb.join("serial")).filter(|s| !s.is_empty()),
            product: read(&usb.join("product")).unwrap_or_else(|| "USB camera".into()),
            serial_writable: (read(&usb.join("idVendor")), read(&usb.join("idProduct")))
                == (Some(super::swyft::USB_ID.0.into()), Some(super::swyft::USB_ID.1.into())),
            path,
            modes,
            controls,
        });
    }
    cache.retain(|key, _| seen.contains(key));
    // Every path is `/dev/videoN`, so shorter paths have smaller numbers: `/dev/video2` sorts before `/dev/video10`.
    devices.sort_by(|a, b| a.path.len().cmp(&b.path.len()).then_with(|| a.path.cmp(&b.path)));
    devices
}

fn probe(path: &str) -> anyhow::Result<(Vec<Mode>, Vec<ControlRange>)> {
    let device = v4l::Device::with_path(path)?;
    let mut modes = Vec::new();
    for size in device.enum_framesizes(MJPG)? {
        let FrameSizeEnum::Discrete(size) = size.size else { continue };
        for interval in device.enum_frameintervals(MJPG, size.width, size.height)? {
            if let FrameIntervalEnum::Discrete(fraction) = interval.interval
                && fraction.numerator > 0
            {
                let fps = (fraction.denominator as f64 / fraction.numerator as f64).round() as u32;
                modes.push(Mode { width: size.width, height: size.height, fps });
            }
        }
    }
    anyhow::ensure!(!modes.is_empty(), "no MJPEG modes");
    modes.sort();
    modes.dedup();
    let descriptions = device.query_controls().unwrap_or_default();
    let controls = CONTROLS
        .iter()
        .filter_map(|(name, id)| {
            let d = descriptions.iter().find(|d| d.id == *id)?;
            Some(ControlRange {
                name: name.to_string(),
                min: d.minimum,
                max: d.maximum,
                step: d.step as i64,
                default: d.default,
            })
        })
        .collect();
    Ok((modes, controls))
}

/// JPEG bytes per frame a high-speed UVC camera's stream carries at `fps`, from the endpoint of the
/// alternate setting the stream uses.
fn usb_budget(usb: &Path, fps: u32) -> Option<usize> {
    if read(&usb.join("speed"))? != "480" {
        return None;
    }
    let (interface, alt) = std::fs::read_dir(usb).ok()?.flatten().find_map(|entry| {
        let dir = entry.path();
        // Class 0e, subclass 02 is UVC video streaming.
        if read(&dir.join("bInterfaceClass"))? != "0e"
            || read(&dir.join("bInterfaceSubClass"))? != "02"
        {
            return None;
        }
        let interface = u8::from_str_radix(&read(&dir.join("bInterfaceNumber"))?, 16).ok()?;
        Some((interface, read(&dir.join("bAlternateSetting"))?.parse().ok()?))
    })?;
    let descriptors = std::fs::read(usb.join("descriptors")).ok()?;
    let (bytes, interval) = endpoint(&descriptors, interface, alt)?;
    // High speed has 8000 microframes a second. Each packet starts with a UVC header of up to 12 bytes.
    let packets = 8000 >> (interval.clamp(1, 16) - 1);
    Some(bytes.saturating_sub(12) * packets / fps as usize).filter(|&budget| budget > 0)
}

/// Bytes per service interval and `bInterval` of the first endpoint of an interface's alternate
/// setting, from raw USB descriptors.
fn endpoint(descriptors: &[u8], interface: u8, alt: u8) -> Option<(usize, u8)> {
    let mut current = None;
    let mut rest = descriptors;
    while let &[len @ (2..), kind, ..] = rest {
        let (descriptor, next) = rest.split_at_checked(len as usize)?;
        match (kind, descriptor) {
            (4, &[_, _, number, setting, ..]) => current = Some((number, setting)),
            (5, &[_, _, _, _, low, high, interval, ..]) if current == Some((interface, alt)) => {
                let size = u16::from_le_bytes([low, high]) as usize;
                // Bits 11-12 count extra transactions per microframe.
                return Some(((size & 0x7ff) * (1 + (size >> 11 & 3)), interval));
            }
            _ => {}
        }
        rest = next;
    }
    None
}

struct V4l2 {
    device: v4l::Device,
    stream: Stream<'static>,
    defaults: HashMap<u32, i64>,
    /// The camera's USB device in sysfs.
    usb: Option<PathBuf>,
    fps: u32,
    /// Starting the stream picks its USB bandwidth, so this is known after the first frame.
    budget: OnceCell<Option<usize>>,
}

pub fn open(device: &Device, mode: Mode, controls: &Controls) -> anyhow::Result<Box<dyn Source>> {
    anyhow::ensure!(device.modes.contains(&mode), "mode {mode} is not supported");
    let handle = v4l::Device::with_path(&device.path).with_context(|| device.path.clone())?;
    let mut format = handle.format()?;
    (format.width, format.height, format.fourcc) = (mode.width, mode.height, MJPG);
    let format = handle.set_format(&format)?;
    anyhow::ensure!(
        (format.width, format.height, format.fourcc) == (mode.width, mode.height, MJPG),
        "camera chose {}x{} {} instead of {mode}",
        format.width,
        format.height,
        format.fourcc
    );
    handle.set_params(&Parameters::with_fps(mode.fps))?;
    let defaults = device
        .controls
        .iter()
        .filter_map(|c| Some((CONTROLS.iter().find(|(n, _)| *n == c.name)?.1, c.default)))
        .collect();
    let mut stream = Stream::with_buffers(&handle, Type::VideoCapture, 4)?;
    stream.set_timeout(TIMEOUT);
    let usb = device.port.as_ref().map(|port| Path::new("/sys/bus/usb/devices").join(port));
    let mut source =
        V4l2 { device: handle, stream, defaults, usb, fps: mode.fps, budget: OnceCell::new() };
    source.apply(controls)?;
    Ok(Box::new(source))
}

impl V4l2 {
    fn set(&self, id: u32, value: Option<i64>) -> anyhow::Result<()> {
        let Some(value) = value.or_else(|| self.defaults.get(&id).copied()) else { return Ok(()) };
        Ok(self.device.set_control(Control { id, value: Value::Integer(value) })?)
    }
}

impl Source for V4l2 {
    fn next(&mut self) -> anyhow::Result<Frame> {
        let start = Instant::now();
        let (buffer, meta) = loop {
            let (buffer, meta) = match self.stream.next() {
                Err(error) if error.kind() == ErrorKind::TimedOut => {
                    anyhow::bail!("No frames for {} s", TIMEOUT.as_secs())
                }
                result => result?,
            };
            // uvcvideo returns corrupt frames, flagged, with `nodrop=1`.
            if !meta.flags.contains(Flags::ERROR) {
                break (buffer, meta);
            }
            anyhow::ensure!(
                start.elapsed() < TIMEOUT,
                "Only corrupt frames for {} s, usually because they outgrew the camera's USB bandwidth. Lower gain or exposure, or use a smaller mode",
                TIMEOUT.as_secs()
            );
        };
        let len = meta.bytesused as usize;
        anyhow::ensure!(
            len > 0 && len <= buffer.len(),
            "invalid V4L2 frame size {len} (buffer {})",
            buffer.len()
        );
        let monotonic_us = meta.timestamp.sec * 1_000_000 + meta.timestamp.usec;
        let jpeg = buffer[..len].to_vec();
        let budget = *self.budget.get_or_init(|| usb_budget(self.usb.as_deref()?, self.fps));
        Ok(Frame { jpeg, monotonic_us, usb_load: budget.map(|budget| len as f64 / budget as f64) })
    }

    fn apply(&mut self, controls: &Controls) -> anyhow::Result<()> {
        let auto_exposure = controls.auto_exposure.map(|mode| match mode {
            AutoExposure::Manual => 1,
            AutoExposure::AperturePriority => 3,
        });
        self.set(AUTO_EXPOSURE, auto_exposure).context("auto_exposure")?;
        let manual =
            auto_exposure.or_else(|| self.defaults.get(&AUTO_EXPOSURE).copied()) == Some(1);
        if manual {
            self.set(EXPOSURE_TIME_ABSOLUTE, controls.exposure_time_absolute.map(i64::from))
                .context("exposure_time_absolute")?;
        }
        self.set(GAIN, controls.gain.map(i64::from)).context("gain")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_endpoint_sizes_from_a_swyft_cameras_descriptors() {
        #[rustfmt::skip]
        let descriptors = [
            // Device, then the control interface and its interrupt endpoint.
            &[0x12, 0x01, 0x00, 0x02, 0xef, 0x02, 0x01, 0x40, 0xda, 0x0b, 0x35, 0x30, 0x01, 0x00, 0x03, 0x01, 0x02, 0x01][..],
            &[0x09, 0x04, 0x00, 0x00, 0x01, 0x0e, 0x01, 0x00, 0x05],
            &[0x07, 0x05, 0x83, 0x03, 0x10, 0x00, 0x06],
            // A class-specific descriptor, then the streaming interface's alternate settings 3, 4, and 7.
            &[0x06, 0x24, 0x0d, 0x01, 0x01, 0x04],
            &[0x09, 0x04, 0x01, 0x03, 0x01, 0x0e, 0x02, 0x00, 0x00],
            &[0x07, 0x05, 0x81, 0x05, 0x00, 0x04, 0x01],
            &[0x09, 0x04, 0x01, 0x04, 0x01, 0x0e, 0x02, 0x00, 0x00],
            &[0x07, 0x05, 0x81, 0x05, 0x00, 0x0b, 0x01],
            &[0x09, 0x04, 0x01, 0x07, 0x01, 0x0e, 0x02, 0x00, 0x00],
            &[0x07, 0x05, 0x81, 0x05, 0x00, 0x14, 0x01],
        ]
        .concat();
        // 0x0400 is one 1024-byte transaction; 0x0b00 is two of 768; 0x1400 is three of 1024.
        assert_eq!(endpoint(&descriptors, 1, 3), Some((1024, 1)));
        assert_eq!(endpoint(&descriptors, 1, 4), Some((1536, 1)));
        assert_eq!(endpoint(&descriptors, 1, 7), Some((3072, 1)));
        assert_eq!(endpoint(&descriptors, 0, 0), Some((16, 6)));
        assert_eq!(endpoint(&descriptors, 1, 5), None);
    }
}
