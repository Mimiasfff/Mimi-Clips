//! Optional, local-only report. Query only these fields, after a destination
//! has been selected. Never write the resulting values into the session log.
use super::clean;
use std::fmt::Write;
use windows_registry::LOCAL_MACHINE;
use windows_sys::Win32::{
    Graphics::Gdi::{DEVMODEW, ENUM_CURRENT_SETTINGS, EnumDisplaySettingsW},
    System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX},
};

// Common CPU strings contain " @ 3.60GHz" or "w/ Radeon". Normalize
// those before applying the log's path and email exclusion rule.
fn model_label(s: &str) -> String {
    clean(&s.trim().replace(" @ ", " at ").replace("w/ ", "with "))
}

pub(super) fn collect() -> String {
    let mut report = String::new();
    if let Ok(win) = LOCAL_MACHINE.open(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion")
        && let Some(build) = win.get_string("CurrentBuildNumber").ok().and_then(|s| s.parse::<u32>().ok())
    {
        let rev = win.get_u32("UBR").map(|v| format!(".{v}")).unwrap_or_default();
        let _ = write!(report, "Windows build {build}{rev}\r\n");
    }
    if let Ok(cpu) = LOCAL_MACHINE.open(r"HARDWARE\DESCRIPTION\System\CentralProcessor\0")
        && let Ok(model) = cpu.get_string("ProcessorNameString")
    {
        let _ = write!(report, "CPU  {}\r\n", model_label(&model));
    }
    if let Ok(n) = std::thread::available_parallelism() {
        let _ = write!(report, "Logical processors available  {n}\r\n");
    }
    let mut ram = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    if unsafe { GlobalMemoryStatusEx(&mut ram) } != 0 {
        let _ = write!(report, "Usable RAM  {:.1} GiB\r\n", ram.ullTotalPhys as f64 / 1073741824.);
    }

    // Match currently enumerated graphics adapters, skipping removed devices
    // and unrelated registry entries. Never include device IDs or serials.
    let mut names = crate::desktop::gpu_names();
    names.sort();
    names.dedup();
    let class = LOCAL_MACHINE.open(r"SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}").ok();
    for name in names {
        let _ = write!(report, "GPU  {}", model_label(&name));
        if let Some(class) = &class
            && let Ok(keys) = class.keys()
        {
            for key in keys.filter(|key| key.len() == 4 && key.bytes().all(|b| b.is_ascii_digit())) {
                let Ok(adapter) = class.open(&key) else { continue };
                if !adapter.get_string("DriverDesc").is_ok_and(|s| s.eq_ignore_ascii_case(&name)) {
                    continue;
                }
                if let Ok(version) = adapter.get_string("DriverVersion")
                    && version.bytes().all(|b| b.is_ascii_digit() || b == b'.')
                {
                    let _ = write!(report, " | driver {version}");
                }
                if let Ok(bytes) = adapter.get_u64("HardwareInformation.qwMemorySize")
                    && bytes > 0
                {
                    let _ = write!(report, " | {:.1} GiB adapter memory", bytes as f64 / 1073741824.);
                }
                break;
            }
        }
        report.push_str("\r\n");
    }
    for (i, m) in crate::desktop::monitors().iter().enumerate() {
        let mut mode = DEVMODEW { dmSize: size_of::<DEVMODEW>() as u16, ..Default::default() };
        let _ = write!(report, "Display {}  {} x {}", i + 1, m.width, m.height);
        if unsafe { EnumDisplaySettingsW(crate::desktop::wide(&m.name).as_ptr(), ENUM_CURRENT_SETTINGS, &mut mode) } != 0
            && mode.dmDisplayFrequency > 1
        {
            let _ = write!(report, " | {} Hz", mode.dmDisplayFrequency);
        }
        report.push_str("\r\n");
    }
    report
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn model_names_preserve_clock_speeds_and_reject_paths() {
        assert_eq!(model_label("CPU @ 3.4GHz"), "CPU at 3.4GHz");
        assert_eq!(model_label("CPU w/ Graphics"), "CPU with Graphics");
        assert!(!model_label(r"C:\Users\tester").contains("tester"));
    }
}
