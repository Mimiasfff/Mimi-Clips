use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    Rdna4,
    Rdna3,
    Rdna2,
    Rdna1,
    Gcn,
    OtherAmd,
    Pascal,
    Turing,
    Ampere,
    Ada,
    Blackwell,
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

#[derive(Clone, Debug, Default)]
pub struct Usage {
    pub rec_cpu: Option<f32>,
    pub rec_ram_mb: Option<u32>,
    pub app_ram_mb: Option<u32>,
    pub gpu_busy: Option<u32>,
    pub enc_busy: Option<u32>,
}

#[derive(Default)]
pub struct Sampler {
    last: Option<(u32, u64, std::time::Instant)>,
}

fn proc_ticks(pid: u32) -> Option<u64> {
    let s = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let rest = &s[s.rfind(')')? + 2..];
    let f: Vec<&str> = rest.split_whitespace().collect();
    Some(f.get(11)?.parse::<u64>().ok()? + f.get(12)?.parse::<u64>().ok()?)
}

fn rss_mb(pid: u32) -> Option<u32> {
    let s = std::fs::read_to_string(format!("/proc/{pid}/status")).ok()?;
    let kb: u32 = s.lines().find(|l| l.starts_with("VmRSS:"))?.split_whitespace().nth(1)?.parse().ok()?;
    Some(kb / 1024)
}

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
            } else if g.family.is_nvidia()
                && let Ok(o) = crate::process::command("nvidia-smi")
                    .args(["--query-gpu=utilization.gpu,utilization.encoder", "--format=csv,noheader,nounits"])
                    .output()
            {
                let s = String::from_utf8_lossy(&o.stdout);
                let mut it = s.lines().next().unwrap_or("").split(',').map(|v| v.trim().parse().ok());
                u.gpu_busy = it.next().flatten();
                u.enc_busy = it.next().flatten();
            }
        }
        u
    }
}

#[derive(Default)]
pub struct Meter {
    sampler: std::sync::Arc<std::sync::Mutex<Sampler>>,
    usage: std::sync::Arc<std::sync::Mutex<Usage>>,
    last: Option<std::time::Instant>,
}

impl Meter {
    pub fn tick(&mut self, ctx: &eframe::egui::Context, recorder: Option<u32>, gpu: Option<&Gpu>) -> Usage {
        let due = self.last.is_none_or(|t| t.elapsed() >= std::time::Duration::from_secs(2));
        if due {
            self.last = Some(std::time::Instant::now());
            let (sampler, usage) = (self.sampler.clone(), self.usage.clone());
            let gpu = gpu.cloned();
            let c = ctx.clone();
            std::thread::spawn(move || {
                let Ok(mut sampler) = sampler.try_lock() else { return };
                let now = sampler.sample(recorder, gpu.as_ref());
                if let Ok(mut usage) = usage.lock() {
                    *usage = now;
                }
                c.request_repaint();
            });
        }
        ctx.request_repaint_after(std::time::Duration::from_secs(2));
        self.usage.lock().map(|u| u.clone()).unwrap_or_default()
    }
}

pub fn nvidia_driver_major() -> Option<u32> {
    let s = std::fs::read_to_string("/proc/driver/nvidia/version").ok()?;
    s.split_whitespace().find(|w| w.contains('.') && w.chars().next().is_some_and(|c| c.is_ascii_digit()))?.split('.').next()?.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nvidia_generations_from_device_ids() {
        assert_eq!(nvidia_family(0x1b80), Family::Pascal);
        assert_eq!(nvidia_family(0x1c82), Family::Pascal);
        assert_eq!(nvidia_family(0x1e84), Family::Turing);
        assert_eq!(nvidia_family(0x2184), Family::Turing);
        assert_eq!(nvidia_family(0x2204), Family::Ampere);
        assert_eq!(nvidia_family(0x2684), Family::Ada);
        assert_eq!(nvidia_family(0x2b85), Family::Blackwell);
        assert_eq!(nvidia_family(0x13c2), Family::OlderNvidia);
    }

    #[test]
    fn this_pcs_gpu_is_recognised_when_present() {
        if let Some(g) = detect(None) {
            assert_eq!(g.family.is_amd(), g.vendor == AMD);
            assert_eq!(g.family.is_nvidia(), g.vendor == NVIDIA);
        }
    }
}
