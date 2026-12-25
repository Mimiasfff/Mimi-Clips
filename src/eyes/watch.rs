use super::cut::Crop;
use super::{Eyes, Stream, Wanted};
use crate::diagnostics as log;
use crate::hold::Hold;
use crate::recorder::Fragment;
use std::io::{Result, Write};
use std::process::Stdio;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Receiver, SyncSender, TrySendError, sync_channel};
use std::sync::{Arc, Mutex};

const WAITING: usize = 4;

type Piece = (Arc<Fragment>, f64);

pub struct Eye {
    eyes: Arc<Eyes>,
    size: (u32, u32),
    turn: Option<u32>,
    feed: Option<SyncSender<Piece>>,
}

impl Eye {
    pub fn new(eyes: Arc<Eyes>, size: (u32, u32)) -> Eye {
        Eye { eyes, size, turn: None, feed: None }
    }

    pub fn see(&mut self, header: &[u8], newest: Option<Arc<Fragment>>, starts: f64) {
        let turn = self.eyes.turn.load(Ordering::Acquire);
        if self.turn != Some(turn) {
            self.turn = Some(turn);
            let wanted = self.eyes.wanted.hold().clone();
            self.feed = (!wanted.is_empty()).then(|| open(self.eyes.clone(), wanted, header.to_vec(), self.size));
        }
        if let (Some(feed), Some(piece)) = (&self.feed, newest)
            && let Err(TrySendError::Disconnected(_)) = feed.try_send((piece, starts))
        {
            log::warn("Moments", "Looking at the recording stopped");
            self.feed = None;
        }
    }
}

fn open(eyes: Arc<Eyes>, wanted: Vec<Wanted>, header: Vec<u8>, size: (u32, u32)) -> SyncSender<Piece> {
    let (feed, pieces) = sync_channel(WAITING);
    std::thread::spawn(move || {
        log::info("Moments", format!("Looking for {} things in the recording", wanted.len()));
        if watch(&eyes, &wanted, &header, size, pieces).is_err() {
            log::warn("Moments", "The recording couldn't be looked at");
        }
    });
    feed
}

fn watch(eyes: &Eyes, wanted: &[Wanted], header: &[u8], size: (u32, u32), pieces: Receiver<Piece>) -> Result<()> {
    let areas: Vec<_> = wanted.iter().map(|w| (w.area, w.grid)).collect();
    let crop = Crop::around(&areas, size);
    let mut child = crate::process::in_background("ffmpeg")
        .args(["-hide_banner", "-nostats", "-threads", "1", "-skip_frame", "nokey", "-analyzeduration", "0", "-copyts"])
        .args(["-f", "mp4", "-i", "pipe:0", "-map", "0:v:0", "-vf", &crop.filter()])
        .args(["-fps_mode", "passthrough", "-threads", "1", "-flush_packets", "1", "-f", "rawvideo", "pipe:1"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let starts = Mutex::new(0.0);
    if let (Some(mut to), Some(mut stream)) = (child.stdin.take(), Stream::of(&mut child, crop)) {
        std::thread::scope(|s| {
            s.spawn(|| {
                let mut sent = to.write_all(header);
                for (piece, at) in pieces {
                    *starts.hold() = at;
                    sent = sent.and_then(|()| piece.write_to(&mut to)).and_then(|()| to.flush());
                    if sent.is_err() {
                        break;
                    }
                }
                drop(to);
            });
            while let Some(at) = stream.next() {
                let at = *starts.hold() + at;
                eyes.look_at(wanted, at, |w| crop.cut(&stream.rgb, size, w.area, w.grid));
            }
        });
    }
    child.wait().map(|_| ())
}
