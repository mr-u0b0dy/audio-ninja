#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
#
# Builds the firmware for one chip, as one file to write to a board from address 0 on.
#
# Usage: ./build.sh esp32s3|esp32 [emulator]
#
# Needs Espressif's Rust (`espup install --toolchain-version 1.98.1.0`), ldproxy and espflash, and the first run
# downloads ESP-IDF and its compiler, which takes a while. With `emulator`, it builds what
# test/emulate.py runs.
set -euo pipefail
cd "$(dirname "$0")"

chip=${1:-}
case "$chip" in
  esp32 | esp32s3) ;;
  *) sed -n 's/^# Usage: /Usage: /p' "$0" >&2; exit 2 ;;
esac

name=audio-ninja-speaker-$chip
configs=sdkconfig.defaults
options=()
if [ "${2:-}" = emulator ]; then
  name+=-emulator
  configs+=';sdkconfig.emulator'
  options=(--features emulator)
fi

# A folder for each, or every change of the chip would build ESP-IDF again.
export MCU=$chip CARGO_TARGET_DIR=$PWD/target/$name CARGO_WORKSPACE_DIR=$PWD ESP_IDF_SDKCONFIG_DEFAULTS=$configs
cargo build --release --target "xtensa-$chip-espidf" "${options[@]}"

program=$CARGO_TARGET_DIR/xtensa-$chip-espidf/release
espflash save-image --chip "$chip" --merge --skip-padding --flash-size 4mb --partition-table partitions.csv \
  --bootloader "$program/bootloader.bin" "$program/audio-ninja-esp32-speaker" "target/$name.bin"
ls -l "target/$name.bin"
