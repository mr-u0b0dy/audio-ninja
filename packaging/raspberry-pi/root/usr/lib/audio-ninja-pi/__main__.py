# SPDX-License-Identifier: Apache-2.0
"""Sets up a Raspberry Pi that has Audio Ninja on it from audio-ninja.toml on its memory card.

  apply    once at each start, before the network: do what the file says
  run      then: join the network or open the setup Wi-Fi, and say how it goes
  output   choose the sound card, each time the speaker starts
"""

import functools
import json
import subprocess
import sys
import threading
import time
from pathlib import Path

import page
import settings
from system import SETUP_ADDRESS, Pi, overwrite, run, write

RUN = Path("/run/audio-ninja-pi")
# How long to try the Wi-Fi of the file before asking for another, and how long to ask.
TRY_WIFI, KEEP_SETUP = 75, 30 * 60


def apply(pi: Pi) -> None:
    if pi.locked():
        if not pi.locked_as_is():
            print("audio-ninja.toml has changed: restarting to save that", flush=True)
            pi.unlock()
            pi.restart()
        return
    problems = []
    restart = False
    text = pi.text()
    try:
        wanted = settings.read(text, pi.variant, set(pi.countries()))
        restart = pi.apply(wanted)
        problems = wanted.problems
        if wanted.wifi_password and pi.saved_wifi() == wanted.wifi_name:
            overwrite(pi.file, settings.without_password(text))
    except ValueError as error:
        problems = [str(error)]
    pi.setup_password()
    if pi.variant == settings.DAEMON:
        pi.code()
    for problem in problems:
        print(problem, flush=True)
    write(RUN / "problems.json", json.dumps(problems))
    if restart:
        print("restarting for the sound board", flush=True)
        pi.restart()


class Setup:
    """The setup Wi-Fi and its page, while they are open."""

    def __init__(self, pi: Pi, device: str, problems: list[str]):
        self.pi = pi
        self.until = time.monotonic() + KEEP_SETUP
        networks = pi.networks()
        pi.open_setup_wifi(device)
        countries = sorted(((code, name) for code, name in pi.countries().items()), key=lambda c: c[1])
        try:
            wanted = settings.read(pi.text(), pi.variant, {c for c, _ in countries})
            given = {k: getattr(wanted, k) or "" for k in ("wifi_name", "country", "name", "dac")}
        except ValueError:
            given = {}
        about = page.Setup(pi.variant, networks, countries, given, problems, self.save)
        self.server = page.serve((SETUP_ADDRESS, 80), about)
        threading.Thread(target=self.server.serve_forever, daemon=True).start()

    def save(self, given: dict[str, str]) -> tuple[list[str], str]:
        problems, note = self.pi.save_page(given)
        if not problems:
            # The answer still has to reach the phone, and the code has to be copied.
            wait = 5 if self.pi.variant == settings.SPEAKER else 45
            threading.Thread(target=self.pi.restart, args=(wait,)).start()
        return problems, note

    def close(self) -> None:
        self.server.shutdown()
        self.server.server_close()
        self.pi.close_setup_wifi()


@functools.lru_cache(maxsize=2)
def qr(text: str) -> str:
    return subprocess.run(
        ["qrencode", "-t", "UTF8", "-m", "1", text], capture_output=True, text=True, check=False
    ).stdout


def watch(pi: Pi) -> None:
    try:
        problems = json.loads((RUN / "problems.json").read_text())
    except (OSError, ValueError):
        problems = []
    try:
        wanted = settings.read(pi.text(), pi.variant, set(pi.countries()))
    except ValueError:
        wanted = settings.Settings()
    online = pi.state / "online"
    began = time.monotonic()
    setup: Setup | None = None
    asked = False
    while True:
        addresses = pi.addresses()
        if addresses:
            if setup:
                setup.close()
                setup = None
            if not online.exists():
                write(online, "")
            if wanted.read_only and not pi.locked():
                pi.lock()
                print("it works: restarting with the card read-only", flush=True)
                pi.restart(3)
                return
        elif setup and time.monotonic() > setup.until:
            setup.close()
            setup = None
        elif not setup and not asked and not online.exists():
            wait = TRY_WIFI if pi.saved_wifi() else 20
            device = pi.wifi_device()
            if device and time.monotonic() - began > wait:
                asked = True
                failed = [f"It couldn't join “{pi.saved_wifi()}”. Is the password right?"] if pi.saved_wifi() else []
                try:
                    pi.wifi_on()
                    run("nmcli", "radio", "wifi", "on")
                    setup = Setup(pi, device, problems + failed)
                except (OSError, RuntimeError) as error:
                    problems.append(f"The setup Wi-Fi can't be opened: {error}")
                    pi.close_setup_wifi()
        show(pi, wanted, problems, addresses, setup, asked)
        time.sleep(3)


def show(pi: Pi, wanted, problems, addresses, setup, asked) -> None:
    """The same words on a screen, if there is one, and in a file on the card."""
    lines = ["Audio Ninja " + ("speaker" if pi.variant == settings.SPEAKER else "daemon"), ""]
    secret = []
    picture = ""
    if addresses:
        lines.append(f"On your network at {', '.join(addresses)}")
        if pi.variant == settings.SPEAKER:
            lines.append(f"Sound card: {pi.output() or 'none found'}")
        else:
            lines.append(f"Open http://{addresses[0]}:8080 on a phone or computer.")
            secret = [f"Code: {pi.code()}"]
            at = "&".join(f"at={a}:8080" for a in addresses[:4])
            picture = qr(f"audio-ninja://pair?{at}&code={pi.code()}")
    elif setup:
        name, password = pi.setup_name(), pi.setup_password()
        lines += ["Not on a network yet. To set it up, join this Wi-Fi with a phone:", ""]
        lines += [f"  Wi-Fi:    {name}", f"  Password: {password}", f"  Then open http://{SETUP_ADDRESS}"]
        picture = qr(f"WIFI:T:WPA;S:{name};P:{password};;")
    elif asked and not (pi.state / "online").exists():
        lines.append("Not on a network. Unplug it and plug it in again to open the setup Wi-Fi.")
    else:
        lines.append("Looking for the network ...")
    lines += [""] + [f"! {p}" for p in problems] if problems else []

    screen = "\n".join([*lines, "", *secret, picture])
    if screen != show.screen:
        show.screen = screen
        try:
            with open("/dev/tty1", "w") as tty:
                tty.write("\033[2J\033[H" + screen.replace("\n", "\r\n") + "\r\n")
        except OSError:
            pass
    if wanted.show_code:
        lines += secret
    # On the card only what stays true, as it is written each time that changes.
    if addresses or setup or problems:
        text = "\r\n".join([*lines, "", "Written by the Raspberry Pi. Change audio-ninja.toml, not this file.", ""])
        try:
            write(pi.status_file, text)
        except OSError as error:
            print(error, flush=True)


show.screen = None


def output(pi: Pi) -> None:
    card = pi.output()
    chosen = f"--output cpal:sysdefault:CARD={card}" if card else ""
    write(RUN / "output.env", f'SPEAKER_OUTPUT="{chosen}"\n')


if __name__ == "__main__":
    {"apply": apply, "run": watch, "output": output}[sys.argv[1]](Pi())
