#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""Writes the licences of everything third-party in the firmware for one chip into one text file, to pass on with it.

Usage: licences.py esp32s3|esp32 FILE

Run it after `./build.sh CHIP`, because it looks at which parts of ESP-IDF went into the program. Needs cargo-about.
"""

import json
import re
import subprocess
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
OPUS = ROOT / "crates/iamf-sys/vendor/opus"
# Parts of ESP-IDF's folders that are for computers, or aren't built.
NOT_IN_IT = re.compile(r"(^|/)(tests?|test_apps|contrib|tools|docs|examples)/|COPYING\.picolibc$")


def main() -> None:
    chip, out = sys.argv[1], Path(sys.argv[2]).resolve()
    target = f"xtensa-{chip}-espidf"
    builds = HERE.glob(f"target/audio-ninja-speaker-{chip}/{target}/release/build/esp-idf-sys-*/out/build")
    build = max(builds, key=lambda b: b.stat().st_mtime, default=None)
    if build is None:
        sys.exit(f"Run ./build.sh {chip} first")
    about = json.loads((build / "project_description.json").read_text())
    linked = (build / "libespidf.map").read_text(errors="replace")

    parts = []
    idf = Path(about["idf_path"])
    parts.append((f"ESP-IDF {about['git_revision']}, by Espressif Systems: https://github.com/espressif/esp-idf", idf / "LICENSE"))
    parts.append(("What ESP-IDF says about the licences of its parts", idf / "docs/en/COPYRIGHT.rst"))
    for name, component in sorted(about["build_component_info"].items()):
        library, folder = Path(component.get("file") or ""), Path(component["dir"])
        if name == "opus" or not library.name or f"{library.name}(" not in linked:
            continue
        for file in sorted(folder.rglob("*")):
            if re.match(r"LICEN[CS]E|COPYING|NOTICE", file.name) and file.is_file():
                if not NOT_IN_IT.search(str(file.relative_to(folder))):
                    parts.append((f"ESP-IDF, {name}: {file.relative_to(folder)}", file))
    parts.append(("Opus 1.4", OPUS / "COPYING"))
    parts.append(("Opus 1.4, patents", OPUS / "LICENSE_PLEASE_READ.txt"))
    for needed in ("freertos", "lwip", "mbedtls", "newlib", "wpa_supplicant", "esp_wifi"):
        if not any(title.startswith(f"ESP-IDF, {needed}:") for title, _ in parts):
            sys.exit(f"No licence found for {needed}, which is in the program")

    crates = subprocess.run(
        [
            "cargo", "+stable", "about", "generate", "--manifest-path", HERE / "Cargo.toml",
            "--config", ROOT / "about.toml", "--target", target, "--fail", ROOT / "about.hbs",
        ],
        cwd=ROOT, check=True, stdout=subprocess.PIPE, text=True,
    ).stdout  # fmt: skip

    line = "=" * 80
    with out.open("w") as f:
        f.write(
            "Third-party software in the Audio Ninja speaker for ESP32 boards\n\n"
            "Audio Ninja itself is licensed under the Apache License 2.0 (LICENSE). Its firmware contains\n"
            "the software below, under the licences given with it. See also NOTICE. The source code of\n"
            "every Rust crate is at https://crates.io/crates/NAME/VERSION. We use them unchanged.\n"
        )
        for title, file in parts:
            f.write(f"\n{line}\n{title}\n{line}\n\n{file.read_text(errors='replace')}\n")
        f.write(f"\n{line}\nRust crates\n{line}\n\n{crates}")
    print(f"Wrote {out}")


if __name__ == "__main__":
    main()
