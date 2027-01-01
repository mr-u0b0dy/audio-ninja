#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""Starts the firmware on Espressif's emulator of the chip and uses it, with a real daemon on this computer.

Usage: test/emulate.py esp32s3|esp32 DAEMON CLI

It runs target/audio-ninja-speaker-CHIP-emulator.bin, from `./build.sh CHIP emulator`. DAEMON and CLI are the programs
audio-ninja-daemon and audio-ninja. Needs qemu-system-xtensa from Espressif (`idf_tools.py install qemu-xtensa`).

The emulator has no Wi-Fi and no I2S. That firmware has a network card and an output to nowhere in their place, and is
the same program otherwise. So this shows that it starts, fits into the memory, is set up over its page, keeps that when
it restarts, and plays in time by its own account. It says nothing about the radio, the sound, or how fast a real chip is.
"""

import http.client
import math
import re
import shutil
import socket
import struct
import subprocess
import sys
import tempfile
import threading
import time
import urllib.parse
import wave
from pathlib import Path

HERE = Path(__file__).resolve().parent
RATE = 48_000
# This computer, as the emulated board sees it, and the board.
COMPUTER, BOARD = "10.0.2.2", "10.0.2.15"
# The machine, the bytes of its fuses that say which revision of the chip it is, and what the board is set up to play:
# the smaller chip gets what takes more.
MACHINES = {
    "esp32s3": (["-machine", "esp32s3", "-m", "32M"], 1024, {38: 0x0C}, ""),
    "esp32": (["-machine", "esp32", "-m", "4M"], 124, {13: 0x80, 22: 0x10}, "stereo_zone"),
}


def free_port(kind: int) -> int:
    with socket.socket(socket.AF_INET, kind) as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]


class Program:
    """A program that runs on, and what it says."""

    def __init__(self, name: str, *command: object):
        self.name, self.lines, self.began = name, [], time.monotonic()
        self.process = subprocess.Popen(
            [str(c) for c in command], stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
            text=True, errors="replace",
        )  # fmt: skip
        threading.Thread(target=self.read, daemon=True).start()

    def read(self) -> None:
        for line in self.process.stdout:
            line = re.sub(r"\x1b\[[0-9;]*m", "", line.rstrip())
            print(f"{time.monotonic() - self.began:5.1f}s {self.name}: {line}", flush=True)
            self.lines.append(line)

    def wait_for(self, pattern: str, seconds: float, after: int = 0) -> re.Match:
        """The first line from `after` on that has `pattern`."""
        end = time.monotonic() + seconds
        while True:
            for line in self.lines[after:]:
                if found := re.search(pattern, line):
                    return found
                if re.search(r"Guru Meditation|panicked|abort\(\)|stack overflow", line):
                    sys.exit(f"{self.name} crashed")
            if time.monotonic() > end:
                sys.exit(f"{self.name} didn't say {pattern!r} within {seconds:.0f} s")
            if self.process.poll() is not None:
                sys.exit(f"{self.name} ended")
            time.sleep(0.05)


def page(port: int, method: str, host: str, path: str = "/", body: str | None = None) -> tuple[int, str, str]:
    c = http.client.HTTPConnection("127.0.0.1", port, timeout=10)
    c.request(method, path, body, {"Host": host})
    r = c.getresponse()
    return r.status, r.getheader("Location", ""), r.read().decode()


def write_music(file: Path, seconds: int) -> None:
    """A tone, as loud as music."""
    with wave.open(str(file), "wb") as w:
        w.setnchannels(1)
        w.setsampwidth(2)
        w.setframerate(RATE)
        samples = (round(12_000 * math.sin(i * 440 * math.tau / RATE)) for i in range(RATE * seconds))
        w.writeframes(b"".join(struct.pack("<h", s) for s in samples))


def main() -> None:
    chip, daemon_program, cli = sys.argv[1], Path(sys.argv[2]), Path(sys.argv[3])
    work = Path(tempfile.mkdtemp(prefix="audio-ninja-esp32-"))
    flash, music = work / "flash.bin", work / "tone.wav"
    shutil.copyfile(HERE.parent / f"target/audio-ninja-speaker-{chip}-emulator.bin", flash)
    with flash.open("r+b") as f:
        f.seek(0, 2)
        f.write(b"\xff" * ((4 << 20) - f.tell()))
    write_music(music, 60)
    machine, size, set_bytes, plays = MACHINES[chip]
    fuses = work / "fuses.bin"
    fuses.write_bytes(bytes(set_bytes.get(i, 0) for i in range(size)))
    api, speakers, clock = free_port(socket.SOCK_STREAM), free_port(socket.SOCK_DGRAM), free_port(socket.SOCK_DGRAM)
    web = free_port(socket.SOCK_STREAM)
    running = []
    try:
        board = Program(
            "board", "qemu-system-xtensa", "-nographic", *machine,
            "-drive", f"file={fuses},if=none,format=raw,id=fuses",
            "-global", f"driver=nvram.{chip}.efuse,property=drive,value=fuses",
            "-global", f"driver=timer.{chip}.timg,property=wdt_disable,value=true",
            "-drive", f"file={flash},if=mtd,format=raw",
            "-nic", f"user,model=open_eth,hostfwd=tcp:127.0.0.1:{web}-:80",
        )  # fmt: skip
        running.append(board)

        print("===== A new board shows the setup page")
        board.wait_for(r"Password: \w{10}", 60)
        board.wait_for(f"Then open http://{BOARD}", 10)
        status, to, _ = page(web, "GET", "connectivitycheck.gstatic.com", "/generate_204")
        assert (status, to) == (302, f"http://{BOARD}/"), (status, to)
        status, _, form = page(web, "GET", BOARD)
        assert status == 200 and "Set up this speaker" in form, form
        fields = {
            "nonce": re.search(r'name="nonce" value="(\w+)"', form)[1],
            "wifi_name": "Emulated", "wifi_password": "not a secret", "name": "Shelf", "plays": plays,
            "bclk": "99", "ws": "", "data": "", "server": f"{COMPUTER}:{speakers}",
        }  # fmt: skip
        status, _, answer = page(web, "POST", BOARD, body=urllib.parse.urlencode(fields))
        assert status == 400 and "BCLK can" in answer, (status, answer)
        for pin in ("bclk", "ws", "data"):
            fields[pin] = re.search(rf'name="{pin}"[^>]* value="(\d+)"', form)[1]
        status, _, answer = page(web, "POST", BOARD, body=urllib.parse.urlencode(fields))
        assert status == 200 and "Saved" in answer, (status, answer)

        print("===== It restarts, and waits for the daemon")
        restarted = len(board.lines)
        speaker = board.wait_for(r"on an ESP32\S*: (esp32-\w+)", 30, restarted)[1]
        board.wait_for("on an emulated network", 30, restarted)
        running.append(
            daemon := Program(
                "daemon", daemon_program, "--output", "null", "--no-config", "--port", api,
                "--speaker-port", speakers, "--timesync-port", clock,
            )
        )  # fmt: skip
        board.wait_for(f"connected to {COMPUTER}:{speakers}, which lists this speaker as rtp:{speaker}", 30, restarted)
        daemon.wait_for(f"network speaker {speaker} at", 1)

        def app(*command: str) -> str:
            done = subprocess.run([cli, "-d", f"http://127.0.0.1:{api}", *command], capture_output=True, text=True)
            assert done.returncode == 0, done.stdout + done.stderr
            return done.stdout

        assert f"rtp:{speaker}" in app("sinks", "list")
        sinks = page(api, "GET", "127.0.0.1", "/api/v1/sinks")[2]
        assert f"Shelf ({'stereo zone' if plays else 'network speaker'})" in sinks, sinks
        # The clock needs a moment.
        time.sleep(3)
        app("layout", "set", "stereo")
        app("processing", "set", "--loudness", "off", "--drc", "off", "--volume", "0")
        app("routing", "set", "FL=null@0" if plays else f"FL=rtp:{speaker}@0")

        for codec in ("pcm", "opus"):
            print(f"===== It plays {codec}")
            app("sinks", "codec", f"rtp:{speaker}", codec)
            app("transport", "load-file", str(music))
            app("transport", "play")
            # The change, and the start, aren't what is looked at.
            time.sleep(3)
            first = len(board.lines)
            board.wait_for("packets,", 15, first)
            first = len(board.lines)
            line = board.wait_for(r"playing, timing.*", 15, first)[0]
            app("transport", "stop")
            timing, peak = float(re.search(r"timing ([+-][\d.]+) ms", line)[1]), int(re.search(r"peak (\d+)", line)[1])
            assert abs(timing) < 1, line
            assert 4_000 < peak < 16_000, line
            lost = int(re.search(r"(\d+) frames lost", line)[1])
            print(f"{codec}: {timing:+.2f} ms from when it was due, loudest sample {peak}, {lost} frames lost")
        print("===== Passed")
    finally:
        for program in running:
            program.process.kill()
            program.process.wait()
        shutil.rmtree(work)


if __name__ == "__main__":
    main()
