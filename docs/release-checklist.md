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
- [ ] Record a four-track clip, mute chat, slow one section down to ¼×, speed another up to 4×, and check lip sync across the cuts. Do it with a 1440p60 clip in HEVC or AV1 as well. Test software fallback and a hardware encoder.
- [ ] Watch a clip, a post, a screenshot and new clips you're sorting in full screen, on one monitor and on the second of two. Confirm there's no black flash, the controls hide and come back, and <kbd>Esc</kbd> leaves everything as it was. On Linux, try it on Wayland and X11.
- [ ] Trash a clip, several clips and a screenshot, and bring them back with **Undo** and with <kbd>Ctrl</kbd> + <kbd>Z</kbd>. Confirm their markers, folders and pictures are still there.
- [ ] Import clips that are a year old to the day and confirm the Clips page offers them. Choose **Not today**, restart, and confirm it stays away until tomorrow.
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
- [ ] On Windows, teach **Things on screen** the picture for a kill in two games, from clips you saved there. Play a match of each and compare every clip and marker with what happened. Count what it missed, click **Wrong** on what it got wrong, and play another.
- [ ] Turn on loud moments with a real microphone and friends in Discord. Talk, laugh and shout, on headphones and on speakers, and compare the markers with what you did.
- [ ] Teach **Clip by voice** your own words with a real microphone. Say them calmly, quickly and excited, on headphones and on speakers, then just talk for ten minutes. Count how often it missed you and how often it was wrong.
- [ ] Add captions to a clip with two people talking, with the smallest speech model and a bigger one. Check the words, the timing and who said what, then export it as a video and a GIF.
- [ ] Clip the same moment on two computers with Clip Together, ask the other person for their angle, send it from there with the button, and make a video with all angles. Check that both pictures and the sound are in step. Make a montage of several clips with a song.
- [ ] Play for a while, save a few clips and close the game. Sort the new clips from the Clips page, post one from there, and confirm only the ones you picked are in the trash. Make a highlight reel and compare it with what happened.
- [ ] Open OBS with the MimiClip window as a source. Confirm Community, your account, your groups and the phone code are covered, **Show it anyway** lasts until you leave the page, and no message about friends pops up. Close OBS and confirm everything is back. Repeat with Streamlabs or XSplit.
- [ ] Turn on **Make old clips smaller** with copies of real clips from different games. Compare a few before and after, open a game while it works, and confirm the originals are in the trash.
- [ ] Play a match with a second person who uses MimiClip, turn on **Clips from my matches** on both computers, post a clip from it to everyone and confirm the other person finds it.
- [ ] Save a setup, open it on another profile, and confirm webhook links, folders and devices aren't in it.
- [ ] Update from the previous release and confirm every setting is kept and a copy of the old settings is in the backups folder.
- [ ] If accounts are open: sign up, set a new password with a recovery code, turn on two-step sign-in with a real authenticator app and with Windows Hello, sign in to a second account and switch between the two, and clip together on two computers.
- [ ] If accounts are open: post a clip with a watch link, open the link in a browser without signing in and paste it into a private Discord channel. Like it and comment on it with another account. Post one while a game is open and confirm it goes up after the game closes.
- [ ] If accounts are open: cut a clip before posting it, post one straight from the editor, save an edit as a clip, and confirm the originals haven't changed.
- [ ] If accounts are open: make a group chat with two other people on other computers. Paste a screenshot, paste a file copied in the file manager, drop a file on the chat, and send a phone video that was filmed sideways. Confirm everyone can play it. Remove someone, leave, and make a new group. Do the last two with Clip Together groups as well, and save a clip in the new one.
- [ ] Close the window with the replay buffer on. Confirm MimiClip stays in the tray and keeps recording, opens again from its icon and by starting it a second time, and quits from the icon's menu. Turn the switch off and confirm closing quits. On Linux, try it on KDE Plasma and on GNOME with and without a tray extension.
- [ ] Import disposable clips with **Copy them, check every copy, then put the old ones in the trash**. Confirm the old ones are in the trash. Do it again with one file that can't be read and confirm nothing is removed.
- [ ] Watch the tour from **Settings → About** in the smallest window. Confirm the text fits and every button and page it names is there.
- [ ] Check screenshot capture, clipboard, pen and crop. Confirm the original stays intact. Test hover previews on several cards.
- [ ] Check recovery from a full test volume and missing tools. Confirm favourites, exports and screenshots survive automatic cleanup.

## Publication

- [ ] Check the signed-out shortcut and the signed-in profile preview from Clips and the editor. Check Close, Escape, Edit profile and the privacy switch in Settings → Account → Looks.
- [ ] Update from the previous release and confirm the blue lights only show on settings that are new, go out once those are used, and stay off after a restart.
- [ ] Choose Furry under Settings → Themes → Cute. Check the preview, a restart, custom accents and the decorations switch.
- [ ] Switch on **Seasons** with a theme of your own in use. Try the whole look and just the decorations, set the computer's date to another season while MimiClip is open, and confirm your own theme is back when you switch it off.
- [ ] Before opening registration, publish the matching rules and privacy pages, check the links from sign-up, and verify moderation, storage capacity and recovery for uploaded media. Keep automated account tests on a local server.

- [ ] League of Legends is only in builds made with `--features league`. Confirm MimiClip is registered on the [Riot Developer Portal](https://developer.riotgames.com/) before releasing one, and add the game and Riot's notice back to the README and privacy policy. Riot requires this for every product that uses its data.
- [ ] Verify the README, screenshots and issue forms on GitHub. Confirm the intended repository visibility and release contents with the maintainer.
- [ ] After publication, test anonymous cloning and the opt-in update check against the public release.
