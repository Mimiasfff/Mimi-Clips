//! FFmpeg emits an initialization section followed by independently decodable
//! fragments. Retain only the rolling window. A save shares immutable fragments
//! with the writer so recording never waits for an export.
use std::{
    collections::VecDeque,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    process::Stdio,
    sync::Arc,
};

enum Storage {
    Memory(Vec<u8>),
    Disk(tempfile::TempPath),
}
struct Fragment {
    bytes: usize,
    start: u64,
    data: Storage,
}
pub struct Ring {
    header: Vec<u8>,
    fragments: VecDeque<Arc<Fragment>>,
    seconds: u64,
    disk: Option<PathBuf>,
}

pub struct Snapshot {
    header: Vec<u8>,
    fragments: Vec<Arc<Fragment>>,
}

// Read mdat directly into the end of the fragment. Copying a second
// multi-megabyte allocation every second wastes memory bandwidth.
fn append_box(input: &mut impl Read, data: &mut Vec<u8>) -> io::Result<[u8; 4]> {
    let mut head = [0; 8];
    input.read_exact(&mut head)?;
    let size = u32::from_be_bytes(head[..4].try_into().unwrap()) as usize;
    if !(8..=128 * 1024 * 1024).contains(&size) {
        return Err(io::Error::other("Invalid MP4 box length"));
    }
    let start = data.len();
    data.reserve_exact(size);
    data.extend_from_slice(&head);
    data.resize(start + size, 0);
    input.read_exact(&mut data[start + 8..])?;
    Ok(head[4..].try_into().unwrap())
}

// The first traf is video (mapped first, timescale 90000). tfdt is in
// decode order, so scene-change keyframes don't shorten the replay window.
fn box_payload<'a>(mut data: &'a [u8], tag: &[u8; 4]) -> Option<&'a [u8]> {
    while data.len() >= 8 {
        let size = u32::from_be_bytes(data[..4].try_into().ok()?) as usize;
        if size < 8 || size > data.len() {
            return None;
        }
        if &data[4..8] == tag {
            return Some(&data[8..size]);
        }
        data = &data[size..];
    }
    None
}
fn decode_time(moof: &[u8]) -> Option<u64> {
    let tfdt = box_payload(box_payload(moof.get(8..)?, b"traf")?, b"tfdt")?;
    if *tfdt.first()? == 1 {
        Some(u64::from_be_bytes(tfdt.get(4..12)?.try_into().ok()?))
    } else {
        Some(u32::from_be_bytes(tfdt.get(4..8)?.try_into().ok()?) as u64)
    }
}

/// Maps the recording's clock to real time. A fragment comes out just after
/// the next one starts, so each arrival bounds when that moment was
/// recorded; the lowest recent bound is the closest.
#[derive(Default)]
pub struct Clock {
    arrived: Option<f64>,
    bounds: VecDeque<f64>,
}

impl Clock {
    /// The fragment that starts `start` seconds into the recording arrived at
    /// `now`, in Unix seconds.
    pub fn arrived(&mut self, start: f64, now: f64) {
        if let Some(prev) = self.arrived {
            self.bounds.push_back(prev - start);
            if self.bounds.len() > 120 {
                self.bounds.pop_front();
            }
        }
        self.arrived = Some(now);
    }

    /// When the moment `t` seconds into the recording was recorded, in Unix seconds.
    pub fn real(&self, t: f64) -> Option<f64> {
        self.bounds.iter().copied().reduce(f64::min).map(|c| c + t)
    }
}

impl Ring {
    pub fn new(seconds: u32, disk: Option<PathBuf>) -> Self {
        Self { header: vec![], fragments: VecDeque::new(), seconds: seconds.max(1) as u64, disk }
    }
    pub fn read_fragment(&mut self, input: &mut impl Read) -> io::Result<()> {
        loop {
            let mut data = Vec::new();
            match &append_box(input, &mut data)? {
                b"ftyp" | b"moov" => self.header.extend(data),
                b"moof" => {
                    let start = decode_time(&data).ok_or_else(|| io::Error::other("Missing video timestamp"))?;
                    if &append_box(input, &mut data)? != b"mdat" {
                        return Err(io::Error::other("Missing video data"));
                    }
                    let bytes = data.len();
                    let data = if let Some(dir) = &self.disk {
                        let mut file = tempfile::NamedTempFile::new_in(dir)?;
                        file.write_all(&data)?;
                        Storage::Disk(file.into_temp_path())
                    } else {
                        Storage::Memory(data)
                    };
                    self.fragments.push_back(Arc::new(Fragment { bytes, start, data }));
                    while self.fragments.get(1).is_some_and(|f| f.start + 90000 * self.seconds <= start + 90000) {
                        self.fragments.pop_front();
                    }
                    return Ok(());
                }
                b"mfra" => return Err(io::ErrorKind::UnexpectedEof.into()),
                _ => {}
            }
        }
    }
    /// Where the newest fragment starts, in seconds of the recording.
    pub fn newest_start(&self) -> Option<f64> {
        self.fragments.back().map(|f| f.start as f64 / 90_000.0)
    }
    pub fn stats(&self) -> (usize, usize) {
        (self.fragments.len(), self.fragments.iter().map(|f| f.bytes).sum())
    }
    pub fn snapshot(&self, seconds: u32) -> Option<Snapshot> {
        // Use the same keyframe boundary as eviction without shortening the live ring.
        let end = self.fragments.back()?.start + 90_000;
        let start = end.saturating_sub(u64::from(seconds.max(1)) * 90_000);
        let first = self.fragments.iter().rposition(|f| f.start <= start).unwrap_or(0);
        Some(Snapshot { header: self.header.clone(), fragments: self.fragments.range(first..).cloned().collect() })
    }
}

impl Snapshot {
    /// Where the saved video starts, in seconds of the recording.
    pub fn start(&self) -> Option<f64> {
        self.fragments.first().map(|f| f.start as f64 / 90_000.0)
    }
    fn write_to(&self, mut out: impl Write) -> io::Result<()> {
        out.write_all(&self.header)?;
        for fragment in &self.fragments {
            match &fragment.data {
                Storage::Memory(data) => out.write_all(data)?,
                Storage::Disk(file) => {
                    io::copy(&mut std::fs::File::open(file)?, &mut out)?;
                }
            }
        }
        Ok(())
    }
    pub fn save(&self, dir: &Path) -> io::Result<PathBuf> {
        let output = tempfile::Builder::new().prefix("Replay_").suffix(".mp4").tempfile_in(dir)?.into_temp_path();
        let mut child = crate::process::command("ffmpeg")
            .args([
                "-v",
                "error",
                "-y",
                "-nostdin",
                "-i",
                "pipe:0",
                "-map",
                "0",
                "-c",
                "copy",
                "-avoid_negative_ts",
                "make_zero",
                "-movflags",
                "+faststart",
            ])
            .arg(&output)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()?;
        let mut err = child.stderr.take().unwrap();
        let errors = std::thread::spawn(move || {
            let mut s = String::new();
            let _ = err.read_to_string(&mut s);
            s
        });
        let written = self.write_to(child.stdin.take().unwrap());
        let status = child.wait()?;
        let errors = errors.join().unwrap_or_default();
        if !status.success() {
            return Err(io::Error::other(format!("Cannot save replay: {errors}")));
        }
        written?;
        if !crate::media::probe(&output).is_some_and(|p| p.duration > 0.0 && p.width > 0) {
            return Err(io::Error::other("Replay has no video. Check ffprobe."));
        }
        output.keep().map_err(|e| e.error)
    }
}
