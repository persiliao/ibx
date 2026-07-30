//! Minimal, dependency-free local date/time formatting.
//!
//! Uses the libc `localtime_r`/`time` calls directly (libc is already required
//! for `config user`), avoiding the much heavier `time`/`chrono` crates and
//! their transitive dependencies. This keeps the release binary small without
//! sacrificing the local-time behaviour the shell helper relied on.

use libc::{localtime_r, time, time_t, tm};

/// Local date as `YYYYMMDD` (used as the default image tag).
pub fn local_date_ymd() -> String {
    let mut now: time_t = 0;
    unsafe {
        time(&mut now);
    }
    let mut broken = unsafe { std::mem::zeroed::<tm>() };
    unsafe {
        localtime_r(&now, &mut broken);
    }
    format!(
        "{:04}{:02}{:02}",
        broken.tm_year + 1900,
        broken.tm_mon + 1,
        broken.tm_mday
    )
}

/// Local date-time as `YYYY-MM-DD HH:MM:SS` (used by `ibx init` timestamps).
pub fn local_datetime() -> String {
    let mut now: time_t = 0;
    unsafe {
        time(&mut now);
    }
    let mut broken = unsafe { std::mem::zeroed::<tm>() };
    unsafe {
        localtime_r(&now, &mut broken);
    }
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
        broken.tm_year + 1900,
        broken.tm_mon + 1,
        broken.tm_mday,
        broken.tm_hour,
        broken.tm_min,
        broken.tm_sec
    )
}
