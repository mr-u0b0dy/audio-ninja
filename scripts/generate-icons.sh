#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
#
# Generate the GUI icons listed in crates/gui/tauri.conf.json from one image.
# Needs ImageMagick (Debian/Ubuntu: imagemagick, macOS: brew install imagemagick).

set -euo pipefail

if [ $# -lt 1 ] || [ $# -gt 2 ]; then
    echo "Usage: $0 <source.png> [output_dir]" >&2
    echo "  source.png  square PNG, 512x512 or larger, transparent background" >&2
    echo "  output_dir  default: crates/gui/icons" >&2
    exit 2
fi

SOURCE="$1"
OUTPUT_DIR="${2:-crates/gui/icons}"

if [ ! -f "$SOURCE" ]; then
    echo "Error: source image not found: $SOURCE" >&2
    exit 1
fi

# ImageMagick 7 is "magick", ImageMagick 6 is "convert".
if command -v magick >/dev/null 2>&1; then
    IM=magick
elif command -v convert >/dev/null 2>&1; then
    IM=convert
else
    echo "Error: ImageMagick not found" >&2
    exit 1
fi

WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT

# PNG32 forces 8-bit RGBA: Tauri rejects icons without an alpha channel.
for size in 16 32 64 128 256 512; do
    "$IM" "$SOURCE" -background none -resize "${size}x${size}" \
        -gravity center -extent "${size}x${size}" -depth 8 -strip \
        "PNG32:$WORK/$size.png"
done

"$IM" "$WORK/256.png" "$WORK/128.png" "$WORK/64.png" "$WORK/32.png" \
    "$WORK/16.png" "$WORK/icon.ico"

# An .icns file is a header plus one tagged PNG per size. ImageMagick can't
# write it and iconutil only exists on macOS, so assemble it here.
be32() {
    local hex
    hex="$(printf '%08x' "$1")"
    printf '%b' "\\x${hex:0:2}\\x${hex:2:2}\\x${hex:4:2}\\x${hex:6:2}"
}
file_size() { wc -c <"$1" | tr -d ' '; }

ICNS_ENTRIES="ic11:32 ic12:64 ic07:128 ic08:256 ic09:512"
total=8
for entry in $ICNS_ENTRIES; do
    total=$((total + 8 + $(file_size "$WORK/${entry#*:}.png")))
done
{
    printf 'icns'
    be32 "$total"
    for entry in $ICNS_ENTRIES; do
        png="$WORK/${entry#*:}.png"
        printf '%s' "${entry%%:*}"
        be32 $((8 + $(file_size "$png")))
        cat "$png"
    done
} >"$WORK/icon.icns"

mkdir -p "$OUTPUT_DIR"
cp "$WORK/512.png" "$OUTPUT_DIR/audio-ninja-logo.png"
cp "$WORK/32.png" "$OUTPUT_DIR/32x32.png"
cp "$WORK/128.png" "$OUTPUT_DIR/128x128.png"
cp "$WORK/256.png" "$OUTPUT_DIR/128x128@2x.png"
cp "$WORK/icon.ico" "$WORK/icon.icns" "$OUTPUT_DIR/"

echo "Icons written to $OUTPUT_DIR"
