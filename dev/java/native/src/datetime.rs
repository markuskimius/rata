//! The rata datetime format, which rata uses for every timestamp it
//! writes: `2026-11-26 14:30:00.000000000 -0400s`, local time with
//! nanoseconds, the UTC offset, and `s` when daylight saving time is in
//! effect (a space when it isn't). Instants cross as seconds since the
//! Unix epoch and nanoseconds, as `java.time.Instant` holds them.

use jni::EnvUnowned;
use jni::objects::{JClass, JLongArray, JString};
use rata_rs::datetime::RataTime;

use crate::{fail, jlongs, jstring, run, string};

/// The time now, in the system's time zone.
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_markuskimius_rata_internal_Native_datetimeNow<'l>(
    mut env: EnvUnowned<'l>,
    _class: JClass<'l>,
) -> JString<'l> {
    run(&mut env, |env| {
        jstring(env, Some(&RataTime::now().to_string()))
    })
}

/// The instant `secs` seconds and `nanos` nanoseconds after the Unix
/// epoch, in the system's time zone.
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_markuskimius_rata_internal_Native_datetimeFormat<'l>(
    mut env: EnvUnowned<'l>,
    _class: JClass<'l>,
    secs: i64,
    nanos: i32,
) -> JString<'l> {
    run(&mut env, |env| {
        let t = jiff::Timestamp::new(secs, nanos)
            .map_err(|e| fail("invalid_datetime", format!("out of range: {e}")))?;
        jstring(env, Some(&RataTime::from_timestamp(t).to_string()))
    })
}

/// Read a rata datetime: [seconds since the Unix epoch, nanoseconds, the
/// UTC offset in seconds, daylight saving time (1 or 0)].
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_markuskimius_rata_internal_Native_datetimeParse<'l>(
    mut env: EnvUnowned<'l>,
    _class: JClass<'l>,
    text: JString<'l>,
) -> JLongArray<'l> {
    run(&mut env, |env| {
        let text = string(env, &text, "the text")?;
        let t: RataTime = text
            .parse()
            .map_err(|e: rata_rs::datetime::ParseError| fail("invalid_datetime", e.to_string()))?;
        jlongs(
            env,
            &[
                t.timestamp.as_second(),
                i64::from(t.timestamp.subsec_nanosecond()),
                i64::from(t.offset.seconds()),
                i64::from(t.dst),
            ],
        )
    })
}
