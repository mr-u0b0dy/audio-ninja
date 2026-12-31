# SPDX-License-Identifier: Apache-2.0
"""The part of emulate.py that runs on the emulated Pi, as root."""

import json
import re
import subprocess
import sys
import time
import traceback
import urllib.parse
from pathlib import Path

variant, step = sys.argv[1:3]
ROOT = Path(sys.argv[3] if step == "prepare" else "/")
HERE = ROOT / "opt/audio-ninja-test"
BOOT = ROOT / "boot/firmware"
FILE, STATUS = BOOT / "audio-ninja.toml", BOOT / "audio-ninja-status.txt"
# With what can go wrong in names and passwords.
HOME, SECRET = "Mum's; Wi-Fi", 'back\\slash "quote" 9'
NAME = 'Mum\'s "room", $5 left'


def sh(*command: str, check: bool = True, **more) -> str:
    done = subprocess.run(command, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, **more)
    if check and done.returncode:
        raise AssertionError(f"{' '.join(command)}: {done.stdout}")
    return done.stdout.strip()


def air(*command: str, **more) -> str:
    """Runs a command on the other side of the radio."""
    return sh("ip", "netns", "exec", "air", *command, **more)


def until(what: str, test, seconds: int = 240):
    end = time.monotonic() + seconds
    while True:
        try:
            if found := test():
                print(f"-- {what}, {Path('/proc/uptime').read_text().split('.')[0]} s after the start", flush=True)
                return found
        except (AssertionError, OSError, ValueError) as error:
            last = error
        else:
            last = None
        if time.monotonic() > end:
            raise AssertionError(f"not within {seconds} s: {what} ({last})")
        time.sleep(1)


def curl(*args: str) -> str:
    return air("curl", "-sS", "--max-time", "20", *args)


def stage() -> int:
    return int((HERE / "stage").read_text())


def set_values(**values) -> None:
    text = FILE.read_text()
    for key, value in values.items():
        text, count = re.subn(rf"^{key} = .*$", lambda _: f"{key} = {json.dumps(value)}", text, flags=re.MULTILINE)
        assert count == 1, key
    FILE.write_text(text)


def prepare() -> None:
    (HERE / "stage").write_text("1")
    if variant == "speaker":
        set_values(id="left", dac="hifiberry-dac-plus")
    else:
        sh("ssh-keygen", "-q", "-t", "ed25519", "-N", "", "-f", str(HERE / "key"))
        set_values(
            wifi_name=HOME, wifi_password=SECRET, country="in", show_code=True, ssh_key=(HERE / "key.pub").read_text()
        )


# The other radio


def split_air() -> None:
    radios = sorted(Path("/sys/class/ieee80211").iterdir())
    assert len(radios) == 2, radios
    sh("ip", "netns", "add", "air")
    sh("iw", "phy", radios[1].name, "set", "netns", "name", "air")
    air("ip", "link", "set", "lo", "up")
    if variant == "daemon" or stage() != 1:
        home_wifi()


def wpa(network: str) -> None:
    conf = Path("/run/air.conf")
    conf.write_text(f"ctrl_interface=/run/air\nnetwork={{\n{network}\n}}\n")
    air("wpa_supplicant", "-B", "-i", "wlan1", "-c", str(conf), "-f", "/run/air.log")


def home_wifi() -> None:
    wpa(
        f"ssid={HOME.encode().hex()}\nmode=2\nfrequency=2437\nkey_mgmt=WPA-PSK\nproto=RSN\npairwise=CCMP\n"
        f"psk={sh('wpa_passphrase', HOME, SECRET).split('psk=')[-1].split()[0]}"
    )
    air("ip", "address", "add", "192.168.77.1/24", "dev", "wlan1")
    air("dnsmasq", "--port=0", "--interface=wlan1", "--bind-interfaces", "--dhcp-range=192.168.77.10,192.168.77.50",
        "--pid-file=/run/air-dnsmasq", "--dhcp-leasefile=/run/air-leases", "--conf-file=/dev/null")  # fmt: skip


def be_a_phone(name: str, password: str) -> None:
    wpa(f'ssid="{name}"\nkey_mgmt=WPA-PSK\npsk="{password}"')
    until("the phone joined the setup Wi-Fi", lambda: "wpa_state=COMPLETED" in air("wpa_cli", "-p", "/run/air", "status"))
    air("dhcpcd", "-4", "--oneshot", "--noarp", "--nohook", "resolv.conf", "wlan1", timeout=90)


# Checks


def common_checks(ports: set[str]) -> None:
    # The emulator has none of the chip that this one asks.
    sh("systemctl", "reset-failed", "rpi-eeprom-update.service", check=False)
    failed = sh("systemctl", "--failed", "--no-legend", "--plain")
    assert not failed, failed
    assert int(sh("df", "--output=size", "-BG", "/").split()[-1].strip("G")) >= 6, "the card isn't used to its end"
    listening = set()
    for line in sh("ss", "-Htuln").splitlines():
        kind, _, _, _, local, *_ = line.split()
        address, port = local.rsplit(":", 1)
        if not address.startswith("127.") and address not in ("[::1]",) and int(port) < 32768:
            listening.add(f"{kind}/{port}")
    print("listening:", *sorted(listening), flush=True)
    # 68 and 546 are the Pi's own questions for an address.
    assert listening - {"udp/68", "udp/546"} == ports, sh("ss", "-tulpn")
    assert Path("/etc/machine-id").read_text().strip(), "no machine id"
    assert sh("passwd", "-S", "pi").split()[1] == "L", "pi has a password"
    assert "without-password" not in sh("sudo", "-l", "-U", "nobody"), "sudo for everybody"


def speaker_joins() -> dict:
    daemon = [str(HERE / "audio-ninja-daemon"), "--output", "null", "--no-config", "--speaker-port", "4850"]
    daemon += ["--timesync-port", "4851", "--no-dlna-search", "--no-cast-search", "--no-update-check"]
    with open("/run/air-daemon.log", "w") as log:
        subprocess.Popen(["ip", "netns", "exec", "air", *daemon], stdout=log, stderr=log)

    def there():
        for sink in json.loads(curl("http://127.0.0.1:8080/api/v1/sinks"))["sinks"]:
            if sink["id"] == "rtp:left":
                return sink
        return None

    return until("the daemon at home found the speaker", there, 400)


def search(partition: str) -> None:
    """In the computer: the partition that every computer can read, with what its file system no longer uses."""
    for words in (SECRET, json.dumps(SECRET)):
        found = subprocess.run(["grep", "-c", "-a", "-F", words, partition], stdout=subprocess.PIPE, text=True).stdout
        assert found.strip() == "0", "the Wi-Fi password can be read on the card's first partition"


def test_speaker() -> None:
    locked = "overlayroot=tmpfs" in Path("/proc/cmdline").read_text()
    if stage() == 1:
        config = (BOOT / "config.txt").read_text()
        assert "\ndtoverlay=hifiberry-dacplus-std\n" in config, config
        assert Path("/etc/hostname").read_text() == "left\n"
        text = until("the card says how to set it up", lambda: "Password:" in STATUS.read_text() and STATUS.read_text(), 400)
        print(text, flush=True)
        name, password = (re.search(rf"{k}: +(.*)", text)[1].strip() for k in ("Wi-Fi", "Password"))
        be_a_phone(name, password)
        found = air("busybox", "nslookup", "connectivitycheck.gstatic.com", "10.42.0.1", check=False)
        assert "10.42.0.1" in found.split("Name:")[-1], found
        known = "connectivitycheck.gstatic.com"
        page = curl("-L", "--resolve", f"{known}:80:10.42.0.1", f"http://{known}/generate_204")
        assert "Set up this speaker" in page and 'value="hifiberry-dac-plus" selected' in page, page
        nonce = re.search(r'name="nonce" value="([^"]+)"', page)[1]
        given = {"nonce": nonce, "wifi_name": HOME, "country": "IN", "name": NAME, "dac": "hifiberry-dac-plus"}
        wrong = curl("-d", urllib.parse.urlencode(given | {"wifi_password": "short"}), "http://10.42.0.1/")
        assert "8 to 63 characters" in wrong, wrong
        (HERE / "stage").write_text("2")
        right = curl("-d", urllib.parse.urlencode(given | {"wifi_password": SECRET}), "http://10.42.0.1/")
        assert "Saved" in right, right
        # Now it restarts by itself.
        time.sleep(600)
        raise AssertionError("it didn't restart after the setup page")

    sink = speaker_joins()
    assert sink["name"] == f"{NAME} (network speaker)", sink
    if not locked:
        assert stage() == 2, stage()
        assert "CARD=Dummy" in Path("/run/audio-ninja-pi/output.env").read_text()
        assert sh("ps", "-o", "user=", "-C", "audio-ninja-spea") != "root"
        assert "On your network at 192.168.77." in until("the card says so too", lambda: "On your" in STATUS.read_text() and STATUS.read_text())
        assert SECRET not in FILE.read_text()
        assert sh("systemctl", "is-active", "ssh", check=False) != "active"
        common_checks({"udp/5353"})
        set_values(read_only=True)
        (HERE / "stage").write_text("3")
        sh("systemctl", "reboot")
        time.sleep(600)
    # The second start with read_only: the first one was only to see that it works.
    assert stage() == 3, stage()
    assert sh("findmnt", "-no", "FSTYPE", "/") == "overlay"
    assert "ro" in sh("findmnt", "-no", "OPTIONS", "/media/root-ro").split(",")
    assert sh("systemctl", "is-active", "apt-daily-upgrade.timer", check=False) != "active"


def test_daemon() -> None:
    text = until("the card has the code", lambda: "Code:" in STATUS.read_text() and STATUS.read_text(), 500)
    print(text, flush=True)
    assert "!" not in text, "problems"
    address, code = re.search(r"http://\S+", text)[0], re.search(r"Code: (\w+)", text)[1]
    api = address + "/api/v1/status"
    until("the app answers at home", lambda: "<title>Audio Ninja" in curl(address), 400)
    assert curl("-o", "/dev/null", "-w", "%{http_code}", api) == "401", "it takes orders without the code"
    assert curl("-o", "/dev/null", "-w", "%{http_code}", "-H", f"Authorization: Bearer {code}", api) == "200"
    sinks = json.loads(curl("-H", f"Authorization: Bearer {code}", address + "/api/v1/sinks"))["sinks"]
    print("outputs:", *(s["id"] for s in sinks), flush=True)
    assert any(s["id"].startswith("cpal:") for s in sinks), "no sound card"
    assert sh("ps", "-o", "user:20=", "-C", "audio-ninja-dae") == "audio-ninja"
    ssh = ["ssh", "-i", str(HERE / "key"), "-o", "StrictHostKeyChecking=no", "-o", "BatchMode=yes"]
    host = address.split("/")[2].split(":")[0]
    until("SSH with the key", lambda: air(*ssh, f"pi@{host}", "sudo", "id", "-u").endswith("0"))
    theirs = air(*ssh, f"pi@{host}", "systemctl --user is-system-running --wait; pgrep -u pi -l 'audio|pipe|wire'", check=False)
    assert "running" in theirs and "pipewire" not in theirs and "audio" not in theirs, theirs
    refused = air(*ssh, "-v", "-o", "PubkeyAuthentication=no", f"pi@{host}", "true", check=False)
    assert "Authentications that can continue: publickey\n" in refused.replace("\r", ""), refused
    assert SECRET not in FILE.read_text()
    common_checks({"udp/5353", "tcp/22", "tcp/8080", "udp/4850", "udp/4851"})


if step == "prepare":
    prepare()
elif step == "search":
    search(sys.argv[3])
else:
    try:
        if step == "air":
            split_air()
        else:
            {"speaker": test_speaker, "daemon": test_daemon}[variant]()
            sh("sync")
            print("AUDIO-NINJA-TEST: passed", flush=True)
    except BaseException:
        traceback.print_exc()
        print(sh("systemd-analyze", "blame", "--no-pager", check=False)[:1500], flush=True)
        print(sh("systemctl", "list-jobs", "--no-pager", check=False), flush=True)
        for unit in ("audio-ninja-pi-apply", "audio-ninja-pi", "audio-ninja-speaker", "NetworkManager", "audio-ninja-test-air"):
            print(sh("journalctl", "-b", "--no-pager", "-o", "short-monotonic", "-n", "40", "-u", unit, check=False), flush=True)
        print(sh("journalctl", "-b", "--no-pager", "-n", "60", "_COMM=audio-ninja-dae", check=False), flush=True)
        print(sh("ip", "address", check=False), flush=True)
        print("AUDIO-NINJA-TEST: failed", flush=True)
