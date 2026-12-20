<div align="center">
  <img src="assets/brand/mimi-kitty.png" width="96" alt="">
  <h1>MimiClip</h1>
  <p><strong>Save the last minute of your game on Linux.</strong><br>
  Press <kbd>Alt</kbd> + <kbd>F10</kbd> to keep a replay, cut it down and mix the audio before you share it.</p>
  <p><a href="#install">Install</a> · <a href="#first-clip">First clip</a> · <a href="#shortcuts">Shortcuts</a> · <a href="#troubleshooting">Troubleshooting</a> · <a href="https://github.com/Mimiasfff/Mimi-Clips/issues/new/choose">Report a bug</a></p>
  <p><img src="docs/editor.png" alt="MimiClip editing a sunset racing clip with two timeline sections, moment markers and separate Game, Chat, Mic and Music controls"></p>
  <p><sub>Wayland and X11 &nbsp; · &nbsp; Rust and egui &nbsp; · &nbsp; GPL-3.0-or-later</sub></p>
</div>

## What you can do

| While you play | After the match |
| --- | --- |
| Keep the last 10–600 seconds in a rolling buffer, in RAM by default. | Hover over a clip for a silent preview. Find it later by game, folder or favourite. |
| Save a short replay or mark a moment without leaving the game. | Find a marked moment on the timeline, trim the ends and slow a section to ½× or ¼×. |
| Record game audio, chat, microphone and music on separate tracks with GPU Screen Recorder. | Mute a conversation or lower the music before export. Check the waveform and red frame-drop markers. |
| Take a screenshot with <kbd>F7</kbd>. | Draw in your theme colours, crop the picture and save a separate PNG. |

## Install

MimiClip builds from source. Use a recent stable Rust toolchain from [rustup](https://rustup.rs/), Git, a C compiler, pkg-config and the Wayland and xkbcommon development libraries. Install **FFmpeg** with `ffprobe`, H.264 encoding and PulseAudio support, plus **[GPU Screen Recorder](https://git.dec05eba.com/gpu-screen-recorder/about/)** for the default recorder and screenshots. The app calls the command-line tools directly.

On Arch Linux or CachyOS, install the system dependencies first.

```sh
sudo pacman -S --needed base-devel git wayland libxkbcommon ffmpeg gpu-screen-recorder
```

Then build and install as your regular user.

```sh
git clone https://github.com/Mimiasfff/Mimi-Clips.git
cd Mimi-Clips
./install.sh
~/.local/bin/mimiclip
```

The installer adds a desktop launcher and places the executable in `~/.local/bin`. Add that directory to your PATH to run the commands below. To try the app without installing, run `cargo run --release --locked` from the checkout.

## First clip

1. Open **Settings → Recording** and choose a capture source. On Wayland, approve the desktop capture prompt. Check **Settings → Audio** before recording a voice chat.
2. Look for the running replay buffer in the sidebar. Click **Start buffer** if it is off.
3. Press <kbd>Alt</kbd> + <kbd>F8</kbd> when something happens, then <kbd>Alt</kbd> + <kbd>F10</kbd> to save. A mark only appears in a saved clip that includes that moment.
4. Open the clip, drag the coloured handles to trim, and press <kbd>S</kbd> to split. Select a section to change its speed or remove it.
5. Pick an export preset. For a portrait clip, enable **Vertical 9:16** and drag the preview sideways to choose the frame.

> [!TIP]
> Right-click a clip and choose **Make a Discord copy** to create a size-limited file in **Exports**. Set your limit in **Settings → Export**. For a private mix, mute unwanted tracks in the editor and export from there. The quick copy uses all tracks.

<details>
<summary><strong>Browse the library</strong> · Click to see the full view</summary>

![MimiClip library with four racing clips, favourites, game filters and folders](docs/library.png)

Use Ctrl+click to pick individual clips or Shift+click for a range. On Wayland, drag a clip into another app or use **Copy**. On X11, use **Show in folder** to share a file.

</details>

## Shortcuts

These are the requested defaults. Your desktop decides which shortcuts it grants. Check **Settings → Hotkeys** for the actual bindings. If the GlobalShortcuts portal is unavailable, assign the commands in your desktop settings while MimiClip is running.

| Keys | Action | Command |
| --- | --- | --- |
| <kbd>Alt</kbd> + <kbd>F10</kbd> | Save the replay, 60 seconds by default | `mimiclip save` |
| <kbd>Alt</kbd> + <kbd>F9</kbd> | Save the last 15 seconds by default | `mimiclip save-short` |
| <kbd>Alt</kbd> + <kbd>F8</kbd> | Mark a moment | `mimiclip mark` |
| <kbd>F7</kbd> | Take a screenshot | `mimiclip screenshot` |
| <kbd>Alt</kbd> + <kbd>Shift</kbd> + <kbd>F10</kbd> | Start or stop the buffer | `mimiclip toggle` |

By default, closing the window keeps an active recording running in the background. Use `mimiclip show` to bring it back. **Quit** or `mimiclip quit` stops recording and clears the unsaved buffer.

## Troubleshooting

<details>
<summary><strong>Recording won't start</strong></summary>

Run `gpu-screen-recorder --version`, `ffmpeg -version` and `ffprobe -version` in a terminal. On Wayland, check that PipeWire and a desktop portal for your compositor are running. The alternative FFmpeg ring buffer uses X11 capture and supports desktop and microphone audio only.

For an encoder list, run `mimiclip encoders`. The editor tries VA-API for large previews and falls back to software decoding. In **Settings → Encoders**, check which hardware and software encoders passed the local test.

</details>

<details>
<summary><strong>A screenshot saves but won't paste, or a popup is missing</strong></summary>

For automatic screenshot copying, install `wl-clipboard` on Wayland or `xclip` on X11. File copying and dragging from the library use Wayland and depend on the receiving app. If copying fails, the file is still in the library.

In-game popups need a compositor with layer-shell support. Try **Settings → General → Preview**. Desktop notifications use `notify-send`. The optional save sound uses `pw-play` or `paplay`.

</details>

<details>
<summary><strong>An export is too large or a cut starts early</strong></summary>

Size presets aim for 10, 50 or 500 MB, or a custom limit. If retries cannot fit the file, shorten the clip or increase the limit. **Original** can copy streams without re-encoding, so a cut can start at a nearby keyframe. Use **High** for a re-encoded cut.

</details>

<details>
<summary><strong>Storage, privacy and updates</strong></summary>

| Item | Default location |
| --- | --- |
| Clips | `~/Videos/MimiClip/<Game>/` |
| Screenshots and exported copies | `Screenshots/` and `Exports/` under the clips folder |
| Temporary drag renders | `.share/` under the clips folder, cleaned on startup after a day |
| Settings | `~/.config/mimiclip/config.toml` |
| Library metadata | `~/.local/share/mimiclip/library.json` |
| Thumbnails and cache | `~/.cache/mimiclip/` |

MimiClip checks running processes locally to identify games. Screen capture can include notifications and private conversations. Review the image and audio before sharing. Exporting a Discord copy saves a local file. You choose where to send it.

Automatic cleanup is off by default. If you enable it in **Clips & storage**, older eligible clips move to the trash. Favourites, screenshots and exports are excluded.

**Settings → Updates** uses `curl` to check GitHub Releases. Startup checks are off by default. To update a clean source checkout, quit MimiClip, run `git pull --ff-only`, then run `./install.sh` again. To uninstall, disable launch at login, quit the app and run `./install.sh uninstall`. Clips and settings stay on disk.

</details>

## Contributing

See the [development and testing guide](CONTRIBUTING.md). When [reporting an issue](https://github.com/Mimiasfff/Mimi-Clips/issues/new/choose), include the desktop, session type, GPU and steps to reproduce it. Remove personal paths and private media from logs and screenshots.

## Credits and licensing

MimiClip is written in Rust with [egui](https://github.com/emilk/egui). The code uses [GPL-3.0-or-later](LICENSE). [Inter](assets/fonts/Inter-OFL.txt) and [JetBrains Mono](assets/fonts/JetBrainsMono-OFL.txt) use the SIL Open Font License. The built-in notification sound is Mimi’s Mimicord sound. The artwork in `assets/brand/` belongs to Mimi and is excluded from the code licence. Please replace it in forks.
