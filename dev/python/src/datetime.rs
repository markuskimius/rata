//! The rata datetime format, which rata uses for every timestamp it
//! writes: `2026-11-26 14:30:00.000000000 -0400s`, local time with
//! nanoseconds, the UTC offset, and `s` when daylight saving time is in
//! effect (a space when it isn't).

use pyo3::prelude::*;
use rata_rs::datetime::RataTime;

use crate::fail;

/// The time now, in the system's time zone.
#[pyfunction]
fn datetime_now() -> String {
    RataTime::now().to_string()
}

/// The instant `secs` seconds and `nanos` nanoseconds after the Unix
/// epoch, in the system's time zone.
#[pyfunction]
fn datetime_format(secs: i64, nanos: u32) -> PyResult<String> {
    let n = i32::try_from(nanos)
        .ok()
        .filter(|n| *n < 1_000_000_000)
        .ok_or_else(|| fail("invalid_datetime", "nanoseconds must be under a second"))?;
    let t = jiff::Timestamp::new(secs, n)
        .map_err(|e| fail("invalid_datetime", format!("out of range: {e}")))?;
    Ok(RataTime::from_timestamp(t).to_string())
}

/// Read a rata datetime: (seconds and nanoseconds since the Unix epoch,
/// the UTC offset in seconds, daylight saving time).
#[pyfunction]
fn datetime_parse(text: &str) -> PyResult<(i64, u32, i32, bool)> {
    let t: RataTime = text
        .parse()
        .map_err(|e: rata_rs::datetime::ParseError| fail("invalid_datetime", e.to_string()))?;
    // Before the epoch, jiff's nanoseconds are negative too.
    let (mut secs, mut ns) = (t.timestamp.as_second(), t.timestamp.subsec_nanosecond());
    if ns < 0 {
        secs -= 1;
        ns += 1_000_000_000;
    }
    Ok((
        secs,
        u32::try_from(ns).unwrap_or(0),
        t.offset.seconds(),
        t.dst,
    ))
}

pub(crate) fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(datetime_now, m)?)?;
    m.add_function(wrap_pyfunction!(datetime_format, m)?)?;
    m.add_function(wrap_pyfunction!(datetime_parse, m)?)?;
    Ok(())
}
