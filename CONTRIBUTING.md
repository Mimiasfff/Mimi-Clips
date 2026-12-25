# Working on MimiClip

Start with the [Linux build dependencies](README.md#linux) or the [Windows build instructions](WINDOWS.md#build-from-the-source-checkout). Build in the checkout with `cargo build --locked --release`. To try that build, save any replay you want to keep and quit an existing instance first. A second launch normally brings the running instance forward.

## Find the right module

| Area | Files under `src/` |
| --- | --- |
| Startup and desktop integration | `main.rs`, `hotkeys.rs`, `dnd.rs`, `overlay.rs` |
| Windows capture, sound, game detection and desktop integration | `windows/`, `build-windows.ps1`, `package-windows.ps1` |
| Recording and recovery | `recorder.rs`, `gpu.rs`, `encoders.rs`, `app/health.rs` |
| Library and game detection | `library.rs`, `game.rs`, `gameicon.rs`, `app/games.rs`, `app/undo.rs`, `app/memories.rs` |
| Playback, editing and export | `media.rs`, `media/` (player, ready players, small pictures), `full.rs`, `editor.rs`, `export.rs`, `app/share.rs`, `app/screenshot.rs` |
| Captions, loud moments and clip by voice | `speech.rs`, `captions.rs`, `loud.rs`, `words.rs`, `words/`, `app/speech.rs`, `app/loud.rs`, `app/words.rs` |
| Things on screen | `eyes.rs`, `eyes/`, `app/eyes.rs`, `app/teach.rs` |
| Montages, highlight reels and all angles | `mix.rs`, `mix/`, `app/mix.rs`, `app/mix/`, `app/evening.rs` |
| Sorting clips and making them smaller | `app/sorting.rs`, `shrink.rs`, `app/shrink.rs`, `library/tidy.rs` |
| Streamer mode | `streaming.rs`, `hide.rs`, `app/streamer.rs` |
| Account, community and connection | `net.rs`, `account.rs`, `social.rs`, `app/account.rs`, `app/community/` |
| Themes and seasons | `theme.rs`, `themes.rs`, `themes/`, `app/looks.rs`, `app/looks/` |
| UI and preferences | `app.rs`, `app/settings.rs`, `app/find.rs`, `app/fresh.rs`, `config.rs`, `icons.rs` |

## Check a change

```sh
cargo fmt --all -- --check
cargo clippy --locked --release --all-targets -- -D warnings
cargo test --locked --release -- --test-threads=1
# Linux only
sh -n install.sh
desktop-file-validate packaging/*.desktop
```

The tests generate temporary video with FFmpeg. For real-time measurements use a local 60 fps clip at least 20 seconds long. The pacing tests print the number of skipped frames and empty display ticks. Inspect those numbers even if the test exits successfully.

```sh
MIMICLIP_PACE_FILE=/path/to/clip.mp4 MIMICLIP_PACE_AUDIO=1 \
  cargo test --locked --release pacing -- --ignored --nocapture --test-threads=1
```

For recorder diagnostics, launch the test binary with `MIMICLIP_DEBUG=1 ./target/release/mimiclip`. Logs may include paths, application names and audio sources. Redact them before posting. Keep sample recordings, credentials and local configuration out of commits.

## Pull requests

Describe the problem, the change and how you verified it. For display or capture changes, include your session type, compositor, GPU and recorder. For UI changes, use screenshots with non-private example media. Keep artwork original and use the existing code-drawn icon set.
