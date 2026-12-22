use super::ring::{Fragment, Snapshot};
use std::{
    io::{self, Read, Write},
    path::{Path, PathBuf},
    process::Stdio,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
        mpsc::{SyncSender, sync_channel},
    },
    thread::JoinHandle,
};

const WAITING: usize = 60;

pub struct Tape {
    feed: SyncSender<Arc<Fragment>>,
    worker: JoinHandle<io::Result<PathBuf>>,
    pub first: f64,
}

pub fn file_name() -> String {
    format!("{}{}.mp4", crate::config::SESSION_PREFIX, jiff::ZonedDateTime::now().strftime("%Y-%m-%d_%H-%M-%S%.3f"))
}

impl Tape {
    pub fn start(dir: &Path, begin: Snapshot, written: Arc<AtomicU64>) -> io::Result<Tape> {
        let first = begin.start().unwrap_or_default();
        let output = dir.join(file_name());
        let mut child = crate::process::command("ffmpeg")
            .args(["-v", "error", "-y", "-i", "pipe:0", "-map", "0", "-c", "copy", "-avoid_negative_ts", "make_zero"])
            .args(["-movflags", "+frag_keyframe+hybrid_fragmented"])
            .arg(&output)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()?;
        let (feed, fragments) = sync_channel::<Arc<Fragment>>(WAITING);
        let worker = std::thread::spawn(move || {
            let mut err = child.stderr.take().ok_or_else(|| io::Error::other("FFmpeg has no error output"))?;
            let errors = std::thread::spawn(move || {
                let mut s = String::new();
                let _ = err.read_to_string(&mut s);
                s
            });
            let written_all = (|| {
                let mut pipe = child.stdin.take().ok_or_else(|| io::Error::other("FFmpeg has no input"))?;
                begin.write_to(&mut pipe)?;
                drop(begin);
                for fragment in fragments {
                    fragment.write_to(&mut pipe)?;
                    written.fetch_add(fragment.bytes() as u64, Ordering::Relaxed);
                }
                pipe.flush()
            })();
            let status = child.wait()?;
            let errors = errors.join().unwrap_or_default();
            if !status.success() || written_all.is_err() {
                let playable = crate::media::probe(&output).is_some_and(|p| p.duration > 0.0);
                if !playable {
                    let _ = std::fs::remove_file(&output);
                    return Err(io::Error::other(format!("Cannot write the recording: {}", errors.trim())));
                }
            }
            Ok(output)
        });
        Ok(Tape { feed, worker, first })
    }

    pub fn push(&self, fragment: Arc<Fragment>) -> bool {
        self.feed.try_send(fragment).is_ok()
    }

    pub fn finish(self) -> io::Result<PathBuf> {
        drop(self.feed);
        self.worker.join().unwrap_or_else(|_| Err(io::Error::other("The recording stopped unexpectedly")))
    }
}
