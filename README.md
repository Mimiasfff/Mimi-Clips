<div align="center">
  <img src="assets/brand/mimi-kitty.png" width="96" alt="">
  <h1>MimiClip</h1>
  <p><strong>Save the last minute of your game on Windows or Linux.</strong><br>
  Press <kbd>Alt</kbd> + <kbd>F10</kbd> to keep a replay, cut it down and mix the audio.<br>
  Then share it anywhere, or with your friends in the built-in <a href="#community">community</a>.</p>
  <p><a href="#install">Install</a> · <a href="#first-clip">First clip</a> · <a href="#community">Community</a> · <a href="#shortcuts">Shortcuts</a> · <a href="#troubleshooting">Troubleshooting</a> · <a href="https://github.com/Mimiasfff/Mimi-Clips/issues/new/choose">Report a bug</a></p>
  <p><img src="docs/editor.png" alt="MimiClip editing a VALORANT clip with two timeline sections, a moment marker and separate Game, Chat, Mic and Music controls"></p>
  <p><sub>Windows x64 · Wayland · X11 &nbsp; · &nbsp; Rust and egui &nbsp; · &nbsp; GPL-3.0-or-later</sub></p>
</div>

## What you can do

| While you play | After the match |
| --- | --- |
| Keep the last 10–600 seconds in a rolling buffer, in RAM by default. | Hover over a clip for a silent preview, or watch it in full screen. Find it later by game, folder or favourite. |
| Save a short replay or mark a moment without leaving the game. | Find a marked moment on the timeline, trim the ends, slow a section down to ¼× and fast-forward the boring ones at 4×. |
| Record game audio, chat, microphone and music on separate tracks with WASAPI on Windows or GPU Screen Recorder on Linux. | Mute a conversation or lower the music before export. Check the waveform and red frame-drop markers. |
| Take a screenshot with <kbd>F7</kbd>. | Draw in your theme colours, crop the picture and save a separate PNG. |
| Record the whole desktop, or only while a game is running. | Scan a QR code to watch or save a clip on your phone, or post it to a Discord channel. |
| Save, mark or take a screenshot with a controller button combo, like View + RB. | Bring in clips from Medal, SteelSeries Moments, Discord, NVIDIA, AMD, the Xbox Game Bar, OBS Studio and Outplayed on Windows, or GPU Screen Recorder and OBS Studio on Linux. |
| Say your own words, like “Clip that!”, and MimiClip saves a clip without a key. | Stream without showing who you talk to: names, messages and codes are hidden while OBS is open. |
| Add your webcam as a layer in a corner of your clips. | Move, resize or hide the webcam, and clean up background noise on your mic when you export. |
| Record a full session next to the replay buffer, by hand or with every game. | Zoom in on a kill, blur a name or a chat box, and undo or redo any edit. |
| Keep different settings for each game, like 30 seconds for one and 2 minutes for another. | Lower the game and music when someone talks. |
| Save the keys or controller buttons you press, to show on the clip. It's never what you type in chat. | Export a GIF, or export and post several clips at once. |
| Record an HDR monitor without washed-out colours, or keep the HDR. | Save your setup to a file and share it with friends. |
| Get a clip by itself when you score, win or get an ace, in Counter-Strike 2, Dota 2 and Rocket League. | Find the clip already named after what happened, with a marker at each moment. |
| Get a clip or a marker when you or your friends shout or laugh out loud, in any game. | Turn what you say into captions. That happens on your PC, and they can go into every kind of export. |
| On Windows, show MimiClip something in one of your clips, like the picture you get for a kill, and it saves a clip every time it sees that again. | Have old clips made smaller by themselves, with the same length and all their sound tracks. |
| Clip at the same moment as your friends with Clip Together, then ask for their angle with one click. | Put everyone's view of that moment into one video, or make a montage of several clips with a song. |
| After playing, go through your new clips with one key each: keep, favourite, trash or post. | Turn the best moments into a highlight reel with one click, then change what you don't like. |
| Let MimiClip dress up for the season, with snow in winter and pumpkins at Halloween. | See your clips from this day in earlier years, also the ones you brought over from another app. |

Each of these can be turned off or changed in **Settings**. Games-only recording, automatic session recording, controller shortcuts, clipping by voice, the webcam layer, the button overlay, automatic clips, loud moments, mic noise removal, lowering sound under voices and the seasonal look are off until you turn them on. After an update, a blinking blue light shows you which settings are new.

Only Clip Together and the [community](#community) need an account, and it's free.

Pick one of 55 themes in **Settings → Themes**, or choose **Build a theme** to start from any of them and set your own colours, shapes and decorations. **Seasons**, on the same page, changes the whole look or just the decorations with the time of year. Your own theme is back as soon as you switch it off. Your themes are small `.css` scripts that can only change how MimiClip looks. Save as many as you like, post one under **Community → Themes**, or use one somebody else made.

Find **Furry** in **Settings → Themes → Cute**. Its foxes and paw prints are static. You can switch them off under **Decorations** or change the accents under **Colours** in **Settings → Appearance**.

## Install

### Windows x64

Choose one download from [GitHub Releases](https://github.com/Mimiasfff/Mimi-Clips/releases). Both include FFmpeg and use the same library and settings.

| Download | How to start |
| --- | --- |
| **MimiClip-…-Windows-x64-Setup.exe** | Run the per-user installer and open **MimiClip** from the Start menu. |
| **MimiClip-…-Windows-x64-Portable.zip** | Extract the entire ZIP into a writable folder. Keep the helper programs beside **MimiClip.exe** and launch it there. |

> [!IMPORTANT]
> On a fresh Windows profile, the replay buffer starts after the encoder check. It captures the main display, application audio and default microphone. Close private windows before launch. You can disable the mic in **Settings → Audio** and automatic recording in **Settings → General**.

To update, use **Settings → Updates → Download and install**, which installs the new version and reopens MimiClip. To update by hand, save your replay and choose **Quit**, then run the new installer or extract the portable edition into a new folder. See the [Windows guide](WINDOWS.md) for GPU settings, audio routing, uninstalling and building from source.

### Linux

Install **FFmpeg** with `ffprobe`, H.264 encoding and PulseAudio support, plus **[GPU Screen Recorder](https://git.dec05eba.com/gpu-screen-recorder/about/)** for the default recorder and screenshots.

On x86-64 with glibc 2.43 or later, download the **Linux-x86_64.tar.gz** file from [GitHub Releases](https://github.com/Mimiasfff/Mimi-Clips/releases). Extract it, open a terminal in the extracted folder and run `./install.sh` as your regular user. The installer adds MimiClip to your application menu. No Rust toolchain is needed for this download.

To build from source, use a recent stable Rust toolchain from [rustup](https://rustup.rs/), Git, a C compiler, pkg-config and the Wayland and xkbcommon development libraries. This also works on systems with older glibc.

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

1. Open **Settings → Recording** and choose a capture source. On Windows, start with **Auto** and **H.264**. On Wayland, approve the desktop capture prompt. Check **Settings → Audio** before recording a voice chat.
2. On the **Clips** page, choose **Clip games only** to record just while a game is open, or **Full desktop capture** to record everything. Look at the replay buffer at the bottom of the sidebar. Click **Start buffer** if it is off, or use its switch.
3. Press <kbd>Alt</kbd> + <kbd>F8</kbd> when something happens, then <kbd>Alt</kbd> + <kbd>F10</kbd> to save. A mark only appears in a saved clip that includes that moment.
4. Open the clip, drag the coloured handles to trim, and press <kbd>S</kbd> to split. Select a section to change its speed or remove it. **Save as a clip** keeps your edit as a new clip, and the one you started from stays as it is.
5. Open the **Export** tab and pick a preset. For a portrait clip, enable **Vertical 9:16** and drag the preview sideways to choose the frame.

Press <kbd>F11</kbd> or double-click the picture to watch in full screen, and <kbd>Esc</kbd> to go back. That also works for screenshots, while you sort new clips and for posts in the Community. If you trashed the wrong clip, choose **Undo** in the message or press <kbd>Ctrl</kbd> + <kbd>Z</kbd> on the Clips page.

> [!TIP]
> Right-click a clip and choose **Make a Discord copy** to create a size-limited file in **Exports**. Set your limit in **Settings → Export**. For a private mix, mute unwanted tracks in the editor and export from there. The quick copy uses all tracks.

To hide a name or zoom in, pause where it should start and use **Blur an area** or **Zoom in here** on the **Edit** tab beside the preview. Drag it into place on the picture, and drag its bar under the timeline to change when it shows. <kbd>Ctrl</kbd> + <kbd>Z</kbd> takes a change back and <kbd>Ctrl</kbd> + <kbd>Y</kbd> puts it back. The original clip is never changed.

To record a whole match, use **Record full session** on the Clips page or in the sidebar. The replay buffer keeps working while it runs. Turn on **Every game** to record each game by itself. Set a length limit or a new file every so often in **Settings → Recording**.

On Windows, recording aims to use about 10 % of your graphics card or less. For that, screens bigger than 1080p are usually recorded in 1080p, and slower cards can go down to 900p. To keep every pixel, choose **Same as screen** in **Settings → Recording**. The limit and the smallest size are there too.

To export several clips at once, point at a clip and click its circle to select it, pick the others the same way, and choose **Export**. Pick a video preset or GIF, and optionally a Discord channel to post them to.

To put several clips into one video, select them and choose **Montage**. It keeps the best part of each clip, and you can change every part, add a song and pick how one goes over into the next. If friends clipped the same moment, choose **All angles** instead. MimiClip lines the clips up by their sound and shows them side by side, or one after the other.

After you close a game, the Clips page shows how many new clips you have. **Sort them** plays them one by one, and each needs one key: <kbd>→</kbd> keeps it, <kbd>F</kbd> makes it a favourite, <kbd>X</kbd> trashes it and <kbd>P</kbd> posts it. Nothing is trashed until you're done, and <kbd>←</kbd> goes back. **Highlight reel** starts a montage with your favourites, every marked moment and the loudest part of your other clips. Choose how long it gets in **Settings → Export**.

On Windows, MimiClip can look out for something in any game. In **Settings → Automatic clips → Things on screen**, choose **Show it something…** and pick a clip where it's there, like the picture you get for a kill. Draw a box around it, and MimiClip shows you where it found the same thing in your other clips of that game. Click the ones that are wrong and save. From then on it saves a clip, or adds a marker, whenever it's on screen. It only looks at its own recording, never at the game itself.

If you stream, MimiClip hides friends, messages, codes and your own name while OBS, Streamlabs, XSplit or another streaming program is open. **Show it anyway** uncovers a page until you leave it. **Settings → General → Streamer mode** switches it off or keeps it on all the time.


To add captions, open a clip and use **Captions** on the **Edit** tab. MimiClip needs a speech model for that and asks before it downloads one. If your microphone and voice chat are recorded on their own tracks, your friends' words get their own colour.

To get a clip onto your phone, right-click it and choose **Send to phone**, then scan the QR code with a phone on the same network. The link works for that clip only and stops after 15 minutes or when you close the window.

To post clips straight to a Discord channel, create a webhook in Discord under **Server Settings → Integrations → Webhooks**, paste its link in **Settings → Sharing**, then right-click a clip and choose **Post to Discord…**. MimiClip makes a smaller copy if the clip is over the channel's upload limit. You can also have every new clip posted to a channel automatically. While a game is open, copies for those posts are made slowly, so your game stays smooth.

Clips from another app can come along too. Open **Settings → Import** to see what MimiClip found. It copies clips by default, so the other app keeps its own. It can also compare every copy with its original and put the old ones in the trash, but only if every single one matched.

<details>
<summary><strong>Browse the library</strong> · Click to see the full view</summary>

![MimiClip library with the choices for what to record, eight VALORANT clips, favourites and folders](docs/library.png)

Use Ctrl+click to pick individual clips or Shift+click for a range. On Windows or Wayland, drag a clip into another app or use **Copy**. On X11, use **Show in folder** to share a file.

</details>

## Community

Show your clips to friends, talk about them and record the next one together, all inside MimiClip. It's free, and you only need an account for this part.

![MimiClip's Community page with VALORANT clips from friends, their likes and comments](docs/community.png)

1. Create your account at **[mimiclip.cc](https://mimiclip.cc/join)**, or in MimiClip under **Community → Create an account**. If new accounts need an invite code at the moment, you're asked for one there.
2. Keep your 10 recovery codes somewhere safe. If you ever forget your password, any of them sets a new one, and each works once.
3. Open **Community** in MimiClip and sign in.

| With your friends | With everyone |
| --- | --- |
| Chat one to one or with up to 20 people. Paste a picture or send any video from your PC. | Post clips, screenshots, setups and configs, and get likes and comments. |
| Start a **Clip Together** group. When one of you saves a clip, everyone's MimiClip saves the same moment from their own screen. | Cut a clip before you post it, tag who was there, and choose who sees it and who can comment. |
| Right-click a clip and pick **Ask for their angle…**. Your friends get a button that finds their clip of that moment and sends it, and it opens in **All angles** next to yours. | Copy a watch link. It plays your clip in any browser and right inside Discord, without an account. |
| See who's online and what they're up to. | Find clips from your own matches that other people posted, in Counter-Strike 2, Dota 2 and Rocket League. |
| Make your profile yours, with pictures, colours, badges, links, your top 5 games and a user ID you can change. | Post a theme you built, or use one somebody else made, under **Community → Themes**. |

**Your password is never sent.** MimiClip and mimiclip.cc scramble it on your computer first, and the server scrambles the result once more. Nobody can look it up, not even the people who run the server. In **Settings → Account** you can add two-step sign-in with an authenticator app or Windows Hello, and sign in to a second account.

**You choose who gets close.** Under **Community → My profile** you decide who can send you requests and messages, who sees your full profile and whether people can find you by name. Block or report anyone from their profile, or report a single post, comment or message. You have to be at least 13, and if you're under 18, your profile starts out for friends only. The [community rules](https://mimiasfff.xyz/rules) apply to everyone, and the [privacy policy](PRIVACY.md) says what the server keeps.

**Old posts make room.** A posted clip is removed after 14 days if nobody else opened, liked or commented on it. MimiClip reminds you 3 days before, so you can keep it. The file on your PC always stays.

**You can hide all of it.** Turn off **Use the community and Clip Together** in **Settings → Account**. To hide only your name and picture from the sidebar, turn off **Show my name and profile picture in the sidebar** under **Looks**, on the same page.

## Shortcuts

Check **Settings → Hotkeys** to see which shortcuts registered. On Windows, click **Change** to pick other keys, or **Off** to free one. On Linux, if the GlobalShortcuts portal is unavailable, bind the commands in your desktop settings. The commands require a running instance. In Windows PowerShell, run them from the application folder using `.\MimiClip.exe save`.

| Keys | Action | Command |
| --- | --- | --- |
| <kbd>Alt</kbd> + <kbd>F10</kbd> | Save the replay, 60 seconds by default | `mimiclip save` |
| <kbd>Alt</kbd> + <kbd>F9</kbd> | Save the last 15 seconds by default | `mimiclip save-short` |
| <kbd>Alt</kbd> + <kbd>F8</kbd> | Mark a moment | `mimiclip mark` |
| <kbd>F7</kbd> | Take a screenshot | `mimiclip screenshot` |
| <kbd>Alt</kbd> + <kbd>Shift</kbd> + <kbd>F10</kbd> | Start or stop the buffer | `mimiclip toggle` |
| <kbd>Alt</kbd> + <kbd>Shift</kbd> + <kbd>F9</kbd> | Start or stop recording a full session | `mimiclip session` |

Closing the window moves MimiClip to the tray, where it keeps running. Click its icon to open it again, or right-click the icon to save a clip, stop or start the buffer, or quit. If you'd rather have the X quit MimiClip, turn off **Closing the window moves MimiClip to the tray** in **Settings → General**. On a Linux desktop without a tray, closing minimizes MimiClip while it records. GNOME needs an extension such as AppIndicator to show tray icons. **Quit** or `mimiclip quit` stops recording and clears the unsaved buffer, and `mimiclip show` brings the window back.

To use a controller, turn on **Use controller buttons as shortcuts** in **Settings → Hotkeys** and choose a button combo for each action. On Windows, MimiClip reads Xbox controllers and controllers that act like one (XInput), and can rumble when it saves. PlayStation and other controllers need a tool that presents them as an Xbox controller. On Linux, it reads any gamepad. Your account needs access to `/dev/input`, usually through the `input` group.

To save a clip with your voice, turn on **Save a clip when I say my words** in **Settings → Hotkeys** and say them four times, so MimiClip knows how they sound. Any language works. MimiClip only compares sounds, so pick words you don't say by accident: three syllables or more are the safest. If it doesn't hear you in the heat of a game, teach it one more way to say them, or choose **Roughly**. It needs your microphone on its own track and the replay buffer running.

## Troubleshooting

<details>
<summary><strong>Recording won't start</strong></summary>

**Windows** · Check **Encoders detected on this PC** in **Settings → Advanced**, then try **Settings → Recording → More video options → Compatibility mode (GDI)** and restart the buffer. For missing audio, click **Refresh** while the app is playing sound. See [Windows troubleshooting](WINDOWS.md#recording-and-sound).

**Linux** · Run `gpu-screen-recorder --version`, `ffmpeg -version` and `ffprobe -version` in a terminal. On Wayland, check that PipeWire and a desktop portal for your compositor are running. The alternative FFmpeg ring buffer uses X11 capture and supports desktop and microphone audio only.

For an encoder list, run `mimiclip encoders`. On Linux, the editor tries VA-API for large previews and falls back to software decoding. In **Settings → Advanced**, check which hardware and software encoders passed the local test.

</details>

<details>
<summary><strong>A screenshot saves but won't paste, or a popup is missing</strong></summary>

**Windows** · Check the clipboard option and selected monitor in **Settings → Hotkeys**. Try pasting in Paint. If popups disappear in exclusive fullscreen, try borderless mode.

**Linux** · For automatic screenshot copying, install `wl-clipboard` on Wayland or `xclip` on X11. File copying and dragging from the library use Wayland and depend on the receiving app. If copying fails, the file is still in the library.

In-game popups need a compositor with layer-shell support. Try **Settings → General → Preview**. Desktop notifications use `notify-send`. The optional save sound uses `pw-play` or `paplay`.

</details>

<details>
<summary><strong>An export is too large or a cut starts early</strong></summary>

Size presets aim for 10, 50 or 500 MB, or a custom limit. If retries cannot fit the file, shorten the clip or increase the limit. **Original** can copy streams without re-encoding, so a cut can start at a nearby keyframe. Use **High** for a re-encoded cut.

</details>

<details>
<summary><strong>My phone can't open the Send to phone link</strong></summary>

Put the phone on the same network as your computer. Guest networks and some routers keep devices apart, so try your main network. If the window shows **Phone can't connect? Try**, pick another address there. On Windows, allow MimiClip on private networks when Windows Firewall asks. The link stops working after the time set in **Settings → Sharing**, 15 minutes by default.

</details>

<details>
<summary><strong>The webcam is missing from a clip</strong></summary>

The webcam is only recorded while the replay buffer runs, so clips saved before you turned it on have none. Check that a camera is picked in **Settings → Recording → Webcam layer**, and click **Refresh** if yours isn't listed. If another app is using the camera, close it. MimiClip tries again within a minute. If you react late or early on camera, move **Timing**.

</details>

<details>
<summary><strong>Storage, privacy and updates</strong></summary>

On Windows, clips default to **Videos → MimiClip**, grouped by game. Settings and library metadata live in `%APPDATA%\mimiclip` and the cache in `%LOCALAPPDATA%\mimiclip`. Both platforms keep screenshots and exports under the clips folder.

| Item | Linux default location |
| --- | --- |
| Clips | `~/Videos/MimiClip/<Game>/` |
| Screenshots and exported copies | `Screenshots/` and `Exports/` under the clips folder |
| Webcam recordings | A `.webcam` file next to each clip saved with the webcam layer on |
| Button presses | A `.buttons` file next to each clip saved with the button overlay on |
| Captions | A `.captions` file next to each clip you add captions to |
| Speech models for captions | `~/.local/share/mimiclip/speech/` |
| Temporary drag renders | `.share/` under the clips folder, cleaned on startup after a day |
| Settings | `~/.config/mimiclip/config.toml`, with copies from before the last few updates in `backups/` |
| Library metadata | `~/.local/share/mimiclip/library.json` |
| Thumbnails and cache | `~/.cache/mimiclip/` |

MimiClip checks running processes locally to identify games. Screen capture can include notifications and private conversations. Review the image and audio before sharing. Exporting a Discord copy saves a local file. You choose where to send it. **Send to phone** only works on your own network, and **Post to Discord** only uploads to channels you add. With an account, only what you put on your profile, post or send to a friend is uploaded. MimiClip has no telemetry or analytics. See the [privacy policy](PRIVACY.md) for details.

**Make old clips smaller** in **Settings → Clips & storage** is off by default. If you turn it on, MimiClip converts clips older than 30 days to a smaller size while no game is open, about 1 MB for each second. It checks each new file before it replaces the old one, and the originals go to the trash, so you get the space once you empty it. Favourites, screenshots and exports are left alone, and so are session recordings unless you include them.

Automatic cleanup is off by default. If you enable it in **Clips & storage**, older eligible clips move to the trash. Favourites, screenshots, exports and session recordings are excluded. You can include session recordings.

**Settings → Updates** checks GitHub Releases. Startup checks are off by default. If you were given a key for a private beta, choose **Beta** there and enter it. When a new version is out, **Download and install** updates MimiClip from GitHub after checking the download against the release's checksums. On Windows it runs the new installer (or refreshes a portable folder) and reopens MimiClip. If another program is using MimiClip's files, it waits up to a minute. If that doesn't help, you keep the version you have and MimiClip tells you why when it reopens. On Linux it replaces the installed program with the release's Linux download, or builds the release's source if there isn't one or it can't run on your system (this needs Rust and about 3 GB of free space). Copies from a package manager or Flatpak are updated there instead. To update a source checkout by hand, quit MimiClip, run `git pull --ff-only`, then run `./install.sh` again. To uninstall, disable launch at login, quit the app and run `./install.sh uninstall`. Clips and settings stay on disk.

</details>

## Contributing

See the [development and testing guide](CONTRIBUTING.md). When [reporting an issue](https://github.com/Mimiasfff/Mimi-Clips/issues/new/choose), include your OS, capture mode, GPU and steps to reproduce it. Remove personal paths and private media from logs and screenshots.

## Credits and licensing

Windows downloads are unsigned. The [release page](https://github.com/Mimiasfff/Mimi-Clips/releases) includes SHA-256 checksums for all three downloads.

MimiClip is written in Rust with [egui](https://github.com/emilk/egui). The code uses [GPL-3.0-or-later](LICENSE). [Inter](assets/fonts/Inter-OFL.txt) and [JetBrains Mono](assets/fonts/JetBrainsMono-OFL.txt) use the SIL Open Font License. The built-in notification sound is Mimi’s Mimicord sound. The artwork in `assets/brand/` belongs to Mimi and is excluded from the code licence. Please replace it in forks.
