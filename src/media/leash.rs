use crate::hold::Hold;
use std::process::{Child, ChildStdin, ChildStdout, Command};
use std::sync::{Arc, Mutex};

static ONE_BY_ONE: Mutex<()> = Mutex::new(());

#[derive(Default)]
struct Tied {
    cut: bool,
    child: Option<Child>,
}

#[derive(Clone, Default)]
pub struct Leash(Arc<Mutex<Tied>>);

impl Leash {
    pub fn start(&self, cmd: &mut Command) -> bool {
        let _turn = ONE_BY_ONE.hold();
        if self.is_cut() {
            return false;
        }
        let Ok(mut child) = cmd.spawn() else { return false };
        let mut tied = self.0.hold();
        if tied.cut {
            drop(tied);
            let _ = child.kill();
            let _ = child.wait();
            return false;
        }
        tied.child = Some(child);
        true
    }

    pub fn is_cut(&self) -> bool {
        self.0.hold().cut
    }

    pub fn output(&self) -> Option<ChildStdout> {
        self.0.hold().child.as_mut()?.stdout.take()
    }

    pub fn input(&self) -> Option<ChildStdin> {
        self.0.hold().child.as_mut()?.stdin.take()
    }

    pub fn end(&self, now: bool) -> bool {
        let Some(mut child) = self.0.hold().child.take() else { return false };
        if now {
            let _ = child.kill();
        }
        child.wait().is_ok_and(|s| s.success())
    }

    pub fn cut(&self) {
        let mut tied = self.0.hold();
        tied.cut = true;
        if let Some(mut child) = tied.child.take() {
            let _ = child.kill();
            std::thread::spawn(move || child.wait());
        }
    }
}
