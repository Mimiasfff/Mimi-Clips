#!/bin/sh
# Build MimiClip and install it for the current user (no root needed).
#   ./install.sh            build + install to ~/.local
#   ./install.sh uninstall  remove it again
set -eu

PREFIX="${PREFIX:-$HOME/.local}"
cd "$(dirname "$0")"

if [ "${1:-}" = "uninstall" ]; then
    rm -f "$PREFIX/bin/mimiclip" \
          "$PREFIX/share/applications/io.github.mimiasfff.MimiClip.desktop" \
          "$PREFIX/share/pixmaps/mimiclip.png"
    echo "MimiClip removed. Your clips and settings were left alone."
    exit 0
fi

command -v cargo >/dev/null || { echo "Rust is needed: https://rustup.rs"; exit 1; }
command -v ffmpeg >/dev/null || echo "warning: ffmpeg not found – install it for thumbnails, the editor and exporting."
command -v gpu-screen-recorder >/dev/null || echo "note: gpu-screen-recorder not found – install it to record on Wayland (Arch: sudo pacman -S gpu-screen-recorder)."

cargo build --release --locked

install -Dm755 target/release/mimiclip "$PREFIX/bin/mimiclip"
install -Dm644 packaging/io.github.mimiasfff.MimiClip.desktop "$PREFIX/share/applications/io.github.mimiasfff.MimiClip.desktop"
install -Dm644 assets/brand/mimi-kitty.png "$PREFIX/share/pixmaps/mimiclip.png"
command -v update-desktop-database >/dev/null && update-desktop-database "$PREFIX/share/applications" 2>/dev/null || true

echo
echo "MimiClip installed to $PREFIX/bin/mimiclip"
case ":$PATH:" in *":$PREFIX/bin:"*) ;; *) echo "Add $PREFIX/bin to your PATH to run it from a terminal." ;; esac
