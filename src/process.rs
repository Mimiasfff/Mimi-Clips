use std::io::{BufRead, BufReader, Read};
use std::process::{Command, Stdio};
#[cfg(windows)]
mod standby;
#[cfg(windows)]
pub use standby::wanted;

pub fn lines(from: impl Read) -> impl Iterator<Item = String> {
    BufReader::new(from).split(b'\n').map_while(Result::ok).map(|l| String::from_utf8_lossy(&l).trim_end_matches('\r').to_string())
}

pub fn everything(mut from: impl Read) -> String {
    let mut all = vec![];
    let _ = from.read_to_end(&mut all);
    String::from_utf8_lossy(&all).into_owned()
}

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
    standby::wanted(program);
    plain(program)
}

#[cfg(windows)]
fn plain(program: &str) -> Command {
    use std::os::windows::process::CommandExt;
    let bundled = std::env::current_exe().ok().map(|p| p.with_file_name(format!("{program}.exe")));
    let mut cmd = match bundled.filter(|p| p.is_file()) {
        Some(path) => Command::new(path),
        None => Command::new(program),
    };
    cmd.creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW);
    cmd
}

#[cfg(unix)]
pub fn step_back(cmd: &mut Command) {
    use std::os::unix::process::CommandExt;
    unsafe {
        cmd.pre_exec(|| {
            libc::setpriority(libc::PRIO_PROCESS, 0, 10);
            Ok(())
        });
    }
}

#[cfg(windows)]
pub fn step_back(cmd: &mut Command) {
    use std::os::windows::process::CommandExt;
    use windows_sys::Win32::System::Threading::{BELOW_NORMAL_PRIORITY_CLASS, CREATE_NO_WINDOW};
    cmd.creation_flags(CREATE_NO_WINDOW | BELOW_NORMAL_PRIORITY_CLASS);
}

pub fn in_background(program: &str) -> Command {
    let mut cmd = command(program);
    step_back(&mut cmd);
    cmd
}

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

#[cfg(windows)]
pub fn powershell(script: &std::path::Path) -> Command {
    use std::os::windows::process::CommandExt;
    let mut cmd = Command::new("powershell.exe");
    cmd.env_remove("PSModulePath");
    cmd.args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-WindowStyle", "Hidden", "-File"]).arg(script);
    cmd.creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW);
    cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    cmd
}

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

#[cfg(test)]
mod tests {
    #[test]
    fn a_strange_letter_does_not_end_the_reading() {
        let text: &[u8] = b"first\r\nna\xEFve\nlast";
        assert_eq!(super::lines(text).collect::<Vec<_>>(), ["first", "na\u{FFFD}ve", "last"]);
    }
}
