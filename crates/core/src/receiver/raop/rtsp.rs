// SPDX-License-Identifier: Apache-2.0

//! RTSP messages (RFC 2326), as AirPlay 1 uses them.

/// Largest request line and headers.
pub const MAX_HEAD: usize = 16 * 1024;
/// Largest body. Titles and SDP are small; cover pictures, which some
/// senders send anyway, are not.
pub const MAX_BODY: usize = 4 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum RtspError {
    #[error("not an RTSP request")]
    NotRtsp,
    #[error("the request is too large")]
    TooLarge,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Request {
    pub method: String,
    pub uri: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Request {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }

    /// The media type of the body, in lower case, without parameters.
    pub fn content_type(&self) -> String {
        let v = self.header("Content-Type").unwrap_or_default();
        let v = v.split(';').next().unwrap_or_default();
        v.trim().to_ascii_lowercase()
    }

    /// `seq=…;rtptime=…` from `RTP-Info`.
    pub fn rtp_info(&self) -> (Option<u16>, Option<u32>) {
        let get = |key: &str| {
            self.header("RTP-Info")?
                .split([';', ','])
                .filter_map(|p| p.split_once('='))
                .find(|(k, _)| k.trim().eq_ignore_ascii_case(key))
                .map(|(_, v)| v.trim())
        };
        (
            get("seq").and_then(|v| v.parse().ok()),
            get("rtptime").and_then(|v| v.parse().ok()),
        )
    }
}

/// The first request in `buf` and how many bytes it takes, or `None` if it
/// has not all arrived.
pub fn parse(buf: &[u8]) -> Result<Option<(Request, usize)>, RtspError> {
    // Empty lines between requests are allowed.
    let start = buf
        .iter()
        .position(|b| !matches!(b, b'\r' | b'\n'))
        .unwrap_or(buf.len());
    let rest = &buf[start..];
    let head_len = rest.windows(4).position(|w| w == b"\r\n\r\n");
    let line_len = rest.windows(2).position(|w| w == b"\r\n");
    // Refuse anything else (a web browser's HTTP, say) from its first line.
    if let Some(n) = line_len {
        request_line(&rest[..n])?;
    }
    let Some(head_len) = head_len else {
        return if rest.len() > MAX_HEAD {
            Err(RtspError::TooLarge)
        } else {
            Ok(None)
        };
    };
    if head_len > MAX_HEAD {
        return Err(RtspError::TooLarge);
    }
    let head = std::str::from_utf8(&rest[..head_len]).map_err(|_| RtspError::NotRtsp)?;
    let mut lines = head.split("\r\n");
    let (method, uri) = request_line(lines.next().unwrap_or_default().as_bytes())?;
    let headers: Vec<(String, String)> = lines
        .filter_map(|l| l.split_once(':'))
        .map(|(k, v)| (k.trim().to_string(), v.trim().to_string()))
        .collect();
    let mut req = Request {
        method,
        uri,
        headers,
        body: Vec::new(),
    };
    let body_len = match req.header("Content-Length") {
        None => 0,
        Some(v) => v.parse::<usize>().map_err(|_| RtspError::NotRtsp)?,
    };
    if body_len > MAX_BODY {
        return Err(RtspError::TooLarge);
    }
    let body = &rest[head_len + 4..];
    if body.len() < body_len {
        return Ok(None);
    }
    req.body = body[..body_len].to_vec();
    Ok(Some((req, start + head_len + 4 + body_len)))
}

fn request_line(line: &[u8]) -> Result<(String, String), RtspError> {
    let line = std::str::from_utf8(line).map_err(|_| RtspError::NotRtsp)?;
    let mut parts = line.split(' ');
    match (parts.next(), parts.next(), parts.next(), parts.next()) {
        (Some(method), Some(uri), Some("RTSP/1.0"), None)
            if !method.is_empty() && method.bytes().all(|b| b.is_ascii_graphic()) =>
        {
            Ok((method.to_string(), uri.to_string()))
        }
        _ => Err(RtspError::NotRtsp),
    }
}

/// An answer.
#[derive(Clone, Debug, PartialEq)]
pub struct Response {
    pub code: u16,
    pub headers: Vec<(&'static str, String)>,
    pub body: Vec<u8>,
}

impl Response {
    pub fn new(code: u16) -> Self {
        Self {
            code,
            headers: Vec::new(),
            body: Vec::new(),
        }
    }

    pub fn ok() -> Self {
        Self::new(200)
    }

    pub fn with(mut self, name: &'static str, value: impl Into<String>) -> Self {
        self.headers.push((name, value.into()));
        self
    }

    /// As it goes out, answering the request numbered `cseq`.
    pub fn encode(&self, cseq: Option<&str>) -> Vec<u8> {
        let reason = match self.code {
            200 => "OK",
            400 => "Bad Request",
            403 => "Forbidden",
            406 => "Not Acceptable",
            415 => "Unsupported Media Type",
            453 => "Not Enough Bandwidth",
            455 => "Method Not Valid in This State",
            461 => "Unsupported Transport",
            501 => "Not Implemented",
            _ => "Error",
        };
        let mut s = format!("RTSP/1.0 {} {reason}\r\n", self.code);
        // Echoed only when it is a number, so nothing else gets in.
        if let Some(n) = cseq.and_then(|c| c.parse::<u64>().ok()) {
            s.push_str(&format!("CSeq: {n}\r\n"));
        }
        s.push_str(&format!("Server: {}\r\n", super::SERVER));
        for (k, v) in &self.headers {
            s.push_str(&format!("{k}: {v}\r\n"));
        }
        if !self.body.is_empty() {
            s.push_str(&format!("Content-Length: {}\r\n", self.body.len()));
        }
        s.push_str("\r\n");
        let mut out = s.into_bytes();
        out.extend_from_slice(&self.body);
        out
    }
}

/// What `SETUP` asks for in its `Transport` header.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Transport {
    /// The sender's ports, if it gave them.
    pub control_port: Option<u16>,
    pub timing_port: Option<u16>,
}

/// Read a `Transport` header; `None` if it is not audio over UDP.
pub fn parse_transport(value: &str) -> Option<Transport> {
    let mut parts = value.split(';').map(str::trim);
    if !parts.next()?.eq_ignore_ascii_case("RTP/AVP/UDP") {
        return None;
    }
    let mut t = Transport {
        control_port: None,
        timing_port: None,
    };
    for (k, v) in parts.filter_map(|p| p.split_once('=')) {
        let port = v.trim().parse().ok().filter(|p| *p != 0);
        match k.trim() {
            "control_port" => t.control_port = port,
            "timing_port" => t.timing_port = port,
            _ => {}
        }
    }
    Some(t)
}

/// A `text/parameters` body: `name: value` lines.
pub fn parameters(body: &[u8]) -> Vec<(String, String)> {
    String::from_utf8_lossy(body)
        .lines()
        .filter_map(|l| l.split_once(':'))
        .map(|(k, v)| (k.trim().to_ascii_lowercase(), v.trim().to_string()))
        .collect()
}

/// A `progress` value, `start/current/end` in RTP time: how long the track
/// is, in ms.
pub fn progress_duration_ms(value: &str, rate: u32) -> Option<u64> {
    let mut p = value.split('/').map(|v| v.trim().parse::<u32>());
    let (Some(Ok(start)), Some(Ok(_)), Some(Ok(end)), None) =
        (p.next(), p.next(), p.next(), p.next())
    else {
        return None;
    };
    // RTP time wraps around.
    let ms = u64::from(end.wrapping_sub(start)) * 1000 / u64::from(rate.max(1));
    (ms > 0).then_some(ms)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ANNOUNCE: &[u8] = b"ANNOUNCE rtsp://192.168.1.9/3413821438 RTSP/1.0\r\n\
        CSeq: 3\r\nContent-Type: application/sdp; charset=x\r\nContent-Length: 5\r\n\r\nv=0\r\n";

    #[test]
    fn test_reads_requests_one_after_the_other() {
        let mut buf = ANNOUNCE.to_vec();
        buf.extend(b"OPTIONS * RTSP/1.0\r\ncseq: 4\r\n\r\nTEAR");
        let (a, n) = parse(&buf).unwrap().unwrap();
        assert_eq!(
            (a.method.as_str(), a.body.as_slice()),
            ("ANNOUNCE", &b"v=0\r\n"[..])
        );
        assert_eq!(a.content_type(), "application/sdp");
        let (o, m) = parse(&buf[n..]).unwrap().unwrap();
        assert_eq!((o.method.as_str(), o.uri.as_str()), ("OPTIONS", "*"));
        assert_eq!(o.header("CSeq"), Some("4"));
        assert_eq!(parse(&buf[n + m..]), Ok(None), "the rest is still to come");
    }

    #[test]
    fn test_waits_for_a_whole_request() {
        for n in 0..ANNOUNCE.len() {
            assert_eq!(parse(&ANNOUNCE[..n]), Ok(None), "{n} bytes");
        }
    }

    #[test]
    fn test_refuses_what_is_not_rtsp() {
        assert_eq!(parse(b"POST / HTTP/1.1\r\n"), Err(RtspError::NotRtsp));
        assert_eq!(parse(b"\x16\x03\x01\xff\r\n"), Err(RtspError::NotRtsp));
        assert_eq!(
            parse(b"SETUP a RTSP/1.0\r\nContent-Length: 99999999\r\n\r\n"),
            Err(RtspError::TooLarge)
        );
        assert_eq!(
            parse(b"SETUP a RTSP/1.0\r\nContent-Length: -1\r\n\r\n"),
            Err(RtspError::NotRtsp)
        );
        assert_eq!(parse(&vec![b'a'; MAX_HEAD + 1]), Err(RtspError::TooLarge));
    }

    #[test]
    fn test_answers() {
        let r = Response::ok().with("Session", "1").encode(Some("7"));
        assert_eq!(
            String::from_utf8(r).unwrap(),
            "RTSP/1.0 200 OK\r\nCSeq: 7\r\nServer: AirTunes/105.1\r\nSession: 1\r\n\r\n"
        );
        let r = Response::new(501).encode(Some("7 evil"));
        assert!(!String::from_utf8(r).unwrap().contains("evil"));
    }

    #[test]
    fn test_transport() {
        let t = parse_transport(
            "RTP/AVP/UDP;unicast;interleaved=0-1;mode=record;control_port=6001;timing_port=6002",
        );
        assert_eq!(
            t,
            Some(Transport {
                control_port: Some(6001),
                timing_port: Some(6002)
            })
        );
        assert_eq!(parse_transport("RTP/AVP/TCP;unicast;mode=record"), None);
        let none = parse_transport("RTP/AVP/UDP;control_port=0;timing_port=70000").unwrap();
        assert_eq!((none.control_port, none.timing_port), (None, None));
    }

    #[test]
    fn test_rtp_info_and_parameters() {
        let req = Request {
            headers: vec![("RTP-Info".into(), "seq=20857;rtptime=2010173117".into())],
            ..Request::default()
        };
        assert_eq!(req.rtp_info(), (Some(20857), Some(2_010_173_117)));
        assert_eq!(Request::default().rtp_info(), (None, None));
        assert_eq!(
            parameters(b"volume: -11.123877\r\n"),
            [("volume".to_string(), "-11.123877".to_string())]
        );
    }

    #[test]
    fn test_progress() {
        assert_eq!(progress_duration_ms("0/44100/441000", 44_100), Some(10_000));
        // Across the wrap.
        assert_eq!(
            progress_duration_ms("4294923196/4294923196/44100", 44_100),
            Some(2_000)
        );
        assert_eq!(progress_duration_ms("1/2", 44_100), None);
        assert_eq!(progress_duration_ms("a/b/c", 44_100), None);
    }
}
