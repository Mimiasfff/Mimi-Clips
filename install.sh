#!/bin/sh
set -eu

prefix=${PREFIX:-"$HOME/.local"}
app_id=io.github.mimiasfff.MimiClip
bin="$prefix/bin/mimiclip"
desktop="$prefix/share/applications/$app_id.desktop"
icon="$prefix/share/pixmaps/mimiclip.png"

usage() {
    printf '%s\n' 'Usage: ./install.sh [install|uninstall]' 'Set PREFIX to an absolute installation directory (default ~/.local).'
}

refresh_desktop() {
    if command -v update-desktop-database >/dev/null 2>&1; then
        update-desktop-database "$prefix/share/applications" 2>/dev/null || true
    fi
}

case "${1:-install}" in
    -h|--help) usage; exit 0 ;;
    install|uninstall) ;;
    *) usage >&2; exit 2 ;;
esac
[ "$#" -le 1 ] || { usage >&2; exit 2; }
case "$prefix" in
    /*) ;;
    *) echo 'PREFIX must be an absolute path.' >&2; exit 2 ;;
esac

if [ "${1:-install}" = uninstall ]; then
    rm -f "$bin" "$desktop" "$icon"
    refresh_desktop
    echo 'MimiClip removed. Your clips and settings were left alone.'
    exit 0
fi

case "$prefix" in
    *'"'*|*'\'*|*'$'*|*'`'*|*'%'*|*[[:cntrl:]]*) echo 'PREFIX contains unsupported desktop launcher characters.' >&2; exit 2 ;;
esac

cd "$(dirname "$0")"
for tool in ffmpeg ffprobe gpu-screen-recorder; do
    command -v "$tool" >/dev/null || printf 'Warning: %s is missing. See README.md for runtime dependencies.\n' "$tool" >&2
done

if [ -f Cargo.toml ]; then
    # A source checkout: build it.
    command -v cargo >/dev/null || { echo 'Install Rust and Cargo from https://rustup.rs' >&2; exit 1; }
    target=${CARGO_TARGET_DIR:-target}
    cargo build --release --locked --target-dir "$target"
    built="$target/release/mimiclip"
else
    # An unpacked Linux release download: the program is already built.
    built=bin/mimiclip
    [ -x "$built" ] || { echo 'bin/mimiclip is missing from this folder.' >&2; exit 1; }
fi

install -Dm755 "$built" "$bin"
install -Dm644 assets/brand/mimi-kitty.png "$icon"
install -d "$prefix/share/applications"
temp=$(mktemp "$desktop.XXXXXX")
trap 'rm -f "$temp"' EXIT
while IFS= read -r line || [ -n "$line" ]; do
    case "$line" in
        Exec=mimiclip*) printf 'Exec="%s"%s\n' "$bin" "${line#Exec=mimiclip}" ;;
        *) printf '%s\n' "$line" ;;
    esac
done < "packaging/$app_id.desktop" > "$temp"
install -m644 "$temp" "$desktop"
refresh_desktop

printf 'MimiClip installed to %s\n' "$bin"
case ":$PATH:" in *":$prefix/bin:"*) ;; *) printf 'Add %s/bin to your PATH to use the CLI.\n' "$prefix" ;; esac
