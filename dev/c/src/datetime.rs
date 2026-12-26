//! The rata datetime format, which rata uses for every timestamp it
//! writes: `2026-11-26 14:30:00.000000000 -0400s`, local time with
//! nanoseconds, the UTC offset, and `s` when daylight saving time is in
//! effect (a space when it isn't).

use rata_rs::datetime::RataTime;
use std::ffi::{c_char, c_int};

use crate::{bad_arg, copy_into, fail, guard, rata_error, text};

/// The length of a rata datetime, without the NUL: a buffer for one needs
/// RATA_DATETIME_LEN + 1 bytes.
pub const RATA_DATETIME_LEN: usize = 36;

fn write(t: RataTime, out: *mut c_char, len: usize) -> c_int {
    let s = t.to_string();
    if out.is_null() || len < s.len() + 1 {
        return -1;
    }
    // SAFETY: the caller gives `len` writable bytes at `out`.
    let dst = unsafe { std::slice::from_raw_parts_mut(out, len) };
    copy_into(dst, &s);
    0
}

/// The time now, in the system's time zone, into `out` of `len` bytes (at
/// least RATA_DATETIME_LEN + 1). Returns 0, or -1 if `out` is too small.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rata_datetime_now(out: *mut c_char, len: usize) -> c_int {
    std::panic::catch_unwind(|| write(RataTime::now(), out, len)).unwrap_or(-1)
}

/// The instant `unix_secs` seconds and `nanos` nanoseconds after the Unix
/// epoch, in the system's time zone, into `out` of `len` bytes (at least
/// RATA_DATETIME_LEN + 1). Returns 0, or -1 if `out` is too small or the
/// instant is out of range (or `nanos` is a second or more).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rata_datetime_format(
    unix_secs: i64,
    nanos: u32,
    out: *mut c_char,
    len: usize,
) -> c_int {
    std::panic::catch_unwind(|| {
        let Ok(n) = i32::try_from(nanos) else {
            return -1;
        };
        match jiff::Timestamp::new(unix_secs, n) {
            Ok(t) if nanos < 1_000_000_000 => write(RataTime::from_timestamp(t), out, len),
            _ => -1,
        }
    })
    .unwrap_or(-1)
}

/// Read a rata datetime: the instant, as seconds and nanoseconds since the
/// Unix epoch, the UTC offset in seconds, and whether it was daylight
/// saving time (1) or not (0). Any of the outputs may be NULL. A missing
/// final flag reads as standard time. Returns 0, or -1 with the error
/// `invalid_datetime`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rata_datetime_parse(
    s: *const c_char,
    unix_secs: *mut i64,
    nanos: *mut u32,
    offset_secs: *mut i32,
    dst: *mut c_int,
    err: *mut rata_error,
) -> c_int {
    unsafe {
        guard(err, -1, || {
            let s = text(s).ok_or_else(|| bad_arg("the datetime"))?;
            let t: RataTime = s.parse().map_err(|e: rata_rs::datetime::ParseError| {
                fail("invalid_datetime", e.to_string())
            })?;
            // Before the epoch, jiff's nanoseconds are negative too.
            let (mut secs, mut ns) = (t.timestamp.as_second(), t.timestamp.subsec_nanosecond());
            if ns < 0 {
                secs -= 1;
                ns += 1_000_000_000;
            }
            if let Some(o) = unix_secs.as_mut() {
                *o = secs;
            }
            if let Some(o) = nanos.as_mut() {
                *o = u32::try_from(ns).unwrap_or(0);
            }
            if let Some(o) = offset_secs.as_mut() {
                *o = t.offset.seconds();
            }
            if let Some(o) = dst.as_mut() {
                *o = c_int::from(t.dst);
            }
            Ok(0)
        })
    }
}
