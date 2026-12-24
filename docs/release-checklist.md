# MimiClip release checks

Use a clean checkout of the proposed release commit. Record the distribution, compositor, GPU, driver, FFmpeg and GPU Screen Recorder versions with each result.

## Build and distribution

- [ ] Match the release tag to the version in Cargo.toml and confirm the in-app changelog.
- [ ] Run the [local checks](../CONTRIBUTING.md#check-a-change) and verify the Windows and Linux workflows on the release commit.
- [ ] Build the [Windows release assets](../WINDOWS.md#package-a-release). Verify SHA-256 hashes, the bundled source and FFmpeg notices. Test Setup, upgrade and uninstall on a clean account. Launch the extracted ZIP without FFmpeg on PATH.
- [ ] Test Windows Graphics Capture and GDI, WASAPI routing, shortcuts and screenshots. Document which GPU families received live tests.
- [ ] Build the Linux download with `./package-linux.sh` (on the oldest distribution you want to support) and add its line to the release's **SHA256SUMS.txt** alongside the Windows lines. The in-app updater refuses files that SHA256SUMS.txt doesn't list. The program needs a glibc at least as new as the build machine's, and where it can't run the updater builds from source.
- [ ] Install into an empty prefix, launch from the application menu and test the desktop actions. Uninstall and check that recordings and preferences remain. Repeat with `./install.sh` from the unpacked Linux download.
- [ ] Test **Settings → Updates → Download and install** from the previous release: Windows Setup, Windows portable, the Linux download and the Linux source fallback. Confirm MimiClip reopens on the new version and settings remain.
- [ ] For a private beta: open mimiclip.cc/beta with a wrong key and a right one, install the download over the version before it, enter the key in **Settings → Updates**, and update from one beta to the next.
- [ ] Review the full Git history and all bundled media for private information and redistribution permissions, including the notification sound and brand assets.
- [ ] Check dependency advisories and document any known issues in the release notes.

## Live desktop

- [ ] In a fresh Wayland session, accept the capture prompt and shortcut requests. Save a replay, mark a moment and save a shorter replay. Verify the mark against the footage.
- [ ] Test the X11 FFmpeg buffer, desktop audio and microphone. Verify the CLI shortcut fallback.
- [ ] Test the popup over a fullscreen game and notification fallback. Confirm it does not steal focus or intercept clicks.
- [ ] Verify recovery after the test recorder exits unexpectedly. Confirm intentional stops stay stopped. Use an isolated session and disposable footage.
- [ ] Record a four-track clip, mute chat, split a section, change its speed and check lip sync across a cut. Test software fallback and a hardware encoder.
- [ ] Export landscape and portrait clips. Check dimensions, audio, duration and file size. Test an impossible size limit.
- [ ] Try drag, copy and paste into a local folder and a Discord draft without sending. Verify a Discord copy remains accessible if clipboard access fails.
- [ ] On the Clips page, switch between **Clip games only** and **Full desktop capture** with a game open and closed. Confirm the buffer starts and stops as they say.
- [ ] On Windows, open the log terminal with a moving picture on screen, then a still one for half a minute, then lock the screen for two. Confirm the graphics figures stay around the limit, also when the picture moves again, and that a clip saved afterwards is in step with its sound.
- [ ] Record a session across a file split, save a clip while it runs, and stop it. Kill MimiClip during another and check it's recovered on the next launch.
- [ ] With HDR switched on, record with each HDR choice and compare the clips with the screen, in MimiClip and in another player.
- [ ] Turn on the button overlay in a game. Check timing, then type in chat and confirm nothing typed shows on the clip.
- [ ] Blur and zoom a moving scene, undo and redo, and export it as a video and a GIF. Export several clips at once.
- [ ] Set a different replay length for one game and confirm it applies when the game opens and ends when it closes.
- [ ] Turn on automatic clips and play a match of Counter-Strike 2, Dota 2 and Rocket League. Compare each clip and marker with what happened. Turn it off and confirm the games' settings are back as they were.
- [ ] Save a setup, open it on another profile, and confirm webhook links, folders and devices aren't in it.
- [ ] Update from the previous release and confirm every setting is kept and a copy of the old settings is in the backups folder.
- [ ] If accounts are open: sign up, turn on two-step sign-in with a real authenticator app, and clip together on two computers. Cut a clip before posting it, post one straight from the editor, save an edit as a clip, and confirm the originals haven't changed.
- [ ] If accounts are open: make a group chat with two other people on other computers. Paste a screenshot, paste a file copied in the file manager, drop a file on the chat, and send a phone video that was filmed sideways. Confirm everyone can play it. Remove someone, leave, and make a new group. Do the last two with Clip Together groups as well, and save a clip in the new one.
- [ ] Close the window with the replay buffer on. Confirm MimiClip stays in the tray and keeps recording, opens again from its icon and by starting it a second time, and quits from the icon's menu. Turn the switch off and confirm closing quits. On Linux, try it on KDE Plasma and on GNOME with and without a tray extension.
- [ ] Import disposable clips with **Copy them, check every copy, then put the old ones in the trash**. Confirm the old ones are in the trash. Do it again with one file that can't be read and confirm nothing is removed.
- [ ] Watch the tour from **Settings → About** in the smallest window. Confirm the text fits and every button and page it names is there.
- [ ] Check screenshot capture, clipboard, pen and crop. Confirm the original stays intact. Test hover previews on several cards.
- [ ] Check recovery from a full test volume and missing tools. Confirm favourites, exports and screenshots survive automatic cleanup.

## Publication

- [ ] Check the signed-out shortcut and the signed-in profile preview from Clips and the editor. Check Close, Escape, Edit profile and the privacy switch in Settings → Account → Looks.
- [ ] Choose Furry under Settings → Appearance → Cute. Check the preview, a restart, custom accents and the decorations switch.
- [ ] Before opening registration, publish the matching rules and privacy pages, check the links from sign-up, and verify moderation, storage capacity and recovery for uploaded media. Keep automated account tests on a local server.

- [ ] League of Legends is only in builds made with `--features league`. Confirm MimiClip is registered on the [Riot Developer Portal](https://developer.riotgames.com/) before releasing one, and add the game and Riot's notice back to the README and privacy policy. Riot requires this for every product that uses its data.
- [ ] Verify the README, screenshots and issue forms on GitHub. Confirm the intended repository visibility and release contents with the maintainer.
- [ ] After publication, test anonymous cloning and the opt-in update check against the public release.
