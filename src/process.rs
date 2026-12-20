//! Starting helper programs (ffmpeg, ffprobe, gpu-screen-recorder …).

use std::process::Command;
#[cfg(unix)]
use std::process::Stdio;

/// A command for a helper MimiClip waits on. If MimiClip quits or crashes,
/// the helper gets SIGINT, so no encoder keeps running in the background
/// (ffmpeg and gpu-screen-recorder stop cleanly on SIGINT).
///
/// The signal fires when the *thread* that started the helper ends, so start
/// these from the thread that also waits for them (every caller does).
#[cfg(unix)]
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

#[cfg(windows)]
pub fn command(program: &str) -> Command {
    use std::os::windows::process::CommandExt;
    let bundled = std::env::current_exe().ok().map(|p| p.with_file_name(format!("{program}.exe")));
    let mut cmd = match bundled.filter(|p| p.is_file()) {
        Some(path) => Command::new(path),
        None => Command::new(program),
    };
    cmd.creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW);
    cmd
}

/// Run a desktop helper (file manager, notification, sound) in the
/// background and reap it when it exits. These are meant to outlive us.
#[cfg(unix)]
pub fn spawn_detached(cmd: &mut Command) -> bool {
    match cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn() {
        Ok(mut child) => {
            std::thread::spawn(move || child.wait());
            true
        }
        Err(_) => false,
    }
}

// Never search PATH for the optional NVENC helper. Probe and record with
// the same file, including when the app is launched from another folder.
#[cfg(windows)]
pub fn compat_path() -> std::path::PathBuf {
    std::env::current_exe().expect("running Windows executable").with_file_name("ffmpeg-nvenc.exe")
}

#[cfg(windows)]
pub fn compat_command() -> Command {
    use std::os::windows::process::CommandExt;
    let mut cmd = Command::new(compat_path());
    cmd.creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW);
    cmd
}
