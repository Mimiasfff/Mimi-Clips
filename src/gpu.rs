//! Which GPU does the recording, and which generation it is.
//!
//! Everything here comes from sysfs (no extra processes): the PCI vendor
//! and device id, and on AMD the graphics IP version the kernel reports.
//! It's used to pick the lightest recorder settings for the card and to
//! show live usage in Settings › Recording.

use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    /// Radeon RX 9000 (GFX12, VCN 5).
    Rdna4,
    /// Radeon RX 7000 (GFX11, VCN 4).
    Rdna3,
    /// Radeon RX 6000 (GFX10.3, VCN 3).
    Rdna2,
    /// Radeon RX 5000 (GFX10.1, VCN 2).
    Rdna1,
    /// Vega / Polaris and older.
    Gcn,
    /// Any other AMD card (no IP version from the kernel).
    OtherAmd,
    /// GTX 10 series (and Volta).
    Pascal,
    /// GTX 16 / RTX 20 series.
    Turing,
    /// RTX 30 series.
    Ampere,
    /// RTX 40 series.
    Ada,
    /// RTX 50 series.
    Blackwell,
    /// GTX 900 series and older.
    OlderNvidia,
    Intel,
    Unknown,
}

impl Family {
    pub fn label(self) -> &'static str {
        match self {
            Family::Rdna4 => "AMD RDNA 4 (RX 9000)",
            Family::Rdna3 => "AMD RDNA 3 (RX 7000)",
            Family::Rdna2 => "AMD RDNA 2 (RX 6000)",
            Family::Rdna1 => "AMD RDNA 1 (RX 5000)",
            Family::Gcn => "AMD GCN / Vega",
            Family::OtherAmd => "AMD",
            Family::Pascal => "NVIDIA Pascal (GTX 10)",
            Family::Turing => "NVIDIA Turing (GTX 16 / RTX 20)",
            Family::Ampere => "NVIDIA Ampere (RTX 30)",
            Family::Ada => "NVIDIA Ada (RTX 40)",
            Family::Blackwell => "NVIDIA Blackwell (RTX 50)",
            Family::OlderNvidia => "NVIDIA (GTX 900 or older)",
            Family::Intel => "Intel",
            Family::Unknown => "Unknown GPU",
        }
    }

    pub fn is_amd(self) -> bool {
        matches!(self, Family::Rdna4 | Family::Rdna3 | Family::Rdna2 | Family::Rdna1 | Family::Gcn | Family::OtherAmd)
    }

    pub fn is_nvidia(self) -> bool {
        matches!(self, Family::Pascal | Family::Turing | Family::Ampere | Family::Ada | Family::Blackwell | Family::OlderNvidia)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Gpu {
    pub family: Family,
    pub vendor: u16,
    pub device: u16,
    /// `/sys/class/drm/cardN/device`.
    pub sysfs: PathBuf,
}

const AMD: u16 = 0x1002;
const NVIDIA: u16 = 0x10de;
const INTEL: u16 = 0x8086;

fn read_hex(p: &Path) -> Option<u16> {
    let s = std::fs::read_to_string(p).ok()?;
    u16::from_str_radix(s.trim().trim_start_matches("0x"), 16).ok()
}

fn read_num(p: &Path) -> Option<u32> {
    std::fs::read_to_string(p).ok()?.trim().parse().ok()
}

/// AMD: the graphics IP version (`GC major.minor`) from IP discovery.
fn amd_family(dev: &Path) -> Family {
    let gc = dev.join("ip_discovery/die/0/GC/0");
    match (read_num(&gc.join("major")), read_num(&gc.join("minor"))) {
        (Some(m), _) if m >= 12 => Family::Rdna4,
        (Some(11), _) => Family::Rdna3,
        (Some(10), Some(n)) if n >= 3 => Family::Rdna2,
        (Some(10), _) => Family::Rdna1,
        (Some(m), _) if m <= 9 => Family::Gcn,
        _ => Family::OtherAmd,
    }
}

/// NVIDIA: the generation from the PCI device id.
pub fn nvidia_family(device: u16) -> Family {
    match device {
        0x2900..=0x2fff => Family::Blackwell,
        0x2600..=0x28ff => Family::Ada,
        0x2200..=0x25ff | 0x2000..=0x20ff => Family::Ampere,
        0x1e00..=0x1fff | 0x2100..=0x21ff => Family::Turing,
        0x15f0..=0x1dff => Family::Pascal,
        _ => Family::OlderNvidia,
    }
}

/// The GPU behind a DRM card (`/dev/dri/card1`), or, without one, the first
/// card that has a PCI id.
pub fn detect(card_path: Option<&str>) -> Option<Gpu> {
    let from_card = |name: &str| PathBuf::from("/sys/class/drm").join(name).join("device");
    let dev = match card_path.and_then(|c| Path::new(c).file_name()).and_then(|n| n.to_str()) {
        Some(name) => from_card(name),
        None => (0..8).map(|i| from_card(&format!("card{i}"))).find(|d| d.join("vendor").exists())?,
    };
    let vendor = read_hex(&dev.join("vendor"))?;
    let device = read_hex(&dev.join("device")).unwrap_or(0);
    let family = match vendor {
        AMD => amd_family(&dev),
        NVIDIA => nvidia_family(device),
        INTEL => Family::Intel,
        _ => Family::Unknown,
    };
    Some(Gpu { family, vendor, device, sysfs: dev })
}

// ---------------------------------------------------------------------------
// Live usage

/// One reading of how busy things are.
#[derive(Clone, Debug, Default)]
pub struct Usage {
    /// Percent of one CPU core used by the recorder since the last reading.
    pub rec_cpu: Option<f32>,
    pub rec_ram_mb: Option<u32>,
    pub app_ram_mb: Option<u32>,
    /// Whole-GPU load (the game included), and the video encoder's when known.
    pub gpu_busy: Option<u32>,
    pub enc_busy: Option<u32>,
}

/// Samples CPU time between calls; cheap enough to run every couple of
/// seconds while Settings › Recording is open.
#[derive(Default)]
pub struct Sampler {
    last: Option<(u32, u64, std::time::Instant)>,
}

fn proc_ticks(pid: u32) -> Option<u64> {
    let s = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    // Fields after the ")" that ends the command name: utime is 14, stime 15.
    let rest = &s[s.rfind(')')? + 2..];
    let f: Vec<&str> = rest.split_whitespace().collect();
    Some(f.get(11)?.parse::<u64>().ok()? + f.get(12)?.parse::<u64>().ok()?)
}

fn rss_mb(pid: u32) -> Option<u32> {
    let s = std::fs::read_to_string(format!("/proc/{pid}/status")).ok()?;
    let kb: u32 = s.lines().find(|l| l.starts_with("VmRSS:"))?.split_whitespace().nth(1)?.parse().ok()?;
    Some(kb / 1024)
}

/// Clock ticks per second (`_SC_CLK_TCK`); 100 on every Linux we run on.
const CLK_TCK: f32 = 100.0;

impl Sampler {
    pub fn sample(&mut self, recorder: Option<u32>, gpu: Option<&Gpu>) -> Usage {
        let mut u = Usage { app_ram_mb: rss_mb(std::process::id()), ..Default::default() };
        if let Some(pid) = recorder {
            u.rec_ram_mb = rss_mb(pid);
            if let Some(t) = proc_ticks(pid) {
                let now = std::time::Instant::now();
                if let Some((p, t0, at)) = self.last
                    && p == pid
                {
                    let secs = now.duration_since(at).as_secs_f32();
                    if secs > 0.2 {
                        u.rec_cpu = Some(t.saturating_sub(t0) as f32 / CLK_TCK / secs * 100.0);
                    }
                }
                self.last = Some((pid, t, now));
            }
        }
        if let Some(g) = gpu {
            if g.family.is_amd() {
                u.gpu_busy = read_num(&g.sysfs.join("gpu_busy_percent"));
            } else if g.family.is_nvidia() {
                // utilization.encoder is NVENC's own load.
                if let Ok(o) = crate::process::command("nvidia-smi")
                    .args(["--query-gpu=utilization.gpu,utilization.encoder", "--format=csv,noheader,nounits"])
                    .output()
                {
                    let s = String::from_utf8_lossy(&o.stdout);
                    let mut it = s.lines().next().unwrap_or("").split(',').map(|v| v.trim().parse().ok());
                    u.gpu_busy = it.next().flatten();
                    u.enc_busy = it.next().flatten();
                }
            }
        }
        u
    }
}

/// Keeps a fresh `Usage` while something is looking at it: samples on a
/// worker thread every 2 s (nvidia-smi can take a moment), never otherwise.
#[derive(Default)]
pub struct Meter {
    shared: std::sync::Arc<std::sync::Mutex<(Sampler, Usage)>>,
    last: Option<std::time::Instant>,
}

impl Meter {
    pub fn tick(&mut self, ctx: &eframe::egui::Context, recorder: Option<u32>, gpu: Option<&Gpu>) -> Usage {
        let due = self.last.is_none_or(|t| t.elapsed() >= std::time::Duration::from_secs(2));
        if due {
            self.last = Some(std::time::Instant::now());
            let shared = self.shared.clone();
            let gpu = gpu.cloned();
            let c = ctx.clone();
            std::thread::spawn(move || {
                // Skip if the previous sample is still running.
                if let Ok(mut g) = shared.try_lock() {
                    let (sampler, usage) = &mut *g;
                    *usage = sampler.sample(recorder, gpu.as_ref());
                    c.request_repaint();
                }
            });
        }
        ctx.request_repaint_after(std::time::Duration::from_secs(2));
        self.shared.lock().map(|g| g.1.clone()).unwrap_or_default()
    }
}

/// NVIDIA driver version (e.g. 580), if the proprietary driver is loaded.
pub fn nvidia_driver_major() -> Option<u32> {
    let s = std::fs::read_to_string("/proc/driver/nvidia/version").ok()?;
    // "NVRM version: NVIDIA UNIX x86_64 Kernel Module  580.82.07  ..."
    s.split_whitespace().find(|w| w.contains('.') && w.chars().next().is_some_and(|c| c.is_ascii_digit()))?.split('.').next()?.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nvidia_generations_from_device_ids() {
        assert_eq!(nvidia_family(0x1b80), Family::Pascal); // GTX 1080
        assert_eq!(nvidia_family(0x1c82), Family::Pascal); // GTX 1050 Ti
        assert_eq!(nvidia_family(0x1e84), Family::Turing); // RTX 2070 Super
        assert_eq!(nvidia_family(0x2184), Family::Turing); // GTX 1660
        assert_eq!(nvidia_family(0x2204), Family::Ampere); // RTX 3090
        assert_eq!(nvidia_family(0x2684), Family::Ada); // RTX 4090
        assert_eq!(nvidia_family(0x2b85), Family::Blackwell); // RTX 5090
        assert_eq!(nvidia_family(0x13c2), Family::OlderNvidia); // GTX 970
    }

    #[test]
    fn this_pcs_gpu_is_recognised_when_present() {
        // Not an assertion about any particular machine: just make sure
        // detection never panics and returns a consistent vendor/family.
        if let Some(g) = detect(None) {
            assert_eq!(g.family.is_amd(), g.vendor == AMD);
            assert_eq!(g.family.is_nvidia(), g.vendor == NVIDIA);
        }
    }
}
