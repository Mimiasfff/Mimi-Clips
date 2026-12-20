# MimiClip for Windows x64

This local test build follows [test-branch at e3198ed](https://github.com/Mimiasfff/Mimi-Clips/tree/e3198eda56ea542509ca576561a5610c544d1206). It includes the eight-step welcome tour. The original GitHub branches are unchanged.

## Start clipping

1. Keep **MimiClip.exe**, **ffmpeg.exe** and **ffprobe.exe** together. Open **MimiClip.exe**. No installation or administrator access is needed.
2. The default replay buffer starts after the encoder check. It captures your primary monitor, app audio and default microphone, keeping about 60 seconds in memory. Use **Settings > General** to disable automatic recording or **Settings > Audio** to switch off the mic.
3. Press **Alt+F10** to save. The new MP4 appears in your Windows Videos folder under **MimiClip**, grouped by the foreground app or Steam game. The **Save clip** button works too. A save waits for the current video fragment to finish.
4. Open a clip to trim, cut, mix or export it. Drag a clip to a folder or an app that accepts file drops. Use **Show in folder** if the destination declines the drop.

**Alt+Shift+F10** toggles recording. Check **Settings > Hotkeys** for shortcut conflicts. Closing the window while recording minimizes it by default. Choose **Quit** in the sidebar to exit. Login startup is opt-in under **Settings > General**.

## Recording and sound

- **Settings > Recording** selects the monitor, encoder, codec, buffer length, RAM or disk, and mouse cursor. Use **Apply & restart buffer** after changes. Try **Compatibility mode (GDI)** if Windows Graphics Capture fails. Both modes capture the selected monitor. This build has no individual-window picker.
- On AMD, **Balanced** is the default replay encoder preset. Choose **Quality** under **Settings > Recording > AMD preset** to spend more encoder time on motion detail. Both use the bitrate selected by the Quality row. Exports still use the Quality encoder preset.
- On supported AMD displays, Windows Graphics Capture passes frames directly through AMF for BT.709 conversion and hardware encoding. If the GPU conversion fails before the first fragment, MimiClip retries once using CPU conversion. The recorder log shows when this happens.
- Start with H.264 and Auto. FFmpeg probes available hardware encoders. Software encoding uses more CPU. If recording stutters, try 30 fps or a lower quality setting.
- **Settings > Audio** routes active Windows audio sessions by executable name. Examples include `discord` for Chat and `spotify` for Music. Game receives the remaining app sessions. Click **Refresh** while the apps are playing to see their names. Restart the buffer after edits.
- For one desktop mix plus a separate mic, disable Chat and Music. If Windows rejects process loopback, the recorder falls back to desktop sound on the enabled Game track. New sessions may take a moment to appear. Protected apps and system sounds may be absent. Check **Settings > Advanced** for audio and recorder errors.
- RAM mode holds compressed video fragments in memory. Disk mode writes temporary fragments to the local cache. Long, high-resolution buffers can take substantial space. A new buffer starts empty.

## Files and commands

Settings and library metadata live in `%APPDATA%\mimiclip`. The cache is in `%LOCALAPPDATA%\mimiclip`. Exports go to the library's `Exports` folder. The app sends deleted library clips to the Recycle Bin.

From PowerShell in the app folder, use `.\MimiClip.exe save`, `.\MimiClip.exe toggle`, `.\MimiClip.exe show` or `.\MimiClip.exe quit`. For console output use `.\MimiClip.exe encoders | Out-String`.

## Build from the source checkout

Use Windows x64 with Rust MSVC, Visual Studio C++ Build Tools, the Windows SDK and a full FFmpeg build on PATH. This package was tested with FFmpeg 9.1. The default capture mode requires the gfxcapture filter.

```powershell
.\build-windows.ps1 -Test
```

The script builds the locked release and copies it with the installed FFmpeg tools into `target\MimiClip-Windows`. For a different destination pass `-Destination`. The normal tests use generated media. Two optional hardware checks run with `cargo test --release --locked -- --ignored`. They briefly capture the display in memory and play a near-silent loopback signal. They save no desktop footage and do not open the mic.

For isolated testing, set `MIMICLIP_PROFILE` to an absolute scratch folder. It separates settings, library, clips, cache and CLI control. Windows startup and global shortcuts still belong to the current Windows session.

MimiClip code is GPL-3.0-or-later. The original branding remains Mimi's artwork. The portable folder includes the font licenses and the installed FFmpeg distribution's license and source information under **Licenses**.
