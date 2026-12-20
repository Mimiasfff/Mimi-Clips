//! Starting helper programs (ffmpeg, ffprobe, gpu-screen-recorder …).

use std::process::{Command, Stdio};

/// A command for a helper MimiClip waits on. If MimiClip quits or crashes,
/// the helper gets SIGINT, so no encoder keeps running in the background
/// (ffmpeg and gpu-screen-recorder stop cleanly on SIGINT).
///
/// The signal fires when the *thread* that started the helper ends, so start
/// these from the thread that also waits for them (every caller does).
pub fn command(program: &str) -> Command {
    use std::os::unix::process::CommandExt;
    let mut cmd = Command::new(program);
    unsafe {
        cmd.pre_exec(|| {
            libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGINT);
            Ok(())
        });
    }
    cmd
}

/// Run a desktop helper (file manager, notification, sound) in the
/// background and reap it when it exits. These are meant to outlive us.
pub fn spawn_detached(cmd: &mut Command) -> bool {
    match cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn() {
        Ok(mut child) => {
            std::thread::spawn(move || child.wait());
            true
        }
        Err(_) => false,
    }
}
