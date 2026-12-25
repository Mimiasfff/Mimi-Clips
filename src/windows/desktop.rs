use std::{os::windows::ffi::OsStrExt, path::PathBuf, ptr::null_mut};
use windows_registry::CURRENT_USER;
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    System::Threading::*,
    UI::{Shell::ShellExecuteW, WindowsAndMessaging::*},
};

pub fn profile() -> Option<PathBuf> {
    std::env::var_os("MIMICLIP_PROFILE").map(PathBuf::from).filter(|p| p.is_absolute())
}

fn dpapi(data: &[u8], lock: bool) -> Option<Vec<u8>> {
    use windows_sys::Win32::Security::Cryptography::{CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData};
    let from = CRYPT_INTEGER_BLOB { cbData: u32::try_from(data.len()).ok()?, pbData: data.as_ptr().cast_mut() };
    let mut to = CRYPT_INTEGER_BLOB::default();
    let ok = unsafe {
        if lock {
            CryptProtectData(
                &from,
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut to,
            )
        } else {
            CryptUnprotectData(&from, null_mut(), std::ptr::null(), std::ptr::null(), std::ptr::null(), CRYPTPROTECT_UI_FORBIDDEN, &mut to)
        }
    };
    if ok == 0 || to.pbData.is_null() {
        return None;
    }
    let out = unsafe { std::slice::from_raw_parts(to.pbData, to.cbData as usize) }.to_vec();
    unsafe { LocalFree(to.pbData.cast()) };
    Some(out)
}

pub fn protect(data: &[u8]) -> Option<Vec<u8>> {
    dpapi(data, true)
}

pub fn unprotect(data: &[u8]) -> Option<Vec<u8>> {
    dpapi(data, false)
}

pub fn wide(s: impl AsRef<std::ffi::OsStr>) -> Vec<u16> {
    s.as_ref().encode_wide().chain([0]).collect()
}
fn string(s: &[u16]) -> String {
    String::from_utf16_lossy(s.split(|v| *v == 0).next().unwrap_or_default())
}

pub struct Monitor {
    pub name: String,
    pub handle: usize,
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub refresh: u32,
}

pub fn monitors() -> Vec<Monitor> {
    unsafe extern "system" fn collect(handle: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> i32 {
        let mut info = MONITORINFOEXW::default();
        info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
        if unsafe { GetMonitorInfoW(handle, &mut info.monitorInfo) } != 0 {
            let r = info.monitorInfo.rcMonitor;
            let mut mode = DEVMODEW { dmSize: size_of::<DEVMODEW>() as u16, ..Default::default() };
            unsafe { EnumDisplaySettingsW(info.szDevice.as_ptr(), ENUM_CURRENT_SETTINGS, &mut mode) };
            let v = unsafe { &mut *(data as *mut Vec<Monitor>) };
            v.push(Monitor {
                name: string(&info.szDevice),
                handle: handle as usize,
                x: r.left,
                y: r.top,
                width: (r.right - r.left) as u32,
                height: (r.bottom - r.top) as u32,
                refresh: if mode.dmDisplayFrequency > 1 { mode.dmDisplayFrequency } else { 60 },
            });
        }
        1
    }
    let mut result: Vec<Monitor> = vec![];
    unsafe {
        EnumDisplayMonitors(null_mut(), std::ptr::null(), Some(collect), &mut result as *mut _ as isize);
    }
    result.sort_by_key(|m| (m.x != 0 || m.y != 0, m.x, m.y));
    result
}

pub fn hdr_white(name: &str) -> Option<u32> {
    use windows_sys::Win32::Devices::Display::*;
    #[repr(C)]
    #[derive(Default)]
    struct Color {
        header: DISPLAYCONFIG_DEVICE_INFO_HEADER,
        flags: u32,
        encoding: i32,
        bits: u32,
        mode: i32,
    }
    unsafe {
        let (mut paths_len, mut modes_len) = (0, 0);
        if GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut paths_len, &mut modes_len) != 0 {
            return None;
        }
        let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); paths_len as usize];
        let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); modes_len as usize];
        if QueryDisplayConfig(QDC_ONLY_ACTIVE_PATHS, &mut paths_len, paths.as_mut_ptr(), &mut modes_len, modes.as_mut_ptr(), null_mut())
            != 0
        {
            return None;
        }
        let header = |kind: i32, size: usize, adapter: LUID, id: u32| DISPLAYCONFIG_DEVICE_INFO_HEADER {
            r#type: kind,
            size: size as u32,
            adapterId: adapter,
            id,
        };
        for path in &paths[..paths_len as usize] {
            let (source, target) = (&path.sourceInfo, &path.targetInfo);
            let mut info = DISPLAYCONFIG_SOURCE_DEVICE_NAME::default();
            info.header = header(DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME, size_of_val(&info), source.adapterId, source.id);
            if DisplayConfigGetDeviceInfo(&mut info.header) != 0 || string(&info.viewGdiDeviceName) != name {
                continue;
            }
            let mut color = Color { header: header(15, size_of::<Color>(), target.adapterId, target.id), ..Default::default() };
            let on = if DisplayConfigGetDeviceInfo(&mut color.header) == 0 {
                color.mode == 2
            } else {
                color.header = header(9, size_of::<Color>() - 4, target.adapterId, target.id);
                DisplayConfigGetDeviceInfo(&mut color.header) == 0 && color.flags & 0b110 == 0b010
            };
            if !on {
                return None;
            }
            let mut level = DISPLAYCONFIG_SDR_WHITE_LEVEL::default();
            level.header = header(DISPLAYCONFIG_DEVICE_INFO_GET_SDR_WHITE_LEVEL, size_of_val(&level), target.adapterId, target.id);
            let known = DisplayConfigGetDeviceInfo(&mut level.header) == 0 && level.SDRWhiteLevel > 0;
            return Some(if known { level.SDRWhiteLevel * 80 / 1000 } else { crate::hdr::USUAL_WHITE });
        }
    }
    None
}

pub fn gpu_names() -> Vec<String> {
    let mut names = Vec::new();
    let mut dev = DISPLAY_DEVICEW { cb: size_of::<DISPLAY_DEVICEW>() as u32, ..Default::default() };
    while unsafe { EnumDisplayDevicesW(std::ptr::null(), names.len() as u32, &mut dev, 0) } != 0 {
        names.push(string(&dev.DeviceString));
    }
    names
}

struct Process(HANDLE);

impl Process {
    fn open(pid: u32) -> Option<Self> {
        let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
        (!handle.is_null()).then_some(Self(handle))
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.0) };
    }
}

pub fn process_path(pid: u32) -> Option<PathBuf> {
    let process = Process::open(pid)?;
    let mut buf = vec![0u16; 32768];
    let mut size = buf.len() as u32;
    let ok = unsafe { QueryFullProcessImageNameW(process.0, 0, buf.as_mut_ptr(), &mut size) };
    (ok != 0).then(|| PathBuf::from(String::from_utf16_lossy(&buf[..size as usize])))
}

pub fn is_running(pid: u32) -> bool {
    let Some(process) = Process::open(pid) else { return program_name(pid).is_some() };
    let mut code = 0;
    unsafe { GetExitCodeProcess(process.0, &mut code) != 0 && code == STILL_ACTIVE as u32 }
}

fn find_program<T>(mut look: impl FnMut(u32, String) -> Option<T>) -> Option<T> {
    use windows_sys::Win32::System::Diagnostics::ToolHelp::*;
    unsafe {
        let all = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if all == INVALID_HANDLE_VALUE {
            return None;
        }
        let mut entry = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let (mut more, mut found) = (Process32FirstW(all, &mut entry), None);
        while more != 0 && found.is_none() {
            found = look(entry.th32ProcessID, string(&entry.szExeFile));
            more = Process32NextW(all, &mut entry);
        }
        CloseHandle(all);
        found
    }
}

fn program_name(pid: u32) -> Option<PathBuf> {
    find_program(|id, name| (id == pid).then(|| name.into()))
}

pub fn programs() -> Vec<String> {
    let mut all = vec![];
    find_program::<()>(|_, name| {
        all.push(name);
        None
    });
    all
}

pub struct Window {
    pub pid: u32,
    pub path: PathBuf,
    handle: HWND,
}

impl Window {
    pub fn of(handle: HWND, pid: u32) -> Option<Self> {
        let path = process_path(pid).or_else(|| program_name(pid))?;
        Some(Self { pid, path, handle })
    }

    pub fn title(&self) -> String {
        let mut text = [0u16; 256];
        unsafe { GetWindowTextW(self.handle, text.as_mut_ptr(), text.len() as i32) };
        string(&text)
    }

    pub fn fills_screen(&self) -> bool {
        !is_store_frame(self.handle) && (fills_screen(self.handle) || has_the_screen_to_itself())
    }
}

fn is_store_frame(window: HWND) -> bool {
    let mut class = [0u16; 64];
    unsafe { GetClassNameW(window, class.as_mut_ptr(), class.len() as i32) };
    string(&class) == "ApplicationFrameWindow"
}

fn owner(window: HWND) -> u32 {
    unsafe extern "system" fn inside(child: HWND, data: LPARAM) -> i32 {
        let (frame, found) = unsafe { &mut *(data as *mut (u32, u32)) };
        unsafe { GetWindowThreadProcessId(child, found) };
        i32::from(found == frame)
    }
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(window, &mut pid) };
    if pid != 0 && is_store_frame(window) {
        let mut pids = (pid, pid);
        unsafe { EnumChildWindows(window, Some(inside), &mut pids as *mut _ as isize) };
        return pids.1;
    }
    pid
}

pub fn front_pid() -> u32 {
    owner(unsafe { GetForegroundWindow() })
}

pub fn front() -> Option<Window> {
    let handle = unsafe { GetForegroundWindow() };
    let pid = owner(handle);
    if handle.is_null() || pid == 0 || pid == std::process::id() { None } else { Window::of(handle, pid) }
}

pub fn windows() -> Vec<(HWND, u32)> {
    unsafe extern "system" fn collect(window: HWND, data: LPARAM) -> i32 {
        let list = unsafe { &mut *(data as *mut Vec<(HWND, u32)>) };
        let tool = unsafe { GetWindowLongW(window, GWL_EXSTYLE) as u32 } & WS_EX_TOOLWINDOW != 0;
        if !tool && unsafe { IsWindowVisible(window) != 0 && GetWindow(window, GW_OWNER).is_null() } && !is_store_frame(window) {
            let mut r = RECT::default();
            let mut pid = 0;
            unsafe {
                GetWindowRect(window, &mut r);
                GetWindowThreadProcessId(window, &mut pid);
            }
            let big = r.right - r.left >= 320 && r.bottom - r.top >= 240;
            if pid != std::process::id() && (big || unsafe { IsIconic(window) } != 0) {
                list.push((window, pid));
            }
        }
        1
    }
    let mut list = vec![];
    unsafe { EnumWindows(Some(collect), &mut list as *mut _ as isize) };
    list
}

fn has_the_screen_to_itself() -> bool {
    use windows_sys::Win32::UI::Shell::{QUNS_RUNNING_D3D_FULL_SCREEN, SHQueryUserNotificationState};
    let mut state = 0;
    unsafe { SHQueryUserNotificationState(&mut state) >= 0 && state == QUNS_RUNNING_D3D_FULL_SCREEN }
}

fn place_and_screen(window: HWND) -> Option<(RECT, RECT)> {
    unsafe {
        let mut r = RECT::default();
        let monitor = MonitorFromWindow(window, MONITOR_DEFAULTTONULL);
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..std::mem::zeroed() };
        let known = GetWindowRect(window, &mut r) != 0 && !monitor.is_null() && GetMonitorInfoW(monitor, &mut info) != 0;
        known.then_some((r, info.rcMonitor))
    }
}

fn fills_screen(window: HWND) -> bool {
    unsafe {
        if window == GetShellWindow() || window == GetDesktopWindow() || IsZoomed(window) != 0 {
            return false;
        }
        if (GetWindowLongW(window, GWL_STYLE) as u32) & WS_CAPTION == WS_CAPTION {
            return false;
        }
    }
    let Some((r, m)) = place_and_screen(window) else { return false };
    r.left <= m.left && r.top <= m.top && r.right >= m.right && r.bottom >= m.bottom
}

pub fn one_row_more(window: isize) {
    let window = window as HWND;
    let Some((r, m)) = place_and_screen(window) else { return };
    if (r.left, r.top, r.right, r.bottom) == (m.left, m.top, m.right, m.bottom) {
        let (wide, high) = (m.right - m.left, m.bottom - m.top + 1);
        unsafe { SetWindowPos(window, null_mut(), m.left, m.top, wide, high, SWP_NOZORDER | SWP_NOACTIVATE) };
    }
}

pub fn open(target: impl AsRef<std::ffi::OsStr>) {
    unsafe {
        ShellExecuteW(null_mut(), wide("open").as_ptr(), wide(target).as_ptr(), std::ptr::null(), std::ptr::null(), SW_SHOWNORMAL);
    }
}
pub fn reveal(path: &std::path::Path) {
    use std::os::windows::process::CommandExt;
    if let Ok(mut child) = std::process::Command::new("explorer.exe").raw_arg("/select,").arg(path).spawn() {
        std::thread::spawn(move || child.wait());
    }
}

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

pub fn install_location() -> Option<PathBuf> {
    CURRENT_USER
        .open(r"Software\Microsoft\Windows\CurrentVersion\Uninstall\MimiClip")
        .and_then(|k| k.get_string("InstallLocation"))
        .ok()
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
}
pub fn steam_folder() -> Option<PathBuf> {
    let path = CURRENT_USER.open(r"Software\Valve\Steam").and_then(|k| k.get_string("SteamPath")).ok()?;
    Some(PathBuf::from(path.replace('/', "\\")))
}
pub fn login_enabled() -> bool {
    CURRENT_USER.open(RUN).and_then(|k| k.get_string("MimiClip")).is_ok()
}
pub fn set_launch_at_login(on: bool, background: bool) -> Result<(), String> {
    if !on && !login_enabled() {
        return Ok(());
    }
    let key = CURRENT_USER.create(RUN).map_err(|e| e.to_string())?;
    if on {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let suffix = if background { " --background" } else { "" };
        key.set_string("MimiClip", format!("\"{}\"{suffix}", exe.display()))
    } else {
        key.remove_value("MimiClip")
    }
    .map_err(|e| e.to_string())
}

pub fn notify(title: &str, body: &str, icon: Option<&std::path::Path>) {
    use crate::hotkeys::APP_ID;
    use windows::{
        Data::Xml::Dom::XmlDocument,
        UI::Notifications::{ToastNotification, ToastNotificationManager},
    };
    let send = || -> windows::core::Result<()> {
        let key = CURRENT_USER.create(format!(r"Software\Classes\AppUserModelId\{APP_ID}"))?;
        key.set_string("DisplayName", "MimiClip")?;
        if let Some(path) = icon {
            key.set_string("IconUri", path.to_string_lossy())?;
        }
        let escape = |s: &str| s.replace(|c: char| c.is_control(), " ").replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
        let xml = XmlDocument::new()?;
        xml.LoadXml(&format!(r#"<toast><visual><binding template="ToastGeneric"><text>{}</text><text>{}</text></binding></visual><audio silent="true"/></toast>"#,escape(title),escape(body)).into())?;
        let toast = ToastNotification::CreateToastNotification(&xml)?;
        ToastNotificationManager::CreateToastNotifierWithId(&APP_ID.into())?.Show(&toast)
    };
    if let Err(e) = send() {
        eprintln!("Notification: {e}");
    }
}
