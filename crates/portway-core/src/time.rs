//! Timestamp helpers, without process-wide state.

/// The local calendar fields of `t`, or `None` when it has none.
#[doc(hidden)]
pub fn local_tm(t: libc::time_t) -> Option<libc::tm> {
    // SAFETY: `tm` is plain integers (and, on Unix, a pointer) valid at zero.
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    // SAFETY: both are the reentrant form: they fill the caller-owned `tm`
    // and touch no shared static.
    #[cfg(unix)]
    let filled = unsafe { !libc::localtime_r(&t, &mut tm).is_null() };
    #[cfg(windows)]
    let filled = unsafe { libc::localtime_s(&mut tm, &t) == 0 };
    filled.then_some(tm)
}

/// `mktime`: normalizes `tm` in place and answers -1 when it names no time.
#[doc(hidden)]
pub fn make_time(tm: &mut libc::tm) -> libc::time_t {
    #[cfg(windows)]
    unsafe extern "C" {
        // C's `mktime` is an inline wrapper around this one on Windows.
        #[link_name = "_mktime64"]
        fn mktime(tm: *mut libc::tm) -> libc::time_t;
    }
    #[cfg(unix)]
    use libc::mktime;
    // SAFETY: `tm` is a live, exclusive reference for the whole call.
    unsafe { mktime(tm) }
}

pub fn stamp() -> String {
    clock(epoch())
}
/// Unix seconds with the sub-second fraction — the clock `stamp()` reads, and
/// what the recorder stores as `ts_unix`.
pub fn epoch() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}

/// Local `YYYY-MM-DD HH:MM:SS`, from a value `epoch()` produced.
pub fn datetime(ts: f64) -> String {
    format_epoch(ts as i64, true)
}

/// Local `HH:MM:SS` of any epoch second, however old — the stamp the dashboard
/// shows for a row read back out of the database. `stamp()` itself only ever
/// answers for the current second.
pub fn clock(ts: f64) -> String {
    format_epoch(ts as i64, false)
}

/// Where the local day `ts` falls in begins, as unix seconds. `mktime`
/// normalizes the fields it is handed — including `tm_isdst` — so the answer
/// follows the calendar the stamps are printed in, and a day the clocks moved
/// in still starts where a reader would say it did.
pub fn midnight(ts: f64) -> f64 {
    let Some(mut tm) = local_tm(ts as libc::time_t) else {
        return ts;
    };
    tm.tm_hour = 0;
    tm.tm_min = 0;
    tm.tm_sec = 0;
    tm.tm_isdst = -1;
    let start = make_time(&mut tm);
    if start == -1 { ts } else { start as f64 }
}

fn format_epoch(epoch: i64, date: bool) -> String {
    let Some(tm) = local_tm(epoch as libc::time_t) else {
        return if date {
            "0000-00-00 00:00:00".to_string()
        } else {
            "00:00:00".to_string()
        };
    };
    if date {
        format!(
            "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
            i64::from(tm.tm_year) + 1900,
            i64::from(tm.tm_mon) + 1,
            tm.tm_mday,
            tm.tm_hour,
            tm.tm_min,
            tm.tm_sec
        )
    } else {
        format!("{:02}:{:02}:{:02}", tm.tm_hour, tm.tm_min, tm.tm_sec)
    }
}
