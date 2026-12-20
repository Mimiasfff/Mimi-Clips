# MimiClip for Windows x64

This local test build follows [test-branch at e3198ed](https://github.com/Mimiasfff/Mimi-Clips/tree/e3198eda56ea542509ca576561a5610c544d1206). It includes the eight-step welcome tour. The original GitHub branches are unchanged.

## Start clipping

1. Keep **MimiClip.exe**, **ffmpeg.exe**, **ffmpeg-nvenc.exe** and **ffprobe.exe** together. Open **MimiClip.exe**. No installation or administrator access is needed.
2. The default replay buffer starts after the encoder check. It captures your primary monitor, app audio and default microphone, keeping about 60 seconds in memory. Use **Settings > General** to disable automatic recording or **Settings > Audio** to switch off the mic.
3. Press **Alt+F10** to save. The new MP4 appears in your Windows Videos folder under **MimiClip**, grouped by the foreground app or Steam game. The **Save clip** button works too. A save waits for the current video fragment to finish.
4. Open a clip to trim, cut, mix or export it. Drag a clip to a folder or an app that accepts file drops. Use **Show in folder** if the destination declines the drop.

**Alt+Shift+F10** toggles recording. Check **Settings > Hotkeys** for shortcut conflicts. Closing the window while recording minimizes it by default. Choose **Quit** in the sidebar to exit. Login startup is opt-in under **Settings > General**.

## Recording and sound

- **Settings > Recording** selects the monitor, encoder, codec, buffer length, RAM or disk, and mouse cursor. Use **Apply & restart buffer** after changes. Try **Compatibility mode (GDI)** if Windows Graphics Capture fails. Both modes capture the selected monitor. This build has no individual-window picker.
- **Balanced** reduces replay overhead on NVIDIA, AMD and Intel. **Quality** uses the export encoder preset. The Quality row controls bitrate separately. Replay settings do not change export presets.
- **Settings > Recording** shows the active encoder and frame path. Direct3D 11 passes GPU surfaces to NVENC, AMF or Intel Quick Sync. If GPU sharing fails at startup, the app retries with CPU conversion. Auto can then try other detected encoders for the selected codec. These retries end after the first video fragment.
- Start with H.264 and Auto. FFmpeg probes available hardware encoders. Software encoding uses more CPU. If recording stutters, try 30 fps or a lower quality setting.
- **Settings > Audio** routes active Windows audio sessions by executable name. Examples include `discord` for Chat and `spotify` for Music. Game receives the remaining app sessions. Click **Refresh** while the apps are playing to see their names. Restart the buffer after edits.
- For one desktop mix plus a separate mic, disable Chat and Music. If Windows rejects process loopback, the recorder falls back to desktop sound on the enabled Game track. New sessions may take a moment to appear. Protected apps and system sounds may be absent. Check **Settings > Advanced** for audio and recorder errors.
- RAM mode holds compressed video fragments in memory. Disk mode writes temporary fragments to the local cache. Long, high-resolution buffers can take substantial space. A new buffer starts empty.

## GPU compatibility and test checklist

The Windows target covers all desktop and notebook GeForce models from the 10 series onward, plus AMD and Intel. **Settings > Encoders** tests a short encode per codec. The GPU, drivers and available hardware determine what works. A short encode cannot predict sustained game performance.

| Hardware to check | Expected recording behavior |
| --- | --- |
| GeForce 10 series and Pascal notebooks | Try H.264 and HEVC where available, including the compatibility helper on older drivers. |
| GTX 16 series and RTX 20 / 30 series | Check H.264 and HEVC independently. AV1 decoding alone does not enable AV1 recording. |
| RTX 40 / 50 series and later | Also check AV1 where the hardware probe passes. |
| Models without NVENC, including GT 1030 | Auto can use another compatible encoder such as Intel Quick Sync, then software if needed. |
| AMD Radeon including older generations and integrated GPUs | Check AMF GPU conversion and the CPU conversion fallback. |
| Intel integrated graphics, Arc and hybrid laptops | Check QSV, internal and external displays, and fallback when the display and encoder use different GPUs. |

See [NVIDIA’s hardware matrix](https://developer.nvidia.com/video-encode-decode-support-matrix). The primary FFmpeg build in this package requires driver 610 for NVENC. The compatibility build targets driver 570 or newer, including the [582 Pascal release](https://www.nvidia.com/en-us/drivers/details/280050/). MimiClip selects the compatibility build for a codec only if the primary probe fails and the compatibility probe succeeds. Recording and export encoding use the selected build. Previews and remuxing use the primary build.

For each machine record the model, driver, encoder, display, preset and active frame path. Compare CPU, 3D and video-engine load after a full replay window at the intended resolution and frame rate. Save two clips, check duration, audio sync, colors and motion, then re-encode an export. Repeat on battery and external power for a laptop where possible. Automated tests simulate driver and codec differences. Real capture and quality still need validation on each GPU family.

## Files and commands

Settings and library metadata live in `%APPDATA%\mimiclip`. The cache is in `%LOCALAPPDATA%\mimiclip`. Exports go to the library's `Exports` folder. The app sends deleted library clips to the Recycle Bin.

From PowerShell in the app folder, use `.\MimiClip.exe save`, `.\MimiClip.exe toggle`, `.\MimiClip.exe show` or `.\MimiClip.exe quit`. For console output use `.\MimiClip.exe encoders | Out-String`.

## Build from the source checkout

Use Windows x64 with Rust MSVC, Visual Studio C++ Build Tools, the Windows SDK and a full FFmpeg build on PATH. This package was tested with FFmpeg 9.1. The default capture mode requires the gfxcapture filter.

```powershell
winget download --id Gyan.FFmpeg --exact --version 8.1.1 --source winget --download-directory .\target\nvenc
.\build-windows.ps1 -Test -NvencArchive .\target\nvenc\FFmpeg_8.1.1_X64_portable_en-US.zip
```

The script checks the archive against the [WinGet SHA-256](https://github.com/microsoft/winget-pkgs/blob/master/manifests/g/Gyan/FFmpeg/8.1.1/Gyan.FFmpeg.installer.yaml). Omitting `-NvencArchive` on a fresh build skips the older driver helper. It builds the locked release and copies it with the installed FFmpeg tools into `target\MimiClip-Windows`. For a different destination pass `-Destination`. The normal tests use generated media. Two optional hardware checks run with `cargo test --release --locked -- --ignored`. They briefly capture the display in memory and play a near-silent loopback signal. They save no desktop footage and do not open the mic.

For isolated testing, set `MIMICLIP_PROFILE` to an absolute scratch folder. It separates settings, library, clips, cache and CLI control. Windows startup and global shortcuts still belong to the current Windows session.

MimiClip code is GPL-3.0-or-later. The original branding remains Mimi's artwork. The portable folder includes the font licenses and the installed FFmpeg distribution's license and source information under **Licenses**.
