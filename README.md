<div align="center">
  <img src="docs/frog.png" width="168" alt="">
  <h1>Clippet</h1>
  <p><strong>Save the last minute of your game on Windows or Linux.</strong><br>
  Press <kbd>Alt</kbd> + <kbd>F10</kbd> to keep a replay, cut it down and mix the audio.<br>
  Then share it anywhere, or with your friends in <a href="#the-pond">the pond</a>.</p>
  <p><a href="https://clippet.cc">Website</a> · <a href="#install">Install</a> · <a href="#first-clip">First clip</a> · <a href="#the-pond">The pond</a> · <a href="#shortcuts">Shortcuts</a> · <a href="#troubleshooting">Troubleshooting</a> · <a href="https://github.com/Mimiasfff/Mimi-Clips/issues/new/choose">Report a bug</a></p>
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/editor-night.webp">
    <img src="docs/editor-day.webp" alt="Clippet editing a VALORANT clip with two timeline sections, a moment marker and separate Game, Chat, Mic and Music controls">
  </picture>
  <p><sub>Windows x64 · Wayland · X11 &nbsp; · &nbsp; Free to use</sub></p>
</div>

> [!NOTE]
> **Clippet was called MimiClip until December 2026.** It's the same app with a new name and a frog, and [everything you had comes along](#coming-from-mimiclip).

## What you can do

| While you play | After the match |
| --- | --- |
| Keep the last 10–600 seconds in a rolling buffer, in RAM by default. | Hover over a clip for a silent preview, or watch it in full screen. Find it later by game, folder or favourite. |
| Save a short replay or mark a moment without leaving the game. | Find a marked moment on the timeline, trim the ends, slow a section down to ¼× and fast-forward the boring ones at 4×. |
| Record game audio, chat, microphone and music on separate tracks with WASAPI on Windows or GPU Screen Recorder on Linux. | Mute a conversation or lower the music before export. Check the waveform and red frame-drop markers. |
| Take a screenshot with <kbd>F7</kbd>. | Draw in your theme colours, crop the picture and save a separate PNG. |
| Record the whole desktop, or only while a game is running. | Scan a QR code to watch or save a clip on your phone, or post it to a Discord channel. |
| Save, mark or take a screenshot with a controller button combo, like View + RB. | Bring in clips from Medal, SteelSeries Moments, Discord, NVIDIA, AMD, the Xbox Game Bar, OBS Studio and Outplayed on Windows, or GPU Screen Recorder and OBS Studio on Linux. |
| Say your own words, like “Clip that!”, and Clippet saves a clip without a key. | Stream without showing who you talk to: names, messages and codes are hidden while OBS is open. |
| Add your webcam as a layer in a corner of your clips. | Move, resize or hide the webcam, and clean up background noise on your mic when you export. |
| Record a full session next to the replay buffer, by hand or with every game. | Zoom in on a kill, blur a name or a chat box, and undo or redo any edit. |
| Keep different settings for each game, like 30 seconds for one and 2 minutes for another. | Lower the game and music when someone talks. |
| Save the keys or controller buttons you press, to show on the clip. It's never what you type in chat. | Export a GIF, or export and post several clips at once. |
| Record an HDR monitor without washed-out colours, or keep the HDR. | Save your setup to a file and share it with friends. |
| Get a clip by itself when you score, win or get an ace, in Counter-Strike 2, Dota 2 and Rocket League. | Find the clip already named after what happened, with a marker at each moment. |
| Get a clip or a marker when you or your friends shout or laugh out loud, in any game. | Turn what you say into captions. That happens on your PC, and they can go into every kind of export. |
| On Windows, show Clippet something in one of your clips, like the picture you get for a kill, and it saves a clip every time it sees that again. | Have old clips made smaller by themselves, with the same length and all their sound tracks. |
| Clip at the same moment as your friends with Clip Together, then ask for their angle with one click. | Put everyone's view of that moment into one video, or make a montage of several clips with a song. |
| After playing, go through your new clips with one key each: keep, favourite, trash or post. | Turn the best moments into a highlight reel with one click, then change what you don't like. |
| Record a single window, even while others are in front of it. | Put your own pictures on a clip, and keep the whole layout as a preset: pictures, webcam and buttons, each in its place and size. |
| Let Clippet dress up for the season, with snow in winter and pumpkins at Halloween. | See your clips from this day in earlier years, also the ones you brought over from another app. |

Each of these can be turned off or changed in **Settings**. Games-only recording, automatic session recording, controller shortcuts, clipping by voice, the webcam layer, the button overlay, automatic clips, loud moments, mic noise removal, lowering sound under voices and the seasonal look are off until you turn them on. After an update, a blinking blue light shows you which settings are new.

Only Clip Together and [the pond](#the-pond) need an account, and it's free.

### A frog and 57 themes

Clippet lives by a pond. **Sunny Pond** is its look by day and **Night Pond** its look by night, and it follows the light or dark setting of your PC unless you choose one of them. The frog naps while the replay buffer is off, looks where your mouse goes, hops when you click it and catches a fly when you save a clip. If you like it calmer, **Settings → Appearance → Decorations** takes the scenery away or just stops it from moving.

Pick any of the 57 themes in **Settings → Themes**, or choose **Build a theme** to start from one of them and set your own colours, shapes and decorations. The look from before the frog is there too, as **The Original**. **Seasons**, on the same page, changes the whole look or just the decorations with the time of year. Your own theme is back as soon as you switch it off.

Your themes are small `.css` scripts that can only change how Clippet looks. Save as many as you like, bring in CSS you already have with **Import CSS**, post one under **The pond → Themes**, or use one somebody else made.

Fly a flag along the top of the window if you like. **Settings → Appearance** has ready ones, or you pick up to 12 colours yourself. It stays when you change your theme.

Find **Furry** in **Settings → Themes → Cute**. Its foxes and paw prints are static. You can switch them off under **Decorations** or change the accents under **Colours** in **Settings → Appearance**.

## Install

### Windows x64

Choose one download from [GitHub Releases](https://github.com/Mimiasfff/Mimi-Clips/releases). Both include FFmpeg and use the same library and settings.

| Download | How to start |
| --- | --- |
| **Clippet-…-Windows-x64-Setup.exe** | Run the per-user installer and open **Clippet** from the Start menu. |
| **Clippet-…-Windows-x64-Portable.zip** | Extract the entire ZIP into a writable folder. Keep the helper programs beside **Clippet.exe** and launch it there. |

> [!IMPORTANT]
> On a fresh Windows profile, the replay buffer starts after the encoder check. It captures the main display, application audio and default microphone. Close private windows before launch. You can disable the mic in **Settings → Audio** and automatic recording in **Settings → General**.

To update, use **Settings → Updates → Download and install**, which installs the new version and reopens Clippet. To update by hand, save your replay and choose **Quit**, then run the new installer or extract the portable edition into a new folder. See the [Windows guide](WINDOWS.md) for GPU settings, audio routing and uninstalling.

### Coming from MimiClip

Clippet takes MimiClip's place. Update like always, with **Settings → Updates → Download and install**, or run the new installer. The first time Clippet opens, it brings your settings, library, themes and sign-in along.

- **Your videos aren't moved.** They stay in **Videos → MimiClip**, and new clips are saved there too.
- **Your account is the same**, and so are your friends, posts and messages. Links to mimiclip.cc keep working.
- **Every release has its files twice**, as **Clippet-…** and as **MimiClip-…**. It's the same program. MimiClip only updates itself from files with its own name, so the second set is for everyone who still has it.
- **On Linux**, the command is `clippet` now. `mimiclip` still works after an update, so keys you set up in your desktop do too. Your desktop may ask again whether Clippet can record the screen and use shortcuts.

### Linux

Install **FFmpeg** with `ffprobe`, H.264 encoding and PulseAudio support, plus **[GPU Screen Recorder](https://git.dec05eba.com/gpu-screen-recorder/about/)** for the default recorder and screenshots.

On x86-64 with glibc 2.39 or later, download the **Linux-x86_64.tar.gz** file from [GitHub Releases](https://github.com/Mimiasfff/Mimi-Clips/releases). Ubuntu 24.04, Debian 13 and Fedora 40 have that glibc, and so does everything newer. Extract the file, open a terminal in the extracted folder and run `./install.sh` as your regular user. The installer adds Clippet to your application menu and puts the program into `~/.local/bin`. Add that folder to your PATH to run the commands below.

On Arch Linux or CachyOS, this installs what Clippet needs.

```sh
sudo pacman -S --needed ffmpeg gpu-screen-recorder
```

## First clip

1. Open **Settings → Recording** and choose a capture source. On Windows, start with **Auto** and **H.264**. On Wayland, approve the desktop capture prompt. Check **Settings → Audio** before recording a voice chat.
2. On the **Clips** page, choose **Clip games only** to record just while a game is open, **Full desktop capture** to record everything, or **One window** to record a single program. Look at the replay buffer at the bottom of the sidebar. Click **Start buffer** if it is off, or use its switch.
3. Press <kbd>Alt</kbd> + <kbd>F8</kbd> when something happens, then <kbd>Alt</kbd> + <kbd>F10</kbd> to save. A mark only appears in a saved clip that includes that moment.
4. Open the clip, drag the coloured handles to trim, and press <kbd>S</kbd> to split. Select a section to change its speed or remove it. **Save as a clip** keeps your edit as a new clip, and the one you started from stays as it is.
5. Open the **Export** tab and pick a preset. For a portrait clip, enable **Vertical 9:16** and drag the preview sideways to choose the frame.

Press <kbd>F11</kbd> or double-click the picture to watch in full screen, and <kbd>Esc</kbd> to go back. That also works for screenshots, while you sort new clips and for posts in the pond. If you trashed the wrong clip, choose **Undo** in the message or press <kbd>Ctrl</kbd> + <kbd>Z</kbd> on the Clips page.

> [!TIP]
> Right-click a clip and choose **Make a Discord copy** to create a size-limited file in **Exports**. Set your limit in **Settings → Export**. For a private mix, mute unwanted tracks in the editor and export from there. The quick copy uses all tracks.

To hide a name or zoom in, pause where it should start and use **Blur an area** or **Zoom in here** on the **Edit** tab beside the preview. Drag it into place on the picture, and drag its bar under the timeline to change when it shows. <kbd>Ctrl</kbd> + <kbd>Z</kbd> takes a change back and <kbd>Ctrl</kbd> + <kbd>Y</kbd> puts it back. The original clip is never changed.

To record a whole match, use **Record full session** on the Clips page or in the sidebar. The replay buffer keeps working while it runs. Turn on **Every game** to record each game by itself. Set a length limit or a new file every so often in **Settings → Recording**.

**One window** records only the window you pick, even while others are in front of it, so notifications and other programs are never in the picture. Recording starts when that window opens. After it closes, you can still save its last seconds for a while, and Clippet waits for it to open again. It never switches to a window you didn't pick. **Settings → Recording → When to record** can tie it to a window's title, record the title bar too, or keep only that program's sound on the Game track. While a window is minimised there is nothing to record.

On Windows, recording aims to use about 10 % of your graphics card or less. For that, screens bigger than 1080p are usually recorded in 1080p, and slower cards can go down to 900p. To keep every pixel, choose **Same as screen** in **Settings → Recording**. The limit and the smallest size are there too.

To export several clips at once, point at a clip and click its circle to select it, pick the others the same way, and choose **Export**. Pick a video preset or GIF, and optionally a Discord channel to post them to.

To put several clips into one video, select them and choose **Montage**. It keeps the best part of each clip, and you can change every part, add a song and pick how one goes over into the next. If friends clipped the same moment, choose **All angles** instead. Clippet lines the clips up by their sound and shows them side by side, or one after the other.

After you close a game, the Clips page shows how many new clips you have. **Sort them** plays them one by one, and each needs one key: <kbd>→</kbd> keeps it, <kbd>F</kbd> makes it a favourite, <kbd>X</kbd> trashes it and <kbd>P</kbd> posts it. Nothing is trashed until you're done, and <kbd>←</kbd> goes back. **Highlight reel** starts a montage with your favourites, every marked moment and the loudest part of your other clips. Choose how long it gets in **Settings → Export**.

On Windows, Clippet can look out for something in any game. In **Settings → Automatic clips → Things on screen**, choose **Show it something…** and pick a clip where it's there, like the picture you get for a kill. Draw a box around it, and Clippet shows you where it found the same thing in your other clips of that game. Click the ones that are wrong and save. From then on it saves a clip, or adds a marker, whenever it's on screen. It only looks at its own recording, never at the game itself.

If you stream, Clippet hides friends, messages, codes and your own name while OBS, Streamlabs, XSplit or another streaming program is open. **Show it anyway** uncovers a page until you leave it. **Settings → General → Streamer mode** switches it off or keeps it on all the time.

To add captions, open a clip and use **Captions** on the **Edit** tab. Clippet needs a speech model for that and asks before it downloads one. If your microphone and voice chat are recorded on their own tracks, your friends' words get their own colour.

To get a clip onto your phone, right-click it and choose **Send to phone**, then scan the QR code with a phone on the same network. The link works for that clip only and stops after 15 minutes or when you close the window.

To post clips straight to a Discord channel, create a webhook in Discord under **Server Settings → Integrations → Webhooks**, paste its link in **Settings → Sharing**, then right-click a clip and choose **Post to Discord…**. Clippet makes a smaller copy if the clip is over the channel's upload limit. You can also have every new clip posted to a channel automatically. While a game is open, copies for those posts are made slowly, so your game stays smooth.

Clips from another app can come along too. Open **Settings → Import** to see what Clippet found. It copies clips by default, so the other app keeps its own. It can also compare every copy with its original and put the old ones in the trash, but only if every single one matched.

<details>
<summary><strong>Browse the library</strong> · Click to see the full view</summary>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/library-night.webp">
  <img src="docs/library-day.webp" alt="Clippet's Clips page with the choices for what to record, eight VALORANT clips, favourites and folders">
</picture>

Use Ctrl+click to pick individual clips or Shift+click for a range. On Windows or Wayland, drag a clip into another app or use **Copy**. On X11, use **Show in folder** to share a file.

</details>

## The pond

The pond is where Clippet's community lives. Show your clips to friends, talk about them and record the next one together, all inside Clippet. It's free, and it's the only part you need an account for.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/pond-night.webp">
  <img src="docs/pond-day.webp" alt="The pond in Clippet with VALORANT clips from friends, their likes and comments">
</picture>

1. Create your account at **[clippet.cc](https://clippet.cc/join)**, or in Clippet under **The pond → Create an account**. If new accounts need an invite code at the moment, you're asked for one there.
2. Keep your 10 recovery codes somewhere safe. If you ever forget your password, any of them sets a new one, and each works once.
3. Open **The pond** in Clippet and sign in.

| With your friends | With everyone |
| --- | --- |
| Chat one to one or with up to 20 people. Reply to a message, paste a picture, send any video from your PC or a GIF from your own library. | Post clips, screenshots, setups and configs, and get likes and comments. |
| Start a **Clip Together** group. When one of you saves a clip, everyone's Clippet saves the same moment from their own screen. | Cut a clip before you post it, tag who was there, and choose who sees it and who can comment. |
| Right-click a clip and pick **Ask for their angle…**. Your friends get a button that finds their clip of that moment and sends it, and it opens in **All angles** next to yours. | Copy a watch link. It plays your clip in any browser and right inside Discord, without an account. |
| See who's online, what they're up to and when they're typing, in the words they picked for it, like “Mimi is barking”. | Find clips from your own matches that other people posted, in Counter-Strike 2, Dota 2 and Rocket League. |
| Make your profile yours, with pictures, colours, badges, links, your top 5 games and a user ID you can change. **Find my games** fills in the hours Steam counted on your PC. | Post a theme you built, or use one somebody else made, under **The pond → Themes**. |
| Write **bold**, lists, `code` and spoilers the way you do on Discord. Type `:` to find an emoji. | Make your own emojis from pictures or GIFs, up to 20 for free. They work in messages, comments, posts and on your profile, and you can share them on the **Emojis** page. |

**New here? You're a tadpole.** For your first two weeks, a small badge next to your name shows that you've only just arrived. You can't take it off, but you grow out of it by yourself.

**Bring your GIFs.** Click the star on a GIF in a chat to keep it. Your library sits behind the GIF button next to the message field, with folders and a search. **From Discord…** brings over the GIFs you saved there: Discord doesn't let other apps read them, so Clippet takes them from the copy of your data you can ask Discord for, or from links you paste.

**Your password is never sent.** Clippet and clippet.cc scramble it on your computer first, and the server scrambles the result once more. Nobody can look it up, not even the people who run the server. In **Settings → Account** you can add two-step sign-in with an authenticator app or Windows Hello, and sign in to a second account.

**You choose who gets close.** Under **The pond → My profile** you decide who can send you requests and messages, who sees your full profile and whether people can find you by name. Block or report anyone from their profile, or report a single post, comment or message. You have to be at least 13, and if you're under 18, your profile starts out for friends only. The [rules of the pond](https://clippet.cc/rules) apply to everyone, and the [privacy policy](PRIVACY.md) says what the server keeps.

**Old posts make room.** A posted clip is removed after 14 days if nobody else opened, liked or commented on it. Clippet reminds you 3 days before, so you can keep it. The file on your PC always stays.

**You can hide all of it.** Turn off **Use the pond and Clip Together** in **Settings → Account**. To hide only your name and picture from the sidebar, turn off **Show my name and profile picture in the sidebar** under **Looks**, on the same page.

## Shortcuts

Check **Settings → Hotkeys** to see which shortcuts registered. On Windows, click **Change** to pick other keys, or **Off** to free one. On Linux, if the GlobalShortcuts portal is unavailable, bind the commands in your desktop settings. The commands require a running instance. In Windows PowerShell, run them from the application folder using `.\Clippet.exe save`.

| Keys | Action | Command |
| --- | --- | --- |
| <kbd>Alt</kbd> + <kbd>F10</kbd> | Save the replay, 60 seconds by default | `clippet save` |
| <kbd>Alt</kbd> + <kbd>F9</kbd> | Save the last 15 seconds by default | `clippet save-short` |
| <kbd>Alt</kbd> + <kbd>F8</kbd> | Mark a moment | `clippet mark` |
| <kbd>F7</kbd> | Take a screenshot | `clippet screenshot` |
| <kbd>Alt</kbd> + <kbd>Shift</kbd> + <kbd>F10</kbd> | Start or stop the buffer | `clippet toggle` |
| <kbd>Alt</kbd> + <kbd>Shift</kbd> + <kbd>F9</kbd> | Start or stop recording a full session | `clippet session` |

Closing the window moves Clippet to the tray, where it keeps running. Click its icon to open it again, or right-click the icon to save a clip, stop or start the buffer, or quit. If you'd rather have the X quit Clippet, turn off **Closing the window moves Clippet to the tray** in **Settings → General**. On a Linux desktop without a tray, closing minimizes Clippet while it records. GNOME needs an extension such as AppIndicator to show tray icons. **Quit** or `clippet quit` stops recording and clears the unsaved buffer, and `clippet show` brings the window back.

To use a controller, turn on **Use controller buttons as shortcuts** in **Settings → Hotkeys** and choose a button combo for each action. On Windows, Clippet reads Xbox controllers and controllers that act like one (XInput), and can rumble when it saves. PlayStation and other controllers need a tool that presents them as an Xbox controller. On Linux, it reads any gamepad. Your account needs access to `/dev/input`, usually through the `input` group.

To save a clip with your voice, turn on **Save a clip when I say my words** in **Settings → Hotkeys** and say them four times, so Clippet knows how they sound. Any language works. Clippet only compares sounds, so pick words you don't say by accident: three syllables or more are the safest. If it doesn't hear you in the heat of a game, teach it one more way to say them, or choose **Roughly**. It needs your microphone on its own track and the replay buffer running.

## Troubleshooting

<details>
<summary><strong>Recording won't start</strong></summary>

**Windows** · Check **Encoders detected on this PC** in **Settings → Advanced**, then try **Settings → Recording → More video options → Compatibility mode (GDI)** and restart the buffer. For missing audio, click **Refresh** while the app is playing sound. See [Windows troubleshooting](WINDOWS.md#recording-and-sound).

**Linux** · Run `gpu-screen-recorder --version`, `ffmpeg -version` and `ffprobe -version` in a terminal. On Wayland, check that PipeWire and a desktop portal for your compositor are running. The alternative FFmpeg ring buffer uses X11 capture and supports desktop and microphone audio only.

For an encoder list, run `clippet encoders`. On Linux, the editor tries VA-API for large previews and falls back to software decoding. In **Settings → Advanced**, check which hardware and software encoders passed the local test.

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

Put the phone on the same network as your computer. Guest networks and some routers keep devices apart, so try your main network. If the window shows **Phone can't connect? Try**, pick another address there. On Windows, allow Clippet on private networks when Windows Firewall asks. The link stops working after the time set in **Settings → Sharing**, 15 minutes by default.

</details>

<details>
<summary><strong>The webcam is missing from a clip</strong></summary>

The webcam is only recorded while the replay buffer runs, so clips saved before you turned it on have none. Check that a camera is picked in **Settings → Recording → Webcam layer**, and click **Refresh** if yours isn't listed. If another app is using the camera, close it. Clippet tries again within a minute. If you react late or early on camera, move **Timing**.

</details>

<details>
<summary><strong>Storage, privacy and updates</strong></summary>

On Windows, clips default to **Videos → Clippet**, grouped by game. If you had MimiClip before, they stay in **Videos → MimiClip**. Settings and library metadata live in `%APPDATA%\clippet` and the cache in `%LOCALAPPDATA%\clippet`. Both platforms keep screenshots and exports under the clips folder.

| Item | Linux default location |
| --- | --- |
| Clips | `~/Videos/Clippet/<Game>/` |
| Screenshots and exported copies | `Screenshots/` and `Exports/` under the clips folder |
| Webcam recordings | A `.webcam` file next to each clip saved with the webcam layer on |
| Button presses | A `.buttons` file next to each clip saved with the button overlay on |
| Captions | A `.captions` file next to each clip you add captions to |
| Speech models for captions | `~/.local/share/clippet/speech/` |
| Temporary drag renders | `.share/` under the clips folder, cleaned on startup after a day |
| Settings | `~/.config/clippet/config.toml`, with copies from before the last few updates in `backups/` |
| Library metadata | `~/.local/share/clippet/library.json` |
| Thumbnails and cache | `~/.cache/clippet/` |

Clippet checks running processes locally to identify games. Screen capture can include notifications and private conversations. Review the image and audio before sharing. Exporting a Discord copy saves a local file. You choose where to send it. **Send to phone** only works on your own network, and **Post to Discord** only uploads to channels you add. With an account, only what you put on your profile, post or send to a friend is uploaded. Clippet has no telemetry or analytics. See the [privacy policy](PRIVACY.md) for details.

**Make old clips smaller** in **Settings → Clips & storage** is off by default. If you turn it on, Clippet converts clips older than 30 days to a smaller size while no game is open, about 1 MB for each second. It checks each new file before it replaces the old one, and the originals go to the trash, so you get the space once you empty it. Favourites, screenshots and exports are left alone, and so are session recordings unless you include them.

Automatic cleanup is off by default. If you enable it in **Clips & storage**, older eligible clips move to the trash. Favourites, screenshots, exports and session recordings are excluded. You can include session recordings.

**Settings → Updates** checks GitHub Releases. Clippet asks you once whether it may look for updates by itself, at most once a day, and only does it after a yes. If you were given a key for a private beta, choose **Beta** there and enter it. When a check finds a new version, a banner says how many versions behind you are, and **Download and install** updates Clippet from GitHub. Clippet first checks that the release is signed with its own key, then checks the download against the signed checksums, and refuses anything else. On Windows it runs the new installer (or refreshes a portable folder) and reopens Clippet. If another program is using Clippet's files, it waits up to a minute. If that doesn't help, you keep the version you have and Clippet tells you why when it reopens. On Linux it replaces the installed program with the release's Linux download. If your system is too old for the new version, you keep the one you have and Clippet tells you what it needs. Copies from a package manager or Flatpak are updated there instead. To uninstall, disable launch at login, quit the app and run `./install.sh uninstall` in the folder you extracted. Clips and settings stay on disk.

</details>

## Questions and bugs

When [reporting an issue](https://github.com/Mimiasfff/Mimi-Clips/issues/new/choose), include your OS, capture mode, GPU and steps to reproduce it. Remove personal paths and private media from logs and screenshots. Please report security problems [in private](SECURITY.md) instead.

## Credits and licensing

Windows downloads have no Windows signature. The [release page](https://github.com/Mimiasfff/Mimi-Clips/releases) includes a SHA-256 checksum for every download. After 0.4.1, the list of checksums is signed with [minisign](https://jedisct1.github.io/minisign/), and the public keys are in [packaging/update-keys.txt](packaging/update-keys.txt).

Clippet is free to use. Its source code isn't public, and [the licence](LICENSE) says what you may do with it. Versions up to 0.4.1 came out under GPL-3.0-or-later, and for those that stays so.

It's written in Rust with [egui](https://github.com/emilk/egui) and [many other libraries](packaging/Third-party.txt). [Fredoka](assets/fonts/Fredoka-OFL.txt), [Inter](assets/fonts/Inter-OFL.txt) and [JetBrains Mono](assets/fonts/JetBrainsMono-OFL.txt) use the SIL Open Font License. The built-in notification sound is Mimi’s Mimicord sound.
