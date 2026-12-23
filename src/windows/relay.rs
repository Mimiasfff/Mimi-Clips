use std::{
    collections::VecDeque,
    io::{self, Write},
    sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError},
    thread,
};

const REAL_SOUND: usize = 2000;
const BATCH: usize = 8;
const GATHER: usize = 4;

#[derive(Default)]
struct Waiting {
    silent: usize,
    sound: VecDeque<Vec<u8>>,
    size: usize,
    late: bool,
    closed: bool,
}

#[derive(Default)]
struct Shared {
    waiting: Mutex<Waiting>,
    wake: Condvar,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Waiting> {
        self.waiting.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

pub struct Relay {
    shared: Arc<Shared>,
    longest: usize,
}

impl Relay {
    pub fn new(mut pipe: impl Write + Send + 'static, longest: usize, too_late: impl FnOnce() + Send + 'static) -> Self {
        let shared = Arc::new(Shared::default());
        let ours = shared.clone();
        thread::spawn(move || {
            if pass_on(&ours, &mut pipe) {
                too_late();
            }
        });
        Self { shared, longest }
    }
}

fn pass_on(shared: &Shared, pipe: &mut impl Write) -> bool {
    let mut out = Vec::new();
    loop {
        out.clear();
        {
            let idle = |w: &mut Waiting| !w.late && !w.closed && w.silent == 0 && w.sound.len() < GATHER;
            let mut w = shared.wake.wait_while(shared.lock(), idle).unwrap_or_else(PoisonError::into_inner);
            if w.late {
                return true;
            }
            if w.silent > 0 {
                let blocks = w.silent.min(BATCH);
                w.silent -= blocks;
                out.resize(blocks * w.size, 0);
            } else {
                let blocks = w.sound.len().min(BATCH);
                w.sound.drain(..blocks).for_each(|block| out.extend(block));
            }
        }
        if out.is_empty() {
            return false;
        }
        if pipe.write_all(&out).is_err() {
            shared.lock().closed = true;
            return false;
        }
    }
}

impl Write for Relay {
    fn write(&mut self, block: &[u8]) -> io::Result<usize> {
        let mut w = self.shared.lock();
        if w.closed {
            return Err(io::ErrorKind::BrokenPipe.into());
        }
        if !w.late {
            w.size = block.len();
            w.sound.push_back(block.to_vec());
            if w.sound.len() > REAL_SOUND {
                w.sound.pop_front();
                w.silent += 1;
            }
            if w.silent + w.sound.len() > self.longest {
                *w = Waiting { late: true, ..Default::default() };
            }
            if w.late || w.silent > 0 || w.sound.len() >= GATHER {
                self.shared.wake.notify_one();
            }
        }
        Ok(block.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Drop for Relay {
    fn drop(&mut self) {
        self.shared.lock().closed = true;
        self.shared.wake.notify_one();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::{Sender, channel};
    use std::time::Duration;

    struct Gate {
        open: Arc<(Mutex<bool>, Condvar)>,
        heard: Vec<u8>,
        done: Sender<Vec<u8>>,
    }

    impl Write for Gate {
        fn write(&mut self, data: &[u8]) -> io::Result<usize> {
            let (lock, wake) = &*self.open;
            drop(wake.wait_while(lock.lock().unwrap(), |open| !*open).unwrap());
            self.heard.extend(data);
            Ok(data.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    impl Drop for Gate {
        fn drop(&mut self) {
            let _ = self.done.send(std::mem::take(&mut self.heard));
        }
    }

    fn numbers(count: u16, longest: usize) -> (Vec<u16>, bool) {
        let open = Arc::new((Mutex::new(false), Condvar::new()));
        let (done, heard) = channel();
        let (late, gave_up) = channel();
        let gate = Gate { open: open.clone(), heard: vec![], done };
        let mut relay = Relay::new(gate, longest, move || late.send(()).unwrap());
        for n in 1..=count {
            relay.write_all(&n.to_le_bytes()).unwrap();
        }
        *open.0.lock().unwrap() = true;
        open.1.notify_all();
        drop(relay);
        let heard = heard.recv_timeout(Duration::from_secs(5)).unwrap();
        let numbers = heard.as_chunks::<2>().0.iter().map(|b| u16::from_le_bytes(*b)).collect();
        (numbers, gave_up.recv_timeout(Duration::from_secs(5)).is_ok())
    }

    #[test]
    fn sound_waits_while_the_picture_stands_still() {
        assert_eq!(numbers(500, 6000), ((1..=500).collect(), false));
    }

    #[test]
    fn a_long_wait_keeps_the_newest_sound_and_the_timing() {
        let (heard, late) = numbers(2500, 6000);
        assert!(!late && heard.len() == 2500, "{} blocks", heard.len());
        assert!(heard[500..].iter().copied().eq(501..=2500), "the last 20 seconds are all there");
        assert!(heard.iter().zip(1..).all(|(h, n)| *h == n || *h == 0));
        assert!(heard.contains(&0), "older sound became silence");
    }

    #[test]
    fn a_screen_that_stays_off_ends_the_wait() {
        let (heard, late) = numbers(300, 100);
        assert!(late && heard.len() <= BATCH, "{} blocks", heard.len());
    }
}
