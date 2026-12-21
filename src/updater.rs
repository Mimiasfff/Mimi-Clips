//! Downloading and installing a new MimiClip release from GitHub.
//!
//! Only runs when the user clicks "Download and install". Every download
//! comes from this project's GitHub releases over HTTPS and is checked
//! against the release's SHA256SUMS.txt before anything is installed.
//!
//! - **Linux:** the release's `MimiClip-<v>-Linux-<arch>.tar.gz` holds a
//!   prebuilt `bin/mimiclip`. It replaces this program's file once it has
//!   shown it runs here. Without one (or if it can't run on this system),
//!   the release's source is built with cargo, the way `install.sh` installs.
//! - **Windows:** an installed copy runs the release's Setup silently after
//!   MimiClip quits; a portable copy unpacks the release's ZIP over its own
//!   folder. Either way MimiClip opens again afterwards.
use crate::updates::{Asset, Release};
use sha2::{Digest, Sha256};
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const SUMS: &str = "SHA256SUMS.txt";

#[cfg_attr(windows, allow(dead_code))]
pub fn linux_asset(version: &str) -> String {
    format!("MimiClip-{version}-Linux-{}.tar.gz", std::env::consts::ARCH)
}
#[cfg_attr(unix, allow(dead_code))]
pub fn windows_setup_asset(version: &str) -> String {
    format!("MimiClip-{version}-Windows-x64-Setup.exe")
}
#[cfg_attr(unix, allow(dead_code))]
pub fn windows_portable_asset(version: &str) -> String {
    format!("MimiClip-{version}-Windows-x64-Portable.zip")
}

/// How this copy of MimiClip can update to a release.
#[cfg_attr(unix, allow(dead_code))]
#[derive(Clone, Debug, PartialEq)]
pub enum Plan {
    /// Replace `exe` with the release's prebuilt Linux build, or build the
    /// release's source if there is none (and cargo is available).
    Linux { binary: Option<(Asset, Asset)>, tag: String, cargo: Option<PathBuf>, exe: PathBuf },
    /// Run the release's installer after MimiClip quits.
    WindowsSetup { setup: Asset, sums: Asset, dir: PathBuf },
    /// Unpack the release's portable ZIP over `dir` after MimiClip quits.
    WindowsPortable { zip: Asset, sums: Asset, dir: PathBuf },
    /// This copy can't update itself; the text says why and what to do.
    Manual(String),
}

impl Plan {
    /// What the update will do, in a few words, for the Updates page.
    pub fn summary(&self) -> String {
        match self {
            Plan::Linux { binary: Some((a, _)), .. } => format!("Downloads {} and replaces this copy.", crate::media::human_size(a.size)),
            Plan::Linux { binary: None, .. } => "Builds the new version from its source with Rust. This takes a few minutes.".into(),
            Plan::WindowsSetup { setup, .. } => {
                format!("Downloads the installer ({}), then closes MimiClip to install it.", crate::media::human_size(setup.size))
            }
            Plan::WindowsPortable { zip, .. } => {
                format!("Downloads the portable ZIP ({}), then closes MimiClip to replace this folder.", crate::media::human_size(zip.size))
            }
            Plan::Manual(why) => why.clone(),
        }
    }
}

/// Decide how to update this copy, which is running from `exe`.
pub fn plan(rel: &Release, exe: &Path) -> Plan {
    let dir = exe.parent().unwrap_or(Path::new("."));
    #[cfg(windows)]
    {
        windows_plan(rel, exe, crate::desktop::install_location().as_deref(), writable(dir))
    }
    #[cfg(unix)]
    {
        linux_plan(rel, exe, writable(dir), std::env::var_os("FLATPAK_ID").is_some(), find_cargo())
    }
}

/// Linux: see [`Plan::Linux`].
#[cfg_attr(windows, allow(dead_code))]
pub fn linux_plan(rel: &Release, exe: &Path, writable: bool, flatpak: bool, cargo: Option<PathBuf>) -> Plan {
    let shown = exe.parent().unwrap_or(exe).display();
    if flatpak {
        return Plan::Manual("This copy came from Flatpak. Update it in your software centre or with `flatpak update`.".into());
    }
    if exe.components().any(|c| c.as_os_str() == "target")
        && exe.parent().and_then(Path::file_name).is_some_and(|d| d == "release" || d == "debug")
    {
        return Plan::Manual("This is a build from a source folder. Update it with `git pull --ff-only` and `./install.sh`.".into());
    }
    if !writable {
        return Plan::Manual(format!(
            "MimiClip is installed in {shown}, which this account can't change. Update it the way you installed it."
        ));
    }
    let binary = rel.asset(&linux_asset(&rel.version)).cloned().zip(rel.asset(SUMS).cloned());
    if binary.is_none() && cargo.is_none() {
        return Plan::Manual(
            "This release has no Linux download, and Rust isn't installed to build it. Install Rust from rustup.rs, or update from the source with `./install.sh`.".into(),
        );
    }
    Plan::Linux { binary, tag: rel.tag.clone(), cargo, exe: exe.to_path_buf() }
}

/// Windows: an installed copy (its folder is Setup's install location) uses
/// Setup; any other copy is portable.
#[cfg_attr(unix, allow(dead_code))]
pub fn windows_plan(rel: &Release, exe: &Path, installed: Option<&Path>, writable: bool) -> Plan {
    // Split on either slash, so this reads Windows paths on any system (tests run on Linux too).
    let dir = PathBuf::from(exe.to_string_lossy().rsplit_once(['\\', '/']).map_or("", |(d, _)| d));
    let sums = rel.asset(SUMS).cloned();
    let same = |a: &Path, b: &Path| {
        let norm = |p: &Path| p.to_string_lossy().trim_end_matches(['\\', '/']).replace('/', "\\").to_lowercase();
        norm(a) == norm(b)
    };
    let none = || Plan::Manual("This release has no Windows download yet. Open the release page to see what's there.".into());
    if installed.is_some_and(|i| same(i, &dir)) {
        return match (rel.asset(&windows_setup_asset(&rel.version)).cloned(), sums) {
            (Some(setup), Some(sums)) => Plan::WindowsSetup { setup, sums, dir },
            _ => none(),
        };
    }
    if !writable {
        return Plan::Manual(format!(
            "MimiClip is in {}, which this account can't change. Download the new version yourself.",
            dir.display()
        ));
    }
    match (rel.asset(&windows_portable_asset(&rel.version)).cloned(), sums) {
        (Some(zip), Some(sums)) => Plan::WindowsPortable { zip, sums, dir },
        _ => none(),
    }
}

fn writable(dir: &Path) -> bool {
    let probe = dir.join(format!(".mimiclip-write-test-{}", std::process::id()));
    let ok = std::fs::File::create(&probe).is_ok();
    let _ = std::fs::remove_file(&probe);
    ok
}

/// cargo on PATH, or in rustup's usual place (a desktop session's PATH
/// often leaves ~/.cargo/bin out).
#[cfg(unix)]
fn find_cargo() -> Option<PathBuf> {
    let on_path = std::env::var_os("PATH").and_then(|p| std::env::split_paths(&p).map(|d| d.join("cargo")).find(|c| c.is_file()));
    on_path.or_else(|| {
        let home = std::env::var_os("CARGO_HOME").map(PathBuf::from).or_else(|| dirs::home_dir().map(|h| h.join(".cargo")))?;
        Some(home.join("bin/cargo")).filter(|c| c.is_file())
    })
}

#[derive(Clone, Debug, PartialEq)]
pub enum Stage {
    Downloading {
        done: u64,
        total: u64,
    },
    Verifying,
    /// Building from source; the text is cargo's latest step.
    Building(String),
    Installing,
    Ready(Finish),
    Failed(String),
}

/// What's left once the update is downloaded.
#[derive(Clone, Debug, PartialEq)]
pub enum Finish {
    /// Linux: the new version is in place at this path. Restart to use it.
    Restart(PathBuf),
    /// Windows: run this installer once MimiClip has quit.
    Setup { package: PathBuf, dir: PathBuf },
    /// Windows: unpack this ZIP over `dir` once MimiClip has quit.
    Portable { package: PathBuf, dir: PathBuf },
}

/// An update being downloaded and prepared on a background thread.
pub struct Job {
    stage: Arc<Mutex<Stage>>,
    cancel: Arc<AtomicBool>,
    pub version: String,
}

impl Job {
    pub fn start(plan: Plan, version: String, ctx: eframe::egui::Context) -> Job {
        let stage = Arc::new(Mutex::new(Stage::Downloading { done: 0, total: 0 }));
        let cancel = Arc::new(AtomicBool::new(false));
        let (s, c, v) = (stage.clone(), cancel.clone(), version.clone());
        std::thread::spawn(move || {
            let set = |st: Stage| {
                *s.lock().unwrap() = st;
                ctx.request_repaint();
            };
            let work = crate::config::cache_dir().join("updates");
            let result = run(&plan, &v, &work, &set, &c);
            set(match result {
                Ok(f) => Stage::Ready(f),
                Err(_) if c.load(Ordering::Relaxed) => Stage::Failed("Cancelled.".into()),
                Err(e) => Stage::Failed(e),
            });
        });
        Job { stage, cancel, version }
    }
    pub fn stage(&self) -> Stage {
        self.stage.lock().unwrap().clone()
    }
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
    pub fn busy(&self) -> bool {
        !matches!(self.stage(), Stage::Ready(_) | Stage::Failed(_))
    }
}

type Set<'a> = &'a dyn Fn(Stage);

fn run(plan: &Plan, version: &str, work: &Path, set: Set, cancel: &AtomicBool) -> Result<Finish, String> {
    let _ = std::fs::remove_dir_all(work);
    std::fs::create_dir_all(work).map_err(|e| format!("Couldn't make the download folder: {e}"))?;
    match plan {
        Plan::Manual(why) => Err(why.clone()),
        Plan::WindowsSetup { setup, sums, dir } => {
            let package = fetch_verified(setup, sums, work, set, cancel)?;
            Ok(Finish::Setup { package, dir: dir.clone() })
        }
        Plan::WindowsPortable { zip, sums, dir } => {
            let package = fetch_verified(zip, sums, work, set, cancel)?;
            Ok(Finish::Portable { package, dir: dir.clone() })
        }
        Plan::Linux { binary, tag, cargo, exe } => {
            let mut prebuilt_problem = None;
            if let Some((archive, sums)) = binary {
                match prebuilt(archive, sums, version, work, set, cancel) {
                    Ok(bin) => {
                        set(Stage::Installing);
                        let done = install_binary(&bin, exe);
                        let _ = std::fs::remove_dir_all(work);
                        return done.map(|()| Finish::Restart(exe.clone()));
                    }
                    Err(e) if cancel.load(Ordering::Relaxed) => return Err(e),
                    Err(e) => prebuilt_problem = Some(e),
                }
            }
            let Some(cargo) = cargo else {
                return Err(prebuilt_problem.unwrap_or_else(|| "Rust isn't installed to build this release.".into()));
            };
            let bin = build_from_source(tag, version, cargo, work, set, cancel).map_err(|e| match &prebuilt_problem {
                Some(p) => format!("{p}\nBuilding it from source didn't work either: {e}"),
                None => e,
            })?;
            set(Stage::Installing);
            let done = install_binary(&bin, exe);
            // The build folder is about a gigabyte; don't leave the download or it behind.
            let _ = std::fs::remove_dir_all(work);
            done.map(|()| Finish::Restart(exe.clone()))
        }
    }
}

/// Download `asset` and check it against the release's checksums.
fn fetch_verified(asset: &Asset, sums: &Asset, work: &Path, set: Set, cancel: &AtomicBool) -> Result<PathBuf, String> {
    if let Some((free, _)) = crate::app::health::disk_space(work)
        && free < asset.size.saturating_mul(2) + (200 << 20)
    {
        return Err(format!("Not enough free space to download the update ({} needed).", crate::media::human_size(asset.size * 2)));
    }
    let list = fetch_text(&sums.url)?;
    let Some(expected) = checksum_for(&list, &asset.name) else {
        return Err(format!("The release's {SUMS} doesn't list {}, so it can't be checked.", asset.name));
    };
    let path = work.join(&asset.name);
    download(&asset.url, &path, asset.size, set, cancel)?;
    set(Stage::Verifying);
    let got = sha256_file(&path).map_err(|e| format!("Couldn't read the download: {e}"))?;
    if !got.eq_ignore_ascii_case(&expected) {
        let _ = std::fs::remove_file(&path);
        return Err(format!("{} didn't match its checksum, so it wasn't installed. Try again later.", asset.name));
    }
    Ok(path)
}

/// The prebuilt Linux program from the release's archive, once it has shown
/// it runs here and is the expected version.
fn prebuilt(archive: &Asset, sums: &Asset, version: &str, work: &Path, set: Set, cancel: &AtomicBool) -> Result<PathBuf, String> {
    let tarball = fetch_verified(archive, sums, work, set, cancel)?;
    unpack_prebuilt(&tarball, version, work)
}

fn unpack_prebuilt(tarball: &Path, version: &str, work: &Path) -> Result<PathBuf, String> {
    let out = work.join("unpacked");
    let _ = std::fs::create_dir_all(&out);
    let ok = std::process::Command::new("tar")
        .arg("-xzf")
        .arg(tarball)
        .arg("-C")
        .arg(&out)
        .stdin(Stdio::null())
        .status()
        .is_ok_and(|s| s.success());
    if !ok {
        return Err("Couldn't unpack the Linux download.".into());
    }
    let bin = find_file(&out, "mimiclip", 3).ok_or("The Linux download doesn't contain MimiClip.")?;
    check_version(&bin, version).map_err(|e| format!("The Linux download doesn't run on this system ({e})."))?;
    Ok(bin)
}

/// Build the release's source with cargo, as `install.sh` does.
fn build_from_source(tag: &str, version: &str, cargo: &Path, work: &Path, set: Set, cancel: &AtomicBool) -> Result<PathBuf, String> {
    const BUILD_SPACE: u64 = 3 << 30;
    if let Some((free, _)) = crate::app::health::disk_space(work)
        && free < BUILD_SPACE
    {
        return Err(format!(
            "Building needs about {} free, and only {} is free.",
            crate::media::human_size(BUILD_SPACE),
            crate::media::human_size(free)
        ));
    }
    let url = format!("{}/archive/refs/tags/{tag}.tar.gz", crate::updates::REPOSITORY);
    let tarball = work.join("source.tar.gz");
    download(&url, &tarball, 0, set, cancel)?;
    let src = work.join("source");
    let _ = std::fs::create_dir_all(&src);
    let ok = std::process::Command::new("tar")
        .arg("-xzf")
        .arg(&tarball)
        .arg("-C")
        .arg(&src)
        .stdin(Stdio::null())
        .status()
        .is_ok_and(|s| s.success());
    let root = std::fs::read_dir(&src)
        .ok()
        .and_then(|mut d| d.find_map(|e| e.ok().map(|e| e.path()).filter(|p| p.join("Cargo.toml").is_file())))
        .filter(|_| ok)
        .ok_or("Couldn't unpack the source.")?;
    set(Stage::Building("Starting the build…".into()));
    let target = work.join("build");
    let mut child = crate::process::command(&cargo.to_string_lossy())
        .args(["build", "--release", "--locked"])
        .current_dir(&root)
        .env("CARGO_TARGET_DIR", &target)
        .env("CARGO_TERM_COLOR", "never")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Couldn't start cargo: {e}"))?;
    // Progress is the number of packages compiled (Cargo.lock also lists
    // other systems' packages, so it can't give a total). The output is kept
    // for the error message if the build fails.
    let compiled = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let err = child.stderr.take().unwrap();
    let reader = {
        let compiled = compiled.clone();
        std::thread::spawn(move || {
            let mut lines = vec![];
            for l in BufReader::new(err).lines().map_while(Result::ok) {
                if l.trim_start().starts_with("Compiling ") {
                    compiled.fetch_add(1, Ordering::Relaxed);
                }
                lines.push(l);
            }
            lines
        })
    };
    let status = wait(&mut child, cancel, || {
        let n = compiled.load(Ordering::Relaxed);
        set(Stage::Building(format!("Building the new version… {n} parts compiled")));
    })?;
    let lines = reader.join().unwrap_or_default();
    if !status {
        let last: Vec<&str> = lines.iter().map(String::as_str).filter(|l| !l.trim().is_empty()).rev().take(4).collect();
        return Err(format!("The build failed:\n{}", last.into_iter().rev().collect::<Vec<_>>().join("\n")));
    }
    let bin = target.join("release/mimiclip");
    check_version(&bin, version)?;
    Ok(bin)
}

/// Wait for `child`, calling `tick` a few times a second; kill it on cancel.
fn wait(child: &mut Child, cancel: &AtomicBool, tick: impl Fn()) -> Result<bool, String> {
    loop {
        if cancel.load(Ordering::Relaxed) {
            let _ = child.kill();
            let _ = child.wait();
            return Err("Cancelled.".into());
        }
        if let Some(st) = child.try_wait().map_err(|e| e.to_string())? {
            return Ok(st.success());
        }
        tick();
        std::thread::sleep(Duration::from_millis(250));
    }
}

fn curl() -> std::process::Command {
    let mut c = crate::process::command("curl");
    c.args([
        "-q",
        "-fsSL",
        "--proto",
        "=https",
        "--proto-redir",
        "=https",
        "--retry",
        "2",
        "--connect-timeout",
        "20",
        "-A",
        "MimiClip-updater",
    ]);
    c
}

fn fetch_text(url: &str) -> Result<String, String> {
    let out = curl().args(["--max-time", "30", url]).stdin(Stdio::null()).output().map_err(|_| "curl isn't installed".to_string())?;
    if !out.status.success() {
        return Err(format!("Couldn't reach GitHub ({})", String::from_utf8_lossy(&out.stderr).trim()));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

fn download(url: &str, to: &Path, total: u64, set: Set, cancel: &AtomicBool) -> Result<(), String> {
    let part = to.with_extension("part");
    let _ = std::fs::remove_file(&part);
    set(Stage::Downloading { done: 0, total });
    let mut child = curl()
        .arg("-o")
        .arg(&part)
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|_| "curl isn't installed".to_string())?;
    let ok = wait(&mut child, cancel, || {
        let done = std::fs::metadata(&part).map_or(0, |m| m.len());
        set(Stage::Downloading { done, total });
    })
    .inspect_err(|_| {
        let _ = std::fs::remove_file(&part);
    })?;
    if !ok {
        let mut err = String::new();
        if let Some(mut e) = child.stderr.take() {
            let _ = e.read_to_string(&mut err);
        }
        let _ = std::fs::remove_file(&part);
        return Err(format!("The download failed ({})", err.trim()));
    }
    std::fs::rename(&part, to).map_err(|e| e.to_string())
}

/// The checksum `SHA256SUMS.txt` lists for `name` (`sha256sum` format).
pub fn checksum_for(list: &str, name: &str) -> Option<String> {
    list.lines().find_map(|l| {
        let (hash, file) = l.trim().split_once(char::is_whitespace)?;
        (file.trim().trim_start_matches('*') == name && hash.len() == 64 && hash.chars().all(|c| c.is_ascii_hexdigit()))
            .then(|| hash.to_lowercase())
    })
}

pub fn sha256_file(path: &Path) -> std::io::Result<String> {
    let mut f = std::fs::File::open(path)?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// Runs `bin --version` and checks it says `version`.
fn check_version(bin: &Path, version: &str) -> Result<(), String> {
    let out = std::process::Command::new(bin).arg("--version").stdin(Stdio::null()).output().map_err(|e| e.to_string())?;
    let said = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if out.status.success() && said == format!("mimiclip {version}") {
        Ok(())
    } else {
        let err = String::from_utf8_lossy(&out.stderr);
        Err(format!("expected version {version}, got {:?}", if said.is_empty() { err.trim() } else { &said }))
    }
}

/// Put `new` in place of `exe` in one step (a rename), so a running copy
/// keeps working and nothing is left half-written.
#[cfg(unix)]
fn install_binary(new: &Path, exe: &Path) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    let tmp = exe.with_file_name(format!(".mimiclip-update-{}", std::process::id()));
    let res = (|| {
        std::fs::copy(new, &tmp)?;
        std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o755))?;
        std::fs::rename(&tmp, exe)
    })();
    res.map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("Couldn't replace {}: {e}", exe.display())
    })
}
#[cfg(windows)]
fn install_binary(_new: &Path, _exe: &Path) -> Result<(), String> {
    Err("Not used on Windows.".into())
}

fn find_file(dir: &Path, name: &str, depth: u32) -> Option<PathBuf> {
    let entries: Vec<_> = std::fs::read_dir(dir).ok()?.flatten().map(|e| e.path()).collect();
    entries.iter().find(|p| p.is_file() && p.file_name().is_some_and(|n| n == name)).cloned().or_else(|| {
        if depth == 0 {
            return None;
        }
        entries.iter().filter(|p| p.is_dir()).find_map(|p| find_file(p, name, depth - 1))
    })
}

/// Hand over to the new version: starts a helper that waits for this
/// MimiClip to exit, installs if needed, and opens MimiClip again. The
/// caller quits right after.
pub fn finish(f: &Finish) -> Result<(), String> {
    #[cfg(unix)]
    {
        let Finish::Restart(exe) = f else { return Err("Not a Linux update.".into()) };
        // Wait for this process to go (so the new one isn't sent to it as a
        // second copy), then start the new version.
        let ok = crate::process::spawn_detached(
            std::process::Command::new("sh")
                .arg("-c")
                .arg(r#"while kill -0 "$1" 2>/dev/null; do sleep 0.2; done; exec "$2""#)
                .arg("mimiclip-restart")
                .arg(std::process::id().to_string())
                .arg(exe),
        );
        if ok { Ok(()) } else { Err("Couldn't restart MimiClip. Close and open it yourself to finish.".into()) }
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let (mode, package, dir) = match f {
            Finish::Setup { package, dir } => ("setup", package, dir),
            Finish::Portable { package, dir } => ("portable", package, dir),
            Finish::Restart(_) => return Err("Not a Windows update.".into()),
        };
        let script = package.with_file_name("install-update.ps1");
        std::fs::write(&script, WINDOWS_HELPER).map_err(|e| e.to_string())?;
        std::process::Command::new("powershell.exe")
            .args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-WindowStyle", "Hidden", "-File"])
            .arg(&script)
            .arg("-WaitPid")
            .arg(std::process::id().to_string())
            .arg("-Mode")
            .arg(mode)
            .arg("-Package")
            .arg(package)
            .arg("-AppDir")
            .arg(dir)
            .creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map(drop)
            .map_err(|e| format!("Couldn't start the installer: {e}"))
    }
}

/// Runs after MimiClip has quit: installs the update, then opens MimiClip
/// again (the old version if the update failed). Logs to update.log beside
/// the download.
#[cfg_attr(unix, allow(dead_code))]
pub const WINDOWS_HELPER: &str = r#"param([int]$WaitPid, [string]$Mode, [string]$Package, [string]$AppDir)
$ErrorActionPreference = 'Stop'
$log = Join-Path (Split-Path -Parent $Package) 'update.log'
Start-Transcript -LiteralPath $log -Force | Out-Null
try {
    Wait-Process -Id $WaitPid -Timeout 120 -ErrorAction SilentlyContinue
    # Let MimiClip's helpers (ffmpeg) finish closing too.
    $prefix = $AppDir.TrimEnd('\') + '\'
    $deadline = (Get-Date).AddSeconds(30)
    while ((Get-Date) -lt $deadline -and (Get-Process | Where-Object { $_.Path -and $_.Path.StartsWith($prefix, [StringComparison]::OrdinalIgnoreCase) })) {
        Start-Sleep -Milliseconds 300
    }
    if ($Mode -eq 'setup') {
        $p = Start-Process -FilePath $Package -ArgumentList '/S' -Wait -PassThru
        if ($p.ExitCode -ne 0) { throw "Setup exited with code $($p.ExitCode)." }
    } else {
        $tmp = Join-Path ([IO.Path]::GetTempPath()) ('MimiClip-update-' + [guid]::NewGuid().ToString('N'))
        Expand-Archive -LiteralPath $Package -DestinationPath $tmp
        $top = Get-ChildItem -LiteralPath $tmp -Directory | Select-Object -First 1
        if (-not $top -or -not (Test-Path -LiteralPath (Join-Path $top.FullName 'MimiClip.exe'))) { throw 'The update has no MimiClip.exe.' }
        Copy-Item -Path (Join-Path $top.FullName '*') -Destination $AppDir -Recurse -Force
        Remove-Item -LiteralPath $tmp -Recurse -Force
    }
    Remove-Item -LiteralPath $Package -Force -ErrorAction SilentlyContinue
    Write-Output 'Update installed.'
} catch {
    Write-Output "Update failed: $_"
} finally {
    Stop-Transcript | Out-Null
    Start-Process -FilePath (Join-Path $AppDir 'MimiClip.exe')
}
"#;

#[cfg(test)]
mod tests {
    use super::*;

    fn asset(name: &str) -> Asset {
        Asset { name: name.into(), url: format!("https://github.com/x/y/releases/download/1.0.0/{name}"), size: 1000 }
    }
    fn release(names: &[&str]) -> Release {
        Release {
            tag: "1.0.0".into(),
            version: "1.0.0".into(),
            name: String::new(),
            url: String::new(),
            notes: String::new(),
            prerelease: false,
            assets: names.iter().map(|n| asset(n)).collect(),
        }
    }

    #[test]
    fn linux_picks_prebuilt_then_source() {
        let exe = Path::new("/home/u/.local/bin/mimiclip");
        let cargo = Some(PathBuf::from("/usr/bin/cargo"));
        let both = release(&[&linux_asset("1.0.0"), SUMS]);
        assert!(matches!(linux_plan(&both, exe, true, false, None), Plan::Linux { binary: Some(_), .. }));
        let none = release(&[SUMS]);
        assert!(matches!(linux_plan(&none, exe, true, false, cargo.clone()), Plan::Linux { binary: None, cargo: Some(_), .. }));
        assert!(matches!(linux_plan(&none, exe, true, false, None), Plan::Manual(_)));
        // A prebuilt download is never used unchecked.
        let unsigned = release(&[&linux_asset("1.0.0")]);
        assert!(matches!(linux_plan(&unsigned, exe, true, false, cargo.clone()), Plan::Linux { binary: None, .. }));
        assert!(matches!(linux_plan(&both, exe, false, false, cargo.clone()), Plan::Manual(_)));
        assert!(matches!(linux_plan(&both, exe, true, true, cargo.clone()), Plan::Manual(_)));
        assert!(matches!(linux_plan(&both, Path::new("/src/mimi/target/release/mimiclip"), true, false, cargo), Plan::Manual(_)));
    }

    #[test]
    fn windows_installed_or_portable() {
        let rel = release(&[&windows_setup_asset("1.0.0"), &windows_portable_asset("1.0.0"), SUMS]);
        let exe = Path::new(r"C:\Users\u\AppData\Local\Programs\MimiClip\MimiClip.exe");
        let installed = Path::new(r"C:\Users\u\AppData\Local\Programs\mimiclip\");
        assert!(matches!(windows_plan(&rel, exe, Some(installed), false), Plan::WindowsSetup { .. }));
        let portable = Path::new(r"D:\Tools\MimiClip\MimiClip.exe");
        assert!(matches!(windows_plan(&rel, portable, Some(installed), true), Plan::WindowsPortable { .. }));
        assert!(matches!(windows_plan(&rel, portable, None, false), Plan::Manual(_)));
        assert!(matches!(windows_plan(&release(&[SUMS]), exe, Some(installed), true), Plan::Manual(_)));
    }

    #[test]
    fn checksums() {
        let list = "9c9c1e03266e2deb03c7485205b3e21811cbee91450449a76eae69f8538de57f  MimiClip-0.1.0-Windows-x64-Setup.exe\n\
                    851F490D52CC515922ACE3A923201B2E5DEDA038FFFF044126F1ADAAF302E1F3 *MimiClip-0.1.0-Windows-x64-Portable.zip\n";
        assert_eq!(checksum_for(list, "MimiClip-0.1.0-Windows-x64-Setup.exe").unwrap()[..6], *"9c9c1e");
        assert_eq!(checksum_for(list, "MimiClip-0.1.0-Windows-x64-Portable.zip").unwrap()[..6], *"851f49");
        assert_eq!(checksum_for(list, "MimiClip-0.1.0-Windows-x64-Setup"), None);
        let dir = std::env::temp_dir().join(format!("mimiclip-sha-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("abc");
        std::fs::write(&f, "abc").unwrap();
        assert_eq!(sha256_file(&f).unwrap(), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A Linux download (as package-linux.sh lays it out) unpacks, runs and
    /// is checked for the right version.
    #[cfg(unix)]
    #[test]
    fn unpacks_the_linux_download() {
        let dir = std::env::temp_dir().join(format!("mimiclip-unpack-{}", std::process::id()));
        let top = dir.join("pkg/MimiClip-2.0.0-Linux-x86_64");
        std::fs::create_dir_all(top.join("bin")).unwrap();
        std::fs::write(top.join("bin/mimiclip"), "#!/bin/sh\necho 'mimiclip 2.0.0'\n").unwrap();
        std::fs::set_permissions(top.join("bin/mimiclip"), std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        let tarball = dir.join("download.tar.gz");
        let made = std::process::Command::new("tar")
            .arg("-C")
            .arg(dir.join("pkg"))
            .arg("-czf")
            .arg(&tarball)
            .arg("MimiClip-2.0.0-Linux-x86_64")
            .status()
            .unwrap();
        assert!(made.success());
        let work = dir.join("work");
        let bin = unpack_prebuilt(&tarball, "2.0.0", &work).unwrap();
        assert!(bin.ends_with("bin/mimiclip"));
        assert!(unpack_prebuilt(&tarball, "2.0.1", &work).unwrap_err().contains("doesn't run"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Installing over a file that is "running" (open) works, and leaves
    /// nothing behind.
    #[cfg(unix)]
    #[test]
    fn replaces_the_program_in_one_step() {
        let dir = std::env::temp_dir().join(format!("mimiclip-swap-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (exe, new) = (dir.join("mimiclip"), dir.join("new"));
        std::fs::write(&exe, "old").unwrap();
        std::fs::write(&new, "#!/bin/sh\necho 'mimiclip 9.9.9'\n").unwrap();
        let _open = std::fs::File::open(&exe).unwrap();
        install_binary(&new, &exe).unwrap();
        check_version(&exe, "9.9.9").unwrap();
        assert!(check_version(&exe, "9.9.8").is_err());
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Downloads and checks the newest release's files from GitHub, then
    /// builds its source if it has no Linux download. Network, several
    /// minutes. Installs into a scratch copy, never over the real program.
    /// `MIMICLIP_UPDATE_TEST_DIR=<dir> cargo test --release live_update -- --ignored --nocapture`
    /// (add `MIMICLIP_UPDATE_TEST_BETA=1` to include pre-releases)
    #[cfg(unix)]
    #[test]
    #[ignore]
    fn live_update() {
        let Ok(dir) = std::env::var("MIMICLIP_UPDATE_TEST_DIR") else { return };
        let dir = PathBuf::from(dir);
        let exe = dir.join("bin/mimiclip");
        std::fs::create_dir_all(exe.parent().unwrap()).unwrap();
        std::fs::write(&exe, "old").unwrap();
        let beta = std::env::var_os("MIMICLIP_UPDATE_TEST_BETA").is_some();
        let rel = crate::updates::check(beta).unwrap().expect("set MIMICLIP_PRETEND_VERSION=0.0.1 to see a release");
        let plan = linux_plan(&rel, &exe, true, false, find_cargo());
        println!("plan: {}", plan.summary());
        let last = Mutex::new(String::new());
        let set = |s: Stage| {
            let t = format!("{s:?}");
            let mut l = last.lock().unwrap();
            if t.split(' ').next() != l.split(' ').next() {
                if !l.is_empty() {
                    println!("  … last: {l}");
                }
                println!("{t}");
            }
            *l = t;
        };
        let f = run(&plan, &rel.version, &dir.join("work"), &set, &AtomicBool::new(false)).unwrap();
        println!("finished: {f:?}");
        check_version(&exe, &rel.version).unwrap();
    }
}
