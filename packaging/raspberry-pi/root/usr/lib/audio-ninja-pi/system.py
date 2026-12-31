# SPDX-License-Identifier: Apache-2.0
"""What the settings change on the Pi. Every function leaves alone what is right already."""

import hashlib
import html
import os
import re
import secrets
import socket
import subprocess
import time
from pathlib import Path

import settings
from settings import DAEMON, SPEAKER, Settings

BEGIN, END = "# Audio Ninja: from audio-ninja.toml, which overwrites this part", "# Audio Ninja: end"
# In the overlay, updates would fill the memory and be gone at the next start.
LOCKED = ["overlayroot=tmpfs:recurse=0", "systemd.mask=apt-daily.timer", "systemd.mask=apt-daily-upgrade.timer"]
WIFI, SETUP_WIFI = "audio-ninja-wifi", "audio-ninja-setup"
SETUP_ADDRESS = "10.42.0.1"
CLEAR_LETTERS = "abcdefghjkmnpqrstuvwxyz23456789"


def run(*command: str, check: bool = True, text: str | None = None) -> str:
    done = subprocess.run(
        command, check=False, capture_output=True, text=True, input=text, env=os.environ | {"LC_ALL": "C"}
    )
    if check and done.returncode:
        # Not the command itself: a password may be in it.
        raise RuntimeError(f"{command[0]}: {done.stderr.strip() or done.returncode}")
    return done.stdout


def write(path: Path, text: str, mode: int = 0o644, owner: tuple[int, int] | None = None) -> bool:
    """Writes the file if it has other text in it. A power cut leaves the old or the new one."""
    if path.exists() and path.read_text(errors="replace") == text:
        return False
    path.parent.mkdir(parents=True, exist_ok=True)
    fresh = path.with_name(path.name + ".new")
    fresh.unlink(missing_ok=True)
    with os.fdopen(os.open(fresh, os.O_WRONLY | os.O_CREAT | os.O_EXCL, mode), "w", newline="") as file:
        file.write(text)
        file.flush()
        os.fsync(file.fileno())
    if owner:
        os.chown(fresh, *owner)
    fresh.replace(path)
    folder = os.open(path.parent, os.O_RDONLY)
    os.fsync(folder)
    os.close(folder)
    return True


def overwrite(path: Path, text: str) -> None:
    """Writes over the old text where it stands on the card, so that it can't be read there later."""
    new = text.encode()
    with open(path, "r+b") as file:
        size = os.fstat(file.fileno()).st_size
        file.write(new.ljust(size, b"\n"))
        file.flush()
        os.fsync(file.fileno())
        file.truncate(len(new))
        os.fsync(file.fileno())


class Pi:
    """One Raspberry Pi. `root` is another folder in the tests."""

    def __init__(self, root: Path = Path("/")):
        self.root = root
        self.boot = root / "boot/firmware"
        self.file = self.boot / "audio-ninja.toml"
        self.status_file = self.boot / "audio-ninja-status.txt"
        self.state = root / "var/lib/audio-ninja-pi"
        self.shared = root / "usr/share/audio-ninja-pi"
        self.connections = root / "etc/NetworkManager/system-connections"
        self.variant = (self.shared / "variant").read_text().strip()

    # What it knows

    def countries(self) -> dict[str, str]:
        lines = (self.root / "usr/share/zoneinfo/iso3166.tab").read_text().splitlines()
        return dict(line.split("\t")[:2] for line in lines if line and not line.startswith("#"))

    def short_code(self) -> str:
        """Four letters and digits that stay with this Pi, to tell several apart."""
        for source in ("proc/device-tree/serial-number", "etc/machine-id"):
            try:
                number = (self.root / source).read_text().strip("\0\n ")
            except OSError:
                continue
            if number.strip("0"):
                return hashlib.sha256(number.encode()).hexdigest()[:4]
        return "0000"

    def default_id(self) -> str:
        return "audio-ninja" if self.variant == DAEMON else f"speaker-{self.short_code()}"

    def text(self) -> str:
        if not self.file.exists():
            write(self.file, (self.shared / "audio-ninja.toml").read_text())
        return settings.decode(self.file.read_bytes())

    def setup_password(self) -> str:
        path = self.state / "setup-password"
        if not path.exists():
            parts = ["".join(secrets.choice(CLEAR_LETTERS) for _ in range(4)) for _ in range(3)]
            write(path, "-".join(parts), 0o600)
        return path.read_text()

    def setup_name(self) -> str:
        return f"Audio Ninja setup {self.short_code()}"

    # Settings

    def apply(self, wanted: Settings) -> bool:
        """Does what the file says. Gives back whether that needs a restart."""
        restart = False
        steps = [
            ("id", lambda: self.set_host(wanted.id or self.default_id())),
            ("wifi_name", lambda: self.set_wifi(wanted)),
            ("country", lambda: self.set_country(wanted.country)),
            ("ssh_key", lambda: self.set_ssh(wanted.ssh_key)),
            ("dac", lambda: self.set_dac(wanted.dac)),
        ]
        if self.variant == SPEAKER:
            steps.append(("name", lambda: self.set_speaker(wanted)))
        for key, step in steps:
            if getattr(wanted, key) is None:
                continue
            try:
                restart |= step() is True and key == "dac"
            except (OSError, RuntimeError, ValueError) as error:
                wanted.problems.append(f"{key}: {error}")
        return restart

    def set_host(self, name: str) -> bool:
        changed = write(self.root / "etc/hostname", name + "\n")
        hosts = self.root / "etc/hosts"
        lines = [line for line in hosts.read_text().splitlines() if not line.startswith("127.0.1.1")]
        write(hosts, "\n".join([*lines, f"127.0.1.1\t{name}"]) + "\n")
        if self.root == Path("/") and socket.gethostname() != name:
            socket.sethostname(name)
        return changed

    def saved_wifi(self) -> str | None:
        """The name of the network whose password is saved."""
        try:
            return (self.state / "wifi").read_text()
        except OSError:
            return None

    def set_wifi(self, wanted: Settings) -> bool:
        path = self.connections / f"{WIFI}.nmconnection"
        if not wanted.wifi_name:
            for gone in (path, self.state / "wifi", self.state / "online"):
                gone.unlink(missing_ok=True)
            return False
        if wanted.wifi_password is None:
            return False
        if not wanted.wifi_password:
            if self.saved_wifi() == wanted.wifi_name and path.exists():
                return False
            raise ValueError(f"the password of “{wanted.wifi_name}” is missing: write it as wifi_password")
        # Without power saving, which adds pauses of 100 ms and more to the sound.
        profile = run(
            "nmcli", "--offline", "connection", "add", "type", "wifi", "con-name", WIFI, "ssid", wanted.wifi_name,
            "connection.autoconnect-retries", "0", "802-11-wireless.powersave", "2",
            "wifi-sec.key-mgmt", "wpa-psk", "wifi-sec.wps-method", "disabled", "wifi-sec.psk", wanted.wifi_password,
        )  # fmt: skip
        write(path, profile, 0o600)
        write(self.state / "wifi", wanted.wifi_name)
        (self.state / "online").unlink(missing_ok=True)
        return True

    def set_country(self, country: str) -> bool:
        if not country:
            return False
        self.change_kernel_options([f"cfg80211.ieee80211_regdom={country}"], ["cfg80211.ieee80211_regdom="])
        if self.root == Path("/"):
            run("iw", "reg", "set", country, check=False)
            # Raspberry Pi OS keeps Wi-Fi off until somebody has chosen the country.
            self.wifi_on()
        return True

    def wifi_on(self) -> None:
        run("rfkill", "unblock", "wifi", check=False)
        write(self.root / "var/lib/NetworkManager/NetworkManager.state", "[main]\nWirelessEnabled=true\n", 0o600)

    def set_ssh(self, keys: list[str]) -> bool:
        home = self.root / "home/pi"
        owner = home.stat()
        folder = home / ".ssh"
        if keys:
            folder.mkdir(mode=0o700, exist_ok=True)
            os.chown(folder, owner.st_uid, owner.st_gid)
            write(folder / "authorized_keys", "\n".join(keys) + "\n", 0o600, (owner.st_uid, owner.st_gid))
        else:
            (folder / "authorized_keys").unlink(missing_ok=True)
        if self.root == Path("/"):
            enabled = run("systemctl", "is-enabled", "ssh.service", check=False).strip() == "enabled"
            if keys:
                # The Pi's own keys, which no two may share. Leaves alone what is there.
                run("ssh-keygen", "-A")
            if bool(keys) != enabled:
                run("systemctl", "enable" if keys else "disable", "--now", "--no-block", "ssh.service")
        return True

    def set_dac(self, dac: str) -> bool:
        """The kernel learns about a board from the Pi's firmware, when it starts."""
        path = self.boot / "config.txt"
        old = path.read_text()
        text = re.sub(rf"\n?{re.escape(BEGIN)}.*?{re.escape(END)}\n", "", old, flags=re.DOTALL)
        text = re.sub(r"^(dtoverlay=vc4-kms-v3d),noaudio$", r"\1", text, flags=re.MULTILINE)
        if dac:
            # With the Pi's own outputs off, the board is the only one.
            text = re.sub(r"^(dtoverlay=vc4-kms-v3d)$", r"\1,noaudio", text, flags=re.MULTILINE)
            text += f"\n{BEGIN}\n[all]\ndtparam=audio=off\ndtoverlay={settings.DACS[dac]}\n{END}\n"
        return write(path, text)

    def set_speaker(self, wanted: Settings) -> bool:
        name = wanted.id or self.default_id()
        values = {
            "SPEAKER_ID": name,
            "SPEAKER_NAME": wanted.name or name,
            "SPEAKER_DAEMON": f"--server {wanted.daemon}" if wanted.daemon else "",
        }
        # systemd reads these with the rules of a shell's double quotes.
        quoted = {key: re.sub(r'([\\"$`])', r"\\\1", value) for key, value in values.items()}
        return write(self.root / "etc/audio-ninja-pi/speaker.env", "".join(f'{k}="{v}"\n' for k, v in quoted.items()))

    # The kernel's options, on one line in cmdline.txt

    def kernel_options(self) -> list[str]:
        return (self.boot / "cmdline.txt").read_text().split()

    def change_kernel_options(self, add: list[str], remove: list[str]) -> bool:
        rest = [option for option in self.kernel_options() if not option.startswith(tuple(remove))]
        return write(self.boot / "cmdline.txt", " ".join([*rest, *add]) + "\n")

    # Read-only: the card is only read, and changes stay in memory until the power goes

    def locked(self) -> bool:
        return LOCKED[0] in (self.root / "proc/cmdline").read_text().split()

    def digest(self) -> str:
        return hashlib.sha256(self.file.read_bytes() if self.file.exists() else b"").hexdigest()

    def locked_as_is(self) -> bool:
        try:
            return (self.state / "locked").read_text() == self.digest()
        except OSError:
            return False

    def lock(self) -> None:
        write(self.state / "locked", self.digest())
        self.change_kernel_options(LOCKED, LOCKED)

    def unlock(self) -> None:
        self.change_kernel_options([], LOCKED)

    # The sound card for the speaker

    def output(self) -> str | None:
        """A board or a USB sound card first, then the Pi's own socket, then HDMI."""
        try:
            listed = (self.root / "proc/asound/cards").read_text()
        except OSError:
            return None
        found = []
        for number, card, driver in re.findall(r"^ *(\d+) \[(\S+) *\]: (\S+)", listed, re.MULTILINE):
            if any((self.root / f"proc/asound/card{number}").glob("pcm*p")):
                rank = 1 if driver.startswith("bcm2835") else 2 if driver.startswith("vc4") else 0
                found.append((rank, int(number), card))
        return min(found)[2] if found else None

    # The code for phones and browsers, which the daemon asks everybody for

    def code(self) -> str:
        path = self.root / "home/audio-ninja/.config/audio-ninja/api-token"
        if not path.exists():
            home = (self.root / "home/audio-ninja").stat()
            for folder in (path.parent.parent, path.parent):
                folder.mkdir(mode=0o700, exist_ok=True)
                os.chown(folder, home.st_uid, home.st_gid)
            write(path, secrets.token_hex(32), 0o600, (home.st_uid, home.st_gid))
        return path.read_text().strip()

    # The network

    def devices(self) -> list[tuple[str, str, str, str]]:
        """Name, type, state and connection of each."""
        listed = run("nmcli", "-t", "-f", "DEVICE,TYPE,STATE,CONNECTION", "device", check=False)
        rows = [re.split(r"(?<!\\):", line, maxsplit=3) for line in listed.splitlines()]
        return [tuple(row) for row in rows if len(row) == 4]

    def addresses(self) -> list[str]:
        """Where other devices reach this one. Empty without a network."""
        out = []
        for device, kind, state, connection in self.devices():
            if kind in ("ethernet", "wifi") and state == "connected" and connection != SETUP_WIFI:
                shown = run("nmcli", "-g", "IP4.ADDRESS", "device", "show", device, check=False)
                out += [part.split("/")[0].strip() for part in re.split(r"[|\n]", shown) if part.strip()]
        return out

    def wifi_device(self) -> str | None:
        return next((d for d, kind, *_ in self.devices() if kind == "wifi"), None)

    def networks(self) -> list[str]:
        """Names of the networks in reach, the strongest first."""
        listed = run("nmcli", "-t", "-e", "no", "-f", "SSID", "device", "wifi", "list", "--rescan", "yes", check=False)
        return list(dict.fromkeys(name for name in listed.splitlines() if name))[:40]

    def open_setup_wifi(self, device: str) -> None:
        run("nmcli", "connection", "delete", SETUP_WIFI, check=False)
        # Not saved: a restart closes it. Channel 6 is allowed in every country.
        run(
            "nmcli", "connection", "add", "save", "no", "type", "wifi", "ifname", device, "con-name", SETUP_WIFI,
            "autoconnect", "no", "ssid", self.setup_name(), "802-11-wireless.mode", "ap",
            "802-11-wireless.band", "bg", "802-11-wireless.channel", "6",
            "wifi-sec.key-mgmt", "wpa-psk", "wifi-sec.proto", "rsn", "wifi-sec.pairwise", "ccmp", "wifi-sec.group", "ccmp",
            "wifi-sec.wps-method", "disabled", "wifi-sec.psk", self.setup_password(),
            "ipv4.method", "shared", "ipv4.addresses", f"{SETUP_ADDRESS}/24", "ipv6.method", "disabled",
        )  # fmt: skip
        run("nmcli", "--wait", "30", "connection", "up", SETUP_WIFI)

    def close_setup_wifi(self) -> None:
        run("nmcli", "connection", "delete", SETUP_WIFI, check=False)

    # What the setup page saves

    def save_page(self, given: dict[str, str]) -> tuple[list[str], str]:
        """The page's answers go the same way as the file's, so the same rules hold for both."""
        keys = ["wifi_name", "wifi_password", "country", "dac"] + (["name"] if self.variant == SPEAKER else [])
        text = self.text()
        try:
            settings.read(text, self.variant, set(self.countries()))
        except ValueError:
            # Broken beyond reading, so begin again.
            text = (self.shared / "audio-ninja.toml").read_text()
        for key in keys:
            text = settings.change(text, key, given.get(key, ""))
        wanted = settings.read(text, self.variant, set(self.countries()))
        problems = list(wanted.problems)
        if not wanted.wifi_name and wanted.wifi_name is not None:
            problems.append("The name of your Wi-Fi is missing.")
        if not wanted.wifi_password and wanted.wifi_password is not None:
            problems.append("The password of your Wi-Fi is missing.")
        # What was wrong in the file before doesn't stop the page.
        problems = [p for p in problems if p.split(":")[0] in keys or ":" not in p]
        if problems:
            return problems, ""
        try:
            self.set_wifi(wanted)
            write(self.file, settings.without_password(text))
        except (OSError, RuntimeError, ValueError) as error:
            return [str(error)], ""
        if self.variant == SPEAKER:
            return [], "<p>Then find it in the app under <b>Room</b>.</p>"
        address = f"http://{wanted.id or self.default_id()}.local:8080"
        return [], (
            f"<p>In a minute, open <code>{html.escape(address)}</code> on a phone or computer in your Wi-Fi. "
            f"It asks for this code, so copy it now:</p><p><code>{self.code()}</code></p>"
        )

    def restart(self, wait: float = 0) -> None:
        time.sleep(wait)
        os.sync()
        run("systemctl", "reboot")
