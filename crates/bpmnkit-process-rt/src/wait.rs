//! Waits resolved to concrete deadlines, subscriptions and task ids.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::Value;
use tokio::time::Instant;

use crate::api::{Timer, Wait};
use crate::vars::Cx;

/// A wait whose FEEL arguments were evaluated when the token started waiting.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Armed {
    Timer {
        at: Instant,
        /// Repetition period and the repetitions left after this one (`None`: unbounded). Only a
        /// non-interrupting boundary repeats; a catch event stops at the first.
        repeat: Option<(Duration, Option<u32>)>,
    },
    Message {
        name: String,
        key: Option<String>,
    },
    Task {
        id: u64,
        name: &'static str,
    },
}

/// Furthest deadline a timer may have, 100 000 years. Arguments come from variables, and larger
/// values overflow `Instant`, `SystemTime` and epoch-millisecond arithmetic.
const MAX_TIMER_SECS: u64 = 100_000 * 365 * 86_400;

/// Pairs a tokio `Instant` with the wall clock at instance start. Timer deadlines are tokio
/// instants (so paused-time tests are instant); date timers and snapshots go through the pair.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Clock {
    pub instant: Instant,
    pub system: SystemTime,
}

impl Clock {
    pub fn start() -> Self {
        Clock {
            instant: Instant::now(),
            system: SystemTime::now(),
        }
    }

    /// The tokio instant for a wall-clock time; times already past map to an instant before now.
    pub fn instant_of(&self, t: SystemTime) -> Instant {
        match t.duration_since(self.system) {
            Ok(ahead) => self.instant + ahead,
            Err(e) => self
                .instant
                .checked_sub(e.duration())
                .unwrap_or(self.instant),
        }
    }

    /// Wall-clock millis since the epoch for a deadline (snapshots).
    pub fn millis_of(&self, at: Instant) -> u64 {
        let sys = if at >= self.instant {
            self.system + (at - self.instant)
        } else {
            self.system - (self.instant - at)
        };
        sys.duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_millis() as u64)
    }
}

/// Evaluates a wait's arguments in the token's scope.
pub(crate) fn arm(
    wait: &Wait,
    cx: &Cx<'_>,
    clock: &Clock,
    next_task: &mut u64,
) -> Result<Armed, String> {
    match wait {
        Wait::Timer(t) => arm_timer(t, cx, clock),
        Wait::Message { name, key } => {
            let name = match cx.eval_arg(*name) {
                Value::String(s) => s,
                other => return Err(format!("message name must be a string, got {other}")),
            };
            let key = match key.map(|k| cx.eval_arg(k)) {
                None | Some(Value::Null) => None,
                Some(v) => Some(correlation_key(&v)),
            };
            Ok(Armed::Message { name, key })
        }
        Wait::UserTask { name } => {
            let id = *next_task;
            *next_task += 1;
            Ok(Armed::Task { id, name })
        }
    }
}

fn arm_timer(t: &Timer, cx: &Cx<'_>, clock: &Clock) -> Result<Armed, String> {
    let now = Instant::now();
    match t {
        Timer::Duration(a) => {
            let d = parse_duration(&text(&cx.eval_arg(*a))?)?;
            Ok(Armed::Timer {
                at: now + d,
                repeat: None,
            })
        }
        Timer::Date(a) => {
            let t = parse_date_time(&text(&cx.eval_arg(*a))?)?;
            Ok(Armed::Timer {
                at: clock.instant_of(t),
                repeat: None,
            })
        }
        Timer::Cycle(a) => {
            let (reps, d) = parse_cycle(&text(&cx.eval_arg(*a))?)?;
            Ok(Armed::Timer {
                at: now + d,
                repeat: Some((d, reps.map(|n| n.saturating_sub(1)))),
            })
        }
    }
}

/// FEEL durations and date-times convert to their ISO 8601 text, so one parser serves literals,
/// strings and FEEL temporal values.
fn text(v: &Value) -> Result<String, String> {
    match v {
        Value::String(s) => Ok(s.clone()),
        other => Err(format!("expected an ISO 8601 string, got {other}")),
    }
}

/// Correlation keys compare as text: `42` and `"42"` are the same key.
pub(crate) fn correlation_key(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

/// `PT5M`, `P1DT2H`, `PT1.5S`. Years and months count 365 and 30 days: a timer has no calendar
/// to anchor them to.
pub(crate) fn parse_duration(s: &str) -> Result<Duration, String> {
    let bad = || format!("invalid ISO 8601 duration {s:?}");
    let body = s.trim().strip_prefix('P').ok_or_else(bad)?;
    let (date, time) = match body.split_once('T') {
        Some((d, t)) => (d, Some(t)),
        None => (body, None),
    };
    if body.is_empty() || time == Some("") {
        return Err(bad());
    }
    let mut total = 0f64;
    for (part, units) in [
        (
            date,
            &[
                ('Y', 365.0 * 86400.0),
                ('M', 30.0 * 86400.0),
                ('W', 7.0 * 86400.0),
                ('D', 86400.0),
            ][..],
        ),
        (
            time.unwrap_or(""),
            &[('H', 3600.0), ('M', 60.0), ('S', 1.0)][..],
        ),
    ] {
        let mut num = String::new();
        let mut last = 0usize;
        for c in part.chars() {
            if c.is_ascii_digit() || c == '.' {
                num.push(c);
                continue;
            }
            let pos = units.iter().position(|(u, _)| *u == c).ok_or_else(bad)?;
            if pos < last || num.is_empty() {
                return Err(bad());
            }
            last = pos + 1;
            total += num.parse::<f64>().map_err(|_| bad())? * units[pos].1;
            num.clear();
        }
        if !num.is_empty() {
            return Err(bad());
        }
    }
    if total > MAX_TIMER_SECS as f64 {
        return Err(format!("ISO 8601 duration {s:?} is out of range"));
    }
    Ok(Duration::from_secs_f64(total))
}

/// `R3/PT10S` or `R/PT10S`: the repetition count (`None`: unbounded) and the period.
pub(crate) fn parse_cycle(s: &str) -> Result<(Option<u32>, Duration), String> {
    let bad = || format!("invalid ISO 8601 repeating interval {s:?}");
    let (r, d) = s.trim().split_once('/').ok_or_else(bad)?;
    let count = r.strip_prefix('R').ok_or_else(bad)?;
    let reps = if count.is_empty() {
        None
    } else {
        Some(count.parse::<u32>().map_err(|_| bad())?)
    };
    Ok((reps, parse_duration(d)?))
}

/// RFC 3339 date-time (`2026-12-24T18:00:00Z`, `+01:00`, fractions); a bare date is midnight UTC
/// and a missing offset means UTC.
pub(crate) fn parse_date_time(s: &str) -> Result<SystemTime, String> {
    let bad = || format!("invalid ISO 8601 date-time {s:?}");
    let s = s.trim();
    let (date, rest) = match s.split_once(['T', ' ']) {
        Some((d, r)) => (d, Some(r)),
        None => (s, None),
    };
    let mut dp = date.splitn(3, '-');
    // `i32` components keep the `i64` second arithmetic below from overflowing.
    let num = |p: Option<&str>| {
        p.and_then(|x| x.parse::<i32>().ok())
            .map(i64::from)
            .ok_or_else(bad)
    };
    let (y, m, d) = (num(dp.next())?, num(dp.next())?, num(dp.next())?);
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return Err(bad());
    }
    let mut secs = days_from_civil(y, m, d) * 86400;
    let mut frac = 0f64;
    if let Some(rest) = rest {
        let split = rest.find(['Z', 'z', '+', '-']);
        let (clock, zone) = split.map_or((rest, ""), |i| rest.split_at(i));
        let mut tp = clock.splitn(3, ':');
        let (h, mi) = (num(tp.next())?, num(tp.next())?);
        let sec: f64 = tp.next().unwrap_or("0").parse().map_err(|_| bad())?;
        // Also refuses `inf` and `NaN`, which parse as `f64`; 60 is a leap second.
        if !(0.0..61.0).contains(&sec) {
            return Err(bad());
        }
        secs += h * 3600 + mi * 60 + sec.trunc() as i64;
        frac = sec.fract();
        if let Some(sign) = zone.chars().next().filter(|c| matches!(c, '+' | '-')) {
            let (zh, zm) = zone[1..].split_once(':').ok_or_else(bad)?;
            let off = num(Some(zh))? * 3600 + num(Some(zm))? * 60;
            secs -= if sign == '+' { off } else { -off };
        } else if !matches!(zone, "" | "Z" | "z") {
            return Err(bad());
        }
    }
    if secs.unsigned_abs() > MAX_TIMER_SECS {
        return Err(format!("ISO 8601 date-time {s:?} is out of range"));
    }
    let t = if secs >= 0 {
        UNIX_EPOCH + Duration::from_secs(secs as u64)
    } else {
        UNIX_EPOCH - Duration::from_secs(secs.unsigned_abs())
    };
    Ok(t + Duration::from_secs_f64(frac))
}

/// Days since 1970-01-01 of a proleptic Gregorian date (Hinnant's algorithm).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}
