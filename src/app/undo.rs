use super::*;
use crate::library::{Gone, from_trash};
use std::sync::mpsc::TryRecvError;

const MOST: usize = 20;
const BUSY: &str = "Bringing it back…";

struct Batch {
    n: u64,
    gone: Vec<Gone>,
    mine: bool,
}

#[derive(Default)]
pub(super) struct Undo {
    batches: Vec<Batch>,
    last: u64,
    coming: Vec<(Batch, Receiver<Result<(), String>>)>,
}

fn clips(n: usize) -> String {
    if n == 1 { "1 clip".into() } else { format!("{n} clips") }
}

fn is_back(back: &[Gone], mine: bool) -> String {
    let spared = if mine { "" } else { ", and cleanup leaves it alone from now on" };
    match back {
        [one] => format!("“{}” is back{spared}", one.meta.title_of(&one.path)),
        _ => format!("{} are back{}", clips(back.len()), spared.replace("leaves it", "leaves them")),
    }
}

impl App {
    pub(super) fn trashed(&mut self, gone: Vec<Gone>, text: String, mine: bool) {
        let undo = &mut self.undo;
        undo.last += 1;
        undo.batches.push(Batch { n: undo.last, gone, mine });
        let over = undo.batches.len().saturating_sub(MOST);
        undo.batches.drain(..over);
        self.toasts.push(Toast { undo: Some(undo.last), ..Toast::new(text, DIM(), LONG_TOAST) });
    }

    pub(super) fn undo_last_trash(&mut self) {
        if let Some(n) = self.undo.batches.iter().rev().find(|b| b.mine).map(|b| b.n) {
            self.bring_back(n);
        }
    }

    pub(super) fn bring_back(&mut self, n: u64) {
        self.toasts.retain(|t| t.undo != Some(n));
        let Some(at) = self.undo.batches.iter().position(|b| b.n == n) else { return };
        let batch = self.undo.batches.remove(at);
        let files: Vec<PathBuf> = batch.gone.iter().flat_map(|g| &g.files).cloned().collect();
        let (tx, rx) = channel();
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(from_trash(&files));
            ctx.request_repaint();
        });
        self.undo.coming.push((batch, rx));
        self.toasts.push(Toast::new(BUSY, DIM(), 60.0));
    }

    pub(super) fn poll_undo(&mut self) {
        for (batch, rx) in std::mem::take(&mut self.undo.coming) {
            match rx.try_recv() {
                Ok(result) => self.is_out_of_the_trash(batch, result),
                Err(TryRecvError::Empty) => self.undo.coming.push((batch, rx)),
                Err(TryRecvError::Disconnected) => self.is_out_of_the_trash(batch, Err("something went wrong".into())),
            }
        }
    }

    fn is_out_of_the_trash(&mut self, Batch { gone, mine, .. }: Batch, result: Result<(), String>) {
        self.toasts.retain(|t| t.text != BUSY);
        let (back, lost): (Vec<Gone>, Vec<Gone>) = gone.into_iter().partition(|g| g.path.exists());
        if !back.is_empty() {
            self.toast(is_back(&back, mine), GREEN());
            self.lib.add_many(back.into_iter().map(|g| (g.path, ClipMeta { spared: g.meta.spared || !mine, ..g.meta })).collect());
            self.refresh_disk(true);
        }
        if !lost.is_empty() {
            let gone = if lost.len() == 1 { "it isn't in the trash any more" } else { "they aren't in the trash any more" };
            let why = result.err().unwrap_or_else(|| gone.into());
            self.toast(format!("Couldn't bring back {}: {why}", clips(lost.len())), RED());
        }
    }
}
