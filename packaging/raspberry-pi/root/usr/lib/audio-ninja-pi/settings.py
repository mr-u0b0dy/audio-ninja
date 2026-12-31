# SPDX-License-Identifier: Apache-2.0
"""audio-ninja.toml, the file on the memory card that people edit: read it, check it, change it.

Nothing here touches the system.
"""

import base64
import json
import re
import tomllib
from dataclasses import dataclass, field

# What people call their board, and what Raspberry Pi's kernel calls it. The names on the right
# are files in /boot/firmware/overlays, which build.sh checks.
DACS = {
    "allo-boss": "allo-boss-dac-pcm512x-audio",
    "allo-boss2": "allo-boss2-dac-audio",
    "allo-digione": "allo-digione",
    "allo-katana": "allo-katana-dac-audio",
    "allo-piano": "allo-piano-dac-pcm512x-audio",
    "allo-piano-plus": "allo-piano-dac-plus-pcm512x-audio",
    "hifiberry-amp": "hifiberry-amp",
    "hifiberry-amp2": "hifiberry-dacplus-std",
    "hifiberry-amp3": "hifiberry-amp3",
    "hifiberry-amp4": "hifiberry-dacplus-std",
    "hifiberry-amp4-pro": "hifiberry-amp4pro",
    "hifiberry-amp100": "hifiberry-amp100",
    "hifiberry-dac": "hifiberry-dac",
    "hifiberry-dac-plus": "hifiberry-dacplus-std",
    "hifiberry-dac-plus-pro": "hifiberry-dacplus-pro",
    "hifiberry-dac-plus-adc": "hifiberry-dacplusadc",
    "hifiberry-dac-plus-adc-pro": "hifiberry-dacplusadcpro",
    "hifiberry-dac2-hd": "hifiberry-dacplushd",
    "hifiberry-dac2-pro": "hifiberry-dacplus-pro",
    "hifiberry-dac8x": "hifiberry-dac8x",
    "hifiberry-digi": "hifiberry-digi",
    "hifiberry-digi-pro": "hifiberry-digi-pro",
    "iqaudio-codec-zero": "iqaudio-codec",
    "iqaudio-dac-plus": "iqaudio-dacplus",
    "iqaudio-dac-pro": "iqaudio-dacplus",
    "iqaudio-digiamp-plus": "iqaudio-dacplus,unmute_amp",
    "justboom-dac": "justboom-dac",
    "justboom-digi": "justboom-digi",
    "raspberry-pi-codec-zero": "rpi-codeczero",
    "raspberry-pi-dac-plus": "rpi-dacplus",
    "raspberry-pi-dac-pro": "rpi-dacpro",
    "raspberry-pi-digiamp-plus": "rpi-digiampplus",
    "i2s": "i2s-dac",
    "max98357a": "max98357a",
}

SPEAKER, DAEMON = "speaker", "daemon"
COMMON = {"wifi_name", "wifi_password", "country", "dac", "id", "ssh_key"}
KEYS = {
    SPEAKER: COMMON | {"name", "daemon", "read_only"},
    DAEMON: COMMON | {"show_code"},
}
SWITCHES = {"read_only", "show_code"}
SSH_KEY = re.compile(r"(ssh-ed25519|ssh-rsa|ecdsa-sha2-nistp\d+|sk-[a-z0-9-]+@openssh\.com) (\S+)( .*)?")
SAVED = "  # Saved on this device, and taken out of this file."


@dataclass
class Settings:
    """What the file says. None is a setting that is wrong: what was there before stays."""

    wifi_name: str | None = ""
    wifi_password: str | None = ""
    country: str | None = ""
    dac: str | None = ""
    id: str | None = ""
    name: str | None = ""
    daemon: str | None = ""
    ssh_key: list[str] | None = field(default_factory=list)
    read_only: bool | None = False
    show_code: bool | None = False
    problems: list[str] = field(default_factory=list)


def decode(raw: bytes) -> str:
    """Windows Notepad may put a mark in front, or save in its own alphabet."""
    try:
        return raw.decode("utf-8-sig")
    except UnicodeDecodeError:
        return raw.decode("cp1252", errors="replace")


def read(text: str, variant: str, countries: set[str]) -> Settings | None:
    """The settings, or None and the reason if the file can't be read at all."""
    try:
        values = tomllib.loads(text.replace("\r\n", "\n"))
    except tomllib.TOMLDecodeError as error:
        raise ValueError(
            f"audio-ninja.toml can't be read: {error}. Nothing in it was used. "
            "Text that has a \" or a \\ in it goes between two ' in place of two \"."
        ) from None

    out = Settings()

    def wrong(key: str, why: str) -> None:
        setattr(out, key, None)
        out.problems.append(f"{key}: {why}")

    for key, value in values.items():
        if isinstance(value, str) and key != "wifi_password":
            value = value.strip()
        if key not in KEYS[variant]:
            out.problems.append(f"{key}: there is no such setting here")
        elif key in SWITCHES:
            if isinstance(value, bool):
                setattr(out, key, value)
            else:
                wrong(key, "write true or false, without quotes")
        elif key == "ssh_key" and isinstance(value, list) and all(isinstance(v, str) for v in value):
            out.ssh_key = [v.strip() for v in value if v.strip()]
        elif not isinstance(value, str):
            wrong(key, "put it in quotes")
        elif any(ord(c) < 32 or ord(c) == 127 for c in value):
            wrong(key, "has a character in it that can't be used")
        elif key == "ssh_key":
            out.ssh_key = [value] if value else []
        else:
            setattr(out, key, value)

    if out.country:
        out.country = out.country.upper()
        if out.country not in countries:
            wrong("country", "write its two letters, such as IN, DE or US")
    if out.wifi_name:
        if len(out.wifi_name.encode()) > 32:
            wrong("wifi_name", "is longer than a Wi-Fi network's name can be")
        elif not out.country:
            wrong("wifi_name", "also needs the country, because Wi-Fi rules differ")
    if out.wifi_password and not good_password(out.wifi_password):
        wrong("wifi_password", "a Wi-Fi password has 8 to 63 characters")
    if out.dac:
        out.dac = out.dac.lower()
        if out.dac not in DACS:
            wrong("dac", f"“{out.dac}” isn't in the list in this file")
    if out.id and not re.fullmatch(r"[A-Za-z0-9]([A-Za-z0-9-]{0,30}[A-Za-z0-9])?", out.id):
        wrong("id", "use up to 32 letters and digits, with a - in between")
    if out.name and len(out.name) > 64:
        wrong("name", "is longer than 64 characters")
    if out.daemon and not re.fullmatch(r"[A-Za-z0-9.:\[\]-]+", out.daemon):
        wrong("daemon", "write an address, such as 192.168.1.20")
    for key in out.ssh_key or []:
        if not good_ssh_key(key):
            wrong("ssh_key", "isn't the public key of SSH: it starts with ssh-ed25519 or ssh-rsa")
            break
    return out


def good_password(password: str) -> bool:
    try:
        size = len(password.encode("ascii"))
    except UnicodeEncodeError:
        return False
    return 8 <= size <= 63 or re.fullmatch(r"[0-9A-Fa-f]{64}", password) is not None


def good_ssh_key(key: str) -> bool:
    match = SSH_KEY.fullmatch(key)
    if not match:
        return False
    try:
        blob = base64.b64decode(match[2], validate=True)
    except ValueError:
        return False
    # The key repeats its kind inside.
    return blob[4 : 4 + int.from_bytes(blob[:4])] == match[1].encode()


def _line(key: str) -> re.Pattern[str]:
    return re.compile(rf"^[ \t]*{key}[ \t]*=[^\r\n]*", re.MULTILINE)


def change(text: str, key: str, value: str) -> str:
    """The file with one setting changed, and everything else as it was."""
    # JSON's strings are strings in TOML too.
    line = f"{key} = {json.dumps(value, ensure_ascii=False)}"
    changed, count = _line(key).subn(lambda _: line, text, count=1)
    return changed if count else f"{line}\n{text}"


def without_password(text: str) -> str:
    """The file without the Wi-Fi password, however it was written."""
    line = f'wifi_password = ""{SAVED}'
    rest = _line("wifi_password").sub(lambda _: line, text)
    # A string in three quotes goes on in the next line: too odd to repair.
    values = tomllib.loads(rest.replace("\r\n", "\n"))
    if values.get("wifi_password"):
        raise ValueError("the password can't be taken out")
    return rest
