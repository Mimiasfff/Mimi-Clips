# MimiClip for Windows x64

Use the installer for a Start menu shortcut, or extract the portable ZIP and open **MimiClip.exe**. Both editions share your existing clips and preferences. Save your replay and choose **Quit** before switching versions.

## Start clipping

1. On a fresh profile, close private windows before launch. Keep **MimiClip.exe**, **ffmpeg.exe**, **ffmpeg-nvenc.exe** and **ffprobe.exe** together.
2. The default replay buffer starts after the encoder check. It captures your primary monitor, app audio and default microphone, keeping about 60 seconds in memory. Use **Settings > General** to disable automatic recording or **Settings > Audio** to switch off the mic.
3. Press **Alt+F10** to save. The new MP4 appears in your Windows Videos folder under **MimiClip**, grouped by the foreground app or Steam game. The **Save clip** button works too. A save waits for the current video fragment to finish.
4. Open a clip to trim, cut, mix or export it. Drag a clip to a folder or an app that accepts file drops. Use **Show in folder** if the destination declines the drop.

Press **Alt+F9** for a shorter replay (15 seconds by default) or **Alt+F8** to mark a moment. A marker appears on the timeline when you save a replay that includes it. Full and short replays start on keyframes, so the duration may vary slightly.

**F7** saves a PNG or JPG in **Screenshots** and copies the image by default. Choose a monitor and clipboard preference in **Settings → Hotkeys**. Automatic follows the recording display. Open a screenshot to crop, draw and save a separate PNG.

**Alt+Shift+F10** stops or starts recording. Stopping clears unsaved footage. Check **Settings > Hotkeys** for shortcut conflicts. Closing the window moves MimiClip to the tray by the clock, where it keeps running. Click its icon to open it, or right-click it to save a clip or quit. Windows may hide the icon behind the **^** arrow; drag it out to keep it in view. To have the X quit MimiClip instead, turn off **Closing the window moves MimiClip to the tray** under **Settings > General**. **Quit** in the sidebar always exits. Login startup is opt-in under **Settings > General**.

## Log terminal and support reports

1. Click **Open log terminal** under **Settings > Advanced** to open a separate live window. **Settings > Appearance** can also show it in the sidebar. It can stay open while you use the main app. Closing the terminal leaves replay running.
2. Reproduce the problem. Use **Pause** to read the screen, search for a source such as Replay or Audio, or select **Warnings and errors only**. **Copy view** copies the matching rows.
3. Click **Export log**. Leave **Include system specs for this export** off for a standard log, or tick it to add a hardware section. Choose **Save as…** and a location. This exports the latest 4,096 events from this session, including hidden messages and events logged while paused. Review the file before sending it. MimiClip does not upload it.
4. After a crash, use **Log folder** and look for **previous.log** before restarting again. The folder is also available under **Settings > Advanced**. MimiClip rotates current.log to previous.log on launch and when it reaches 1 MiB. Both files stay under the local cache.

The optional report reads the Windows build, CPU model and available logical processors, usable RAM, graphics adapters, driver versions, adapter memory and display modes when available. It runs after you choose a destination. Those fields go only into that export. The checkbox resets every time. No account name, device serial, computer name or network address is requested. Device checks used for recording and encoder selection work independently of this option.

The normal log records local times, capture resolution, settings, encoder probes and fallback, audio routing, save and export results, whether an update installed, and error categories. Encoder names can indicate the GPU vendor. While replay runs, it samples buffer size, combined app and recorder CPU, and how busy the recorder and MimiClip's own window keep the graphics card, about every ten seconds. CPU is averaged over logical processors. The graphics figure is the busiest engine, the same way Task Manager counts it, but without the false jumps described under **Encoder speed**. Captured frames, audio samples, game titles, clip paths and raw FFmpeg commands are excluded. The older recorder output in Advanced is separate and may contain more private details.

## Recording and sound

- **Settings > Recording** selects the monitor, quality, picture size, frame rate, replay length and mouse cursor. **More video options** holds the encoder, codec, encoder effort and speed, frame timing, and RAM or disk. Use **Apply & restart buffer** after changes. Try **Compatibility mode (GDI)** there if Windows Graphics Capture fails. Both modes capture the selected monitor. This build has no individual-window picker.
- **Picture size** is **Auto** by default. It picks the biggest picture that is expected to stay under the **Graphics card use** limit, 10 % unless you change it, starting with your screen's size. If recording stays more than a tenth over the limit for about 20 seconds, it goes a size smaller, remembers that, and the buffer starts fresh. At 60 fps this means 1080p on most 1440p and 4K screens. **Auto goes down to** sets the smallest size it may pick: 1080p, 900p (the default) or 720p. Pick **Same as screen** to keep every pixel. Auto never changes the frame rate or codec, so pick 30 fps or HEVC yourself if you want less load still.
- **Encoder effort** is **Light** by default, the least work for NVENC, AMF or Quick Sync. **Balanced** is a little sharper in fast scenes. **Quality** uses the export encoder preset and can take twice as much of the graphics card. The Quality row controls bitrate separately. Replay settings do not change export presets.
- **Encoder speed** shows up with AMD cards and is **Full** by default, so the card finishes every picture as soon as it can. On **Power saving**, the driver may run its encoder more slowly. That saves under a watt on the test PC, but recording in 1080p then shows up as about twice the use, with the same picture. Auto doesn't shrink the picture because of what it measures in that mode.
- **Jumps in Task Manager with AMD cards** can be false. On the test PC, Windows often counts the time the encoder sleeps as work. When something moves again after a moment of stillness, like a loading screen, the reading can jump as high as 100 % for a second, though the card did nothing extra. FFmpeg shows the same without any screen capture. MimiClip leaves these jumps out of its log and out of what Auto decides.
- **Frame timing** is **Only new pictures** by default. Moments where nothing on the screen changed aren't encoded again, so clips have a variable frame rate. While the screen stands completely still, MimiClip changes one nearly invisible pixel in its corner about twice a second, which keeps sound and picture flowing. Choose **Steady** for a constant frame rate, for example if a video editor has trouble with your clips.
- After the screen was off or locked for more than a minute, or ten seconds with **Steady** timing, the buffer starts fresh. A full session carries on in a new file.
- **Settings > Recording** shows the active encoder and frame path. Direct3D 11 passes GPU surfaces to NVENC, AMF or Intel Quick Sync. If GPU sharing fails at startup, the app retries with CPU conversion. Auto can then try other detected encoders for the selected codec. These retries end after the first video fragment.
- Start with H.264 and Auto. FFmpeg probes available hardware encoders. Software encoding uses more CPU. If recording stutters, try 30 fps or a lower quality setting.
- **Settings > Audio** routes active Windows audio sessions by executable name. Examples include `discord` for Chat and `spotify` for Music. Game receives the remaining app sessions. Click **Refresh** while the apps are playing to see their names. Restart the buffer after edits.
- For one desktop mix plus a separate mic, disable Chat and Music. If Windows rejects process loopback, the recorder falls back to desktop sound on the enabled Game track. New sessions may take a moment to appear. Protected apps and system sounds may be absent. Check **Settings > Advanced** for audio and recorder errors.
- Each track has a **Record from** list in **Settings > Audio**. Game, Chat and Music record their apps by default. Pick **Everything that plays on** a device to record that whole device instead, for example when an app plays through SteelSeries Sonar or another virtual device that hides it from per-app capture. MimiClip warns when a track can't capture its app, and may switch Game to everything you hear on your output device so the sound isn't lost.
- **Full desktop capture** and **Clip games only** on the Clips page choose when to record. Full desktop records whenever the buffer is on. Games only starts the buffer when a game opens and stops it a while after the game closes, and puts no load on the graphics card the rest of the time. **When to record** in **Settings > Recording** is the same choice, with how long to wait after a game closes. **Settings > Appearance** can hide the choices on the Clips page.
- The **Webcam layer** in **Settings > Recording** records a DirectShow camera through FFmpeg alongside the replay buffer. It's off by default. Choose 360p, 480p or 720p, and use **Timing** if the camera runs early or late. The camera's light stays on while the buffer runs.
- **Record full session** on the Clips page and in the sidebar records from start to stop next to the replay buffer, from the same encoded picture, so it adds almost no load. **Every game** next to it records each game by itself, from when it opens until it closes. **Settings > Recording > Full session recording** also has a length limit, a new file every so often and the free space to keep. After a crash, MimiClip recovers what was recorded the next time it opens.
- **Per-game settings** in **Settings > Games** change the replay length, short clip length, quality, frame rate, codec, resolution, mouse cursor or session recording for one game. A change to the picture, such as the frame rate, restarts the buffer when the game opens.
- **HDR monitor** in **Settings > Recording** has three choices. **Make it look normal** converts to standard colours while recording. **Keep HDR** records HDR10 and needs HEVC or AV1. **Off** records as earlier versions did. It only does anything while Windows has HDR switched on for the recorded monitor. Conversion uses Vulkan through libplacebo. If that fails at startup, the recorder falls back to the normal path and tells you.
- The **Button overlay** in **Settings > Recording** saves the keys and controller buttons you choose. It's off by default, only works while a game is in front, and stops after a chat key until you press Enter or Escape. Turn it off before typing a password inside a game.
- **Settings > Automatic clips** saves a clip or adds a marker when something happens in Counter-Strike 2, Dota 2 or Rocket League. It's off by default. Every event can save a clip, add a marker or do nothing. Restart a game once after turning it on. Dota 2 also needs the `-gamestateintegration` launch option in Steam. If a game isn't found, choose the folder it's installed in. It uses only the data these games officially share on this computer, and nothing is saved while the replay buffer is off.
- **Things on screen** in **Settings > Automatic clips** works in any game. Pick a clip with something that only shows up when it matters, like the picture you get for a kill, and draw a box around it, bigger if it moves. MimiClip then looks for it in your newest clips of that game, up to 20 minutes of them, and you click the ones it got wrong. It works better once you have a few clips of the game. While you play, it looks at one picture of the recording about every second, so it can miss something that's gone faster than that. Teach it again if the game's display changes in size or look.
- Controller shortcuts in **Settings > Hotkeys** read XInput controllers, such as Xbox controllers. Other controllers need a tool that presents them as an Xbox controller.
- **Settings > Hotkeys > Clip by voice** saves a clip, adds a marker, takes a screenshot or starts a session recording when you say your own words. It's off by default. It needs the Mic track in **Settings > Audio** and the replay buffer running, and normally only acts while a game is open. MimiClip compares sounds, so words that sound nearly the same can set it off.
- **Settings > General > Streamer mode** hides friends, messages, codes and your Windows name in MimiClip while OBS, Streamlabs, XSplit or another streaming program is open. **Show it anyway** uncovers a page until you leave it. It only changes MimiClip's own window: other programs, and videos you play, look the same as always.
- **Settings > Sharing > Your setup** saves your theme, shortcuts and other choices to a `.mimiclip` file, and opens one after showing what it changes.
- **Send to phone** listens on your local network. Windows Firewall may ask about MimiClip the first time. Allow private networks so your phone can connect.
- **Settings → Games** shows the game MimiClip sees. It checks every second and knows games from Steam, Epic Games, GOG, EA, Ubisoft, Riot, Xbox and the Microsoft Store, Minecraft, Roblox, and every game Windows itself recognises. A game keeps counting while you use another window. Launchers and Steam tools such as Wallpaper Engine don't count. **Not a game** stops a wrong match, and **Your games** adds or renames one.
- **Settings → Themes** has 55 themes in six groups: Classic, Nature, Seasons, Gaming, Cute and Pride. Themes from earlier versions kept their place under a new name. **Seasons** at the top of the page picks one of them by the date, and is off by default.
- The editor decodes recordings above 1080p60 on the graphics card, and so does it with 2× or 4× sections of big recordings. If the card can't, the processor does it.
- Where starting FFmpeg is slow, one idle `ffmpeg.exe` (sometimes also `ffprobe.exe`) waits in the background so that clips open at once. It takes about 20 MB of memory and leaves two minutes after it was last needed.
- Full screen stays a normal window that's one row of pixels taller than the monitor, so popups and other windows can still come up on top of it.
- The popup uses a click-through window on your main monitor. Try borderless mode if a game hides it. You can switch to desktop notifications in **Settings → General**.
- RAM mode holds compressed video fragments in memory. Disk mode writes temporary fragments to the local cache. Long, high-resolution buffers can take substantial space. A new buffer starts empty.

## GPU compatibility and test checklist

MimiClip probes for NVIDIA NVENC, AMD AMF, Intel Quick Sync and software encoders. **Settings > Advanced** shows the result of a short test encode per codec. The GPU, drivers and available hardware determine what works. A short encode cannot predict sustained game performance.

| Hardware to check | Expected recording behavior |
| --- | --- |
| GeForce 10 series and Pascal notebooks | Try H.264 and HEVC where available, including the compatibility helper on older drivers. |
| GTX 16 series and RTX 20 / 30 series | Check H.264 and HEVC independently. AV1 decoding alone does not enable AV1 recording. |
| RTX 40 / 50 series and later | Also check AV1 where the hardware probe passes. |
| Models without NVENC, including GT 1030 | Auto can use another compatible encoder such as Intel Quick Sync, then software if needed. |
| AMD Radeon including older generations and integrated GPUs | Check AMF GPU conversion and the CPU conversion fallback. |
| Intel integrated graphics, Arc and hybrid laptops | Check QSV, internal and external displays, and fallback when the display and encoder use different GPUs. |

The package includes an older FFmpeg build for NVENC compatibility. MimiClip selects the compatibility build for a codec only if the primary probe fails and the compatibility probe succeeds. Recording and export encoding use the selected build. Previews and remuxing use the primary build.

For each machine record the model, driver, encoder, display, preset and active frame path. Compare CPU, 3D and video-engine load after a full replay window at the intended resolution and frame rate. The log has the recorder's CPU and graphics load every ten seconds. Save two clips, check duration, audio sync, colors and motion, then re-encode an export. Repeat on battery and external power for a laptop where possible. Automated tests simulate driver and codec differences. Real capture and quality still need validation on each GPU family.

### What has been tested on real hardware

| Checked | On |
| --- | --- |
| Replay, sessions, exports, GIFs, blur and zoom | Radeon RX 9060 XT, Windows 11, AMF and software encoders |
| Graphics load | Radeon RX 9060 XT with a busy 2560×1440 screen at 60 fps. In H.264 about 10 % at Auto's 1080p and 16 % at the screen's size, in HEVC or AV1 about 8 % at 1080p. Version 0.1.6 took about 22 % in H.264 at 1080p on the same PC, because the driver ran its encoder slowly. NVIDIA hardware has been confirmed working. Comparable NVIDIA and Intel load measurements aren't available |
| Updating | A separate test copy on the same PC. An installed copy while it was recording, with a file in use for 9 seconds, with a file in use for too long, and with MimiClip opened again halfway. A portable copy while it was recording. A portable copy from the button in Settings to the end, from beta 1 to beta 2 and from beta 2 to beta 3, with a local server. Not yet run that way with an installed copy |
| Picture and sound in step | The same PC, with a test window that flashes and beeps, on each capture path and codec the card has |
| HDR conversion filters and timing | The same PC with generated HDR video. Recording a monitor with HDR switched on has not been tested |
| NVIDIA | Confirmed working on physical hardware by testers. Model, driver, codecs and load figures were not reported. Fallback order also has simulated tests. |
| Intel | Command lines and fallback order tested in simulation. Physical hardware remains unverified. |
| Large clip library | The same PC with 1,200 generated clips |
| Button overlay | Simulated key and controller input. Not yet tried in a game |
| Webcam layer | Generated video. Not yet tried with a physical camera in this version |
| Community, accounts and Clip Together | The server's real code on the same PC. An automated walkthrough clicks through sign-up, friends, messages, sidebar profile preview, profile editing, local time, top 5 games, user ID, posts, editing a clip before it's posted, saving an edit, reports, blocking and suspension. More walkthroughs cover the Moderation page, once as the owner and once as a moderator with fewer rights, badges, group chats between three made-up people, sending a Clip Together code, leaving a Clip Together group and making a new one, being in several groups at once, pasted pictures, copied files, and ten made-up videos that are sideways, in pieces, uneven in size, without a length, silent, in surround sound or in older formats. Two copies of MimiClip with the usual settings ran against each other: one makes a group and sends the code, the other joins with the button, they see each other, and each hears about the other's clip. That also worked with WebSockets refused, and with WebSockets that never answer. Random clicks and typing ran for about 7,500 steps without a crash. Testers confirmed Clip Together between PCs. Account creation and posting have also been used on the live service. Paid ID changes and emails remain unverified |
| Connection to the internet | Built into MimiClip, so the curl that comes with Windows no longer matters. Accounts, beta keys, posts, pictures and uploads ran against the server's real code on the same PC. Reading from the live server, GitHub and Discord worked directly and through a proxy, without an account or a post. Not yet tried on another PC |
| Pasting into messages | The real window on a hidden desktop with its own clipboard. Ctrl+V with two copied files, then with a copied picture. Dropping files is simulated. Copying from File Explorer and dropping by hand haven't been tried |
| Closing to the tray | The real window on a hidden desktop with a stand-in taskbar, and an earlier build with the real one: closing, the icon and its menu, starting a second time, starting in the background, quitting, and closing with the switch off. The notification that shows the first time hasn't been tried |
| Import that removes the old clips | Made-up folders and files, with missing, changed and look-alike copies. Not yet tried with real clips from another app |
| Automatic clips | Stand-ins that send what each game documents, with the app saving real clips. Not yet tried with any of the real games |
| Things on screen | Made-up games, taught from one clip and from three, then two hours of play in which the picture never shows up. Recordings in H.264, HEVC and AV1. Not yet tried with a real game |
| Loud moments | The computer voices that come with Windows, talking and getting louder, as the microphone and as voice chat. Not yet tried with real people or in Discord |
| Clip by voice | The computer voices that come with Windows, saying the words at different speeds and pitches in between almost an hour of chatter, also over game noise and with an echo. Not yet tried with real people |
| Captions | A tiny model made for testing, from the download to the finished video. Not yet tried with a real speech model |
| Montages and all angles | Generated clips of one moment that start at different times, with noise and a drifting clock. Not yet tried with friends' real recordings |
| Highlight reels and quick sort | Generated clips, and a made-up full recording with markers. Not yet tried after a real evening of playing |
| Asking for an angle | The server's real code on the same PC, with a made-up friend: asking, sending only the part around the moment, and the clip opening next to yours. Not yet tried between two people |
| Streamer mode | A made-up OBS and made-up friends. An automated walkthrough reads every text MimiClip draws on each settings page, in Community and in the sharing windows, and looks for their names, messages and codes. Not yet tried with a real streaming program |
| Making old clips smaller | Generated clips, also while a game starts in between. Not yet tried with real recordings |
| Watch links, likes, comments, tags and clips from matches | The server's real code on the same PC, and a browser without a window. Not yet tried in Discord or with two real players |
| Recovery codes, two-step sign-in, Windows Hello and switching accounts | The server's real code on the same PC, with a stand-in for the Windows Hello prompt. Codes by email haven't been tried with a real mail service |
| Accounts made at mimiclip.cc | The page and the server's real code on the same PC, in a wide and a narrow window. Then signing in to such an account with MimiClip, up to the limit of 2 on one PC |

## Files and commands

Settings and library metadata live in `%APPDATA%\mimiclip`. The cache is in `%LOCALAPPDATA%\mimiclip`. Exports go to the library's `Exports` folder. The app sends deleted library clips to the Recycle Bin.

Uninstall Setup builds in **Windows Settings → Apps → Installed apps**. For portable builds, disable launch at login, quit and remove the extracted folder. Keep your clips outside that folder. Uninstalling leaves your settings and saved media in place. If you use automatic clips, turn them off first so MimiClip takes its settings back out of your games. **Settings > Uninstall** in MimiClip does that for you.

From PowerShell in the app folder, run `.\MimiClip.exe` with `save`, `save-short`, `mark`, `screenshot`, `toggle`, `session`, `show` or `quit`. For console output use `.\MimiClip.exe encoders | Out-String`.

## Build from the source checkout

Use Windows x64 with Rust MSVC, Visual Studio C++ Build Tools, the Windows SDK and a full FFmpeg build on PATH. This package was tested with FFmpeg 9.1. The default capture mode requires the gfxcapture filter.

```powershell
winget download --id Gyan.FFmpeg --exact --version 8.1.1 --source winget --download-directory .\target\nvenc
.\build-windows.ps1 -Test -NvencArchive .\target\nvenc\FFmpeg_8.1.1_X64_portable_en-US.zip
```

The script checks the archive against the [WinGet SHA-256](https://github.com/microsoft/winget-pkgs/blob/master/manifests/g/Gyan/FFmpeg/8.1.1/Gyan.FFmpeg.installer.yaml). Omitting `-NvencArchive` on a fresh build skips the older driver helper. It builds the locked release and copies it with the installed FFmpeg tools into `target\MimiClip-Windows`. For a different destination pass `-Destination`. The normal tests use generated media. Two optional hardware checks run with `cargo test --release --locked -- windows_capture_smoke process_loopback_opens --ignored --test-threads=1`. They briefly capture the display in memory and play a near-silent loopback signal. They save no desktop footage and do not open the mic.

For isolated testing, set `MIMICLIP_PROFILE` to an absolute scratch folder. It separates settings, library, clips, cache and CLI control. Windows startup and global shortcuts still belong to the current Windows session.

## Package a release

The Windows build script takes local source, Cargo and build paths out of the Rust and C parts of the program. `package-windows.ps1` stops if your user folder or the source folder is still named in it. Before publishing, verify that the packaged executable's reported version matches the release.

Use a clean Git checkout, PowerShell 7, NSIS 3 and the full Gyan FFmpeg 9.1 distribution on PATH. Download the 8.1.1 archive using the command above. From the repository root, run the following with `makensis.exe` on PATH or supply its path via `-MakeNSIS`.

```powershell
.\package-windows.ps1 -Test -NvencArchive .\target\nvenc\FFmpeg_8.1.1_X64_portable_en-US.zip
```

The script creates an unsigned per-user installer, portable ZIP and **SHA256SUMS.txt** in `target\release-assets`. Use a new `-OutputDirectory` for another build. Each package includes a source archive of the current commit under **Licenses**. Review the [release checklist](docs/release-checklist.md) before publishing. The script does not upload files or create a tag.

For a private beta, give Cargo.toml a version such as `0.3.0-beta.1` first. It counts as older than `0.3.0`, so testers get the finished release too. The finished files go on the account server with `mimiclip beta FOLDER`, where people with a beta key can download them.

MimiClip code is GPL-3.0-or-later. The original branding remains Mimi's artwork. The portable folder includes the font licenses and the installed FFmpeg distribution's license and source information under **Licenses**.
