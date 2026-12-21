# MimiClip release checks

Use a clean checkout of the proposed release commit. Record the distribution, compositor, GPU, driver, FFmpeg and GPU Screen Recorder versions with each result.

## Build and distribution

- [ ] Match the release tag to the version in Cargo.toml and confirm the in-app changelog.
- [ ] Run the [local checks](../CONTRIBUTING.md#check-a-change) and verify the Windows and Linux workflows on the release commit.
- [ ] Build the [Windows release assets](../WINDOWS.md#package-a-release). Verify SHA-256 hashes, the bundled source and FFmpeg notices. Test Setup, upgrade and uninstall on a clean account. Launch the extracted ZIP without FFmpeg on PATH.
- [ ] Test Windows Graphics Capture and GDI, WASAPI routing, shortcuts and screenshots. Document which GPU families received live tests.
- [ ] Build the Linux download with `./package-linux.sh` (on the oldest distribution you want to support) and add its line to the release's **SHA256SUMS.txt** alongside the Windows lines. The in-app updater refuses files that SHA256SUMS.txt doesn't list.
- [ ] Install into an empty prefix, launch from the application menu and test the desktop actions. Uninstall and check that recordings and preferences remain. Repeat with `./install.sh` from the unpacked Linux download.
- [ ] Test **Settings → Updates → Download and install** from the previous release: Windows Setup, Windows portable, the Linux download and the Linux source fallback. Confirm MimiClip reopens on the new version and settings remain.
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
- [ ] Check screenshot capture, clipboard, pen and crop. Confirm the original stays intact. Test hover previews on several cards.
- [ ] Check recovery from a full test volume and missing tools. Confirm favourites, exports and screenshots survive automatic cleanup.

## Publication

- [ ] Verify the README, screenshots and issue forms on GitHub. Confirm the intended repository visibility and release contents with the maintainer.
- [ ] After publication, test anonymous cloning and the opt-in update check against the public release.
