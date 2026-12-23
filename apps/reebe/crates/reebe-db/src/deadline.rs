use chrono::{DateTime, Duration, Utc};

/// The furthest a deadline lies from now: 1000 years. Durations come from clients as any
/// `i64`; adding a large one overflows `DateTime` (a panic), and a year past 9999 is
/// stored by SQLite in a form that cannot be read back.
const MAX_OFFSET_MS: i64 = 1000 * 365 * 24 * 60 * 60 * 1000;

/// The point in time `ms` milliseconds after `now`, at most [`MAX_OFFSET_MS`] away.
pub fn deadline_after(now: DateTime<Utc>, ms: i64) -> DateTime<Utc> {
    now + Duration::milliseconds(ms.clamp(-MAX_OFFSET_MS, MAX_OFFSET_MS))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_deadline_is_exact_within_the_limit_and_clamped_beyond_it() {
        let now = DateTime::from_timestamp(1_700_000_000, 0).unwrap();
        assert_eq!(
            deadline_after(now, 1500),
            now + Duration::milliseconds(1500)
        );
        assert_eq!(
            deadline_after(now, -1500),
            now - Duration::milliseconds(1500)
        );
        let max = Duration::milliseconds(MAX_OFFSET_MS);
        assert_eq!(deadline_after(now, i64::MAX), now + max);
        assert_eq!(deadline_after(now, i64::MIN), now - max);
    }
}
