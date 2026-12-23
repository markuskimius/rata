//! RMP messages as settled on 2026-12-20: one `type` field, then `topic`,
//! `id`, and the payload in `content`, last. Parsing reads the envelope and
//! keeps `content` as raw bytes; writing goes straight into a buffer.

use serde::Deserialize;
use serde_json::value::RawValue;

/// The envelope of any message. `content` is not parsed.
#[derive(Deserialize)]
pub struct Envelope<'a> {
    #[serde(rename = "type", borrow)]
    pub kind: &'a str,
    #[serde(borrow, default)]
    pub topic: Option<&'a str>,
    #[serde(borrow, default)]
    pub id: Option<&'a str>,
    #[serde(borrow, default)]
    pub status: Option<&'a str>,
    #[serde(borrow, default)]
    pub content: Option<&'a RawValue>,
}

pub fn parse(bytes: &[u8]) -> Result<Envelope<'_>, serde_json::Error> {
    serde_json::from_slice(bytes)
}

/// Append a request. `topic` and `id` must not need JSON escaping (topics
/// are letters, digits, and `_`; generated ids are letters and digits).
pub fn write_request(out: &mut Vec<u8>, topic: &str, id: &str, content: Option<&[u8]>) {
    out.extend_from_slice(br#"{"type":"request","topic":""#);
    out.extend_from_slice(topic.as_bytes());
    out.extend_from_slice(br#"","id":""#);
    out.extend_from_slice(id.as_bytes());
    out.push(b'"');
    if let Some(c) = content {
        out.extend_from_slice(br#","content":"#);
        out.extend_from_slice(c);
    }
    out.push(b'}');
}

/// Append an `ok` reply that echoes `topic` and `id`.
pub fn write_reply(out: &mut Vec<u8>, topic: &str, id: Option<&str>, content: Option<&[u8]>) {
    out.extend_from_slice(br#"{"type":"reply","topic":""#);
    out.extend_from_slice(topic.as_bytes());
    out.push(b'"');
    if let Some(id) = id {
        out.extend_from_slice(br#","id":""#);
        out.extend_from_slice(id.as_bytes());
        out.push(b'"');
    }
    out.extend_from_slice(br#","status":"ok""#);
    if let Some(c) = content {
        out.extend_from_slice(br#","content":"#);
        out.extend_from_slice(c);
    }
    out.push(b'}');
}

/// The generated id: prefix, 8+ digit counter, partition.
pub fn write_id(out: &mut String, prefix: &str, counter: u64, partition: char) {
    use std::fmt::Write;
    out.clear();
    let _ = write!(out, "{prefix}{counter:08}{partition}");
}

/// A JSON object of roughly `size` bytes, used as reply content.
pub fn content_of_size(size: usize) -> Vec<u8> {
    let fill = size.saturating_sub(12).max(1);
    format!(r#"{{"data":"{}"}}"#, "x".repeat(fill)).into_bytes()
}
