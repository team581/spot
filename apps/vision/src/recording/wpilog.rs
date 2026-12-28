//! Rolling segments spool payloads to disk. Keep their offsets until the enable window closes.
use std::collections::{BTreeMap, HashMap};
use std::fs::File;
use std::io::{BufWriter, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

struct Record {
    name: Arc<str>,
    time: i64,
    range: std::ops::Range<usize>,
    video_key: Option<bool>,
}

#[derive(Default)]
pub(super) struct Index(Vec<Record>);

pub(super) struct Spool {
    file: BufWriter<File>,
    index: Index,
}

impl Spool {
    pub fn new(path: &Path) -> std::io::Result<Self> {
        Ok(Self { file: BufWriter::new(File::create_new(path)?), index: Index::default() })
    }

    pub fn push(
        &mut self,
        name: &str,
        time: i64,
        data: &[u8],
        video_key: Option<bool>,
    ) -> std::io::Result<()> {
        let offset = self.index.0.last().map_or(0, |r| r.range.end);
        self.file.write_all(data)?;
        self.index.0.push(Record {
            name: name.into(),
            time,
            range: offset..offset + data.len(),
            video_key,
        });
        Ok(())
    }

    pub fn close(mut self) -> std::io::Result<Arc<Index>> {
        self.file.flush()?;
        Ok(Arc::new(self.index))
    }
}

// WPILOG 1.0 permits fixed-width entry IDs, sizes and timestamps (4, 4 and 8 bytes).
const HEADER: u64 = 17;
fn record(out: &mut impl Write, id: u32, time: i64, data: &[u8]) -> std::io::Result<()> {
    out.write_all(&[0x7f])?;
    out.write_all(&id.to_le_bytes())?;
    out.write_all(&(data.len() as u32).to_le_bytes())?;
    out.write_all(&time.to_le_bytes())?;
    out.write_all(data)
}

fn start_entry(
    out: &mut impl Write,
    id: u32,
    name: &str,
    kind: &str,
    time: i64,
) -> std::io::Result<()> {
    let mut start = vec![0];
    start.extend(id.to_le_bytes());
    for value in [name, kind, ""] {
        start.extend((value.len() as u32).to_le_bytes());
        start.extend(value.as_bytes());
    }
    record(out, 0, time, &start)
}

pub(super) fn merge(
    inputs: &[(PathBuf, Arc<Index>)],
    temporary: &Path,
    output: &Path,
    start: i64,
    end: i64,
) -> anyhow::Result<()> {
    let mut out = BufWriter::new(File::create_new(temporary)?);
    // The optional extra header points to the first video record for range-based replay.
    out.write_all(b"WPILOG\x00\x01\x10\0\0\0")?;
    out.write_all(b"0000000000000000")?;
    let mut entries = HashMap::new();
    let mut frames = BTreeMap::<&str, Vec<_>>::new();
    let mut offset = 0;
    let mut video = Vec::new();
    for (path, index) in inputs {
        let bytes = std::fs::read(path)?;
        let mut selected = Vec::new();
        for r in &index.0 {
            let name = &*r.name;
            if r.time > end || (r.time < start && !matches!(name, "/spot/config" | "/spot/field")) {
                continue;
            }
            let next = entries.len() as u32 + 1;
            let id = match entries.entry(name) {
                std::collections::hash_map::Entry::Occupied(e) => *e.get(),
                std::collections::hash_map::Entry::Vacant(e) => {
                    // The trim may have removed this camera's preceding IDR.
                    if r.video_key == Some(false) {
                        continue;
                    }
                    let kind = if r.video_key.is_some() { "video:h264" } else { "json" };
                    start_entry(&mut out, next, name, kind, r.time)?;
                    *e.insert(next)
                }
            };
            if let Some(key) = r.video_key {
                let stream = frames.entry(name).or_default();
                selected.push((id, r));
                stream.push((r.time, offset + HEADER, r.range.len(), key));
                offset += HEADER + r.range.len() as u64;
            } else {
                record(&mut out, id, r.time, &bytes[r.range.clone()])?;
            }
        }
        video.push((path, selected));
    }
    let id = entries.len() as u32 + 1;
    start_entry(&mut out, id, "/spot/replay", "json", end)?;
    record(&mut out, id, end, &serde_json::to_vec(&frames)?)?;
    let video_start = out.stream_position()?;
    for (path, selected) in video {
        let bytes = std::fs::read(path)?;
        for (id, r) in selected {
            record(&mut out, id, r.time, &bytes[r.range.clone()])?;
        }
    }
    out.seek(SeekFrom::Start(12))?;
    write!(out, "{video_start:016}")?;
    out.flush()?;
    drop(out);
    std::fs::rename(temporary, output)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recording::{FrameResult, Recorder};

    #[test]
    fn trimmed_streams_start_at_idrs_and_index_complete_frames() {
        let dir = std::env::temp_dir().join(format!("spot-video-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let recorder = Recorder::new(&dir);
        {
            let mut state = recorder.state.lock().unwrap();
            recorder.rotate(&mut state, 0);
            state.write("/spot/config", 0, br#"{"cameras":{},"ignored_tags":[4]}"#, None);
        }
        let mut cameras = HashMap::new();
        // These names would collide if detections and video shared a namespace.
        for (camera, level) in [("Cameras", 50), ("detections", 150)] {
            for i in 0..=35 {
                let time = 1_000_000 + i * 33_333;
                let (width, height) =
                    if i >= 33 && camera == "Cameras" { (1280, 720) } else { (64, 48) };
                recorder.write_frame(
                    &mut cameras,
                    FrameResult {
                        camera: camera.into(),
                        monotonic_us: time + 3_600_000_000,
                        gray: vec![level + i as u8; (width * height) as usize],
                        jpeg: vec![],
                        width,
                        height,
                        detections: vec![],
                        used_tags: vec![],
                        estimate: None,
                        charuco: None,
                    },
                    Some(time),
                );
            }
        }
        recorder.shutdown();
        let output = dir.join("test.wpilog");
        {
            let state = recorder.state.lock().unwrap();
            let segment = &state.segments[0];
            merge(
                &[(segment.path.clone(), segment.index.clone())],
                &dir.join("tmp"),
                &output,
                1_900_000,
                2_150_000,
            )
            .unwrap();
        }
        let bytes = std::fs::read(&output).unwrap();
        assert_eq!(&bytes[..8], b"WPILOG\0\x01");
        let base: usize = std::str::from_utf8(&bytes[12..28]).unwrap().parse().unwrap();
        let mut pos = 28;
        let mut names = HashMap::new();
        let mut frames = BTreeMap::<&str, Vec<_>>::new();
        let mut index = serde_json::Value::Null;
        let mut config = false;
        let mut video_entries = 0;
        while pos < bytes.len() {
            let id = u32::from_le_bytes(bytes[pos + 1..pos + 5].try_into().unwrap());
            let size = u32::from_le_bytes(bytes[pos + 5..pos + 9].try_into().unwrap()) as usize;
            let time = i64::from_le_bytes(bytes[pos + 9..pos + 17].try_into().unwrap());
            pos += 17;
            let payload = &bytes[pos..pos + size];
            if id == 0 {
                let entry = u32::from_le_bytes(payload[1..5].try_into().unwrap());
                assert_eq!(payload[0], 0);
                let len = u32::from_le_bytes(payload[5..9].try_into().unwrap()) as usize;
                let name = std::str::from_utf8(&payload[9..9 + len]).unwrap();
                if name.starts_with("/Cameras/") {
                    assert_eq!(&payload[9 + len..], b"\x0a\0\0\0video:h264\0\0\0\0");
                    video_entries += 1;
                }
                names.insert(entry, name);
            } else {
                match names[&id] {
                    "/spot/config" => config = true,
                    "/spot/replay" => index = serde_json::from_slice(payload).unwrap(),
                    name if name.starts_with("/Cameras/") => {
                        let stream = frames.entry(name).or_default();
                        let key =
                            stream.is_empty() || (name == "/Cameras/Cameras" && stream.len() == 3);
                        assert!(
                            payload.starts_with(&[0, 0, 0, 1]) || payload.starts_with(&[0, 0, 1])
                        );
                        let types: Vec<_> = payload
                            .windows(4)
                            .filter(|n| n[..3] == [0, 0, 1])
                            .map(|n| n[3] & 31)
                            .collect();
                        if stream.is_empty() {
                            assert_eq!(time, 1_999_990);
                        }
                        if key {
                            assert!(types.starts_with(&[7, 8]) && types.ends_with(&[5]));
                        } else {
                            assert_eq!(types, [1]);
                        }
                        stream.push((time, pos - base, size, key));
                    }
                    _ => {}
                }
            }
            pos += size;
        }
        assert!(config);
        assert_eq!(video_entries, 2);
        for camera in ["/Cameras/Cameras", "/Cameras/detections"] {
            assert_eq!(frames[camera].len(), 5);
        }
        assert_eq!(index, serde_json::to_value(frames).unwrap());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
