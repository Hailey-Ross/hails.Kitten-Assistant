//! Meeting heads-up (`kitten-assistant calendar URL`): a calendar's iCalendar (.ics) feed, read every 15 minutes, so
//! the kitten counts down to the next meeting a few minutes before it starts. Google Calendar ("secret address in
//! iCal format"), Outlook ("publish calendar", ICS link) and a local .ics file all work.
//!
//! Enough of iCalendar for meetings: single events, DAILY and WEEKLY repeats (INTERVAL, COUNT, UNTIL, BYDAY),
//! EXDATE, moved or canceled single occurrences (RECURRENCE-ID), canceled events. A time with a TZID goes by that
//! time zone's own rules, which the feed carries (VTIMEZONE); a zone it doesn't define is taken as local time. All-day
//! events are left out (they are not meetings).

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

/// A meeting time: Unix seconds, or a wall-clock time to turn into one (daylight saving can differ per date), in the
/// feed's time zone or, without one, the PC's.
#[derive(Clone, Debug, PartialEq)]
enum When {
    Utc(f64),
    Local { days: i64, secs: i64, zone: Option<Arc<Zone>> },
}

/// A time zone as the feed defines it: when each standard or daylight time begins, and its offset.
#[derive(Clone, Debug, Default, PartialEq)]
struct Zone {
    changes: Vec<Change>,
}

/// One STANDARD or DAYLIGHT part of a VTIMEZONE. Its times are wall-clock seconds since 1970, by the old offset.
#[derive(Clone, Debug, Default, PartialEq)]
struct Change {
    begins: i64,
    /// more single dates (RDATE)
    also: Vec<i64>,
    from: i64,
    to: i64,
    yearly: Option<Yearly>,
}

/// A change that comes every year: "the second Sunday of March".
#[derive(Clone, Debug, PartialEq)]
struct Yearly {
    month: i64,
    /// 0 = Monday, and which one in the month (1 the first, -1 the last); None: the day of the month it began on
    day: Option<(i64, i64)>,
    /// only these days of the month (another way to say "the second Sunday": a Sunday from 8 to 14)
    month_days: Vec<i64>,
    until: Option<f64>,
}

impl Change {
    /// The last time it began at or before `wall`.
    fn last(&self, wall: i64) -> Option<i64> {
        let single = std::iter::once(self.begins).chain(self.also.iter().copied()).filter(|t| *t <= wall).max();
        let Some(y) = &self.yearly else { return single };
        let (year, ..) = civil_from_days(wall.div_euclid(86400));
        let yearly = [year, year - 1].into_iter().filter_map(|year| {
            let t = y.date(year, civil_from_days(self.begins.div_euclid(86400)).2)? * 86400 + self.begins.rem_euclid(86400);
            (t <= wall && t >= self.begins && y.until.is_none_or(|u| (t - self.from) as f64 <= u)).then_some(t)
        });
        // past its UNTIL it began for the last time some years ago
        let ended = y.until.filter(|u| *u < (wall - self.from) as f64).and_then(|u| {
            let end = u as i64 + self.from;
            let (year, ..) = civil_from_days(end.div_euclid(86400));
            [year, year - 1].into_iter().filter_map(|year| Some(y.date(year, civil_from_days(self.begins.div_euclid(86400)).2)? * 86400 + self.begins.rem_euclid(86400))).filter(|t| *t <= end && *t >= self.begins).max()
        });
        yearly.chain(ended).chain(single).max()
    }
}

impl Yearly {
    /// The day it falls on in `year` (days since 1970); `first` is the day of the month it began on.
    fn date(&self, year: i64, first: i64) -> Option<i64> {
        let start = days_from_civil(year, self.month, 1);
        let next = if self.month == 12 { days_from_civil(year + 1, 1, 1) } else { days_from_civil(year, self.month + 1, 1) };
        let Some((weekday_, nth)) = self.day else { return Some(start + self.month_days.first().copied().unwrap_or(first) - 1).filter(|d| *d < next) };
        let mut days = (start..next).filter(|d| weekday(*d) == weekday_ && (self.month_days.is_empty() || self.month_days.contains(&(d - start + 1))));
        if nth < 0 { days.rev().nth((-nth - 1) as usize) } else { days.nth((nth.max(1) - 1) as usize) }
    }
}

impl Zone {
    /// Its offset from UTC in seconds at a wall-clock time.
    fn offset(&self, wall: i64) -> i64 {
        let now = self.changes.iter().filter_map(|c| c.last(wall).map(|t| (t, c.to))).max_by_key(|x| x.0);
        now.map(|x| x.1).or_else(|| self.changes.iter().min_by_key(|c| c.begins).map(|c| c.from)).unwrap_or(0)
    }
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
    fn unix(&self) -> f64 {
        match self {
            When::Utc(t) => *t,
            When::Local { days, secs, zone: None } => local_to_unix(*days, *secs),
            When::Local { days, secs, zone: Some(z) } => {
                let wall = days * 86400 + secs;
                (wall - z.offset(wall)) as f64
            }
        }
    }

    /// The same time of day `n` days later.
    fn plus_days(&self, n: i64) -> When {
        match self {
            When::Utc(t) => When::Utc(t + n as f64 * 86400.0),
            When::Local { days, secs, zone } => When::Local { days: days + n, secs: *secs, zone: zone.clone() },
        }
    }

    /// Days since the epoch of its date (UTC date for a UTC time).
    fn day(&self) -> i64 {
        match self {
            When::Utc(t) => (t / 86400.0).floor() as i64,
            When::Local { days, .. } => *days,
        }
    }
}

/// `20261217T150000Z` (UTC) or `20261217T150000` (in `zone`, else local); None for a date alone (all day) or a bad
/// value.
fn parse_time(v: &str, zone: Option<&Arc<Zone>>) -> Option<When> {
    let v = v.trim();
    // the slices below go by byte
    if !v.is_ascii() {
        return None;
    }
    let (date, rest) = v.split_once('T')?;
    if date.len() != 8 || rest.len() < 6 {
        return None;
    }
    let n = |s: &str| s.parse::<i64>().ok();
    let (y, m, d) = (n(&date[0..4])?, n(&date[4..6])?, n(&date[6..8])?);
    let (hh, mm, ss) = (n(&rest[0..2])?, n(&rest[2..4])?, n(&rest[4..6])?);
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) || !(0..24).contains(&hh) || !(0..60).contains(&mm) || !(0..=60).contains(&ss) {
        return None;
    }
    let days = days_from_civil(y, m, d);
    let secs = hh * 3600 + mm * 60 + ss.min(59);
    Some(if rest.ends_with('Z') { When::Utc((days * 86400 + secs) as f64) } else { When::Local { days, secs, zone: zone.cloned() } })
}

/// `-0500` or `+053000`, in seconds.
fn parse_offset(v: &str) -> Option<i64> {
    let v = v.trim();
    let (sign, digits) = match v.strip_prefix('-') {
        Some(d) => (-1, d),
        None => (1, v.strip_prefix('+').unwrap_or(v)),
    };
    if !matches!(digits.len(), 4 | 6) || !digits.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let n = |i: usize| digits.get(i..i + 2).and_then(|s| s.parse::<i64>().ok()).unwrap_or(0);
    Some(sign * (n(0) * 3600 + n(2) * 60 + n(4)))
}

/// A weekday code with its place in the month: `2SU`, `-1SU`, `MO` (place 0).
fn parse_day(v: &str) -> Option<(i64, i64)> {
    let v = v.trim();
    let at = v.find(|c: char| c.is_ascii_alphabetic())?;
    let i = ["MO", "TU", "WE", "TH", "FR", "SA", "SU"].iter().position(|x| x.eq_ignore_ascii_case(&v[at..]))?;
    Some((i as i64, if at == 0 { 0 } else { v[..at].parse().ok()? }))
}

/// The RRULE of a time zone's change: FREQ=YEARLY with a month.
fn parse_yearly(v: &str) -> Option<Yearly> {
    let mut y = Yearly { month: 0, day: None, month_days: Vec::new(), until: None };
    for part in v.trim().split(';') {
        let (k, val) = part.split_once('=')?;
        match k.to_ascii_uppercase().as_str() {
            "FREQ" if !val.eq_ignore_ascii_case("YEARLY") => return None,
            "BYMONTH" => y.month = val.parse().ok().filter(|m| (1..=12).contains(m))?,
            "BYDAY" => y.day = Some(parse_day(val)?),
            "BYMONTHDAY" => y.month_days = val.split(',').filter_map(|d| d.trim().parse().ok()).filter(|d| (1..=31).contains(d)).collect(),
            "UNTIL" => y.until = parse_time(val, None).or_else(|| parse_time(&format!("{val}T235959Z"), None)).map(|w| w.unix()),
            _ => {}
        }
    }
    (y.month > 0).then_some(y)
}

/// One content line: its name, its parameters and its value (a quoted parameter may hold `:` and `;`).
fn split_line(line: &str) -> Option<(String, Vec<(String, String)>, &str)> {
    let mut quoted = false;
    let mut cuts = Vec::new();
    let mut end = None;
    for (i, c) in line.char_indices() {
        match c {
            '"' => quoted = !quoted,
            ';' if !quoted => cuts.push(i),
            ':' if !quoted => {
                end = Some(i);
                break;
            }
            _ => {}
        }
    }
    let end = end?;
    cuts.push(end);
    let name = line[..cuts[0]].trim().to_ascii_uppercase();
    let params = cuts.windows(2).filter_map(|w| line[w[0] + 1..w[1]].split_once('=')).map(|(k, v)| (k.trim().to_ascii_uppercase(), v.trim().trim_matches('"').to_string())).collect();
    Some((name, params, &line[end + 1..]))
}

/// The feed's time zones by name (TZID).
fn zones(lines: &[String]) -> HashMap<String, Arc<Zone>> {
    let mut out = HashMap::new();
    let mut zone: Option<(String, Zone)> = None;
    let mut change: Option<Change> = None;
    let wall = |v: &str| match parse_time(v, None) {
        Some(When::Local { days, secs, .. }) => Some(days * 86400 + secs),
        Some(When::Utc(t)) => Some(t as i64),
        None => None,
    };
    for line in lines {
        let Some((name, _, value)) = split_line(line) else { continue };
        let v = value.trim();
        match (name.as_str(), v.to_ascii_uppercase().as_str()) {
            ("BEGIN", "VTIMEZONE") => zone = Some(Default::default()),
            ("BEGIN", "STANDARD" | "DAYLIGHT") if zone.is_some() => change = Some(Change { begins: i64::MIN, ..Default::default() }),
            ("END", "STANDARD" | "DAYLIGHT") => {
                if let (Some((_, z)), Some(c)) = (zone.as_mut(), change.take().filter(|c| c.begins != i64::MIN)) {
                    z.changes.push(c);
                }
            }
            ("END", "VTIMEZONE") => {
                if let Some((id, z)) = zone.take().filter(|(id, z)| !id.is_empty() && !z.changes.is_empty()) {
                    out.insert(id, Arc::new(z));
                }
            }
            _ => match (change.as_mut(), zone.as_mut(), name.as_str()) {
                (Some(c), _, "DTSTART") => c.begins = wall(v).unwrap_or(i64::MIN),
                (Some(c), _, "RDATE") => c.also.extend(v.split(',').filter_map(wall)),
                (Some(c), _, "TZOFFSETFROM") => c.from = parse_offset(v).unwrap_or(0),
                (Some(c), _, "TZOFFSETTO") => c.to = parse_offset(v).unwrap_or(0),
                (Some(c), _, "RRULE") => c.yearly = parse_yearly(v),
                (None, Some((id, _)), "TZID") => *id = v.trim_matches('"').to_string(),
                _ => {}
            },
        }
    }
    out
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
            "UNTIL" => r.until = parse_time(val, None).or_else(|| parse_time(&format!("{val}T235959"), None)).map(|w| w.unix()),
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
    let lines = unfold(text);
    let zones = zones(&lines);
    for line in &lines {
        let Some((name, params, value)) = split_line(line) else { continue };
        let param = |k: &str| params.iter().find(|p| p.0 == k).map(|p| p.1.as_str());
        let date_only = param("VALUE").is_some_and(|v| v.eq_ignore_ascii_case("DATE"));
        let zone = param("TZID").and_then(|id| zones.get(id));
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
                    "DTSTART" => match parse_time(value, zone) {
                        Some(w) if !date_only => e.start = w,
                        _ => all_day = true,
                    },
                    "RRULE" => e.rule = parse_rule(value.trim()),
                    "EXDATE" => e.skip.extend(value.split(',').filter_map(|v| parse_time(v, zone)).map(|w| w.unix())),
                    "RECURRENCE-ID" => e.recurrence_id = parse_time(value, zone),
                    "STATUS" => e.canceled = value.trim().eq_ignore_ascii_case("CANCELLED"),
                    _ => {}
                }
            }
        }
    }
    // a moved or canceled occurrence replaces its slot in the series
    let moved: Vec<(String, f64)> = events.iter().filter_map(|e| e.recurrence_id.as_ref().map(|r| (e.uid.clone(), r.unix()))).collect();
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
            // "every weekday" can also be written as DAILY on Monday to Friday
            k % r.interval == 0 && (r.by_day.is_empty() || r.by_day.contains(&weekday(day)))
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
static READER: OnceLock<std::thread::Thread> = OnceLock::new();
static SOURCE: Mutex<String> = Mutex::new(String::new());

/// Follow this calendar (a URL or a file); empty stops. The old one's meetings go at once and the new one is read right
/// away. The reading thread starts the first time.
pub fn set(source: &str) {
    let source = source.trim();
    {
        // both under SOURCE's lock, like the reader: a slow read of the old calendar can't come back afterward
        let mut s = SOURCE.lock().unwrap_or_else(|e| e.into_inner());
        *s = source.to_string();
        EVENTS.lock().unwrap_or_else(|e| e.into_inner()).clear();
    }
    if let Some(t) = READER.get() {
        t.unpark();
    } else if !source.is_empty() {
        let reader = std::thread::Builder::new().name("calendar".into()).spawn(|| loop {
            let src = SOURCE.lock().unwrap_or_else(|e| e.into_inner()).clone();
            if !src.is_empty() {
                match read(&src) {
                    Ok(text) => {
                        let events = parse(&text);
                        let now = SOURCE.lock().unwrap_or_else(|e| e.into_inner());
                        if *now == src {
                            *EVENTS.lock().unwrap_or_else(|e| e.into_inner()) = events;
                        }
                    }
                    Err(e) => crate::log(&format!("calendar: {e}")),
                }
            }
            std::thread::park_timeout(std::time::Duration::from_secs(15 * 60));
        });
        match reader {
            Ok(h) => {
                let _ = READER.set(h.thread().clone());
            }
            Err(e) => crate::log(&format!("calendar: {e}")),
        }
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

    /// New York as Google writes it, and the same rules as Outlook does (from 1601).
    const NEW_YORK: &str = "BEGIN:VTIMEZONE\r\nTZID:America/New_York\r\nBEGIN:DAYLIGHT\r\nTZOFFSETFROM:-0500\r\nTZOFFSETTO:-0400\r\nTZNAME:EDT\r\nDTSTART:20070311T020000\r\nRRULE:FREQ=YEARLY;BYMONTH=3;BYDAY=2SU\r\nEND:DAYLIGHT\r\nBEGIN:STANDARD\r\nTZOFFSETFROM:-0400\r\nTZOFFSETTO:-0500\r\nTZNAME:EST\r\nDTSTART:20071104T020000\r\nRRULE:FREQ=YEARLY;BYMONTH=11;BYDAY=1SU\r\nEND:STANDARD\r\nEND:VTIMEZONE\r\n";
    const EASTERN: &str = "BEGIN:VTIMEZONE\r\nTZID:Eastern: \r\nEND:VTIMEZONE\r\nBEGIN:VTIMEZONE\r\nTZID:Eastern Standard Time\r\nBEGIN:STANDARD\r\nDTSTART:16010101T020000\r\nTZOFFSETFROM:-0400\r\nTZOFFSETTO:-0500\r\nRRULE:FREQ=YEARLY;INTERVAL=1;BYDAY=1SU;BYMONTH=11\r\nEND:STANDARD\r\nBEGIN:DAYLIGHT\r\nDTSTART:16010101T020000\r\nTZOFFSETFROM:-0500\r\nTZOFFSETTO:-0400\r\nRRULE:FREQ=YEARLY;INTERVAL=1;BYDAY=2SU;BYMONTH=3\r\nEND:DAYLIGHT\r\nEND:VTIMEZONE\r\n";

    fn event(lines: &str) -> String {
        format!("BEGIN:VEVENT\r\nUID:z\r\nSUMMARY:Sync\r\n{lines}\r\nEND:VEVENT\r\n")
    }

    #[test]
    fn a_meeting_in_another_time_zone() {
        for (zone, id) in [(NEW_YORK, "America/New_York"), (EASTERN, "\"Eastern Standard Time\"")] {
            // 9:00 in New York: 14:00 UTC in winter, 13:00 in summer, whatever this PC's zone is
            for (day, at) in [("20261217", utc(2026, 12, 17, 14)), ("20260701", utc(2026, 7, 1, 13)), ("20260308", utc(2026, 3, 8, 13)), ("20260307", utc(2026, 3, 7, 14)), ("20261101", utc(2026, 11, 1, 14)), ("20261031", utc(2026, 10, 31, 13)), ("20270105", utc(2027, 1, 5, 14))] {
                let ev = parse(&format!("{zone}{}", event(&format!("DTSTART;TZID={id}:{day}T090000"))));
                assert_eq!(ev[0].start.unix(), at, "{id} {day}");
            }
        }
        // a weekly meeting keeps its wall-clock time over the change, and EXDATE goes by the zone too
        let ev = parse(&format!("{}{NEW_YORK}", event("DTSTART;TZID=America/New_York:20261026T090000\r\nRRULE:FREQ=WEEKLY\r\nEXDATE;TZID=America/New_York:20261109T090000")));
        assert_eq!(starts(&ev[0], 0.0, utc(2026, 11, 17, 0)), vec![utc(2026, 10, 26, 13), utc(2026, 11, 2, 14), utc(2026, 11, 16, 14)]);
        // a zone the feed doesn't define is local time, as before
        let ev = parse(&event("DTSTART;TZID=Nowhere:20261217T090000"));
        assert_eq!(ev[0].start.unix(), local_to_unix(days_from_civil(2026, 12, 17), 9 * 3600));
    }

    #[test]
    fn zones_without_or_with_ended_daylight_time() {
        let tokyo = "BEGIN:VTIMEZONE\nTZID:Asia/Tokyo\nBEGIN:STANDARD\nTZOFFSETFROM:+0900\nTZOFFSETTO:+0900\nDTSTART:19700101T000000\nEND:STANDARD\nEND:VTIMEZONE\n";
        let ev = parse(&format!("{tokyo}{}", event("DTSTART;TZID=Asia/Tokyo:20261217T090000")));
        assert_eq!(ev[0].start.unix(), utc(2026, 12, 17, 0));
        // summer time on the last Sunday of March and October until 2014, then +0300 for good
        let old = "BEGIN:VTIMEZONE\nTZID:X\nBEGIN:DAYLIGHT\nTZOFFSETFROM:+0200\nTZOFFSETTO:+0300\nDTSTART:20000326T020000\nRRULE:FREQ=YEARLY;BYMONTH=3;BYDAY=-1SU;UNTIL=20140330T000000Z\nEND:DAYLIGHT\nBEGIN:STANDARD\nTZOFFSETFROM:+0300\nTZOFFSETTO:+0200\nDTSTART:20001029T030000\nRRULE:FREQ=YEARLY;BYMONTH=10;BYDAY=-1SU;UNTIL=20131027T000000Z\nEND:STANDARD\nEND:VTIMEZONE\n";
        for (day, at) in [("20130701", utc(2013, 7, 1, 6)), ("20131201", utc(2013, 12, 1, 7)), ("20261217", utc(2026, 12, 17, 6))] {
            let ev = parse(&format!("{old}{}", event(&format!("DTSTART;TZID=X:{day}T090000"))));
            assert_eq!(ev[0].start.unix(), at, "{day}");
        }
        assert_eq!((parse_offset("-0330"), parse_offset("+05"), parse_offset("0100")), (Some(-12600), None, Some(3600)));
    }

    #[test]
    fn every_weekday_skips_the_weekend() {
        // from Friday 18 Dec 2026, two times: that Friday and the Monday after
        let ev = parse(&event("DTSTART:20261218T160000Z\r\nRRULE:FREQ=DAILY;BYDAY=MO,TU,WE,TH,FR;COUNT=2"));
        assert_eq!(starts(&ev[0], 0.0, utc(2027, 1, 1, 0)), vec![utc(2026, 12, 18, 16), utc(2026, 12, 21, 16)]);
    }

    #[test]
    fn a_garbled_calendar_is_harmless() {
        for bad in ["20261217T1\u{e9}0000Z", "2026\u{e9}17T100000", "20269917T100000Z", "20261217T996000", "T", "\u{1f431}", "-0261217T-1-1-1Z"] {
            assert_eq!(parse_time(bad, None), None, "{bad}");
            let _ = parse(&event(&format!("DTSTART;TZID=\"\u{e9}:RRULE:{bad}\r\nDTSTART:{bad}\r\nEXDATE:{bad},{bad}\r\nRRULE:FREQ=WEEKLY;BYDAY=\u{e9}MO;UNTIL={bad}")));
            let _ = parse(&format!("BEGIN:VTIMEZONE\nTZID:X\nBEGIN:STANDARD\nDTSTART:{bad}\nTZOFFSETTO:{bad}\nRRULE:FREQ=YEARLY;BYMONTH=2;BYDAY=9SU;BYMONTHDAY=31\nEND:STANDARD\nEND:VTIMEZONE\n{}", event("DTSTART;TZID=X:20261217T090000")));
        }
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
