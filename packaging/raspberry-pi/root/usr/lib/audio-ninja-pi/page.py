# SPDX-License-Identifier: Apache-2.0
"""The setup page, which only devices on the setup Wi-Fi can open."""

import html
import secrets
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.parse import parse_qs

import settings

STYLE = """
:root{color-scheme:light dark}
body{font:17px/1.5 system-ui,sans-serif;max-width:28rem;margin:0 auto;padding:1.5rem;background:#faf7f2;color:#26221d}
h1{font-size:1.5rem;margin:0 0 .5rem}label{display:block;margin:1.1rem 0 .3rem;font-weight:600}
input,select,button{font:inherit;width:100%;box-sizing:border-box;padding:.7rem;border:1px solid #8a8177;border-radius:.5rem;
background:#fff;color:inherit}
button{margin-top:1.6rem;background:#b3420a;border-color:#b3420a;color:#fff;font-weight:600}
small{color:#5d564e}code{overflow-wrap:anywhere;user-select:all}
.wrong{border-left:4px solid #b3261e;padding:.3rem .8rem;background:#fbe9e7;color:#26221d}
@media(prefers-color-scheme:dark){body{background:#1b1815;color:#f0ebe4}input,select{background:#28241f}
small{color:#b9b0a5}.wrong{background:#4a1f1b;color:#f0ebe4}}
"""


def document(body: str) -> bytes:
    return (
        '<!doctype html><html lang="en"><meta charset="utf-8">'
        '<meta name="viewport" content="width=device-width,initial-scale=1">'
        f"<title>Audio Ninja setup</title><style>{STYLE}</style><main>{body}</main></html>"
    ).encode()


def options(pairs: list[tuple[str, str]], chosen: str) -> str:
    return "".join(
        f'<option value="{html.escape(value)}"{" selected" if value == chosen else ""}>{html.escape(label)}</option>'
        for value, label in pairs
    )


def form(setup: "Setup", nonce: str, given: dict[str, str], problems: list[str]) -> bytes:
    def value(key: str) -> str:
        return html.escape(given.get(key, ""), quote=True)

    speaker = setup.variant == settings.SPEAKER
    wrong = "".join(f'<p class="wrong" role="alert">{html.escape(p)}</p>' for p in problems)
    networks = "".join(f'<option value="{html.escape(n, quote=True)}">' for n in setup.networks)
    boards = [("", "None, or a USB one")] + [(dac, dac) for dac in settings.DACS]
    name = (
        f'<label for="name">Name of this speaker</label>'
        f'<input id="name" name="name" maxlength="64" placeholder="Living room left" value="{value("name")}">'
        if speaker
        else ""
    )
    return document(
        f"<h1>Set up {'this speaker' if speaker else 'Audio Ninja'}</h1>{wrong}"
        f'<form method="post" action="/"><input type="hidden" name="nonce" value="{nonce}">'
        f'<label for="wifi_name">Your Wi-Fi</label>'
        f'<input id="wifi_name" name="wifi_name" list="networks" required autocapitalize="off" autocorrect="off" '
        f'value="{value("wifi_name")}"><datalist id="networks">{networks}</datalist>'
        f'<label for="wifi_password">Its password</label>'
        f'<input id="wifi_password" name="wifi_password" type="password" required autocomplete="off">'
        f'<label for="country">Country</label><select id="country" name="country" required>'
        f"{options([('', 'Choose')] + setup.countries, given.get('country', ''))}</select>"
        f"<small>Which Wi-Fi channels are allowed depends on it.</small>{name}"
        f'<label for="dac">Sound board on the Pi</label><select id="dac" name="dac">'
        f"{options(boards, given.get('dac', ''))}</select>"
        f"<button>Save and restart</button></form>"
    )


def saved(note: str) -> bytes:
    return document(f"<h1>Saved</h1><p>It restarts in a moment and joins your Wi-Fi. This setup Wi-Fi closes.</p>{note}")


class Setup:
    """What the page needs to know, and `save`, which gives back what was wrong and a last note."""

    def __init__(self, variant, networks, countries, given, problems, save):
        self.variant = variant
        self.networks = networks
        self.countries = countries
        self.given = given
        self.problems = problems
        self.save = save


def serve(address: tuple[str, int], setup: Setup) -> ThreadingHTTPServer:
    # Only the page itself knows it, so no other page can send the form.
    nonce = secrets.token_urlsafe(16)
    home = f"http://{address[0]}" + ("" if address[1] == 80 else f":{address[1]}") + "/"

    class Handler(BaseHTTPRequestHandler):
        timeout = 20
        server_version, sys_version = "AudioNinja", ""

        def log_message(self, *_):
            pass

        def answer(self, body: bytes, code: int = 200) -> None:
            self.send_response(code)
            self.send_header("Content-Type", "text/html; charset=utf-8")
            self.send_header("Content-Length", str(len(body)))
            self.send_header("Cache-Control", "no-store")
            self.send_header("Content-Security-Policy", "default-src 'none'; style-src 'unsafe-inline'; form-action 'self'; frame-ancestors 'none'")
            self.end_headers()
            self.wfile.write(body)

        def do_GET(self) -> None:
            # Phones ask for a page they know, and show whatever else comes as the setup page.
            if self.headers.get("Host", "").split(":")[0] != address[0] or self.path != "/":
                self.send_response(302)
                self.send_header("Location", home)
                self.send_header("Content-Length", "0")
                self.end_headers()
                return
            self.answer(form(setup, nonce, setup.given, setup.problems))

        def do_POST(self) -> None:
            try:
                size = int(self.headers.get("Content-Length", "0"))
            except ValueError:
                size = -1
            if not 0 <= size <= 8192:
                self.close_connection = True
                return self.answer(document("<h1>That was too much</h1>"), 413)
            fields = parse_qs(self.rfile.read(size).decode("utf-8", "replace"), keep_blank_values=True)
            given = {key: values[0] for key, values in fields.items()}
            if not secrets.compare_digest(given.pop("nonce", "").encode(), nonce.encode()):
                return self.answer(form(setup, nonce, {}, ["The page was too old. Please fill it in again."]), 403)
            problems, note = setup.save(given)
            if problems:
                return self.answer(form(setup, nonce, given, problems), 400)
            self.answer(saved(note))

    server = ThreadingHTTPServer(address, Handler)
    server.daemon_threads = True
    return server
