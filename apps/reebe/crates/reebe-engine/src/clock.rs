use chrono::{DateTime, Duration, Utc};
use std::sync::{Arc, Mutex};

/// Due date of a wait too long for a date to hold, such as `P2000000000D`. Four-digit
/// years sort and print the same in every database.
const FAR_FUTURE: DateTime<Utc> = DateTime::from_timestamp(253_402_300_799, 0).unwrap();

/// `from` plus `ms` milliseconds. Lengths come from documents, variables and API calls, so
/// a sum no date can hold is [`FAR_FUTURE`], or `from` (already due) for a negative one.
pub(crate) fn after_millis(from: DateTime<Utc>, ms: i64) -> DateTime<Utc> {
    Duration::try_milliseconds(ms)
        .and_then(|d| from.checked_add_signed(d))
        .unwrap_or(if ms < 0 { from } else { FAR_FUTURE })
}

/// Injectable clock for testability and WASM virtual time support.
pub trait Clock: Send + Sync {
    fn now(&self) -> DateTime<Utc>;
}

/// Real wall-clock time. Used in server builds.
pub struct RealClock;

impl Clock for RealClock {
    fn now(&self) -> DateTime<Utc> {
        Utc::now()
    }
}

/// Virtual clock for WASM playground and tests.
/// Time is manually advanced via `advance()` or `set()`.
pub struct VirtualClock {
    current: Arc<Mutex<DateTime<Utc>>>,
}

impl VirtualClock {
    pub fn new(start: DateTime<Utc>) -> Self {
        Self {
            current: Arc::new(Mutex::new(start)),
        }
    }

    /// Move the clock by `duration`. It stays put when no date can hold the result.
    pub fn advance(&self, duration: Duration) {
        let mut t = self.current.lock().unwrap();
        *t = t.checked_add_signed(duration).unwrap_or(*t);
    }

    pub fn set(&self, t: DateTime<Utc>) {
        *self.current.lock().unwrap() = t;
    }
}

impl Clock for VirtualClock {
    fn now(&self) -> DateTime<Utc> {
        *self.current.lock().unwrap()
    }
}
