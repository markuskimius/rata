//! The parts of WebSocket (RFC 6455) RMP needs: the upgrade handshake and
//! text frames. No fragmentation, no extensions.

use crate::conn::Conn;
use base64::Engine;
use std::io;

const GUID: &str = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";
pub const SUBPROTOCOL: &str = "rmp.1+json";

fn accept_key(key: &str) -> String {
    let mut sha = sha1_smol::Sha1::new();
    sha.update(key.as_bytes());
    sha.update(GUID.as_bytes());
    base64::engine::general_purpose::STANDARD.encode(sha.digest().bytes())
}

/// Read an HTTP head (up to the blank line). Returns it and any bytes that
/// arrived after it.
fn read_head(conn: &mut Conn) -> io::Result<(String, Vec<u8>)> {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 4096];
    loop {
        let n = conn.recv(&mut chunk)?;
        if n == 0 {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "closed during handshake",
            ));
        }
        buf.extend_from_slice(&chunk[..n]);
        if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            let rest = buf.split_off(i + 4);
            return Ok((String::from_utf8_lossy(&buf).into_owned(), rest));
        }
        if buf.len() > 16384 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "handshake too long",
            ));
        }
    }
}

fn header<'a>(head: &'a str, name: &str) -> Option<&'a str> {
    head.lines().find_map(|l| {
        let (k, v) = l.split_once(':')?;
        k.trim().eq_ignore_ascii_case(name).then(|| v.trim())
    })
}

/// Server side of the upgrade. Returns bytes that followed the request.
pub fn accept(conn: &mut Conn) -> io::Result<Vec<u8>> {
    let (head, rest) = read_head(conn)?;
    let key = header(&head, "Sec-WebSocket-Key")
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "no Sec-WebSocket-Key"))?;
    let resp = format!(
        "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\
         Sec-WebSocket-Accept: {}\r\nSec-WebSocket-Protocol: {SUBPROTOCOL}\r\n\r\n",
        accept_key(key)
    );
    conn.send(resp.as_bytes())?;
    Ok(rest)
}

/// Client side of the upgrade. Returns bytes that followed the response.
pub fn connect(conn: &mut Conn, host: &str) -> io::Result<Vec<u8>> {
    let key = "dGhlIHNhbXBsZSBub25jZQ==";
    let req = format!(
        "GET / HTTP/1.1\r\nHost: {host}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\
         Sec-WebSocket-Key: {key}\r\nSec-WebSocket-Version: 13\r\n\
         Sec-WebSocket-Protocol: {SUBPROTOCOL}\r\n\r\n"
    );
    conn.send(req.as_bytes())?;
    let (head, rest) = read_head(conn)?;
    if !head.starts_with("HTTP/1.1 101")
        || header(&head, "Sec-WebSocket-Accept") != Some(&accept_key(key))
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "bad upgrade response",
        ));
    }
    Ok(rest)
}

/// Find one complete frame at the start of `buf`. Unmasks it in place.
/// Returns (bytes used, payload start, payload end).
pub fn parse_frame(buf: &mut [u8]) -> Option<(usize, usize, usize)> {
    if buf.len() < 2 {
        return None;
    }
    let masked = buf[1] & 0x80 != 0;
    let (len, mut pos) = match buf[1] & 0x7f {
        126 => {
            if buf.len() < 4 {
                return None;
            }
            (u16::from_be_bytes([buf[2], buf[3]]) as usize, 4)
        }
        127 => {
            if buf.len() < 10 {
                return None;
            }
            (
                u64::from_be_bytes(buf[2..10].try_into().unwrap()) as usize,
                10,
            )
        }
        n => (n as usize, 2),
    };
    let mask = if masked {
        if buf.len() < pos + 4 {
            return None;
        }
        let m: [u8; 4] = buf[pos..pos + 4].try_into().unwrap();
        pos += 4;
        Some(m)
    } else {
        None
    };
    let end = pos + len;
    if buf.len() < end {
        return None;
    }
    if let Some(m) = mask {
        for (i, b) in buf[pos..end].iter_mut().enumerate() {
            *b ^= m[i & 3];
        }
    }
    Some((end, pos, end))
}

/// Append a text frame. Clients mask; servers don't.
pub fn write_frame(out: &mut Vec<u8>, payload: &[u8], mask: Option<[u8; 4]>) {
    out.push(0x81); // FIN + text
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
            out.extend(payload.iter().enumerate().map(|(i, b)| b ^ k[i & 3]));
        }
        None => out.extend_from_slice(payload),
    }
}
