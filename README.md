# MimiClip

**Windows test build** · This local port is based on [test-branch](https://github.com/Mimiasfff/Mimi-Clips/tree/test-branch) at e3198ed, including the welcome tour. See [Windows setup and controls](WINDOWS.md) for capture, audio, startup and build instructions. The Linux instructions below apply to the Linux build.

A lightweight, open-source game clipper for Windows and Linux. Keep a replay buffer running while you play, hit a hotkey to save the last moments, then trim, rebalance the audio and export at the size you need. Written in Rust.

## Features

- **Replay buffer.** Saves the last 10–600 seconds when you press the hotkey (default **Alt+F10**). The buffer lives in RAM by default, so your disk doesn't wear down.
- **Works on Wayland and X11.** On Wayland it captures through the desktop portal (KDE Plasma, GNOME, Hyprland and others). On X11 it can also capture a monitor or window directly.
- **Every major GPU encoder.** MimiClip runs a quick test encode with each encoder ffmpeg offers and keeps only the ones that work on your PC:
  - Video APIs: NVIDIA NVENC, AMD AMF, Intel Quick Sync, VA-API (AMD and Intel) and Vulkan Video.
  - Codecs: H.264, HEVC and AV1.
  - If no GPU encoder works, it falls back to x264, x265 or SVT-AV1 on the CPU.
  - On multi-GPU systems you can choose which GPU encodes.
- **Separate audio channels, like SteelSeries.** **Game**, **Chat** (Discord, Vesktop, TeamSpeak and so on), **Mic** and **Music** (Spotify and so on) are each saved as their own track. You can rebalance or mute each one for every clip.
- **Clip library.** Clips are auto-tagged with the game you were playing (Steam, Proton, Lutris, Heroic, Wine). The library has thumbnails, favourites, search, sorting, rename and move-to-trash.
- **Editor.**
  - Preview with sound.
  - Drag the trim handles and scrub the thumbnail timeline.
  - Split a clip and cut sections out.
  - Each audio track gets its own volume slider and mute button.
- **Exporter with file sizes.**
  - Presets: Original, High, Medium and Low, plus Discord (10 MB), Discord Nitro Basic (50 MB), Discord Nitro (500 MB) and a custom size.
  - Each preset shows its file size before you export.
  - Target-size exports are checked after encoding and re-encoded smaller if they overshoot. When the bitrate is tight, MimiClip lowers the resolution or frame rate the way GG does.
  - "Original" does a lossless cut when nothing needs re-encoding.
- **Drag out to share, like GG.** Drag any clip from the library straight into Discord, a browser, a chat app or a folder. In the editor, drag the video (or the **Drag to share** card) to send your edit. MimiClip renders it with your export settings, so a Discord preset stays under the upload limit, and it isn't added to your library. This needs a Wayland session; on X11, export and use **Show in folder**.
- **Themes, lots of them.** Catgirl Café, Femboy Pastel, Neko Night, Sakura Dream, Bubblegum Kawaii, Magical Girl, Kitsune Autumn, Strawberry Milk, Idol Stage, Cyber Kitty, Vaporwave, Lavender Haze and Mint Choco, plus pride-flag themes (trans, lesbian, bi, pan, enby, ace, genderfluid, rainbow) and plain Midnight and OLED Black. Decorations such as paw prints, hearts, falling petals, stars, cat ears and thigh-high stripes are drawn by MimiClip itself, so no third-party art ships with the app. You can add your own header and background pictures, pick your own accent colours, and scale the whole interface.
- **Settings for everything.** Launch at login, background start, save sounds, export defaults, automatic cleanup of old clips (favourites are never touched, and everything goes to the trash), an Updates page, logs and reset in Advanced.
- **Light on resources.** While recording, the UI uses about 1% of one CPU core, and it doesn't redraw while the window is unfocused. Encoding runs on your GPU.

## Linux install

You need **ffmpeg** (thumbnails, editor, exporter) and **[gpu-screen-recorder](https://git.dec05eba.com/gpu-screen-recorder/about/)** (recording).

```sh
# Arch / CachyOS / Manjaro
sudo pacman -S ffmpeg gpu-screen-recorder

# then, from this folder
./install.sh
```

`install.sh` builds a release binary and installs it to `~/.local/bin`, along with a desktop entry. You need a Rust toolchain from [rustup.rs](https://rustup.rs).

## Linux hotkeys

On desktops that support the XDG **GlobalShortcuts** portal (KDE Plasma 6, GNOME 48+, Hyprland), MimiClip registers its hotkeys the first time it starts. Your desktop asks you to confirm them, and you can rebind them in its shortcut settings.

Anywhere else, bind these commands to keys yourself:

```sh
mimiclip save      # save a clip
mimiclip toggle    # start / stop the replay buffer
mimiclip show      # bring the window up
mimiclip quit      # stop recording and close MimiClip completely
mimiclip encoders  # list the encoders that work on this PC
```

### Closing vs. quitting

While the replay buffer is on, closing the window only minimizes MimiClip so it keeps recording, like GG. Hotkeys and `mimiclip save` keep working while it's minimized. To close it completely, click **Quit** in the sidebar, right-click MimiClip in your taskbar or app menu and choose **Quit MimiClip**, or run `mimiclip quit`. You can turn this off in Settings › Recording ("Keep recording when the window is closed").

## Linux recording engines

| Engine | Sessions | Encoders | Per-app audio tracks |
|---|---|---|---|
| **GPU Screen Recorder** (default) | Wayland + X11 | NVENC, VA-API (AMD / Intel), Vulkan Video, CPU | Yes: Game / Chat / Mic / Music |
| **FFmpeg ring buffer** | X11 | Any ffmpeg encoder detected (NVENC, AMF, QSV, VA-API, Vulkan, CPU) | Desktop + Mic |

On Wayland the only unprivileged way to capture the screen is the desktop portal, which is why GPU Screen Recorder is the default there. Exporting always uses the full ffmpeg encoder list.

## Where things live on Linux

- Clips: `~/Videos/MimiClip/<Game>/` (exports go in `Exports/`). You can change this in Settings.
- Drag-out renders: `~/Videos/MimiClip/.share/`. They are kept for a day so the receiving app can finish uploading, then removed the next time MimiClip starts.
- Settings: `~/.config/mimiclip/config.toml`
- Library data (titles, favourites, track names): `~/.local/share/mimiclip/library.json`
- Thumbnails: `~/.cache/mimiclip/`

## Building and hacking

```sh
cargo run --release
cargo test --release          # exporter, ring-buffer stitching, player (needs ffmpeg)
MIMICLIP_DEBUG=1 mimiclip     # print recorder commands and errors
```

Code layout:

- `encoders.rs`: encoder detection and the per-API ffmpeg arguments.
- `recorder.rs`: the two replay-buffer engines.
- `export.rs`: presets, size estimates and target-size encoding.
- `media.rs`: ffprobe, still frames and the preview player.
- `editor.rs`, `app.rs`, `theme.rs`, `icons.rs`: the UI, built with [egui](https://github.com/emilk/egui).

## License

The code is licensed under GPL-3.0-or-later (see `LICENSE`).

The fonts are Inter and JetBrains Mono, both under the SIL Open Font License (see `assets/fonts/`).

The artwork in `assets/brand/` is Mimi's branding and is **not** covered by the GPL. If you fork MimiClip, please replace it.
