//! Meeting heads-up (`kitten-assistant calendar URL`): a calendar's iCalendar (.ics) feed, read every 15 minutes, so
//! the kitten counts down to the next meeting a few minutes before it starts. Google Calendar ("secret address in
//! iCal format"), Outlook ("publish calendar", ICS link) and a local .ics file all work.
//!
//! Enough of iCalendar for meetings: single events, DAILY and WEEKLY repeats (INTERVAL, COUNT, UNTIL, BYDAY),
//! EXDATE, moved or canceled single occurrences (RECURRENCE-ID), canceled events. Times with a TZID are taken as
//! local time; all-day events are left out (they are not meetings).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

/// A meeting time: Unix seconds, or a local wall-clock time to turn into one (daylight saving can differ per date).
#[derive(Clone, Copy, Debug, PartialEq)]
enum When {
    Utc(f64),
    Local { days: i64, secs: i64 },
}

#[derive(Clone, Debug, PartialEq)]
struct Rule {
    weekly: bool,
    interval: i64,
    count: Option<i64>,
    until: Option<f64>,
    /// 0 = Monday
    by_day: Vec<i64>,
}

#[derive(Clone, Debug)]
struct Event {
    uid: String,
    summary: String,
    start: When,
    rule: Option<Rule>,
    /// occurrences left out (EXDATE, or moved by a RECURRENCE-ID), in Unix seconds
    skip: Vec<f64>,
    recurrence_id: Option<When>,
    canceled: bool,
}

/// Days since 1970-01-01 of a date (proleptic Gregorian).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { yoe + era * 400 + 1 } else { yoe + era * 400 }, m, d)
}

/// 0 = Monday for days since the epoch (1970-01-01 was a Thursday).
fn weekday(days: i64) -> i64 {
    (days + 3).rem_euclid(7)
}

/// A local wall-clock time as Unix seconds, through Windows' own time zone rules.
fn local_to_unix(days: i64, secs: i64) -> f64 {
    use windows_sys::Win32::Foundation::{FILETIME, SYSTEMTIME};
    use windows_sys::Win32::System::Time::{SystemTimeToFileTime, TzSpecificLocalTimeToSystemTime};
    let (y, m, d) = civil_from_days(days);
    let local = SYSTEMTIME {
        wYear: y as u16,
        wMonth: m as u16,
        wDayOfWeek: 0,
        wDay: d as u16,
        wHour: (secs / 3600) as u16,
        wMinute: (secs / 60 % 60) as u16,
        wSecond: (secs % 60) as u16,
        wMilliseconds: 0,
    };
    let naive = (days * 86400 + secs) as f64;
    unsafe {
        let mut utc: SYSTEMTIME = std::mem::zeroed();
        let mut ft: FILETIME = std::mem::zeroed();
        if TzSpecificLocalTimeToSystemTime(std::ptr::null(), &local, &mut utc) == 0 || SystemTimeToFileTime(&utc, &mut ft) == 0 {
            return naive;
        }
        let t = ((ft.dwHighDateTime as u64) << 32 | ft.dwLowDateTime as u64) as f64 / 10_000_000.0;
        t - 11_644_473_600.0
    }
}

impl When {
    fn unix(self) -> f64 {
        match self {
            When::Utc(t) => t,
            When::Local { days, secs } => local_to_unix(days, secs),
        }
    }

    /// The same time of day `n` days later.
    fn plus_days(self, n: i64) -> When {
        match self {
            When::Utc(t) => When::Utc(t + n as f64 * 86400.0),
            When::Local { days, secs } => When::Local { days: days + n, secs },
        }
    }

    /// Days since the epoch of its date (UTC date for a UTC time).
    fn day(self) -> i64 {
        match self {
            When::Utc(t) => (t / 86400.0).floor() as i64,
            When::Local { days, .. } => days,
        }
    }
}

/// `20261217T150000Z` (UTC) or `20261217T150000` (local); None for a date alone (all day) or a bad value.
fn parse_time(v: &str) -> Option<When> {
    let v = v.trim();
    let (date, rest) = v.split_once('T')?;
    if date.len() != 8 || rest.len() < 6 {
        return None;
    }
    let n = |s: &str| s.parse::<i64>().ok();
    let (y, m, d) = (n(&date[0..4])?, n(&date[4..6])?, n(&date[6..8])?);
    let (hh, mm, ss) = (n(&rest[0..2])?, n(&rest[2..4])?, n(&rest[4..6])?);
    let days = days_from_civil(y, m, d);
    let secs = hh * 3600 + mm * 60 + ss;
    Some(if rest.ends_with('Z') { When::Utc((days * 86400 + secs) as f64) } else { When::Local { days, secs } })
}

fn parse_rule(v: &str) -> Option<Rule> {
    let mut r = Rule { weekly: false, interval: 1, count: None, until: None, by_day: Vec::new() };
    let mut freq = None;
    for part in v.split(';') {
        let (k, val) = part.split_once('=')?;
        match k.to_ascii_uppercase().as_str() {
            "FREQ" => freq = Some(val.to_ascii_uppercase()),
            "INTERVAL" => r.interval = val.parse().ok().filter(|i| *i >= 1)?,
            "COUNT" => r.count = val.parse().ok(),
            // a date alone runs to the end of that day
            "UNTIL" => r.until = parse_time(val).map(When::unix).or_else(|| parse_time(&format!("{val}T235959")).map(When::unix)),
            "BYDAY" => {
                for d in val.split(',') {
                    let code = d.trim().trim_start_matches(|c: char| c == '+' || c == '-' || c.is_ascii_digit());
                    let i = ["MO", "TU", "WE", "TH", "FR", "SA", "SU"].iter().position(|x| x.eq_ignore_ascii_case(code))?;
                    r.by_day.push(i as i64);
                }
            }
            _ => {}
        }
    }
    match freq.as_deref() {
        Some("DAILY") => Some(r),
        Some("WEEKLY") => Some(Rule { weekly: true, ..r }),
        // monthly and yearly repeats are not meetings often enough to handle
        _ => None,
    }
}

/// The lines of an .ics with folded lines joined.
fn unfold(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for l in text.split('\n') {
        let l = l.strip_suffix('\r').unwrap_or(l);
        if (l.starts_with(' ') || l.starts_with('\t')) && !out.is_empty() {
            out.last_mut().unwrap().push_str(&l[1..]);
        } else {
            out.push(l.to_string());
        }
    }
    out
}

fn unescape(v: &str) -> String {
    v.replace("\\n", " ").replace("\\N", " ").replace("\\,", ",").replace("\\;", ";").replace("\\\\", "\\")
}

fn parse(text: &str) -> Vec<Event> {
    let mut events = Vec::new();
    let mut cur: Option<Event> = None;
    let mut all_day = false;
    for line in unfold(text) {
        let Some((head, value)) = line.split_once(':') else { continue };
        let mut parts = head.split(';');
        let name = parts.next().unwrap_or("").to_ascii_uppercase();
        let date_only = parts.any(|p| p.eq_ignore_ascii_case("VALUE=DATE"));
        match name.as_str() {
            "BEGIN" if value.eq_ignore_ascii_case("VEVENT") => {
                cur = Some(Event { uid: String::new(), summary: String::new(), start: When::Utc(0.0), rule: None, skip: Vec::new(), recurrence_id: None, canceled: false });
                all_day = false;
            }
            "END" if value.eq_ignore_ascii_case("VEVENT") => {
                if let Some(e) = cur.take() {
                    if !all_day && e.start != When::Utc(0.0) {
                        events.push(e);
                    }
                }
            }
            _ => {
                let Some(e) = cur.as_mut() else { continue };
                match name.as_str() {
                    "UID" => e.uid = value.trim().to_string(),
                    "SUMMARY" => e.summary = unescape(value.trim()),
                    "DTSTART" => match parse_time(value) {
                        Some(w) if !date_only => e.start = w,
                        _ => all_day = true,
                    },
                    "RRULE" => e.rule = parse_rule(value.trim()),
                    "EXDATE" => e.skip.extend(value.split(',').filter_map(parse_time).map(When::unix)),
                    "RECURRENCE-ID" => e.recurrence_id = parse_time(value),
                    "STATUS" => e.canceled = value.trim().eq_ignore_ascii_case("CANCELLED"),
                    _ => {}
                }
            }
        }
    }
    // a moved or canceled occurrence replaces its slot in the series
    let moved: Vec<(String, f64)> = events.iter().filter_map(|e| e.recurrence_id.map(|r| (e.uid.clone(), r.unix()))).collect();
    for e in events.iter_mut().filter(|e| e.recurrence_id.is_none()) {
        e.skip.extend(moved.iter().filter(|(uid, _)| *uid == e.uid).map(|(_, t)| *t));
    }
    events.retain(|e| !e.canceled);
    events
}

/// Every start of `e` from `from` to `to` (Unix seconds).
fn starts(e: &Event, from: f64, to: f64) -> Vec<f64> {
    let skipped = |t: f64| e.skip.iter().any(|s| (s - t).abs() < 1.0);
    let Some(r) = &e.rule else {
        let t = e.start.unix();
        return if t >= from && t <= to && !skipped(t) { vec![t] } else { Vec::new() };
    };
    let first = e.start.day();
    // the week the series starts in (from its Monday), for INTERVAL on weekly repeats
    let week0 = first - weekday(first);
    let days: Vec<i64> = if r.by_day.is_empty() { vec![weekday(first)] } else { r.by_day.clone() };
    let mut out = Vec::new();
    let mut n = 0i64;
    // at most ~30 years of days; stops at `to`
    for k in 0..11_000i64 {
        let w = e.start.plus_days(k);
        let day = first + k;
        let on = if r.weekly {
            ((day - week0) / 7) % r.interval == 0 && days.contains(&weekday(day))
        } else {
            k % r.interval == 0
        };
        if !on {
            continue;
        }
        let t = w.unix();
        if r.until.is_some_and(|u| t > u) || t > to {
            break;
        }
        n += 1;
        if r.count.is_some_and(|c| n > c) {
            break;
        }
        if t >= from && !skipped(t) {
            out.push(t);
        }
    }
    out
}

/// The next meeting starting after `now` and within `ahead` seconds: (start, title).
fn next(events: &[Event], now: f64, ahead: f64) -> Option<(f64, String)> {
    events
        .iter()
        .flat_map(|e| starts(e, now, now + ahead).into_iter().map(move |t| (t, e.summary.clone())))
        .min_by(|a, b| a.0.total_cmp(&b.0))
}

static EVENTS: Mutex<Vec<Event>> = Mutex::new(Vec::new());
static STARTED: AtomicBool = AtomicBool::new(false);
static SOURCE: Mutex<String> = Mutex::new(String::new());

/// Follow this calendar (a URL or a file); empty stops. The reading thread starts the first time.
pub fn set(source: &str) {
    *SOURCE.lock().unwrap_or_else(|e| e.into_inner()) = source.trim().to_string();
    if source.trim().is_empty() {
        EVENTS.lock().unwrap_or_else(|e| e.into_inner()).clear();
        return;
    }
    if !STARTED.swap(true, Ordering::SeqCst) {
        std::thread::spawn(|| loop {
            let src = SOURCE.lock().unwrap_or_else(|e| e.into_inner()).clone();
            if !src.is_empty() {
                match read(&src) {
                    Ok(text) => *EVENTS.lock().unwrap_or_else(|e| e.into_inner()) = parse(&text),
                    Err(e) => crate::log(&format!("calendar: {e}")),
                }
            }
            std::thread::sleep(std::time::Duration::from_secs(15 * 60));
        });
    }
}

/// The calendar's text: fetched for a URL, read for a file.
pub fn read(src: &str) -> Result<String, String> {
    let lower = src.to_ascii_lowercase();
    let src = if lower.starts_with("webcal://") { format!("https://{}", &src[9..]) } else { src.to_string() };
    let bytes = if src.to_ascii_lowercase().starts_with("http") {
        crate::update::curl(&[&src])?
    } else {
        std::fs::read(&src).map_err(|e| format!("{src}: {e}"))?
    };
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// The next meeting within `ahead` seconds of `now`: (start, title).
pub fn upcoming(now: f64, ahead: f64) -> Option<(f64, String)> {
    next(&EVENTS.lock().unwrap_or_else(|e| e.into_inner()), now, ahead)
}

/// How many events the calendar text holds and the next one in a week (for `calendar test`).
pub fn check(text: &str, now: f64) -> (usize, Option<(f64, String)>) {
    let events = parse(text);
    (events.len(), next(&events, now, 7.0 * 86400.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    const ICS: &str = "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:a\r\nSUMMARY:Stand\r\n  up\r\nDTSTART:20261216T160000Z\r\nRRULE:FREQ=WEEKLY;BYDAY=MO,WE,FR\r\nEXDATE:20261218T160000Z\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:a\r\nRECURRENCE-ID:20261221T160000Z\r\nSUMMARY:Stand up (moved)\r\nDTSTART:20261221T170000Z\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:b\r\nSUMMARY:Holiday\r\nDTSTART;VALUE=DATE:20261217\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:c\r\nSUMMARY:Gone\r\nSTATUS:CANCELLED\r\nDTSTART:20261217T120000Z\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";

    fn utc(y: i64, m: i64, d: i64, h: i64) -> f64 {
        (days_from_civil(y, m, d) * 86400 + h * 3600) as f64
    }

    #[test]
    fn dates_round_trip() {
        assert_eq!(days_from_civil(1970, 1, 1), 0);
        assert_eq!(civil_from_days(days_from_civil(2026, 12, 17)), (2026, 12, 17));
        assert_eq!(weekday(days_from_civil(2026, 12, 17)), 3, "a Thursday");
    }

    #[test]
    fn repeats_skips_and_moves() {
        let ev = parse(ICS);
        assert_eq!(ev.len(), 2, "the all-day and the canceled ones are left out");
        assert_eq!(ev[0].summary, "Stand up", "folded lines are joined");
        // Thu 17th noon: Fri 18th is skipped, so the next is the moved Monday one at 17:00
        let (t, title) = next(&ev, utc(2026, 12, 17, 12), 7.0 * 86400.0).unwrap();
        assert_eq!((t, title.as_str()), (utc(2026, 12, 21, 17), "Stand up (moved)"));
        // after that, Wednesday 23rd at 16:00
        assert_eq!(next(&ev, utc(2026, 12, 21, 18), 7.0 * 86400.0).unwrap().0, utc(2026, 12, 23, 16));
        assert!(next(&ev, utc(2026, 12, 17, 12), 3600.0).is_none(), "nothing in the next hour");
    }

    #[test]
    fn rules_parse() {
        let r = parse_rule("FREQ=WEEKLY;INTERVAL=2;BYDAY=TU;COUNT=3").unwrap();
        assert!(r.weekly && r.interval == 2 && r.count == Some(3) && r.by_day == vec![1]);
        assert!(parse_rule("FREQ=MONTHLY;BYMONTHDAY=1").is_none());
        // every other Tuesday, three times, from Tue 1 Dec 2026
        let e = Event { uid: "x".into(), summary: "x".into(), start: When::Utc(utc(2026, 12, 1, 9)), rule: Some(r), skip: vec![], recurrence_id: None, canceled: false };
        assert_eq!(starts(&e, 0.0, utc(2027, 6, 1, 0)), vec![utc(2026, 12, 1, 9), utc(2026, 12, 15, 9), utc(2026, 12, 29, 9)]);
    }
}
