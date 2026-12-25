use crate::hold::Hold;
use crate::net::{Answer, Ask, STOPPED};
use crate::updates::{Asset, Release};
use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const SUMS: &str = "SHA256SUMS.txt";
const FROM: &str = "the download server";
const LONGEST: u64 = 6 * 60 * 60;
const LARGEST: u64 = 2 << 30;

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

#[cfg_attr(unix, allow(dead_code))]
#[derive(Clone, Debug, PartialEq)]
pub enum Plan {
    Linux { binary: Option<(Asset, Asset)>, tag: String, cargo: Option<PathBuf>, exe: PathBuf },
    WindowsSetup { setup: Asset, sums: Asset, dir: PathBuf },
    WindowsPortable { zip: Asset, sums: Asset, dir: PathBuf },
    Manual(String),
}

impl Plan {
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

pub fn plan(rel: &Release, exe: &Path) -> Plan {
    if let Some(why) = &rel.blocked {
        return Plan::Manual(why.clone());
    }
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
    let cargo = cargo.filter(|_| !rel.private());
    if binary.is_none() && rel.private() {
        return Plan::Manual("This beta has no Linux download yet.".into());
    }
    if binary.is_none() && cargo.is_none() {
        return Plan::Manual(
            "This release has no Linux download, and Rust isn't installed to build it. Install Rust from rustup.rs, or update from the source with `./install.sh`.".into(),
        );
    }
    Plan::Linux { binary, tag: rel.tag.clone(), cargo, exe: exe.to_path_buf() }
}

#[cfg_attr(unix, allow(dead_code))]
pub fn same_folder(a: &Path, b: &Path) -> bool {
    let plain = |p: &Path| p.to_string_lossy().trim_end_matches(['\\', '/']).replace('/', "\\").to_lowercase();
    plain(a) == plain(b)
}

#[cfg_attr(unix, allow(dead_code))]
pub fn windows_plan(rel: &Release, exe: &Path, installed: Option<&Path>, writable: bool) -> Plan {
    let dir = PathBuf::from(exe.to_string_lossy().rsplit_once(['\\', '/']).map_or("", |(d, _)| d));
    let sums = rel.asset(SUMS).cloned();
    let none = || match rel.private() {
        true => Plan::Manual("This beta has no Windows download yet.".into()),
        false => Plan::Manual("This release has no Windows download yet. Open the release page to see what's there.".into()),
    };
    if installed.is_some_and(|i| same_folder(i, &dir)) {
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
    Downloading { done: u64, total: u64 },
    Verifying,
    Building(String),
    Installing,
    Ready(Finish),
    Failed(String),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Finish {
    Restart(PathBuf),
    Setup { package: PathBuf, dir: PathBuf },
    Portable { package: PathBuf, dir: PathBuf },
}

pub struct Job {
    stage: Arc<Mutex<Stage>>,
    cancel: Arc<AtomicBool>,
    pub version: String,
}

impl Job {
    pub fn start(plan: Plan, version: String, beta_key: Option<String>, ctx: eframe::egui::Context) -> Job {
        let stage = Arc::new(Mutex::new(Stage::Downloading { done: 0, total: 0 }));
        let cancel = Arc::new(AtomicBool::new(false));
        let (s, c, v) = (stage.clone(), cancel.clone(), version.clone());
        std::thread::spawn(move || {
            let set = |st: Stage| {
                *s.hold() = st;
                ctx.request_repaint();
            };
            let work = crate::config::cache_dir().join("updates");
            let plan = beta_key.map_or(Ok(plan), |key| fresh_plan(&crate::account::home(), &key, &v));
            let result = plan.and_then(|p| run(&p, &v, &work, &set, &c));
            set(match result {
                Ok(f) => Stage::Ready(f),
                Err(_) if c.load(Ordering::Relaxed) => Stage::Failed("Cancelled.".into()),
                Err(e) => Stage::Failed(e),
            });
        });
        Job { stage, cancel, version }
    }
    pub fn stage(&self) -> Stage {
        self.stage.hold().clone()
    }
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
    pub fn busy(&self) -> bool {
        !matches!(self.stage(), Stage::Ready(_) | Stage::Failed(_))
    }
}

fn fresh_plan(server: &str, key: &str, version: &str) -> Result<Plan, String> {
    let up = crate::updates::private(server, key)?.filter(|r| r.version == version);
    let rel = up.ok_or("That beta isn't up any more. Check for updates again.")?;
    Ok(plan(&rel, &std::env::current_exe().map_err(|e| e.to_string())?))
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
            let ready = binary.as_ref().map(|(archive, sums)| prebuilt(archive, sums, version, work, set, cancel));
            let bin = match (ready, cargo) {
                (Some(Ok(bin)), _) => bin,
                (Some(Err(e)), _) if cancel.load(Ordering::Relaxed) => return Err(e),
                (Some(Err(e)), None) => return Err(e),
                (None, None) => return Err("Rust isn't installed to build this release.".into()),
                (Some(Err(p)), Some(cargo)) => build_from_source(tag, version, cargo, work, set, cancel)
                    .map_err(|e| format!("{p}\nBuilding it from source didn't work either: {e}"))?,
                (None, Some(cargo)) => build_from_source(tag, version, cargo, work, set, cancel)?,
            };
            set(Stage::Installing);
            let done = install_binary(&bin, exe);
            let _ = std::fs::remove_dir_all(work);
            done.map(|()| Finish::Restart(exe.clone()))
        }
    }
}

fn fetch_verified(asset: &Asset, sums: &Asset, work: &Path, set: Set, cancel: &AtomicBool) -> Result<PathBuf, String> {
    let needed = asset.size.saturating_mul(2).saturating_add(200 << 20);
    if let Some((free, _)) = crate::app::health::disk_space(work)
        && free < needed
    {
        return Err(format!("Not enough free space to download the update ({} needed).", crate::media::human_size(needed)));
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

fn prebuilt(archive: &Asset, sums: &Asset, version: &str, work: &Path, set: Set, cancel: &AtomicBool) -> Result<PathBuf, String> {
    let tarball = fetch_verified(archive, sums, work, set, cancel)?;
    unpack_prebuilt(&tarball, version, work)
}

fn untar(tarball: &Path, into: &Path) -> bool {
    let _ = std::fs::create_dir_all(into);
    let mut tar = std::process::Command::new("tar");
    tar.arg("-xzf").arg(tarball).arg("-C").arg(into).stdin(Stdio::null()).status().is_ok_and(|s| s.success())
}

fn unpack_prebuilt(tarball: &Path, version: &str, work: &Path) -> Result<PathBuf, String> {
    let out = work.join("unpacked");
    if !untar(tarball, &out) {
        return Err("Couldn't unpack the Linux download.".into());
    }
    let bin = find_file(&out, "mimiclip", 3).ok_or("The Linux download doesn't contain MimiClip.")?;
    check_version(&bin, version).map_err(|e| format!("The Linux download doesn't run on this system ({e})."))?;
    Ok(bin)
}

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
    let ok = untar(&tarball, &src);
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
    let compiled = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let err = child.stderr.take().unwrap();
    let reader = {
        let compiled = compiled.clone();
        std::thread::spawn(move || {
            let mut lines = vec![];
            for l in crate::process::lines(err) {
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

fn ask(url: &str, secs: u64) -> Ask {
    Ask::get(url, secs).follow(10).header("User-Agent", "MimiClip-updater")
}

fn keep_trying(mut once: impl FnMut() -> Answer) -> Result<String, String> {
    let mut wait = 1;
    loop {
        let (why, again) = match once() {
            Ok((200, text)) => return Ok(text),
            Ok((code, _)) => (format!("The server answered with error {code}"), matches!(code, 408 | 429 | 500..)),
            Err(why) => (why.clone(), why != STOPPED),
        };
        if !again || wait > 2 {
            return Err(why);
        }
        std::thread::sleep(Duration::from_secs(wait));
        wait *= 2;
    }
}

fn fetch_text(url: &str) -> Result<String, String> {
    keep_trying(|| ask(url, 30).text(FROM, None)).map_err(|e| format!("The checksums couldn't be loaded. {e}."))
}

fn download(url: &str, to: &Path, total: u64, set: Set, cancel: &AtomicBool) -> Result<(), String> {
    let part = to.with_extension("part");
    set(Stage::Downloading { done: 0, total });
    let got = keep_trying(|| ask(url, LONGEST).save(FROM, &part, LARGEST, Some(cancel), |done| set(Stage::Downloading { done, total })));
    got.map_err(|e| format!("The download didn't work. {e}."))
        .and_then(|_| std::fs::rename(&part, to).map_err(|e| e.to_string()))
        .inspect_err(|_| _ = std::fs::remove_file(&part))
}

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

fn pending() -> PathBuf {
    crate::config::cache_dir().join("installing.txt")
}

fn verdict(wanted: &str, log: &str) -> Result<String, String> {
    if wanted == crate::updates::CURRENT {
        return Ok(wanted.into());
    }
    let why = log.lines().filter_map(|l| l.trim().strip_prefix("Update failed: ")).next_back();
    Err(format!(
        "MimiClip {wanted} didn't install, so you still have {}. {}",
        crate::updates::CURRENT,
        why.unwrap_or("It stopped before it was done. Please try again.")
    ))
}

pub fn outcome() -> Option<Result<String, String>> {
    let wanted = std::fs::read_to_string(pending()).ok()?;
    let _ = std::fs::remove_file(pending());
    let work = crate::config::cache_dir().join("updates");
    let log = std::fs::read(work.join("update.log")).unwrap_or_default();
    for file in std::fs::read_dir(&work).into_iter().flatten().flatten().map(|e| e.path()) {
        if file.extension().is_some_and(|e| e == "exe" || e == "zip") {
            let _ = std::fs::remove_file(file);
        }
    }
    Some(verdict(wanted.trim(), &String::from_utf8_lossy(&log)))
}

pub fn finish(f: &Finish, version: &str) -> Result<(), String> {
    let _ = std::fs::write(pending(), version);
    hand_over(f).inspect_err(|_| {
        let _ = std::fs::remove_file(pending());
    })
}

fn hand_over(f: &Finish) -> Result<(), String> {
    #[cfg(unix)]
    {
        let Finish::Restart(exe) = f else { return Err("Not a Linux update.".into()) };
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
        let (mode, package, dir) = match f {
            Finish::Setup { package, dir } => ("setup", package, dir),
            Finish::Portable { package, dir } => ("portable", package, dir),
            Finish::Restart(_) => return Err("Not a Windows update.".into()),
        };
        run_helper(mode, package, dir, std::process::id(), 60).map(drop).map_err(|e| format!("Couldn't start the installer: {e}"))
    }
}

#[cfg(windows)]
fn run_helper(mode: &str, package: &Path, dir: &Path, wait_for: u32, patience: u32) -> std::io::Result<Child> {
    let script = package.with_file_name("install-update.ps1");
    std::fs::write(&script, WINDOWS_HELPER)?;
    crate::process::powershell(&script)
        .args(["-WaitPid", &wait_for.to_string(), "-Patience", &patience.to_string(), "-Mode", mode])
        .args(["-Sign", &crate::hotkeys::updating_sign()])
        .arg("-Package")
        .arg(package)
        .arg("-AppDir")
        .arg(dir)
        .spawn()
}

#[cfg_attr(unix, allow(dead_code))]
pub const WINDOWS_HELPER: &str = r#"param([int]$WaitPid, [string]$Mode, [string]$Package, [string]$AppDir, [string]$Sign, [int]$Patience = 60)
$ErrorActionPreference = 'Stop'
try { $busy = New-Object System.Threading.Mutex($false, $Sign) } catch { $busy = $null }
$log = Join-Path (Split-Path -Parent $Package) 'update.log'
try { Start-Transcript -LiteralPath $log -Force | Out-Null } catch { }
$programs = 'MimiClip.exe', 'ffmpeg.exe', 'ffmpeg-nvenc.exe', 'ffprobe.exe' | ForEach-Object { Join-Path $AppDir $_ }
function Find-Locked {
    foreach ($file in $programs) {
        if (Test-Path -LiteralPath $file) {
            try { [IO.File]::Open($file, 'Open', 'ReadWrite', 'None').Close() } catch { if ($_.Exception.InnerException) { return $file } }
        }
    }
}
function Wait-Unlocked {
    $until = (Get-Date).AddSeconds($Patience)
    while ($file = Find-Locked) {
        if ((Get-Date) -gt $until) { throw "Another program is using $(Split-Path -Leaf $file). Close it or restart Windows, then try again." }
        Start-Sleep -Milliseconds 250
    }
}
$fresh = Join-Path $AppDir ('.update-' + [guid]::NewGuid().ToString('N'))
$swapped = @()
try {
    Wait-Process -Id $WaitPid -Timeout 120 -ErrorAction SilentlyContinue
    if ($Mode -eq 'setup') {
        Wait-Unlocked
        $p = Start-Process -FilePath $Package -ArgumentList '/S' -Wait -PassThru
        if ($p.ExitCode -eq 5) { throw 'Another program is using one of the files. Close it or restart Windows, then try again.' }
        if ($p.ExitCode -ne 0) { throw "Setup stopped with code $($p.ExitCode)." }
    } else {
        Expand-Archive -LiteralPath $Package -DestinationPath $fresh
        $top = Get-ChildItem -LiteralPath $fresh -Directory | Select-Object -First 1
        if (-not $top -or -not (Test-Path -LiteralPath (Join-Path $top.FullName 'MimiClip.exe'))) { throw 'The update has no MimiClip.exe.' }
        Wait-Unlocked
        foreach ($new in Get-ChildItem -LiteralPath $top.FullName -File) {
            $old = Join-Path $AppDir $new.Name
            if (Test-Path -LiteralPath $old) {
                Move-Item -LiteralPath $old -Destination "$old.old" -Force
                $swapped += $old
            }
            Move-Item -LiteralPath $new.FullName -Destination $old
        }
        Get-ChildItem -LiteralPath $top.FullName -Directory | Copy-Item -Destination $AppDir -Recurse -Force
    }
    Write-Output 'Update installed.'
    foreach ($old in $swapped) { Remove-Item -LiteralPath "$old.old" -Force -ErrorAction SilentlyContinue }
} catch {
    Write-Output "Update failed: $_"
    foreach ($old in $swapped) { Move-Item -LiteralPath "$old.old" -Destination $old -Force -ErrorAction SilentlyContinue }
} finally {
    if (Test-Path -LiteralPath $fresh) { Remove-Item -LiteralPath $fresh -Recurse -Force -ErrorAction SilentlyContinue }
    try { Stop-Transcript | Out-Null } catch { }
    if ($busy) { $busy.Dispose() }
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
            blocked: None,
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
    fn a_private_beta_never_builds_from_source_or_offers_a_page() {
        let exe = Path::new("/home/u/.local/bin/mimiclip");
        let cargo = || Some(PathBuf::from("/usr/bin/cargo"));
        let private = |names: &[&str]| Release { tag: String::new(), url: String::new(), ..release(names) };
        let Plan::Linux { binary: Some(_), cargo: None, .. } =
            linux_plan(&private(&[&linux_asset("1.0.0"), SUMS]), exe, true, false, cargo())
        else {
            panic!("the Linux download is used")
        };
        let none = private(&[&windows_setup_asset("1.0.0"), SUMS]);
        assert_eq!(linux_plan(&none, exe, true, false, cargo()), Plan::Manual("This beta has no Linux download yet.".into()));
        let windows = windows_plan(&none, Path::new(r"D:\Tools\MimiClip\MimiClip.exe"), None, true);
        assert_eq!(windows, Plan::Manual("This beta has no Windows download yet.".into()));
        let blocked = Release { blocked: Some("Used up.".into()), ..none };
        assert_eq!(plan(&blocked, exe), Plan::Manual("Used up.".into()));
    }

    #[test]
    #[ignore = "needs the account server running at MIMICLIP_TEST_SERVER, with a beta build of 9.9.9-beta.1 and two keys"]
    fn a_private_beta_downloads_with_its_key() {
        let server = std::env::var("MIMICLIP_TEST_SERVER").unwrap();
        let keys = std::env::var("MIMICLIP_TEST_KEYS").unwrap();
        let (key, off) = keys.split_once(' ').unwrap();
        let ask = |key: &str| crate::updates::private(&server, key);
        for wrong in ["", "MIMI-AAAA-AAAA-AAAA-AAAA", off] {
            assert_eq!(ask(wrong).unwrap_err(), "That beta key doesn't work. Check it for typos, or ask for a new one.");
        }
        let rel = ask(&key.to_lowercase()).unwrap().unwrap();
        assert_eq!((rel.version.as_str(), rel.blocked.as_deref()), ("9.9.9-beta.1", None));
        assert_eq!(rel.notes, "- Something new\n- \"Quotes\" & <tags>");

        let dir = std::env::temp_dir().join(format!("mimiclip-beta-{}", std::process::id()));
        let app = dir.join("app");
        std::fs::create_dir_all(&app).unwrap();
        let exe = app.join("MimiClip.exe");
        let seen = Mutex::new(vec![]);
        let set = |s: Stage| seen.hold().push(s);
        let go = |plan: &Plan, name: &str| run(plan, &rel.version, &dir.join(name), &set, &AtomicBool::new(false));
        let Finish::Setup { package, .. } = go(&windows_plan(&rel, &exe, Some(&app), true), "one").unwrap() else {
            panic!("the installer")
        };
        assert_eq!(std::fs::read_to_string(&package).unwrap(), "the installer");
        let Finish::Portable { package, .. } = go(&windows_plan(&rel, &exe, None, true), "two").unwrap() else { panic!("the ZIP") };
        assert_eq!(std::fs::read_to_string(&package).unwrap(), "the zip");
        assert!(seen.hold().contains(&Stage::Verifying));

        assert!(!matches!(fresh_plan(&server, key, "9.9.9-beta.1").unwrap(), Plan::Manual(_)));
        assert_eq!(fresh_plan(&server, key, "9.9.9-beta.0").unwrap_err(), "That beta isn't up any more. Check for updates again.");
        assert!(fresh_plan(&server, off, "9.9.9-beta.1").unwrap_err().starts_with("That beta key doesn't work"));

        let broken = Asset { name: "broken.zip".into(), ..rel.asset(&windows_portable_asset(&rel.version)).unwrap().clone() };
        let plan = Plan::WindowsPortable { zip: broken, sums: rel.asset(SUMS).unwrap().clone(), dir: app.clone() };
        assert!(go(&plan, "three").unwrap_err().contains("doesn't list broken.zip"));
        for i in 0..3 {
            let _ = fresh_plan(&server, key, &rel.version).and_then(|p| go(&p, &format!("more-{i}")));
        }
        let Plan::Manual(why) = fresh_plan(&server, key, &rel.version).unwrap() else { panic!("a key runs out") };
        assert_eq!(why, "This key was already used for all of its downloads of this version. Ask for a new one.");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    #[ignore = "asks GitHub for the newest release, with MIMICLIP_PRETEND_VERSION=0.0.1"]
    fn the_release_that_people_get_can_be_downloaded() {
        let rel = crate::updates::check(false, "").unwrap().unwrap();
        let zip = rel.asset(&windows_portable_asset(&rel.version)).unwrap();
        let sums = fetch_text(&rel.asset(SUMS).unwrap().url).unwrap();
        assert!(checksum_for(&sums, &zip.name).is_some(), "{sums}");
        let (to, cancel) = (std::env::temp_dir().join(format!("mimiclip-part-{}.zip", std::process::id())), AtomicBool::new(false));
        let set = |s: Stage| cancel.store(matches!(s, Stage::Downloading { done, .. } if done > 1 << 20), Ordering::Relaxed);
        assert!(download(&zip.url, &to, zip.size, &set, &cancel).unwrap_err().contains(STOPPED));
        assert!(!to.exists() && !to.with_extension("part").exists());
        assert!(fetch_text(&format!("{}x", rel.asset(SUMS).unwrap().url)).unwrap_err().contains("404"));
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

    #[test]
    fn an_update_that_failed_says_so() {
        let now = crate::updates::CURRENT;
        assert_eq!(verdict(now, "Update failed: an older try"), Ok(now.to_string()));
        let said = verdict("99.0.0", "Update failed: first\r\n  Update failed: ffmpeg.exe is busy.\r\nEnd").unwrap_err();
        assert!(said.contains("99.0.0") && said.contains(now) && said.ends_with("ffmpeg.exe is busy."), "{said}");
        assert!(verdict("99.0.0", "").unwrap_err().ends_with("Please try again."));
    }

    #[cfg(windows)]
    #[test]
    fn a_windows_update_waits_for_files_in_use_and_never_leaves_half_a_copy() {
        use std::os::windows::fs::OpenOptionsExt;
        const PROGRAMS: [&str; 4] = ["MimiClip.exe", "ffmpeg.exe", "ffmpeg-nvenc.exe", "ffprobe.exe"];
        let quiet = PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("System32/rundll32.exe");
        let update = |held_for: Duration, patience: u32| {
            let root = tempfile::tempdir().unwrap();
            let (app, work) = (root.path().join("app"), root.path().join("work"));
            let new = root.path().join("new/MimiClip-9.9.9");
            for dir in [&app, &work, &new.join("Licenses")] {
                std::fs::create_dir_all(dir).unwrap();
            }
            for name in PROGRAMS {
                std::fs::write(app.join(name), "old").unwrap();
                std::fs::write(new.join(name), "new").unwrap();
            }
            std::fs::copy(&quiet, app.join(PROGRAMS[0])).unwrap();
            std::fs::copy(&quiet, new.join(PROGRAMS[0])).unwrap();
            std::fs::write(new.join("Licenses/LICENSE"), "new").unwrap();
            let package = work.join("update.zip");
            let zipped = std::process::Command::new("powershell.exe")
                .args(["-NoProfile", "-Command", "Compress-Archive -LiteralPath $env:FROM -DestinationPath $env:TO"])
                .env_remove("PSModulePath")
                .env("FROM", &new)
                .env("TO", &package)
                .status()
                .unwrap();
            assert!(zipped.success());
            let held = std::fs::OpenOptions::new().read(true).share_mode(1).open(app.join("ffprobe.exe")).unwrap();
            let mut helper = run_helper("portable", &package, &app, 1, patience).unwrap();
            std::thread::sleep(held_for);
            let waited = helper.try_wait().unwrap().is_none();
            drop(held);
            assert!(helper.wait().unwrap().success());
            let log = String::from_utf8_lossy(&std::fs::read(work.join("update.log")).unwrap()).into_owned();
            let is = |text: &str| PROGRAMS[1..].iter().all(|n| std::fs::read_to_string(app.join(n)).unwrap() == text);
            assert_eq!(std::fs::read_dir(&app).unwrap().count(), if is("new") { 5 } else { 4 }, "nothing is left behind");
            (is("new"), is("old"), waited, log)
        };
        let (new, _, waited, log) = update(Duration::from_secs(3), 60);
        assert!(new && waited && log.contains("Update installed."), "{log}");
        let (_, old, _, log) = update(Duration::from_secs(5), 1);
        assert!(old && verdict("99.0.0", &log).unwrap_err().contains("using ffprobe.exe"), "{log}");
    }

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
        let key = std::env::var("MIMICLIP_UPDATE_TEST_KEY").unwrap_or_default();
        let rel = crate::updates::check(beta, &key).unwrap().expect("set MIMICLIP_PRETEND_VERSION=0.0.1 to see a release");
        let plan = linux_plan(&rel, &exe, true, false, find_cargo());
        println!("plan: {}", plan.summary());
        let last = Mutex::new(String::new());
        let set = |s: Stage| {
            let t = format!("{s:?}");
            let mut l = last.hold();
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
