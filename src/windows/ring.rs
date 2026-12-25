use std::{
    collections::VecDeque,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    process::Stdio,
    sync::Arc,
};

const SECOND: u64 = 90_000;

enum Storage {
    Memory(Vec<u8>),
    Disk(tempfile::TempPath),
}
pub struct Fragment {
    bytes: usize,
    start: u64,
    length: u64,
    pictures: u32,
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
    input.take(size as u64 - 8).read_to_end(data)?;
    if data.len() != start + size {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    Ok(head[4..].try_into().unwrap())
}

fn word(data: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(data.get(at..at + 4)?.try_into().ok()?))
}

fn boxes(mut data: &[u8]) -> impl Iterator<Item = (&[u8], &[u8])> {
    std::iter::from_fn(move || {
        let size = word(data, 0)? as usize;
        let found = (data.get(4..8)?, data.get(8..size)?);
        data = &data[size..];
        Some(found)
    })
}

fn box_payload<'a>(data: &'a [u8], tag: &[u8; 4]) -> Option<&'a [u8]> {
    boxes(data).find(|(t, _)| t == tag).map(|(_, payload)| payload)
}

fn pictures(moof: &[u8]) -> Option<(u32, u64)> {
    let track = box_payload(moof.get(8..)?, b"traf")?;
    let head = box_payload(track, b"tfhd")?;
    let flags = word(head, 0)?;
    let usual = if flags & 8 != 0 { word(head, 8 + if flags & 1 != 0 { 8 } else { 0 } + if flags & 2 != 0 { 4 } else { 0 })? } else { 0 };
    let (mut count, mut length) = (0, 0);
    for (_, run) in boxes(track).filter(|(t, _)| t == b"trun") {
        let flags = word(run, 0)?;
        let pictures = word(run, 4)?;
        let first = 8 + 4 * (flags & 0b101).count_ones() as usize;
        let step = 4 * (flags >> 8 & 0xf).count_ones() as usize;
        for i in 0..pictures as usize {
            length += u64::from(if flags & 0x100 != 0 { word(run, first + i * step)? } else { usual });
        }
        count += pictures;
    }
    Some((count, length))
}
fn decode_time(moof: &[u8]) -> Option<u64> {
    let tfdt = box_payload(box_payload(moof.get(8..)?, b"traf")?, b"tfdt")?;
    if *tfdt.first()? == 1 {
        Some(u64::from_be_bytes(tfdt.get(4..12)?.try_into().ok()?))
    } else {
        Some(u32::from_be_bytes(tfdt.get(4..8)?.try_into().ok()?) as u64)
    }
}

pub struct Clock {
    origin: f64,
    arrived: Option<f64>,
    bounds: VecDeque<f64>,
    usual: Option<f64>,
}

impl Clock {
    pub fn new(origin: f64) -> Self {
        Self { origin, arrived: None, bounds: VecDeque::new(), usual: None }
    }

    fn lowest(&self) -> Option<f64> {
        self.bounds.iter().copied().reduce(f64::min)
    }

    pub fn arrived(&mut self, start: f64, now: f64) {
        if let Some(prev) = self.arrived {
            self.bounds.push_back(prev - start);
            if self.bounds.len() > 120 {
                self.bounds.pop_front();
            }
        }
        self.arrived = Some(now);
        if self.usual.is_none() && self.bounds.len() >= 60 {
            self.usual = self.lowest();
        }
    }

    pub fn real(&self, t: f64) -> f64 {
        let drift = self.usual.zip(self.lowest()).map_or(0.0, |(before, now)| now - before);
        self.origin + drift + t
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
                    let (pictures, length) = pictures(&data).unwrap_or((0, SECOND));
                    let data = if let Some(dir) = &self.disk {
                        let mut file = tempfile::NamedTempFile::new_in(dir)?;
                        file.write_all(&data)?;
                        Storage::Disk(file.into_temp_path())
                    } else {
                        Storage::Memory(data)
                    };
                    self.fragments.push_back(Arc::new(Fragment { bytes, start, length, pictures, data }));
                    self.trim();
                    return Ok(());
                }
                b"mfra" => return Err(io::ErrorKind::UnexpectedEof.into()),
                _ => {}
            }
        }
    }
    pub fn newest_start(&self) -> Option<f64> {
        self.fragments.back().map(|f| f.start as f64 / SECOND as f64)
    }
    pub fn newest(&self) -> Option<Arc<Fragment>> {
        self.fragments.back().cloned()
    }
    pub fn header(&self) -> &[u8] {
        &self.header
    }
    pub fn keep(&mut self, seconds: u32) {
        self.seconds = u64::from(seconds.max(1));
        self.trim();
    }
    fn trim(&mut self) {
        let Some(end) = self.fragments.back().map(|f| f.start + f.length) else { return };
        while self.fragments.get(1).is_some_and(|f| f.start + SECOND * self.seconds <= end) {
            self.fragments.pop_front();
        }
    }
    pub fn stats(&self) -> (usize, usize) {
        (self.fragments.len(), self.fragments.iter().map(|f| f.bytes).sum())
    }
    pub fn snapshot(&self, seconds: u32) -> Option<Snapshot> {
        let end = self.fragments.back().map(|f| f.start + f.length)?;
        let start = end.saturating_sub(u64::from(seconds.max(1)) * SECOND);
        let first = self.fragments.iter().rposition(|f| f.start <= start).unwrap_or(0);
        Some(Snapshot { header: self.header.clone(), fragments: self.fragments.range(first..).cloned().collect() })
    }
}

impl Fragment {
    pub fn bytes(&self) -> usize {
        self.bytes
    }
    pub fn pictures(&self) -> u32 {
        self.pictures
    }
    pub fn seconds(&self) -> f64 {
        self.length as f64 / SECOND as f64
    }
    pub fn write_to(&self, out: &mut impl Write) -> io::Result<()> {
        match &self.data {
            Storage::Memory(data) => out.write_all(data),
            Storage::Disk(file) => io::copy(&mut std::fs::File::open(file)?, out).map(|_| ()),
        }
    }
}

impl Snapshot {
    pub fn start(&self) -> Option<f64> {
        self.fragments.first().map(|f| f.start as f64 / SECOND as f64)
    }
    pub fn write_to(&self, mut out: impl Write) -> io::Result<()> {
        out.write_all(&self.header)?;
        for fragment in &self.fragments {
            fragment.write_to(&mut out)?;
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
