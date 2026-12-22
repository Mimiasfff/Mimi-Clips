# Privacy policy

_Last updated 22 December 2026_

This policy is also published at <https://mimiasfff.xyz/privacy>.

## The short version

- MimiClip has no accounts, no ads, no analytics, no tracking and no telemetry.
- Your clips, screenshots, settings and logs stay on your computer. MimiClip only sends a clip somewhere when you choose to: to your phone over your own network, or to a Discord channel you’ve added.
- The app only goes online to post a clip to Discord, or if you turn on update checks or click **Check for updates**. An update check asks GitHub for the list of releases and nothing else. If you then click **Download and install**, it downloads that release from GitHub.
- If Discord is running, MimiClip shows “Playing MimiClip” in your Discord status, with what you’re clipping, such as the game, and links to the website and GitHub. It’s on by default, and you can turn it off in **Settings → General**.
- The webcam layer is off by default. If you turn it on, MimiClip records your webcam while the replay buffer runs, on your computer only.
- The website has no tracking or advertising cookies and runs no tracking scripts. Cloudflare hosts it and runs a quick “Verifying you are human” check, which stores one security cookie.

This policy covers the MimiClip website at **mimiasfff.xyz** and the MimiClip app for Linux and Windows. MimiClip is a free, open-source project run by Mimi ([Mimiasfff on GitHub](https://github.com/Mimiasfff)). “I” and “me” below mean Mimi.

## The website

The website is a set of static pages. It has no sign-up, no forms and no comments, and it doesn’t ask you for any information.

- **No tracking cookies.** The site itself stores nothing in your browser. The only cookie is Cloudflare’s security cookie, described below.
- **No analytics or tracking.** There are no tracking pixels, advertising scripts or third-party analytics.
- **No third-party content.** The site’s scripts, styles, fonts and images all come from the website itself. Apart from Cloudflare, which hosts and protects the site, loading it doesn’t contact any other company.

**Security check.** To keep automated bots out, Cloudflare may show a “Verifying you are human” check before the site loads. The check runs Cloudflare’s own code, which looks at technical signals from your browser and connection. Sometimes it asks you to tick a box. When you pass, Cloudflare stores a cookie called `cf_clearance` so you aren’t asked again for a while. It is needed for security, isn’t used for advertising or to track you on other sites, and expires automatically. Cloudflare handles the check under its [privacy policy](https://www.cloudflare.com/privacypolicy/) and [cookie policy](https://www.cloudflare.com/cookie-policy/).

**Hosting.** The site is hosted by Cloudflare. As with any website, your browser sends technical information when it loads a page: your IP address, your browser and device type, the page you asked for and the time. Cloudflare uses this to deliver the site and protect it from attacks, and may keep short-lived logs under its own [privacy policy](https://www.cloudflare.com/privacypolicy/). Basic request information may be visible to me in Cloudflare’s dashboard for troubleshooting. I don’t use it to identify you, build profiles or track you across sites.

**Links to GitHub.** Downloads, release notes, guides and the bug tracker are hosted on GitHub. When you follow one of those links, GitHub’s [privacy statement](https://docs.github.com/site-policy/privacy-policies/github-general-privacy-statement) applies. The website tells your browser not to send GitHub the address of the page you came from.

## The MimiClip app

### What it records

MimiClip records your screen and the audio sources you choose, such as game audio, voice chat, your microphone and music, so you can save replays. Recording happens entirely on your computer, using GPU Screen Recorder or FFmpeg on Linux and FFmpeg on Windows.

- **The replay buffer** keeps only the most recent seconds or minutes, in memory or in the app’s cache folder, and keeps overwriting them. Nothing becomes a clip until you save one. Choosing **Quit** stops recording and clears the buffer.
- **On Wayland**, your desktop asks your permission before screen capture starts.
- **On a new Windows profile**, replay starts after the first encoder check and captures your main display, app audio and default microphone. Review **Settings → Audio** before playing, or turn off automatic recording in **Settings → General**.
- **Game detection** looks at the names of running programs on your computer to tell which game you’re playing, so clips can be sorted by game. This happens on your computer and is never sent anywhere.
- **When to record.** By default the replay buffer records the whole desktop whenever it’s on. If you choose **Games only** in **Settings → Recording**, it starts when MimiClip detects a game and stops a while after the game closes.
- **Controller shortcuts** are off by default. If you turn them on in **Settings → Hotkeys**, MimiClip reads your controller’s buttons to spot your shortcuts. Button presses aren’t stored or sent anywhere.

Screen recordings can capture anything on screen, including notifications, messages and other private information. Review a clip before you share it.

### Webcam layer

The webcam layer is **off by default**. If you turn on **Record my webcam with my clips** in **Settings → Recording** and choose a camera, MimiClip records that camera, without sound, whenever the replay buffer is running. The camera’s light stays on while it records. MimiClip never records the camera at any other time.

- **While it records**, MimiClip keeps only the most recent camera video, a little longer than your replay, in the `webcam` folder in its cache folder, and keeps overwriting it. That folder is deleted about 20 seconds after the replay buffer stops, and when MimiClip closes.
- **When you save a clip**, the matching part of the camera video is saved next to it, in a file with the same name ending in `.webcam`. Renaming or deleting the clip in MimiClip does the same to its webcam file.
- **When you share or post a clip**, the webcam is only in it if it’s shown on that clip. You can hide it or move it in the editor.

### Where your data is stored

Everything MimiClip creates stays on your computer:

| What | Linux | Windows |
| --- | --- | --- |
| Clips, screenshots and exports, and the webcam files saved with clips | `~/Videos/MimiClip/` | **Videos → MimiClip** |
| Settings, including any Discord webhook links you add | `~/.config/mimiclip/` | `%APPDATA%\mimiclip` |
| Library details, such as favourites and markers, and pictures you add to clips | `~/.local/share/mimiclip/` | `%APPDATA%\mimiclip` |
| Thumbnails, cache, the replay and webcam buffers, and short-lived copies made for your phone or Discord | `~/.cache/mimiclip/` | `%LOCALAPPDATA%\mimiclip` |
| Logs | `~/.cache/mimiclip/logs/` | `%LOCALAPPDATA%\mimiclip\logs` |

I can’t see, access or recover any of it. To delete your data, use **Settings → Uninstall**, which removes MimiClip and its folders and can also delete your clips, or delete these folders yourself. Uninstalling with Setup’s own uninstaller leaves your clips and settings in place.

### Logs

MimiClip keeps a log of what the app does, so problems can be tracked down. It’s written to `current.log` in the logs folder above. On each launch, and whenever it reaches 1 MB, the old log becomes `previous.log` and the one before that is deleted.

- **What’s in it:** times, settings, capture resolution, encoder checks, audio routing, whether saves, exports, imports and Discord posts worked, error types and, while recording, buffer size and CPU use. Encoder names can show your GPU brand.
- **What’s left out:** captured video and audio, webcam video, game titles, clip names and paths, window titles, network addresses, Discord webhook links and raw FFmpeg commands. Any message that looks like a file path, email address or token is replaced with “[private detail omitted]”.
- **Exporting:** **Export log** in the log terminal saves a copy wherever you choose. On Windows you can tick **Include system specs for this export** to add your Windows version, CPU, RAM, graphics cards, driver versions and display modes to that one file. It never includes your account name, computer name, serial numbers or network address, and the box is unticked again next time.

MimiClip never uploads a log. If you share one, for example in a GitHub issue, read it first.

### Update checks

Update checks are **off by default**. If you turn on **Check for updates when MimiClip starts** in **Settings → Updates**, MimiClip checks at most once a day. It also checks when you click **Check for updates**. MimiClip never downloads or installs an update unless you click **Download and install**.

A check asks GitHub’s public API for the list of MimiClip releases. GitHub receives your IP address and a label saying the request comes from a MimiClip update check. No clips, settings, usage information or identifiers are sent. MimiClip only remembers when it last checked, in your settings file.

If you click **Download and install**, MimiClip downloads the new version's files from the release on GitHub: the Windows installer or portable ZIP, or on Linux the Linux download or, if there isn't one, the release's source code. GitHub receives your IP address and a label saying the request comes from the MimiClip updater. MimiClip checks each file against the release's published checksums before installing it, keeps the download in its cache folder only until it's installed, and sends nothing about you or your clips.

### Discord status

This is **on by default**. When the Discord app is running on your computer, MimiClip asks it to show “Playing MimiClip” in your status. The status says whether you’re browsing clips, clipping or editing a clip. While the replay buffer runs, it names what MimiClip is clipping: the game it detects, such as “Clipping VALORANT”, or “Clipping Desktop” when it doesn’t detect one. The status also shows how long MimiClip has been open, and has buttons to the MimiClip website and GitHub.

MimiClip sends this only to the Discord app on your own computer, not over the internet itself. Discord then shows it to people who can see your status, under Discord’s [privacy policy](https://discord.com/privacy). Apart from the name of the game you’re clipping, MimiClip doesn’t tell Discord anything about your clips, your games or anything else.

To stop it, turn off **Show “Playing MimiClip” in my Discord status** in **Settings → General**. The status disappears straight away, and also whenever you quit MimiClip.

### Sharing clips

**Make a Discord copy**, copying and drag and drop all create files on your computer. Once you send a clip to Discord, a browser or anywhere else yourself, that service’s privacy policy covers it.

If **Mic noise removal** is on, MimiClip cleans up the mic track on your computer while it makes a copy. Nothing is sent anywhere for it.

### Send to phone

**Send to phone** shows a QR code for a link on your own network. Your phone loads the clip straight from your computer over Wi-Fi or a cable, so nothing goes through the internet or any other company.

- **One clip, for a short time.** The link only works for the clip you chose, contains a long random code that can’t be guessed, and stops working when you close the window or after 15 minutes. You can change the time in **Settings → Sharing**.
- **Anyone on the same network who has the link** can watch and download the clip while it works, so only use it on networks you trust.
- **Phone-friendly copies.** If a phone can’t play the clip as it is, MimiClip makes a copy in its cache folder and deletes it when the window closes.
- **Finding the address.** MimiClip asks your computer which network address it uses, to put it in the link. This sends nothing.
- **On Windows**, Windows Firewall may ask whether MimiClip can use your network the first time. Your phone can only connect if you allow it.

To hide it, turn off **Offer “Send to phone” on clips** in **Settings → Sharing**.

### Post to Discord

Posting to Discord is the only feature that sends clips over the internet, and only to channels you add yourself.

- **Adding a channel.** You paste a webhook link that you create in Discord, under **Server Settings → Integrations → Webhooks**. MimiClip only accepts links to Discord, and asks Discord about the link once to show which channel it posts to.
- **What a post sends.** The video, the message you set, which is the clip’s title unless you change it and can also include the game, date and length, and the name to post under if you set one. Posts never ping anyone. If the clip is too big for the channel, or in a format some people can’t play, MimiClip first makes a suitable copy in its cache folder, and deletes it after posting.
- **Automatic posting** is off for every channel. If you turn on **Post every new clip here automatically**, each new clip you save is posted to that channel without asking.
- **Who sees it.** Discord receives your IP address and a label saying the request comes from MimiClip. It shows the post to everyone who can see that channel, under Discord’s [privacy policy](https://discord.com/privacy). To remove a post, delete it in Discord.
- **The webhook link** is stored in your settings file. Anyone who has it can post in that channel, so don’t share your settings file. MimiClip never writes the link to its logs. To remove it, delete the channel in **Settings → Sharing**, and delete the webhook in Discord if you no longer need it.

### Importing clips from other apps

**Settings → Import** brings in clips from other clipping apps on your computer, such as Medal, SteelSeries Moments, NVIDIA, AMD and OBS Studio. To find them, MimiClip looks in the folders those apps save to by default, reads the recording folder from OBS Studio’s profile settings, and looks in any folder you add. Importing copies clips into your MimiClip folder and leaves the originals where they are, unless you choose to move them.

**Tell me in the library when clips from other apps are found** is on by default. It makes MimiClip look in those folders when it starts, and only tells you what it found. All of this happens on your computer, and nothing is sent anywhere.

## Children

MimiClip isn’t aimed at children and doesn’t knowingly collect information from anyone, at any age.

## Changes to this policy

If MimiClip or the website starts handling data differently, I’ll update this policy and the date at the top. You can see every past version in this file’s history.

## Contact

For privacy questions, please [open an issue on GitHub](https://github.com/Mimiasfff/Mimi-Clips/issues/new/choose). Issues are public, so don’t include personal information, clips or logs that show private details.
