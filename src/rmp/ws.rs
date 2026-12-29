//! The WebSocket (RFC 6455) parts RMP uses: the upgrade handshake and
//! frames. No I/O here: callers feed bytes in and send what comes out.
//!
//! RMP sends one complete JSON message per text frame, so fragmented
//! frames are refused, as are extensions such as compression.

use super::auth::b64;
use super::msg::SUBPROTOCOL;

const GUID: &[u8] = b"258EAFA5-E914-47DA-95CA-C5AB0DC85B11";

/// The longest HTTP head accepted during the upgrade.
pub const MAX_HEAD: usize = 16 * 1024;

/// Frame opcodes.
pub mod op {
    /// Continuation of a fragmented message (refused).
    pub const CONTINUATION: u8 = 0x0;
    /// Text: one RMP message.
    pub const TEXT: u8 = 0x1;
    /// Binary (refused).
    pub const BINARY: u8 = 0x2;
    /// Close.
    pub const CLOSE: u8 = 0x8;
    /// Ping.
    pub const PING: u8 = 0x9;
    /// Pong.
    pub const PONG: u8 = 0xA;
}

/// WebSocket close codes RMP uses (`docs/reference/rmp-protocol.md`, "Close codes").
pub mod close {
    /// Normal close.
    pub const NORMAL: u16 = 1000;
    /// The server is stopping.
    pub const GOING_AWAY: u16 = 1001;
    /// WebSocket protocol error.
    pub const PROTOCOL: u16 = 1002;
    /// Binary frame received.
    pub const UNSUPPORTED: u16 = 1003;
    /// Not valid UTF-8 or JSON.
    pub const INVALID_DATA: u16 = 1007;
    /// Policy violation.
    pub const POLICY: u16 = 1008;
    /// Message larger than `max_message`.
    pub const TOO_BIG: u16 = 1009;
    /// Internal error.
    pub const INTERNAL: u16 = 1011;
    /// RMP: authentication failed.
    pub const AUTH_FAILED: u16 = 4001;
    /// RMP: a required `response` didn't arrive in time.
    pub const HANDSHAKE_TIMEOUT: u16 = 4002;
    /// RMP: the node left PRIMARY, and the client wanted the primary.
    pub const NOT_PRIMARY: u16 = 4003;
}

/// The `Sec-WebSocket-Accept` value for a key.
pub fn accept_key(key: &str) -> String {
    let mut ctx = aws_lc_rs::digest::Context::new(&aws_lc_rs::digest::SHA1_FOR_LEGACY_USE_ONLY);
    ctx.update(key.trim().as_bytes());
    ctx.update(GUID);
    b64(ctx.finish().as_ref(), false)
}

/// Where an HTTP head ends (just after the blank line), if it has.
pub fn head_end(buf: &[u8]) -> Option<usize> {
    buf.windows(4).position(|w| w == b"\r\n\r\n").map(|i| i + 4)
}

fn header<'a>(head: &'a str, name: &str) -> Option<&'a str> {
    head.split("\r\n").skip(1).find_map(|l| {
        let (k, v) = l.split_once(':')?;
        k.trim().eq_ignore_ascii_case(name).then(|| v.trim())
    })
}

fn has_token(value: Option<&str>, token: &str) -> bool {
    value.is_some_and(|v| v.split(',').any(|t| t.trim().eq_ignore_ascii_case(token)))
}

/// Check a client's upgrade request (the head, including the blank line).
/// Returns the response to send: `101 Switching Protocols`, or an HTTP
/// error with the reason.
pub fn accept(head: &[u8]) -> Result<Vec<u8>, Vec<u8>> {
    accept_on(head, None)
}

/// [`accept`] by a server that follows its node's state (`Some`, even if
/// the state isn't known yet): the response carries `Rmp-Node`, and a
/// client whose `Rmp-Node-Want` the node doesn't match gets `421
/// Misdirected Request`.
pub fn accept_on(
    head: &[u8],
    node: Option<Option<&super::node::NodeInfo>>,
) -> Result<Vec<u8>, Vec<u8>> {
    use super::node::{NODE_HEADER, PRIMARY_HEADER, WANT_HEADER, Want, serves};
    let bad = |status: &str, why: &str| {
        format!("HTTP/1.1 {status}\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{why}", why.len())
            .into_bytes()
    };
    let head = std::str::from_utf8(head).map_err(|_| bad("400 Bad Request", "not UTF-8"))?;
    if !head.starts_with("GET ") {
        return Err(bad(
            "405 Method Not Allowed",
            "RMP needs a WebSocket upgrade (GET)",
        ));
    }
    if !has_token(header(head, "Upgrade"), "websocket")
        || !has_token(header(head, "Connection"), "upgrade")
    {
        return Err(bad("426 Upgrade Required", "RMP is a WebSocket protocol"));
    }
    if header(head, "Sec-WebSocket-Version") != Some("13") {
        return Err(bad(
            "426 Upgrade Required",
            "WebSocket version 13 is required",
        ));
    }
    let Some(key) = header(head, "Sec-WebSocket-Key") else {
        return Err(bad("400 Bad Request", "no Sec-WebSocket-Key"));
    };
    if !has_token(header(head, "Sec-WebSocket-Protocol"), SUBPROTOCOL) {
        return Err(bad(
            "400 Bad Request",
            "the client must offer subprotocol rmp.1+json",
        ));
    }
    let mut extra = String::new();
    if let Some(info) = node {
        let want = match header(head, WANT_HEADER) {
            None => None,
            Some(w) => Some(Want::parse(w).ok_or_else(|| {
                bad(
                    "400 Bad Request",
                    "Rmp-Node-Want must be primary, local, or any",
                )
            })?),
        };
        if let Some(i) = info {
            extra = format!("{NODE_HEADER}: {}\r\n", i.header());
        }
        if let Err(why) = serves(info, want) {
            let hint = info
                .and_then(|i| i.primary.as_ref())
                .map(|p| format!("{PRIMARY_HEADER}: {p}\r\n"))
                .unwrap_or_default();
            return Err(format!(
                "HTTP/1.1 421 Misdirected Request\r\n{extra}{hint}Content-Type: text/plain\r\n\
                 Content-Length: {}\r\nConnection: close\r\n\r\n{why}",
                why.len()
            )
            .into_bytes());
        }
    }
    Ok(format!(
        "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\
         Sec-WebSocket-Accept: {}\r\nSec-WebSocket-Protocol: {SUBPROTOCOL}\r\n{extra}\r\n",
        accept_key(key)
    )
    .into_bytes())
}

/// Which copy of a service the upgrade request `head` wants, if it says
/// (an invalid value is refused by [`accept_on`]).
pub fn wanted(head: &[u8]) -> Option<super::node::Want> {
    let head = std::str::from_utf8(head).ok()?;
    header(head, super::node::WANT_HEADER).and_then(super::node::Want::parse)
}

/// A header of an HTTP head (request or response), by name.
pub fn header_of(head: &[u8], name: &str) -> Option<String> {
    let head = String::from_utf8_lossy(head);
    header(&head, name).map(str::to_string)
}

/// A client's upgrade request.
pub fn request(host: &str, key: &str) -> Vec<u8> {
    request_wanting(host, key, None)
}

/// A client's upgrade request, saying which copy of the service it wants
/// (`Rmp-Node-Want`).
pub fn request_wanting(host: &str, key: &str, want: Option<super::node::Want>) -> Vec<u8> {
    let want = want
        .map(|w| format!("{}: {}\r\n", super::node::WANT_HEADER, w.as_str()))
        .unwrap_or_default();
    format!(
        "GET / HTTP/1.1\r\nHost: {host}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\
         Sec-WebSocket-Key: {key}\r\nSec-WebSocket-Version: 13\r\nSec-WebSocket-Protocol: {SUBPROTOCOL}\r\n{want}\r\n"
    )
    .into_bytes()
}

/// Check the server's answer to [`request`]. On refusal, returns the
/// status line and body.
pub fn check_response(head: &[u8], body: &[u8], key: &str) -> Result<(), String> {
    let head = String::from_utf8_lossy(head);
    let status = head.lines().next().unwrap_or("").to_string();
    if !status.starts_with("HTTP/1.1 101") {
        let body = String::from_utf8_lossy(body);
        return Err(format!("{status}: {}", body.trim())
            .trim_end_matches(": ")
            .to_string());
    }
    if header(&head, "Sec-WebSocket-Accept") != Some(accept_key(key).as_str()) {
        return Err("the server's Sec-WebSocket-Accept is wrong".into());
    }
    if header(&head, "Sec-WebSocket-Protocol") != Some(SUBPROTOCOL) {
        return Err("the server didn't confirm subprotocol rmp.1+json".into());
    }
    Ok(())
}

/// A frame found at the start of a buffer.
#[derive(Debug, PartialEq, Eq)]
pub struct Frame {
    /// The opcode.
    pub op: u8,
    /// Where the payload starts and ends in the buffer.
    pub payload: std::ops::Range<usize>,
    /// Bytes the frame takes, header included.
    pub len: usize,
}

/// Why a frame was refused.
#[derive(Debug, PartialEq, Eq)]
pub enum FrameError {
    /// A WebSocket protocol error (close code 1002).
    Protocol(&'static str),
    /// The payload is larger than allowed (close code 1009).
    TooBig(u64),
}

/// Read one frame from the start of `buf`, unmasking it in place.
/// `Ok(None)`: not complete yet. Servers pass `masked = true` (clients must
/// mask), clients `false`. Fragmented frames, reserved bits, and unknown
/// opcodes are refused. Data payloads may be at most `max`; control frames
/// at most 125 bytes.
pub fn decode(buf: &mut [u8], masked: bool, max: usize) -> Result<Option<Frame>, FrameError> {
    if buf.len() < 2 {
        return Ok(None);
    }
    let (b0, b1) = (buf[0], buf[1]);
    let fin = b0 & 0x80 != 0;
    let op = b0 & 0x0f;
    if b0 & 0x70 != 0 {
        return Err(FrameError::Protocol(
            "reserved bits set (extensions aren't used)",
        ));
    }
    let control = op & 0x08 != 0;
    match op {
        op::TEXT | op::BINARY if !fin => return Err(FrameError::Protocol("fragmented message")),
        op::CONTINUATION => return Err(FrameError::Protocol("fragmented message")),
        op::TEXT | op::BINARY | op::CLOSE | op::PING | op::PONG => {}
        _ => return Err(FrameError::Protocol("unknown opcode")),
    }
    if control && !fin {
        return Err(FrameError::Protocol("fragmented control frame"));
    }
    if (b1 & 0x80 != 0) != masked {
        return Err(FrameError::Protocol(if masked {
            "client frame not masked"
        } else {
            "server frame masked"
        }));
    }
    let (len, mut pos) = match b1 & 0x7f {
        126 => {
            if buf.len() < 4 {
                return Ok(None);
            }
            (u64::from(u16::from_be_bytes([buf[2], buf[3]])), 4)
        }
        127 => {
            if buf.len() < 10 {
                return Ok(None);
            }
            (
                u64::from_be_bytes(buf[2..10].try_into().expect("8 bytes")),
                10,
            )
        }
        n => (u64::from(n), 2),
    };
    if control && len > 125 {
        return Err(FrameError::Protocol("control frame too long"));
    }
    if len > max as u64 {
        return Err(FrameError::TooBig(len));
    }
    let len = len as usize;
    let mask = if masked {
        if buf.len() < pos + 4 {
            return Ok(None);
        }
        let m: [u8; 4] = buf[pos..pos + 4].try_into().expect("4 bytes");
        pos += 4;
        Some(m)
    } else {
        None
    };
    // A length near usize::MAX (possible when max is that large) would wrap.
    let Some(end) = pos.checked_add(len) else {
        return Err(FrameError::TooBig(len as u64));
    };
    if buf.len() < end {
        return Ok(None);
    }
    if let Some(m) = mask {
        unmask(&mut buf[pos..end], m);
    }
    Ok(Some(Frame {
        op,
        payload: pos..end,
        len: end,
    }))
}

fn unmask(data: &mut [u8], m: [u8; 4]) {
    let word = u32::from_ne_bytes(m);
    let (chunks, rest) = data.as_chunks_mut::<4>();
    for c in chunks {
        *c = (u32::from_ne_bytes(*c) ^ word).to_ne_bytes();
    }
    for (i, b) in rest.iter_mut().enumerate() {
        *b ^= m[i];
    }
}

/// Append a frame. Clients pass a mask; servers don't.
pub fn encode(out: &mut Vec<u8>, op: u8, payload: &[u8], mask: Option<[u8; 4]>) {
    out.push(0x80 | op);
    let m = if mask.is_some() { 0x80 } else { 0 };
    match payload.len() {
        n if n < 126 => out.push(m | n as u8),
        n if n <= 0xffff => {
            out.push(m | 126);
            out.extend_from_slice(&(n as u16).to_be_bytes());
        }
        n => {
            out.push(m | 127);
            out.extend_from_slice(&(n as u64).to_be_bytes());
        }
    }
    match mask {
        Some(k) => {
            out.extend_from_slice(&k);
            let start = out.len();
            out.extend_from_slice(payload);
            unmask(&mut out[start..], k);
        }
        None => out.extend_from_slice(payload),
    }
}

/// Append a text frame whose payload is already at the end of `out`,
/// starting at `start`: writes the header in front of it. Saves a copy when
/// a message is serialized straight into the output buffer. Servers only
/// (no mask).
pub fn wrap_text(out: &mut Vec<u8>, start: usize) {
    let n = out.len() - start;
    let mut head = [0u8; 10];
    head[0] = 0x80 | op::TEXT;
    let hlen = match n {
        n if n < 126 => {
            head[1] = n as u8;
            2
        }
        n if n <= 0xffff => {
            head[1] = 126;
            head[2..4].copy_from_slice(&(n as u16).to_be_bytes());
            4
        }
        n => {
            head[1] = 127;
            head[2..10].copy_from_slice(&(n as u64).to_be_bytes());
            10
        }
    };
    out.splice(start..start, head[..hlen].iter().copied());
}

/// A close frame's payload: the code and a reason (cut to fit 125 bytes).
pub fn close_payload(code: u16, reason: &str) -> Vec<u8> {
    let mut p = code.to_be_bytes().to_vec();
    let mut r = reason;
    while r.len() > 123 {
        let mut cut = 123;
        while !r.is_char_boundary(cut) {
            cut -= 1;
        }
        r = &r[..cut];
    }
    p.extend_from_slice(r.as_bytes());
    p
}

/// A close frame's code, if it has one.
pub fn close_code(payload: &[u8]) -> Option<u16> {
    (payload.len() >= 2).then(|| u16::from_be_bytes([payload[0], payload[1]]))
}

#[cfg(test)]
mod tests {

    #[test]
    fn a_length_near_usize_max_is_refused_not_wrapped() {
        // Found by examples/rmp-fuzz.rs: with max = usize::MAX, the end of
        // the frame used to wrap around (a panic, or a backwards range).
        let mut f = vec![0x81, 0x7f, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff];
        f.extend_from_slice(b"\"request\",\"topic\"");
        assert_eq!(
            decode(&mut f.clone(), false, usize::MAX),
            Err(FrameError::TooBig(u64::MAX))
        );
        let mut masked = f.clone();
        masked[1] |= 0x80;
        assert!(decode(&mut masked, true, usize::MAX).is_err());
    }

    use super::*;

    #[test]
    fn rfc_accept_key() {
        // RFC 6455, section 1.3.
        assert_eq!(
            accept_key("dGhlIHNhbXBsZSBub25jZQ=="),
            "s3pPLMBiTxaQ9kYGzzhZRbK+xOo="
        );
    }

    #[test]
    fn handshake_round_trip() {
        let req = request("localhost", "dGhlIHNhbXBsZSBub25jZQ==");
        let end = head_end(&req).unwrap();
        let resp = accept(&req[..end]).unwrap();
        let rend = head_end(&resp).unwrap();
        assert_eq!(
            check_response(&resp[..rend], &[], "dGhlIHNhbXBsZSBub25jZQ=="),
            Ok(())
        );
    }

    #[test]
    fn a_node_refuses_clients_that_want_another() {
        use crate::rmp::node::{NodeInfo, Want};
        let req = |want: Option<Want>| request_wanting("x", "dGhlIHNhbXBsZSBub25jZQ==", want);
        let mut info = NodeInfo::parse("cluster=C; node=NY2; state=SECONDARY; epoch=4").unwrap();
        info.primary = Some("NY1".into());
        let refused =
            String::from_utf8(accept_on(&req(Some(Want::Primary)), Some(Some(&info))).unwrap_err())
                .unwrap();
        assert!(
            refused.starts_with("HTTP/1.1 421 Misdirected Request\r\n"),
            "{refused}"
        );
        assert!(
            refused.contains("\r\nRmp-Node: cluster=C; node=NY2; state=SECONDARY; epoch=4\r\n")
        );
        assert!(refused.contains("\r\nRmp-Primary: NY1\r\n"));
        assert!(refused.ends_with("NY2 is SECONDARY, not PRIMARY; the primary is NY1"));
        for w in [None, Some(Want::Local), Some(Want::Any)] {
            let ok = accept_on(&req(w), Some(Some(&info))).unwrap();
            let end = head_end(&ok).unwrap();
            assert_eq!(
                header_of(&ok[..end], "Rmp-Node").as_deref(),
                Some("cluster=C; node=NY2; state=SECONDARY; epoch=4")
            );
        }
        // A server that follows no node ignores what the client wants.
        assert!(accept_on(&req(Some(Want::Primary)), None).is_ok());
        assert!(accept_on(&req(Some(Want::Primary)), Some(None)).is_err());
        let bad = b"GET / HTTP/1.1\r\nHost: x\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\
                    Sec-WebSocket-Key: a\r\nSec-WebSocket-Version: 13\r\nSec-WebSocket-Protocol: rmp.1+json\r\n\
                    Rmp-Node-Want: nearest\r\n\r\n";
        assert!(
            String::from_utf8(accept_on(bad, Some(None)).unwrap_err())
                .unwrap()
                .starts_with("HTTP/1.1 400")
        );
    }

    #[test]
    fn handshake_needs_the_subprotocol() {
        let req = b"GET / HTTP/1.1\r\nHost: x\r\nUpgrade: websocket\r\nConnection: keep-alive, Upgrade\r\n\
                    Sec-WebSocket-Key: a\r\nSec-WebSocket-Version: 13\r\n\r\n";
        let resp = accept(req).unwrap_err();
        assert!(String::from_utf8(resp).unwrap().starts_with("HTTP/1.1 400"));
        let plain = b"GET / HTTP/1.1\r\nHost: x\r\n\r\n";
        assert!(
            String::from_utf8(accept(plain).unwrap_err())
                .unwrap()
                .starts_with("HTTP/1.1 426")
        );
    }

    #[test]
    fn frames_round_trip_at_every_length_form() {
        for n in [0usize, 5, 125, 126, 1000, 65535, 65536, 70000] {
            let payload: Vec<u8> = (0..n).map(|i| (i % 251) as u8).collect();
            for mask in [None, Some([1, 2, 3, 4])] {
                let mut buf = Vec::new();
                encode(&mut buf, op::TEXT, &payload, mask);
                buf.extend_from_slice(b"next");
                let f = decode(&mut buf, mask.is_some(), 1 << 20).unwrap().unwrap();
                assert_eq!(f.op, op::TEXT);
                assert_eq!(&buf[f.payload.clone()], &payload[..], "n={n} mask={mask:?}");
                assert_eq!(&buf[f.len..], b"next");
                // Every proper prefix is incomplete.
                for cut in [0, 1, f.len / 2, f.len - 1] {
                    let mut part = Vec::new();
                    encode(&mut part, op::TEXT, &payload, mask);
                    part.truncate(cut);
                    assert_eq!(decode(&mut part, mask.is_some(), 1 << 20), Ok(None));
                }
            }
        }
    }

    #[test]
    fn wrap_text_matches_encode() {
        for n in [3usize, 200, 70000] {
            let payload = vec![b'a'; n];
            let mut a = Vec::new();
            encode(&mut a, op::TEXT, &payload, None);
            let mut b = b"xy".to_vec();
            b.extend_from_slice(&payload);
            wrap_text(&mut b, 2);
            assert_eq!(&b[2..], &a[..]);
        }
    }

    #[test]
    fn refuses_what_rmp_does_not_use() {
        let mut frag = vec![0x01, 0x80, 0, 0, 0, 0];
        assert_eq!(
            decode(&mut frag, true, 100),
            Err(FrameError::Protocol("fragmented message"))
        );
        let mut unmasked = Vec::new();
        encode(&mut unmasked, op::TEXT, b"x", None);
        assert!(matches!(
            decode(&mut unmasked, true, 100),
            Err(FrameError::Protocol(_))
        ));
        let mut big = Vec::new();
        encode(&mut big, op::TEXT, &[0; 200], Some([0; 4]));
        assert_eq!(decode(&mut big, true, 100), Err(FrameError::TooBig(200)));
        let mut rsv = vec![0xC1, 0x80, 0, 0, 0, 0];
        assert!(matches!(
            decode(&mut rsv, true, 100),
            Err(FrameError::Protocol(_))
        ));
    }

    #[test]
    fn close_payload_fits() {
        let p = close_payload(4001, &"é".repeat(100));
        assert!(p.len() <= 125);
        assert_eq!(close_code(&p), Some(4001));
        assert!(std::str::from_utf8(&p[2..]).is_ok());
    }
}
