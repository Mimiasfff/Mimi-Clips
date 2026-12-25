#!/bin/sh
set -eu
cd "$(dirname "$0")"

[ -z "$(git status --porcelain)" ] || { echo 'Package a clean commit so the download matches the source.' >&2; exit 1; }
version=$(cargo metadata --locked --no-deps --format-version 1 | sed -n 's/.*"version":"\([^"]*\)".*/\1/p' | head -n1)
[ -n "$version" ] || { echo 'Could not read the version from Cargo.toml.' >&2; exit 1; }
arch=$(uname -m)
name="MimiClip-$version-Linux-$arch"
out=${OUTPUT_DIRECTORY:-target/release-assets}
target=${CARGO_TARGET_DIR:-target}

separator=$(printf '\037')
CARGO_ENCODED_RUSTFLAGS="--remap-path-prefix=$HOME=/build$separator--remap-path-prefix=$PWD=/build"
CFLAGS="${CFLAGS:-} -ffile-prefix-map=$HOME=/build"
export CARGO_ENCODED_RUSTFLAGS CFLAGS
cargo build --release --locked --target-dir "$target"
"$target/release/mimiclip" --version | grep -qx "mimiclip $version" || { echo 'The build reports the wrong version.' >&2; exit 1; }
for private in "$HOME" "$PWD"; do
    ! grep -qaF -- "$private/" "$target/release/mimiclip" || { echo "The program contains a path from this PC: $private" >&2; exit 1; }
done

stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
dir="$stage/$name"
install -Dm755 "$target/release/mimiclip" "$dir/bin/mimiclip"
install -Dm755 install.sh "$dir/install.sh"
install -Dm644 packaging/io.github.mimiasfff.MimiClip.desktop "$dir/packaging/io.github.mimiasfff.MimiClip.desktop"
install -Dm644 assets/brand/mimi-kitty.png "$dir/assets/brand/mimi-kitty.png"
install -Dm644 LICENSE "$dir/LICENSE"
install -Dm644 README.md "$dir/README.md"
git archive --format=tar.gz --prefix="Mimi-Clips-$version/" --output="$dir/MimiClip-Source.tar.gz" HEAD

mkdir -p "$out"
tarball="$out/$name.tar.gz"
[ ! -e "$tarball" ] || { echo "Output file already exists: $tarball" >&2; exit 1; }
tar -C "$stage" --owner=0 --group=0 --numeric-owner -czf "$tarball" "$name"

sums="$out/SHA256SUMS.txt"
line=$(cd "$out" && sha256sum "$name.tar.gz")
{ [ -f "$sums" ] && grep -v "  $name.tar.gz\$" "$sums" || true; printf '%s\n' "$line"; } > "$sums.tmp"
mv "$sums.tmp" "$sums"
printf 'Saved %s\nChecksum added to %s\n' "$tarball" "$sums"
