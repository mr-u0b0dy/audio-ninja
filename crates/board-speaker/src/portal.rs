// SPDX-License-Identifier: Apache-2.0

//! The setup page, and the little of HTTP and DNS that a phone needs to show it.
//!
//! The board opens a Wi-Fi of its own. A phone that joins it asks for a page it knows: [`dns_reply`] says that the board
//! is that server, and [`Portal::answer`] sends it on to the setup page, which makes the phone open it by itself.

use crate::settings::{Chip, Settings, ONE_SPEAKER, STEREO};

/// A longer request is refused.
pub const MAX_REQUEST: usize = 4_096;

const STYLE: &str = ":root{color-scheme:light dark}\
body{font:17px/1.5 system-ui,sans-serif;max-width:28rem;margin:0 auto;padding:1.5rem;background:#faf7f2;color:#26221d}\
h1{font-size:1.5rem;margin:0 0 .5rem}label{display:block;margin:1.1rem 0 .3rem;font-weight:600}\
input,select,button{font:inherit;width:100%;box-sizing:border-box;padding:.7rem;border:1px solid #8a8177;border-radius:.5rem;\
background:#fff;color:inherit}\
button{margin-top:1.6rem;background:#b3420a;border-color:#b3420a;color:#fff;font-weight:600}\
small{color:#5d564e}summary{margin-top:1.4rem;font-weight:600;padding:.3rem 0}\
.pins{display:grid;grid-template-columns:repeat(3,1fr);gap:.8rem}\
.wrong{border-left:4px solid #b3261e;padding:.3rem .8rem;background:#fbe9e7;color:#26221d}\
@media(prefers-color-scheme:dark){body{background:#1b1815;color:#f0ebe4}input,select{background:#28241f}\
small{color:#b9b0a5}.wrong{background:#4a1f1b;color:#f0ebe4}}";

/// What to send back.
#[derive(Debug)]
pub struct Reply {
    pub bytes: Vec<u8>,
    /// Save these and restart, once `bytes` are sent.
    pub save: Option<Settings>,
}

/// A request that has come in so far.
#[derive(Debug, PartialEq)]
enum Request<'a> {
    /// Go on reading.
    Part,
    Bad,
    Whole {
        post: bool,
        path: &'a str,
        host: &'a str,
        body: &'a [u8],
    },
}

pub struct Portal {
    chip: Chip,
    /// The board's address in the setup Wi-Fi.
    address: String,
    /// The Wi-Fis around.
    networks: Vec<String>,
    settings: Settings,
    /// Why the page is there although the board was set up.
    trouble: Option<String>,
    /// Only the page itself knows it, so no other page can send the form.
    nonce: String,
}

impl Portal {
    pub fn new(
        chip: Chip,
        address: &str,
        mut networks: Vec<String>,
        settings: Settings,
        trouble: Option<String>,
        random: u64,
    ) -> Self {
        networks.retain(|n| !n.is_empty());
        networks.sort();
        networks.dedup();
        Self {
            chip,
            address: address.into(),
            networks,
            settings,
            trouble,
            nonce: format!("{random:016x}"),
        }
    }

    /// Answer what has come in on a connection; `None` while more has to come.
    pub fn answer(&self, received: &[u8]) -> Option<Reply> {
        let (post, path, host, body) = match parse(received) {
            Request::Part => return None,
            Request::Bad => {
                return Some(html("400 Bad Request", "<h1>That wasn't understood</h1>"))
            }
            Request::Whole {
                post,
                path,
                host,
                body,
            } => (post, path, host, body),
        };
        if host.split(':').next() != Some(&self.address) || path != "/" {
            let head = format!(
                "HTTP/1.1 302 Found\r\nLocation: http://{}/\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                self.address
            );
            return Some(Reply {
                bytes: head.into_bytes(),
                save: None,
            });
        }
        if !post {
            let trouble: Vec<String> = self.trouble.iter().cloned().collect();
            return Some(html("200 OK", &self.form(&self.settings, &trouble)));
        }
        let fields = form_fields(body);
        if !fields.iter().any(|(k, v)| k == "nonce" && *v == self.nonce) {
            let old = ["The page was too old. Please fill it in again.".to_string()];
            return Some(html("403 Forbidden", &self.form(&self.settings, &old)));
        }
        let mut settings = self.settings.clone();
        settings.take(&fields);
        let wrong = settings.problems(&self.chip);
        if !wrong.is_empty() {
            return Some(html("400 Bad Request", &self.form(&settings, &wrong)));
        }
        let saved = "<h1>Saved</h1><p>The speaker restarts and joins your Wi-Fi. This setup Wi-Fi closes.</p>\
                     <p>Then find it in Audio Ninja under <b>Room</b>.</p>";
        Some(Reply {
            save: Some(settings),
            ..html("200 OK", saved)
        })
    }

    fn form(&self, s: &Settings, problems: &[String]) -> String {
        let wrong: String = problems
            .iter()
            .map(|p| format!("<p class=\"wrong\" role=\"alert\">{}</p>", escape(p)))
            .collect();
        let networks: String = self
            .networks
            .iter()
            .map(|n| format!("<option value=\"{}\">", escape(n)))
            .collect();
        let plays: String = [
            (ONE_SPEAKER, "One speaker of the room"),
            (STEREO, "A stereo mix of everything"),
        ]
        .iter()
        .map(|(value, label)| {
            let chosen = if *value == s.plays { " selected" } else { "" };
            format!("<option value=\"{value}\"{chosen}>{label}</option>")
        })
        .collect();
        let pin = |id: &str, label: &str, pin: u8| {
            let value = if pin == u8::MAX {
                String::new()
            } else {
                pin.to_string()
            };
            format!(
                "<div><label for=\"{id}\">{label}</label>\
                 <input id=\"{id}\" name=\"{id}\" inputmode=\"numeric\" required value=\"{value}\"></div>"
            )
        };
        let pins_open = if s.pins == self.chip.pins && problems.is_empty() {
            ""
        } else {
            " open"
        };
        let known = if self.settings.wifi_name.is_empty() {
            ""
        } else {
            "<small>Leave it empty to keep the saved one.</small>"
        };
        format!(
            "<h1>Set up this speaker</h1>{wrong}<form method=\"post\" action=\"/\">\
             <input type=\"hidden\" name=\"nonce\" value=\"{nonce}\">\
             <label for=\"wifi_name\">Your Wi-Fi</label>\
             <input id=\"wifi_name\" name=\"wifi_name\" list=\"networks\" required autocapitalize=\"off\" \
             autocorrect=\"off\" value=\"{wifi}\"><datalist id=\"networks\">{networks}</datalist>\
             <small>2.4 GHz only: this board can't use 5 GHz.</small>\
             <label for=\"wifi_password\">Its password</label>\
             <input id=\"wifi_password\" name=\"wifi_password\" type=\"password\" autocomplete=\"off\">{known}\
             <label for=\"name\">Name of this speaker</label>\
             <input id=\"name\" name=\"name\" maxlength=\"64\" placeholder=\"Living room left\" value=\"{name}\">\
             <label for=\"plays\">It plays</label><select id=\"plays\" name=\"plays\">{plays}</select>\
             <details{pins_open}><summary>Wiring and address</summary>\
             <small>The GPIO numbers that your DAC or amplifier is wired to.</small>\
             <div class=\"pins\">{bclk}{ws}{data}</div>\
             <label for=\"server\">Address of Audio Ninja</label>\
             <input id=\"server\" name=\"server\" placeholder=\"Found by itself\" autocapitalize=\"off\" \
             autocorrect=\"off\" value=\"{server}\"></details>\
             <button>Save and restart</button></form>",
            nonce = self.nonce,
            wifi = escape(&s.wifi_name),
            name = escape(&s.name),
            server = escape(&s.server),
            bclk = pin("bclk", "BCLK", s.pins.bclk),
            ws = pin("ws", "LRC", s.pins.ws),
            data = pin("data", "DIN", s.pins.data),
        )
    }
}

fn html(status: &str, body: &str) -> Reply {
    let page = format!(
        "<!doctype html><html lang=\"en\"><meta charset=\"utf-8\">\
         <meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">\
         <title>Audio Ninja setup</title><style>{STYLE}</style><main>{body}</main></html>"
    );
    let head = format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\n\
         Cache-Control: no-store\r\nConnection: close\r\nContent-Security-Policy: default-src 'none'; \
         style-src 'unsafe-inline'; form-action 'self'; frame-ancestors 'none'\r\n\r\n",
        page.len()
    );
    Reply {
        bytes: [head.as_bytes(), page.as_bytes()].concat(),
        save: None,
    }
}

fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
    out
}

fn parse(received: &[u8]) -> Request<'_> {
    let Some(end) = received.windows(4).position(|w| w == b"\r\n\r\n") else {
        return if received.len() < MAX_REQUEST {
            Request::Part
        } else {
            Request::Bad
        };
    };
    let Ok(head) = std::str::from_utf8(&received[..end]) else {
        return Request::Bad;
    };
    let mut lines = head.split("\r\n");
    let mut first = lines.next().unwrap_or_default().split(' ');
    let (method, Some(path)) = (first.next(), first.next()) else {
        return Request::Bad;
    };
    let (mut host, mut length) = ("", 0);
    for (key, value) in lines.filter_map(|l| l.split_once(':')) {
        if key.eq_ignore_ascii_case("host") {
            host = value.trim();
        } else if key.eq_ignore_ascii_case("content-length") {
            length = value.trim().parse().unwrap_or(usize::MAX);
        }
    }
    let post = match method {
        Some("GET" | "HEAD") => false,
        Some("POST") => true,
        _ => return Request::Bad,
    };
    let start = end + 4;
    if length > MAX_REQUEST - start.min(MAX_REQUEST) {
        return Request::Bad;
    }
    match received.get(start..start + length) {
        Some(body) => Request::Whole {
            post,
            path,
            host,
            body,
        },
        None => Request::Part,
    }
}

/// The fields of a form as a browser sends them (`application/x-www-form-urlencoded`).
fn form_fields(body: &[u8]) -> Vec<(String, String)> {
    let plain = |text: &[u8]| {
        let mut out = Vec::with_capacity(text.len());
        let mut i = 0;
        while i < text.len() {
            let hex = |at: usize| text.get(at).and_then(|b| char::from(*b).to_digit(16));
            match (text[i], hex(i + 1), hex(i + 2)) {
                (b'%', Some(a), Some(b)) => {
                    out.push((a * 16 + b) as u8);
                    i += 3;
                    continue;
                }
                (b'+', ..) => out.push(b' '),
                (c, ..) => out.push(c),
            }
            i += 1;
        }
        String::from_utf8_lossy(&out).into_owned()
    };
    body.split(|b| *b == b'&')
        .filter_map(|pair| {
            let at = pair.iter().position(|b| *b == b'=')?;
            Some((plain(&pair[..at]), plain(&pair[at + 1..])))
        })
        .collect()
}

/// The answer to any question for a server's address: the board's own. `None` for what isn't a question.
pub fn dns_reply(question: &[u8], address: [u8; 4]) -> Option<Vec<u8>> {
    let counts = question.get(..12)?;
    if counts[2] & 0xF8 != 0 || counts[4..6] != [0, 1] {
        return None;
    }
    // The name asked for, its end, then the type and the class.
    let mut end = 12;
    while let n @ 1.. = usize::from(*question.get(end)?) {
        if n > 63 {
            return None;
        }
        end += n + 1;
    }
    let asked = question.get(12..end + 5)?;
    let for_address = asked[asked.len() - 4..] == [0, 1, 0, 1];
    let mut reply = question[..2].to_vec();
    reply.extend_from_slice(&[0x81, 0x80, 0, 1, 0, u8::from(for_address), 0, 0, 0, 0]);
    reply.extend_from_slice(asked);
    if for_address {
        // The same name, its address, good for 10 seconds.
        reply.extend_from_slice(&[0xC0, 12, 0, 1, 0, 1, 0, 0, 0, 10, 0, 4]);
        reply.extend_from_slice(&address);
    }
    Some(reply)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::{Pins, ESP32_S3};

    fn portal() -> Portal {
        let networks = ["Home", "Café <5>", "", "Home"].map(String::from).to_vec();
        Portal::new(
            ESP32_S3,
            "192.168.4.1",
            networks,
            Settings::new(&ESP32_S3),
            None,
            0xABC,
        )
    }

    fn get(p: &Portal, host: &str, path: &str) -> String {
        let r = p
            .answer(
                format!("GET {path} HTTP/1.1\r\nHost: {host}\r\nAccept: */*\r\n\r\n").as_bytes(),
            )
            .unwrap();
        assert!(r.save.is_none());
        String::from_utf8(r.bytes).unwrap()
    }

    fn post(p: &Portal, body: &str) -> Reply {
        let r = format!(
            "POST / HTTP/1.1\r\nhost: 192.168.4.1\r\ncontent-length: {}\r\n\r\n{body}",
            body.len()
        );
        // It comes in pieces.
        for n in [0, 10, r.len() - 1] {
            assert!(p.answer(&r.as_bytes()[..n]).is_none(), "{n}");
        }
        p.answer(r.as_bytes()).unwrap()
    }

    #[test]
    fn test_any_page_leads_to_the_form() {
        let p = portal();
        for (host, path) in [
            ("connectivitycheck.gstatic.com", "/generate_204"),
            ("captive.apple.com", "/"),
            ("192.168.4.1", "/favicon.ico"),
        ] {
            let r = get(&p, host, path);
            assert!(
                r.starts_with("HTTP/1.1 302 Found\r\nLocation: http://192.168.4.1/\r\n"),
                "{r}"
            );
        }
        let form = get(&p, "192.168.4.1", "/");
        assert!(form.starts_with("HTTP/1.1 200 OK"));
        assert_eq!(form.matches("<option value=\"Home\">").count(), 1);
        assert!(form.contains("Café &lt;5&gt;"));
        let (head, page) = form.split_once("\r\n\r\n").unwrap();
        assert!(head.contains(&format!("Content-Length: {}\r\n", page.len())));
    }

    #[test]
    fn test_the_form_is_saved_once_it_is_right() {
        let p = portal();
        let good = "nonce=0000000000000abc&wifi_name=Caf%C3%A9+%3C5%3E&wifi_password=a%2Bb+c%25d%26&name=Left\
                    &plays=&bclk=15&ws=16&data=17&server=";
        let r = post(&p, good);
        let s = r.save.unwrap();
        assert_eq!(
            (s.wifi_name.as_str(), s.wifi_password.as_str()),
            ("Café <5>", "a+b c%d&")
        );
        assert_eq!(
            s.pins,
            Pins {
                bclk: 15,
                ws: 16,
                data: 17
            }
        );
        assert!(String::from_utf8_lossy(&r.bytes).contains("Saved"));

        let r = post(&p, &good.replace("bclk=15", "bclk=99"));
        let page = String::from_utf8_lossy(&r.bytes);
        assert!(r.save.is_none() && page.starts_with("HTTP/1.1 400"));
        assert!(page.contains("BCLK can&#39;t be on that pin") && page.contains("value=\"Left\""));
        assert!(!page.contains("a+b c"), "the password doesn't go back");

        let r = post(&p, &good.replace("0abc", "0abd"));
        assert!(r.save.is_none() && r.bytes.starts_with(b"HTTP/1.1 403"));
    }

    #[test]
    fn test_what_is_no_request() {
        let p = portal();
        for odd in ["\r\n\r\n", "BREW / HTCPCP/1.0\r\n\r\n", "GET\r\n\r\n"] {
            assert!(p
                .answer(odd.as_bytes())
                .unwrap()
                .bytes
                .starts_with(b"HTTP/1.1 400"));
        }
        for length in ["9999999", "-1", "18446744073709551615"] {
            let r = format!("POST / HTTP/1.1\r\nContent-Length: {length}\r\n\r\n");
            assert!(p
                .answer(r.as_bytes())
                .unwrap()
                .bytes
                .starts_with(b"HTTP/1.1 400"));
        }
        assert!(
            p.answer(&[b'a'; MAX_REQUEST]).is_some(),
            "it doesn't go on for ever"
        );
        assert!(p.answer(&[b'a'; 100]).is_none());
        assert!(form_fields(b"a=%zz%4&b&=c").contains(&("a".into(), "%zz%4".into())));
    }

    #[test]
    fn test_every_name_is_the_board() {
        let ask = |kind: u8| {
            let mut q = vec![0x12, 0x34, 1, 0, 0, 1, 0, 0, 0, 0, 0, 0];
            q.extend_from_slice(b"\x07captive\x05apple\x03com\x00");
            q.extend_from_slice(&[0, kind, 0, 1]);
            q
        };
        let r = dns_reply(&ask(1), [192, 168, 4, 1]).unwrap();
        assert_eq!(r[..12], [0x12, 0x34, 0x81, 0x80, 0, 1, 0, 1, 0, 0, 0, 0]);
        assert!(r.ends_with(&[0, 4, 192, 168, 4, 1]));
        // It has no IPv6 address, and says so at once.
        let r = dns_reply(&ask(28), [192, 168, 4, 1]).unwrap();
        assert_eq!((r[7], r.len()), (0, ask(28).len()));
        for n in 0..ask(1).len() {
            assert!(dns_reply(&ask(1)[..n], [1; 4]).is_none());
        }
        assert!(dns_reply(&r, [1; 4]).is_none(), "an answer is no question");
    }
}
