//! The rata datetime format, which rata uses for every timestamp it
//! writes: `2026-11-26 14:30:00.000000000 -0400s`, local time with
//! nanoseconds, the UTC offset, and `s` when daylight saving time is in
//! effect (a space when it isn't). Instants cross as nanoseconds since the
//! Unix epoch in decimal text (JavaScript makes a BigInt of it).

use napi_derive::napi;
use rata_rs::datetime::RataTime;

use crate::fail;

/// The time now, in the system's time zone.
#[napi]
pub fn datetime_now() -> String {
    RataTime::now().to_string()
}

/// The instant `unix_ns` (decimal text) nanoseconds after the Unix epoch,
/// in the system's time zone.
#[napi]
pub fn datetime_format(unix_ns: String) -> napi::Result<String> {
    let ns: i128 = unix_ns.parse().map_err(|_| {
        fail(
            "invalid_datetime",
            format!("not a number of nanoseconds: {unix_ns}"),
        )
    })?;
    let secs = i64::try_from(ns.div_euclid(1_000_000_000))
        .map_err(|_| fail("invalid_datetime", "out of range"))?;
    let n = ns.rem_euclid(1_000_000_000) as i32;
    let t = jiff::Timestamp::new(secs, n)
        .map_err(|e| fail("invalid_datetime", format!("out of range: {e}")))?;
    Ok(RataTime::from_timestamp(t).to_string())
}

/// Read a rata datetime: [nanoseconds since the Unix epoch as decimal
/// text, the UTC offset in seconds, daylight saving time ("1" or "0")].
#[napi]
pub fn datetime_parse(text: String) -> napi::Result<Vec<String>> {
    let t: RataTime = text
        .parse()
        .map_err(|e: rata_rs::datetime::ParseError| fail("invalid_datetime", e.to_string()))?;
    let ns = i128::from(t.timestamp.as_second()) * 1_000_000_000
        + i128::from(t.timestamp.subsec_nanosecond());
    Ok(vec![
        ns.to_string(),
        t.offset.seconds().to_string(),
        if t.dst { "1" } else { "0" }.to_string(),
    ])
}
