//! Removes MimiClip from this computer from inside the app.
//!
//! MimiClip writes its settings and log as it closes, so nothing is deleted
//! while it runs. `start` writes a list of what to remove and a small helper
//! script to a temporary folder. The helper waits for MimiClip to exit,
//! removes everything on the list and then deletes itself.
//!
//! Only things MimiClip made are listed: its own settings, data and cache
//! folders, its launch-at-login entry, its program files and, if asked, the
//! clips, screenshots and exports in the library. Other files in the clips
//! folder, or in the folder a portable copy runs from, are left alone.

use std::path::{Path, PathBuf};

/// One thing for the helper to remove.
#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    /// Delete this file.
    File(PathBuf),
    /// Delete this folder and everything in it. Only MimiClip's own folders.
    Tree(PathBuf),
    /// Delete this folder if it's empty by then.
    EmptyDir(PathBuf),
    /// Windows: run Setup's uninstaller silently.
    Uninstaller(PathBuf),
    /// Windows: delete this key under HKEY_CURRENT_USER.
    RegistryKey(String),
}

/// How the program itself is removed.
#[derive(Clone, Debug, PartialEq)]
pub enum Program {
    /// Setup's uninstaller removes it, with its shortcuts and its entry in
    /// Installed apps.
    Uninstaller(PathBuf),
    /// Delete these files, then these folders if they're empty.
    Files { files: Vec<PathBuf>, dirs: Vec<PathBuf> },
    /// This copy can't be removed from here. The reason, for the user.
    Keep(String),
}

impl Program {
    pub fn summary(&self) -> String {
        match self {
            Program::Uninstaller(_) => "The program, its shortcuts and its entry in Installed apps".into(),
            Program::Files { files, .. } => format!("The program files ({})", files.len()),
            Program::Keep(why) => why.clone(),
        }
    }
}

/// The files a portable Windows copy ships with (the same list Setup removes).
#[cfg_attr(unix, allow(dead_code))]
const WINDOWS_FILES: &[&str] = &[
    "MimiClip.exe",
    "ffmpeg.exe",
    "ffprobe.exe",
    "ffmpeg-nvenc.exe",
    "WINDOWS.md",
    "MimiClip-Quick-Start.txt",
    r"Licenses\FFmpeg-LICENSE",
    r"Licenses\FFmpeg-README.txt",
    r"Licenses\FFmpeg-NVENC-LICENSE",
    r"Licenses\FFmpeg-NVENC-README.txt",
    r"Licenses\Inter-OFL.txt",
    r"Licenses\JetBrainsMono-OFL.txt",
    r"Licenses\LICENSE",
    r"Licenses\MimiClip-Source.zip",
];

/// Windows: an installed copy uses Setup's uninstaller. A portable copy (a
/// folder laid out like the release ZIP) deletes its own files. Anything else,
/// such as a development build, stays.
#[cfg_attr(unix, allow(dead_code))]
pub fn windows_program(exe: &Path, installed: Option<&Path>, exists: impl Fn(&Path) -> bool) -> Program {
    let Some(dir) = exe.parent() else { return Program::Keep(keep_text()) };
    let same = |a: &Path, b: &Path| {
        let norm = |p: &Path| p.to_string_lossy().trim_end_matches(['\\', '/']).replace('/', "\\").to_lowercase();
        norm(a) == norm(b)
    };
    let uninstaller = dir.join("Uninstall.exe");
    if installed.is_some_and(|i| same(i, dir)) && exists(&uninstaller) {
        return Program::Uninstaller(uninstaller);
    }
    if exists(&dir.join("ffmpeg.exe")) && exists(&dir.join(r"Licenses\LICENSE")) {
        let files = WINDOWS_FILES.iter().map(|f| dir.join(f)).filter(|p| exists(p)).collect();
        return Program::Files { files, dirs: vec![dir.join("Licenses"), dir.to_path_buf()] };
    }
    Program::Keep(keep_text())
}

/// Linux: a copy installed with `./install.sh` removes the program, its
/// launcher and its icon, as `./install.sh uninstall` does.
#[cfg_attr(windows, allow(dead_code))]
pub fn linux_program(exe: &Path, flatpak: bool, exists: impl Fn(&Path) -> bool) -> Program {
    if flatpak {
        return Program::Keep("The Flatpak stays. Remove it from your software centre, or with flatpak uninstall.".into());
    }
    let in_bin = exe.file_name().is_some_and(|n| n == "mimiclip") && exe.parent().and_then(Path::file_name).is_some_and(|n| n == "bin");
    let Some(prefix) = exe.parent().and_then(Path::parent).filter(|_| in_bin) else { return Program::Keep(keep_text()) };
    let launcher = prefix.join("share/applications/io.github.mimiasfff.MimiClip.desktop");
    if !exists(&launcher) {
        return Program::Keep(keep_text());
    }
    let icon = prefix.join("share/pixmaps/mimiclip.png");
    let files = [exe.to_path_buf(), launcher, icon].into_iter().filter(|p| exists(p)).collect();
    Program::Files { files, dirs: Vec::new() }
}

fn keep_text() -> String {
    "This copy wasn't installed with Setup or install.sh, so its program files stay. Delete them yourself.".into()
}

/// How this copy would be removed.
pub fn this_program() -> Program {
    let Ok(exe) = std::env::current_exe() else { return Program::Keep(keep_text()) };
    #[cfg(windows)]
    {
        if crate::desktop::profile().is_some() {
            return Program::Keep("A test profile is in use (MIMICLIP_PROFILE), so the program stays.".into());
        }
        windows_program(&exe, crate::desktop::install_location().as_deref(), |p| p.exists())
    }
    #[cfg(unix)]
    {
        linux_program(&exe, std::env::var_os("FLATPAK_ID").is_some(), |p| p.exists())
    }
}

/// MimiClip's own folders: settings, library data and saved pictures, and
/// the cache (thumbnails, logs, replay buffer).
pub fn own_folders() -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = Vec::new();
    for dir in [crate::config::config_dir(), crate::config::data_dir(), crate::config::cache_dir()] {
        if is_own_folder(&dir) && !v.contains(&dir) {
            v.push(dir);
        }
    }
    v
}

/// Only an absolute folder named for MimiClip, or one inside a test profile,
/// is ever removed whole.
fn is_own_folder(dir: &Path) -> bool {
    if !dir.is_absolute() {
        return false;
    }
    #[cfg(windows)]
    if let Some(profile) = crate::desktop::profile()
        && dir.starts_with(&profile)
        && dir != profile
    {
        return true;
    }
    dir.file_name().is_some_and(|n| n.eq_ignore_ascii_case("mimiclip"))
}

/// The library's files that are inside `root`, the clips folder, and the
/// webcam file saved next to any of them.
pub fn clip_files(clips: &[PathBuf], root: &Path) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> =
        clips.iter().filter(|c| root.is_absolute() && c.starts_with(root) && c.as_path() != root).cloned().collect();
    let cams: Vec<PathBuf> = files.iter().map(|c| crate::webcam::sidecar(c)).filter(|c| c.is_file()).collect();
    files.extend(cams);
    files
}

/// Everything to remove, in order.
pub fn steps(program: &Program, folders: &[PathBuf], clips: &[PathBuf], clips_root: Option<&Path>, registry: &[String]) -> Vec<Step> {
    let mut v = Vec::new();
    match program {
        Program::Uninstaller(p) => v.push(Step::Uninstaller(p.clone())),
        Program::Files { files, dirs } => {
            v.extend(files.iter().cloned().map(Step::File));
            v.extend(dirs.iter().cloned().map(Step::EmptyDir));
        }
        Program::Keep(_) => {}
    }
    v.extend(folders.iter().cloned().map(Step::Tree));
    v.extend(registry.iter().cloned().map(Step::RegistryKey));
    if let Some(root) = clips_root {
        v.extend(clips.iter().cloned().map(Step::File));
        v.push(Step::Tree(root.join(crate::editor::SHARE_DIR)));
        // The folders those clips were in (game folders and so on), deepest
        // first, then the clips folder itself: each only if it's now empty.
        let mut dirs: Vec<PathBuf> = Vec::new();
        for clip in clips {
            let mut d = clip.parent();
            while let Some(dir) = d.filter(|d| d.starts_with(root)) {
                if !dirs.iter().any(|x| x == dir) {
                    dirs.push(dir.to_path_buf());
                }
                d = dir.parent();
            }
        }
        if !dirs.iter().any(|x| x == root) {
            dirs.push(root.to_path_buf());
        }
        dirs.sort_by_key(|d| std::cmp::Reverse(d.components().count()));
        v.extend(dirs.into_iter().map(Step::EmptyDir));
    }
    v
}

/// The list the helper reads: one `kind<TAB>target` line per step. A path
/// with a tab or line break in it is left out rather than misread.
pub fn manifest(steps: &[Step]) -> String {
    let mut out = String::new();
    for step in steps {
        let (kind, target) = match step {
            Step::File(p) => ("file", p.to_string_lossy()),
            Step::Tree(p) => ("tree", p.to_string_lossy()),
            Step::EmptyDir(p) => ("emptydir", p.to_string_lossy()),
            Step::Uninstaller(p) => ("uninstaller", p.to_string_lossy()),
            Step::RegistryKey(k) => ("regkey", k.as_str().into()),
        };
        if target.is_empty() || target.contains(['\t', '\n', '\r']) {
            continue;
        }
        out.push_str(kind);
        out.push('\t');
        out.push_str(&target);
        out.push('\n');
    }
    out
}

/// Writes the list and the helper, and starts the helper. The caller quits
/// right after; the helper waits for that.
pub fn start(steps: &[Step]) -> Result<(), String> {
    let work = std::env::temp_dir().join(format!("mimiclip-uninstall-{}", std::process::id()));
    std::fs::create_dir_all(&work).map_err(|e| e.to_string())?;
    let list = work.join("remove.txt");
    std::fs::write(&list, manifest(steps)).map_err(|e| e.to_string())?;
    let pid = std::process::id().to_string();
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let script = work.join("uninstall.ps1");
        std::fs::write(&script, WINDOWS_HELPER).map_err(|e| e.to_string())?;
        std::process::Command::new("powershell.exe")
            .args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-WindowStyle", "Hidden", "-File"])
            .arg(&script)
            .arg("-WaitPid")
            .arg(&pid)
            .arg("-List")
            .arg(&list)
            .creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .map(drop)
            .map_err(|e| format!("Couldn't start the uninstaller: {e}"))
    }
    #[cfg(unix)]
    {
        let script = work.join("uninstall.sh");
        std::fs::write(&script, UNIX_HELPER).map_err(|e| e.to_string())?;
        let ok = crate::process::spawn_detached(std::process::Command::new("sh").arg(&script).arg(&pid).arg(&list));
        if ok { Ok(()) } else { Err("Couldn't start the uninstaller.".into()) }
    }
}

/// Runs after MimiClip has quit. Retries for a while, since closing
/// recorders can hold files for a moment.
#[cfg_attr(unix, allow(dead_code))]
pub const WINDOWS_HELPER: &str = r#"param([int]$WaitPid, [string]$List)
Wait-Process -Id $WaitPid -Timeout 120 -ErrorAction SilentlyContinue
Start-Sleep -Milliseconds 500
function Remove-Retrying([string]$Path, [switch]$Recurse) {
    for ($i = 0; $i -lt 20; $i++) {
        if (-not (Test-Path -LiteralPath $Path)) { return }
        try { Remove-Item -LiteralPath $Path -Force -Recurse:$Recurse -ErrorAction Stop; return } catch { Start-Sleep -Milliseconds 500 }
    }
}
foreach ($line in [IO.File]::ReadAllLines($List)) {
    $kind, $target = $line -split "`t", 2
    if (-not $target) { continue }
    switch ($kind) {
        'uninstaller' { if (Test-Path -LiteralPath $target) { Start-Process -FilePath $target -ArgumentList '/S' -Wait } }
        'file' { Remove-Retrying $target }
        'tree' { Remove-Retrying $target -Recurse }
        'emptydir' {
            if ((Test-Path -LiteralPath $target) -and -not (Get-ChildItem -LiteralPath $target -Force | Select-Object -First 1)) {
                Remove-Item -LiteralPath $target -Force -ErrorAction SilentlyContinue
            }
        }
        'regkey' { Remove-Item -LiteralPath ('Registry::HKEY_CURRENT_USER\' + $target) -Recurse -Force -ErrorAction SilentlyContinue }
    }
}
Remove-Item -LiteralPath (Split-Path -Parent $List) -Recurse -Force -ErrorAction SilentlyContinue
"#;

#[cfg_attr(windows, allow(dead_code))]
pub const UNIX_HELPER: &str = r#"#!/bin/sh
pid=$1
list=$2
while kill -0 "$pid" 2>/dev/null; do sleep 0.2; done
sleep 0.5
tab=$(printf '\t')
while IFS="$tab" read -r kind target; do
    [ -n "$target" ] || continue
    case $kind in
        file) rm -f -- "$target" ;;
        tree) rm -rf -- "$target" ;;
        emptydir) rmdir -- "$target" 2>/dev/null ;;
    esac
done < "$list"
if command -v update-desktop-database >/dev/null 2>&1; then
    update-desktop-database "${XDG_DATA_HOME:-$HOME/.local/share}/applications" 2>/dev/null
fi
rm -rf -- "$(dirname -- "$list")"
"#;

#[cfg(test)]
mod tests {
    use super::*;

    fn exists_in(files: &[&str]) -> impl Fn(&Path) -> bool {
        let files: Vec<PathBuf> = files.iter().map(PathBuf::from).collect();
        move |p: &Path| files.iter().any(|f| f == p)
    }

    #[cfg(windows)]
    #[test]
    fn windows_copies() {
        let exe = Path::new(r"C:\Users\a\AppData\Local\Programs\MimiClip\MimiClip.exe");
        let installed = Path::new(r"C:\Users\a\AppData\Local\Programs\MimiClip\");
        let has = exists_in(&[r"C:\Users\a\AppData\Local\Programs\MimiClip\Uninstall.exe"]);
        assert_eq!(
            windows_program(exe, Some(installed), has),
            Program::Uninstaller(PathBuf::from(r"C:\Users\a\AppData\Local\Programs\MimiClip\Uninstall.exe"))
        );

        let exe = Path::new(r"D:\Tools\MimiClip\MimiClip.exe");
        let has = exists_in(&[r"D:\Tools\MimiClip\MimiClip.exe", r"D:\Tools\MimiClip\ffmpeg.exe", r"D:\Tools\MimiClip\Licenses\LICENSE"]);
        let Program::Files { files, dirs } = windows_program(exe, Some(installed), has) else { panic!("portable") };
        assert_eq!(files.len(), 3, "only files that are there");
        assert_eq!(dirs, [PathBuf::from(r"D:\Tools\MimiClip\Licenses"), PathBuf::from(r"D:\Tools\MimiClip")]);

        // A development build has no package layout around it.
        let exe = Path::new(r"D:\build\target\debug\mimiclip.exe");
        assert!(matches!(windows_program(exe, None, exists_in(&[r"D:\build\target\debug\mimiclip.exe"])), Program::Keep(_)));
    }

    #[cfg(unix)]
    #[test]
    fn linux_copies() {
        let exe = Path::new("/home/a/.local/bin/mimiclip");
        let has = exists_in(&["/home/a/.local/bin/mimiclip", "/home/a/.local/share/applications/io.github.mimiasfff.MimiClip.desktop"]);
        let Program::Files { files, .. } = linux_program(exe, false, has) else { panic!("install.sh copy") };
        assert_eq!(files.len(), 2);
        assert!(matches!(linux_program(exe, true, exists_in(&[])), Program::Keep(_)));
        let dev = Path::new("/home/a/src/target/release/mimiclip");
        assert!(matches!(linux_program(dev, false, exists_in(&["/home/a/src/target/release/mimiclip"])), Program::Keep(_)));
    }

    #[test]
    fn clips_only_inside_the_folder_and_folders_only_if_empty() {
        let root = std::env::temp_dir().join("clips-root");
        let inside = root.join("Some Game").join("a.mp4");
        let shot = root.join("b.png");
        let outside = std::env::temp_dir().join("elsewhere").join("c.mp4");
        let chosen = clip_files(&[inside.clone(), shot.clone(), outside], &root);
        assert_eq!(chosen, [inside.clone(), shot.clone()]);

        let steps = steps(&Program::Keep(String::new()), &[], &chosen, Some(&root), &[]);
        assert_eq!(
            steps,
            [
                Step::File(inside),
                Step::File(shot),
                Step::Tree(root.join(crate::editor::SHARE_DIR)),
                Step::EmptyDir(root.join("Some Game")),
                Step::EmptyDir(root.clone()),
            ]
        );
        // Without the option, clips aren't touched at all.
        assert!(super::steps(&Program::Keep(String::new()), &[], &chosen, None, &[]).is_empty());
    }

    #[test]
    fn manifest_skips_paths_it_cant_write() {
        let good = std::env::temp_dir().join("a b");
        let text = manifest(&[Step::File(good.clone()), Step::File(PathBuf::from("bad\nname")), Step::RegistryKey(r"Software\X".into())]);
        assert_eq!(text, format!("file\t{}\nregkey\tSoftware\\X\n", good.display()));
    }

    #[test]
    fn only_own_folders_are_removed_whole() {
        assert!(!is_own_folder(Path::new("mimiclip")), "relative");
        assert!(!is_own_folder(&std::env::temp_dir()), "not ours");
        assert!(is_own_folder(&std::env::temp_dir().join("mimiclip")));
    }

    /// Runs the real helper on a scratch folder and checks what's left.
    #[test]
    fn helper_removes_only_what_is_listed() {
        let base = std::env::temp_dir().join(format!("mimiclip-uninstall-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let own = base.join("mimiclip");
        let clips = base.join("Clips");
        std::fs::create_dir_all(own.join("logs")).unwrap();
        std::fs::create_dir_all(clips.join("Game")).unwrap();
        std::fs::create_dir_all(clips.join("Mine")).unwrap();
        for f in [own.join("logs/current.log"), clips.join("Game/a.mp4"), clips.join("b.mp4"), clips.join("Mine/keep.txt")] {
            std::fs::write(f, "x").unwrap();
        }
        let chosen = clip_files(&[clips.join("Game/a.mp4"), clips.join("b.mp4")], &clips);
        let list = base.join("work").join("remove.txt");
        std::fs::create_dir_all(list.parent().unwrap()).unwrap();
        std::fs::write(&list, manifest(&steps(&Program::Keep(String::new()), std::slice::from_ref(&own), &chosen, Some(&clips), &[])))
            .unwrap();

        // A process id that has already exited, so the helper doesn't wait.
        let done = std::process::Command::new(if cfg!(windows) { "cmd" } else { "true" })
            .args(if cfg!(windows) { &["/c", "exit"][..] } else { &[][..] })
            .spawn()
            .unwrap();
        let pid = done.id().to_string();
        let mut done = done;
        done.wait().unwrap();
        #[cfg(windows)]
        let status = {
            let script = base.join("work").join("uninstall.ps1");
            std::fs::write(&script, WINDOWS_HELPER).unwrap();
            std::process::Command::new("powershell.exe")
                .args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-File"])
                .arg(&script)
                .args(["-WaitPid", &pid, "-List"])
                .arg(&list)
                .status()
                .unwrap()
        };
        #[cfg(unix)]
        let status = {
            let script = base.join("work").join("uninstall.sh");
            std::fs::write(&script, UNIX_HELPER).unwrap();
            std::process::Command::new("sh").arg(&script).arg(&pid).arg(&list).status().unwrap()
        };
        assert!(status.success());
        assert!(!own.exists(), "MimiClip's folder is gone");
        assert!(!clips.join("Game").exists(), "an emptied game folder is gone");
        assert!(!clips.join("b.mp4").exists());
        assert!(clips.join("Mine/keep.txt").exists(), "other files stay");
        assert!(clips.exists(), "the clips folder stays while it has other files");
        assert!(!base.join("work").exists(), "the helper cleans up after itself");
        let _ = std::fs::remove_dir_all(&base);
    }
}
