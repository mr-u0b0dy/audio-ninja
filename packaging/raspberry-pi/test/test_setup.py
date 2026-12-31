# SPDX-License-Identifier: Apache-2.0
"""The program on the image, without a Raspberry Pi: python3 -m unittest discover -s packaging/raspberry-pi/test"""

import base64
import http.client
import shutil
import sys
import tempfile
import threading
import tomllib
import unittest
import urllib.parse
from pathlib import Path
from unittest import mock

HERE = Path(__file__).resolve().parent.parent
sys.dont_write_bytecode = True
sys.path.insert(0, str(HERE / "root/usr/lib/audio-ninja-pi"))

import page  # noqa: E402
import settings  # noqa: E402
import system  # noqa: E402
from settings import DAEMON, SPEAKER  # noqa: E402

COUNTRIES = {"IN", "DE"}
KEY = "ssh-ed25519 " + base64.b64encode(b"\0\0\0\x0bssh-ed25519" + b"\0\0\0\x20" + bytes(32)).decode()
CONFIG = "dtparam=audio=on\ndtoverlay=vc4-kms-v3d\n\n[cm5]\ndtoverlay=dwc2,dr_mode=host\n\n[all]\n"


def template(variant: str) -> str:
    return (HERE / variant / "usr/share/audio-ninja-pi/audio-ninja.toml").read_text()


def read(text: str, variant: str = SPEAKER) -> settings.Settings:
    return settings.read(text, variant, COUNTRIES)


class TheFile(unittest.TestCase):
    def test_as_it_comes_nothing_is_set_or_wrong(self):
        for variant in (SPEAKER, DAEMON):
            text = template(variant)
            self.assertEqual(set(tomllib.loads(text)), settings.KEYS[variant])
            self.assertEqual(read(text, variant).problems, [])
        self.assertEqual(read(template(DAEMON), DAEMON).id, "audio-ninja")

    def test_it_lists_every_board(self):
        for variant in (SPEAKER, DAEMON):
            listed = "".join(line[4:] + " " for line in template(variant).splitlines() if line.startswith("#   "))
            self.assertEqual({d.strip() for d in listed.split(",")}, set(settings.DACS))

    def test_from_windows(self):
        raw = "\ufeffname = \"Küche\"\r\ncountry = \"in\"\r\n".encode()
        self.assertEqual(read(settings.decode(raw)).name, "Küche")
        self.assertEqual(read(settings.decode(raw)).country, "IN")
        self.assertEqual(settings.decode('name = "Küche"'.encode("cp1252")), 'name = "Küche"')

    def test_one_wrong_setting_leaves_the_others(self):
        s = read('wifi_name = "Home"\nwifi_password = "long enough"\ncountry = "IN"\ndac = "hifi"\nnmae = "x"\nread_only = "yes"')
        self.assertEqual((s.wifi_name, s.dac, s.read_only), ("Home", None, None))
        self.assertEqual([p.split(":")[0] for p in s.problems], ["nmae", "read_only", "dac"])

    def test_what_is_wrong(self):
        for text in (
            'wifi_name = "Home"',
            'country = "XX"',
            f'country = "IN"\nwifi_name = "{"x" * 33}"',
            'wifi_password = "short"',
            'wifi_password = "pässword"',
            'id = "has space"',
            'id = "-x"',
            "name = 5",
            'name = "a\\nb"',
            'daemon = "1.2.3.4 --mode x"',
            'ssh_key = "hello"',
            'ssh_key = "ssh-rsa ' + KEY.split()[1] + '"',
            f'ssh_key = "{KEY}\\nmore"',
            f'ssh_key = ["{KEY}", "no-pty {KEY}"]',
        ):
            self.assertEqual(len(read(text).problems), 1, text)
        with self.assertRaisesRegex(ValueError, "line 2"):
            read('name = "a"\nid = "b"c"\n')
        self.assertEqual(read('read_only = true', DAEMON).problems, ["read_only: there is no such setting here"])

    def test_ssh_keys(self):
        self.assertEqual(read(f'ssh_key = " {KEY} me@laptop "').ssh_key, [f"{KEY} me@laptop"])
        self.assertEqual(read(f'ssh_key = ["{KEY}", ""]').ssh_key, [KEY])

    def test_changing_keeps_the_rest(self):
        text = settings.change(template(SPEAKER), "name", 'Mum\'s "room" \\ ü')
        self.assertEqual(read(text).name, 'Mum\'s "room" \\ ü')
        self.assertEqual(len(text.splitlines()), len(template(SPEAKER).splitlines()))
        self.assertEqual(settings.change("id = 'a'\n", "name", "b"), "name = \"b\"\nid = 'a'\n")

    def test_the_password_goes(self):
        for written in ('"secret word"', "'secret word'", '"secret word" # mine', '"\\u0073ecret word"'):
            text = settings.without_password(f'wifi_name = "a"\r\nwifi_password = {written}\r\n')
            self.assertNotIn("ecret", text)
            self.assertEqual(text.count("\r\n"), 2)
            self.assertEqual(read(text).wifi_password, "")
        with self.assertRaises(ValueError):
            settings.without_password('wifi_password = """\nsecret word"""\n')

    def test_the_old_text_is_overwritten_in_place(self):
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder, "f")
            path.write_text("secret" * 9)
            number = path.stat().st_ino
            system.overwrite(path, "short\n")
            self.assertEqual((path.read_text(), path.stat().st_ino), ("short\n", number))
            system.overwrite(path, "longer than that\n")
            self.assertEqual(path.read_text(), "longer than that\n")


class OnAPi(unittest.TestCase):
    variant = SPEAKER

    def setUp(self):
        self.root = Path(tempfile.mkdtemp())
        self.addCleanup(shutil.rmtree, self.root)
        for path, text in {
            "boot/firmware/config.txt": CONFIG,
            "boot/firmware/cmdline.txt": "console=tty1 root=PARTUUID=1-02 rootwait\n",
            "proc/cmdline": "console=tty1",
            "proc/device-tree/serial-number": "10000000abcdef01\0",
            "etc/hosts": "127.0.0.1\tlocalhost\n127.0.1.1\traspberrypi\n",
            "usr/share/zoneinfo/iso3166.tab": "# comment\nDE\tGermany\nIN\tIndia\n",
            "usr/share/audio-ninja-pi/variant": self.variant + "\n",
            "usr/share/audio-ninja-pi/audio-ninja.toml": template(self.variant),
            "home/pi/x": "",
            "home/audio-ninja/x": "",
        }.items():
            (self.root / path).parent.mkdir(parents=True, exist_ok=True)
            (self.root / path).write_text(text)
        self.pi = system.Pi(self.root)
        self.nmcli = self.enterContext(mock.patch.object(system, "run", side_effect=lambda *c, **_: "\n".join(c)))

    def apply(self, text: str) -> tuple[bool, list[str]]:
        wanted = read(text, self.variant)
        return self.pi.apply(wanted), wanted.problems

    def get(self, path: str) -> str:
        return (self.root / path).read_text()

    def test_a_board_needs_one_restart_and_can_go_again(self):
        self.assertEqual(self.apply('dac = "iqaudio-digiamp-plus"'), (True, []))
        config = self.get("boot/firmware/config.txt")
        self.assertIn("dtoverlay=vc4-kms-v3d,noaudio\n", config)
        self.assertRegex(config, r"\[all\]\ndtparam=audio=off\ndtoverlay=iqaudio-dacplus,unmute_amp\n")
        self.assertEqual(self.apply('dac = "iqaudio-digiamp-plus"'), (False, []))
        self.assertEqual(self.apply('dac = "i2s"'), (True, []))
        self.assertEqual(self.get("boot/firmware/config.txt").count("dtoverlay=i2s-dac"), 1)
        self.assertEqual(self.apply(""), (True, []))
        self.assertEqual(self.get("boot/firmware/config.txt"), CONFIG)

    def test_a_wrong_board_leaves_the_one_before(self):
        self.apply('dac = "i2s"')
        self.assertFalse(self.apply('dac = "i2ss"')[0])
        self.assertIn("i2s-dac", self.get("boot/firmware/config.txt"))

    def test_the_wifi_is_saved_once_and_stays_without_the_password(self):
        wifi = 'wifi_name = "Home"\ncountry = "IN"\n'
        path = "etc/NetworkManager/system-connections/audio-ninja-wifi.nmconnection"
        self.assertRegex(self.apply(wifi)[1][0], "password of “Home” is missing")
        self.assertEqual(self.apply(wifi + 'wifi_password = "secret word"')[1], [])
        self.assertIn("secret word", self.get(path))
        self.assertEqual((self.root / path).stat().st_mode & 0o777, 0o600)
        self.assertEqual(self.pi.saved_wifi(), "Home")
        self.assertEqual(self.apply(wifi)[1], [])
        self.assertIn("secret word", self.get(path))
        self.assertIn("missing", self.apply(wifi.replace("Home", "Other"))[1][0])
        self.apply("")
        self.assertFalse((self.root / path).exists())
        self.assertIn(" cfg80211.ieee80211_regdom=IN\n", self.get("boot/firmware/cmdline.txt"))
        self.assertEqual(self.get("boot/firmware/cmdline.txt").count("regdom"), 1)

    def test_names(self):
        self.apply("")
        code = self.pi.short_code()
        self.assertRegex(code, "^[0-9a-f]{4}$")
        self.assertEqual(self.get("etc/hostname"), f"speaker-{code}\n")
        self.assertIn(f'SPEAKER_NAME="speaker-{code}"\n', self.get("etc/audio-ninja-pi/speaker.env"))
        self.apply('id = "left"\nname = \'Mum\'\'\ndaemon = "10.0.0.2:4850"'.replace("'Mum''", '"Mum\'s $HOME \\"den\\""'))
        self.assertEqual(self.get("etc/hosts"), "127.0.0.1\tlocalhost\n127.0.1.1\tleft\n")
        self.assertEqual(
            self.get("etc/audio-ninja-pi/speaker.env"),
            'SPEAKER_ID="left"\nSPEAKER_NAME="Mum\'s \\$HOME \\"den\\""\nSPEAKER_DAEMON="--server 10.0.0.2:4850"\n',
        )

    def test_ssh_needs_a_key(self):
        path = self.root / "home/pi/.ssh/authorized_keys"
        self.apply(f'ssh_key = "{KEY}"')
        self.assertEqual((path.read_text(), path.stat().st_mode & 0o777), (KEY + "\n", 0o600))
        self.apply('ssh_key = "nonsense"')
        self.assertTrue(path.exists())
        self.apply("")
        self.assertFalse(path.exists())

    def test_read_only_and_back(self):
        before = self.get("boot/firmware/cmdline.txt")
        self.pi.text()
        self.pi.lock()
        self.assertIn(" overlayroot=tmpfs:recurse=0 ", self.get("boot/firmware/cmdline.txt"))
        self.assertTrue(self.pi.locked_as_is())
        self.assertFalse(self.pi.locked())
        self.pi.file.write_text("name = 'x'")
        self.assertFalse(self.pi.locked_as_is())
        self.pi.unlock()
        self.assertEqual(self.get("boot/firmware/cmdline.txt"), before)

    def test_the_sound_card(self):
        def cards(*listed: str) -> str | None:
            shutil.rmtree(self.root / "proc/asound", ignore_errors=True)
            for number, card in enumerate(listed):
                (self.root / f"proc/asound/card{number}/pcm0p").mkdir(parents=True)
            if listed:
                self.pi.root.joinpath("proc/asound/cards").write_text(
                    "".join(f" {n} [{c.split()[0]:<15}]: {c.split()[1]} - x\n      x at y\n" for n, c in enumerate(listed))
                )
            return self.pi.output()

        self.assertIsNone(cards())
        self.assertEqual(cards("vc4hdmi0 vc4-hdmi", "vc4hdmi1 vc4-hdmi"), "vc4hdmi0")
        self.assertEqual(cards("vc4hdmi vc4-hdmi", "Headphones bcm2835_headpho"), "Headphones")
        self.assertEqual(cards("Headphones bcm2835_headpho", "vc4hdmi vc4-hdmi", "Dongle USB-Audio"), "Dongle")
        shutil.rmtree(self.root / "proc/asound/card2/pcm0p")
        self.assertEqual(self.pi.output(), "Headphones", "a USB microphone isn't a speaker")

    def test_the_setup_password_is_its_own(self):
        password = self.pi.setup_password()
        self.assertRegex(password, "^[a-z2-9]{4}-[a-z2-9]{4}-[a-z2-9]{4}$")
        self.assertEqual(self.pi.setup_password(), password)
        self.assertEqual((self.pi.state / "setup-password").stat().st_mode & 0o777, 0o600)


class ThePage(OnAPi):
    def setUp(self):
        super().setUp()
        about = page.Setup(self.variant, ['Tom & "Ann"'], [("IN", "India")], {}, ["<b>"], self.pi.save_page)
        self.server = page.serve(("127.0.0.1", 0), about)
        self.server.server_close()
        self.server = page.serve(("127.0.0.1", self.server.server_address[1]), about)
        threading.Thread(target=self.server.serve_forever, daemon=True).start()
        self.addCleanup(self.server.server_close)
        self.addCleanup(self.server.shutdown)

    def ask(self, method: str = "GET", path: str = "/", body: str | None = None, **headers):
        c = http.client.HTTPConnection("127.0.0.1", self.server.server_address[1], timeout=5)
        c.request(method, path, body, headers)
        answer = c.getresponse()
        return answer.status, answer.read().decode(), answer.headers

    def send(self, **fields):
        nonce = self.ask()[1].split('name="nonce" value="')[1].split('"')[0]
        return self.ask("POST", "/", urllib.parse.urlencode({"nonce": nonce} | fields))

    def test_it_shows_names_as_they_are(self):
        text = self.ask()[1]
        self.assertIn("Tom &amp; &quot;Ann&quot;", text)
        self.assertIn("&lt;b&gt;", text)

    def test_phones_are_led_to_it(self):
        status, _, headers = self.ask(path="/generate_204", Host="connectivitycheck.gstatic.com")
        self.assertEqual((status, headers["Location"][:17]), (302, "http://127.0.0.1:"))

    def test_only_its_own_form_counts(self):
        body = urllib.parse.urlencode({"nonce": "x", "wifi_name": "a", "wifi_password": "secret word", "country": "IN"})
        self.assertEqual(self.ask("POST", "/", body)[0], 403)
        self.assertEqual(self.ask("POST", "/", "x" * 9000)[0], 413)
        self.assertIsNone(self.pi.saved_wifi())

    def test_mistakes_come_back(self):
        status, text, _ = self.send(wifi_name="Home", wifi_password="short", country="IN")
        self.assertEqual(status, 400)
        self.assertIn('value="Home"', text)
        self.assertNotIn("short", text.split("<form")[1])
        self.assertIsNone(self.pi.saved_wifi())

    def test_it_saves(self):
        self.pi.file.write_text('id = "left"\nwifi_name = "Old"\nshow = 1\n')
        status, text, _ = self.send(wifi_name="Home", wifi_password="secret word", country="IN", dac="i2s", name="Küche")
        self.assertEqual((status, "Saved" in text), (200, True), text)
        self.assertEqual(self.pi.saved_wifi(), "Home")
        self.assertNotIn("secret", self.pi.file.read_text())
        s = read(self.pi.text())
        self.assertEqual((s.id, s.wifi_name, s.country, s.dac), ("left", "Home", "IN", "i2s"))
        # As at the next start.
        self.assertTrue(self.apply(self.pi.text())[0])

    def test_it_repairs_a_broken_file(self):
        self.pi.file.write_text('name = "x')
        self.assertEqual(self.send(wifi_name="Home", wifi_password="secret word", country="IN")[0], 200)
        self.assertEqual(read(self.pi.text()).wifi_name, "Home")


class ThePageOfTheDaemon(ThePage):
    variant = DAEMON

    def test_names(self):
        self.apply("")
        self.assertEqual(self.get("etc/hostname"), "audio-ninja\n")

    def test_it_saves(self):
        status, text, _ = self.send(wifi_name="Home", wifi_password="secret word", country="IN", dac="")
        self.assertEqual(status, 200)
        self.assertIn("http://audio-ninja.local:8080", text)
        path = self.root / "home/audio-ninja/.config/audio-ninja/api-token"
        self.assertIn(path.read_text(), text)
        self.assertEqual((len(path.read_text()), path.stat().st_mode & 0o777), (64, 0o600))
        self.assertEqual(self.pi.code(), path.read_text())


if __name__ == "__main__":
    unittest.main()
