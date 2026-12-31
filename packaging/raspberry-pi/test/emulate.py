#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""Starts an image from build.sh on an emulated Raspberry Pi 3, with the Pi's own kernel, and uses it.

Usage: sudo packaging/raspberry-pi/test/emulate.py speaker|daemon IMAGE DAEMON

DAEMON is the program audio-ninja-daemon for ARM. The emulated Pi has no Wi-Fi and no sound,
so it gets two simulated radios and a sound card that plays to nowhere: one radio is the Pi's,
and guest.py uses the other as a phone and as the Wi-Fi at home. It checks what a person would see.

Needs qemu-system-arm and device-tree-compiler. The image itself stays as it is.
"""

import os
import shutil
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
MINUTES = {"speaker": 25, "daemon": 12}

# The emulator restarts the Pi as soon as anything touches its watchdog. Without that driver the
# Pi can't restart itself either, so this program does it when the kernel says so.
QUIRKS = "dwc_otg.fiq_fsm_enable=0 initcall_blacklist=bcm2835_wdt_driver_init"


def sh(*command: str) -> str:
    return subprocess.run(command, check=True, stdout=subprocess.PIPE, text=True).stdout.strip()


class Card:
    """The memory card in the computer, not in the Pi."""

    def __init__(self, image: Path, folder: Path):
        self.image, self.folder = image, folder

    def __enter__(self) -> Path:
        self.loop = sh("losetup", "--find", "--show", "--partscan", str(self.image))
        sh("udevadm", "settle")
        sh("mount", self.loop + "p2", str(self.folder))
        sh("mount", self.loop + "p1", str(self.folder / "boot/firmware"))
        return self.folder

    def __exit__(self, *_):
        sh("umount", "--recursive", str(self.folder))
        sh("losetup", "--detach", self.loop)


def main() -> int:
    variant, image, daemon = sys.argv[1], Path(sys.argv[2]), Path(sys.argv[3])
    work = Path(tempfile.mkdtemp(prefix="audio-ninja-pi-"))
    card, folder = work / "card.img", work / "mnt"
    folder.mkdir()
    shutil.copyfile(image, card)
    # A larger card than the image, as every one is. The emulated Pi wants a power of two.
    os.truncate(card, 8 << 30)

    with Card(card, folder) as mounted:
        tests = mounted / "opt/audio-ninja-test"
        tests.mkdir(parents=True)
        shutil.copy(HERE / "guest.py", tests)
        shutil.copy(daemon, tests / "audio-ninja-daemon")
        (tests / "audio-ninja-daemon").chmod(0o755)
        (mounted / "etc/modules-load.d/audio-ninja-test.conf").write_text("mac80211_hwsim\nsnd-dummy\n")
        # Telling the emulated card which space is free holds up everything else for minutes.
        for off in ("serial-getty@ttyAMA1.service", "fstrim.service", "fstrim.timer"):
            (mounted / "etc/systemd/system" / off).symlink_to("/dev/null")
        for step, when in (("air", "Before=NetworkManager.service\nAfter=systemd-modules-load.service"), ("test", "After=audio-ninja-pi-apply.service audio-ninja-pi.service")):
            unit = f"[Unit]\n{when}\n[Service]\nType={'oneshot' if step == 'air' else 'exec'}\nRemainAfterExit=yes\n"
            unit += f"ExecStart=/usr/bin/python3 -u /opt/audio-ninja-test/guest.py {variant} {step}\n"
            unit += "StandardOutput=tty\nStandardError=tty\nTTYPath=/dev/ttyAMA1\nTimeoutStartSec=infinity\nKillMode=none\n"
            name = f"audio-ninja-test-{step}.service"
            (mounted / "etc/systemd/system" / name).write_text(unit)
            wants = mounted / "etc/systemd/system/multi-user.target.wants"
            (wants / name).symlink_to(f"/etc/systemd/system/{name}")
        sh(sys.executable, str(HERE / "guest.py"), variant, "prepare", str(mounted))

    end = time.monotonic() + MINUTES[variant] * 60
    for start in range(1, 12):
        # What the Pi's firmware does, which isn't emulated.
        with Card(card, folder) as mounted:
            boot = mounted / "boot/firmware"
            for name in ("kernel8.img", "initramfs8", "bcm2710-rpi-3-b.dtb"):
                shutil.copy(boot / name, work)
            options = (boot / "cmdline.txt").read_text().strip()
        # Without Bluetooth, which sits on the only serial port that the emulator has.
        sh("fdtput", "-r", str(work / "bcm2710-rpi-3-b.dtb"), "/soc/serial@7e201000/bluetooth")
        options = options.replace("console=serial0,115200 ", "").replace(" quiet", "")
        print(f"\n===== Start {start}: {options}", flush=True)
        began = time.monotonic()
        qemu = subprocess.Popen(
            [
                "qemu-system-aarch64", "-M", "raspi3b", "-display", "none", "-serial", "stdio", "-no-reboot",
                "-kernel", work / "kernel8.img", "-initrd", work / "initramfs8", "-dtb", work / "bcm2710-rpi-3-b.dtb",
                "-append", options + " console=ttyAMA1,115200 loglevel=5 systemd.show_status=0 systemd.journald.forward_to_console=1 systemd.journald.max_level_console=info " + QUIRKS,
                "-drive", f"file={card},if=sd,format=raw,cache=unsafe",
            ],
            stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, text=True, errors="replace",
        )  # fmt: skip
        verdict = None
        # Stops it if it hangs without a word.
        alarm = threading.Timer(max(end - began, 1), qemu.kill)
        alarm.start()
        for line in qemu.stdout:
            print(f"{time.monotonic() - began:6.0f}s {line.rstrip()}", flush=True)
            if "AUDIO-NINJA-TEST:" in line:
                verdict = line.split("AUDIO-NINJA-TEST:")[1].strip()
                break
            if "reboot: Restarting system" in line:
                break
        alarm.cancel()
        qemu.kill()
        qemu.wait()
        print(f"===== {time.monotonic() - began:.0f} s", flush=True)
        if verdict == "passed":
            loop = sh("losetup", "--find", "--show", "--partscan", "--read-only", str(card))
            sh("udevadm", "settle")
            sh(sys.executable, str(HERE / "guest.py"), variant, "search", loop + "p1")
            sh("losetup", "--detach", loop)
        if verdict:
            shutil.rmtree(work)
            return verdict != "passed"
        if time.monotonic() > end:
            break
    print("The emulated Pi didn't get to the end")
    return 1


if __name__ == "__main__":
    sys.exit(main())
