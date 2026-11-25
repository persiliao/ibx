//! Minimal, dependency-free local date/time formatting.
//!
//! Uses the platform C library directly (`libc` is already required for
//! `config user`), avoiding the much heavier `time`/`chrono` crates and their
//! transitive dependencies. This keeps the release binary small without
//! sacrificing the local-time behaviour the shell helper relied on.
//!
//! Unix has the thread-safe `localtime_r`; the Windows CRT spells the same call
//! `localtime_s` with the two arguments swapped and an error code returned.

use libc::{time, time_t, tm};

/// Local broken-down time for "now".
fn local_now() -> tm {
    let mut now: time_t = 0;
    unsafe {
        time(&mut now);
    }
    let mut broken = unsafe { std::mem::zeroed::<tm>() };
    #[cfg(unix)]
    unsafe {
        libc::localtime_r(&now, &mut broken);
    }
    #[cfg(windows)]
    unsafe {
        libc::localtime_s(&mut broken, &now);
    }
    broken
}

/// Local date as `YYYYMMDD` (used as the default image tag).
pub fn local_date_ymd() -> String {
    let broken = local_now();
    format!(
        "{:04}{:02}{:02}",
        broken.tm_year + 1900,
        broken.tm_mon + 1,
        broken.tm_mday
    )
}

/// Local date-time as `YYYY-MM-DD HH:MM:SS` (used by `ibx init` timestamps).
pub fn local_datetime() -> String {
    let broken = local_now();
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
