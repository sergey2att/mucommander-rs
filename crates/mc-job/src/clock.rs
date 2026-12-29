//! Источник времени для заданий (инъекция для детерминированных тестов).

use std::time::{SystemTime, UNIX_EPOCH};

/// Источник текущего времени в миллисекундах эпохи.
pub trait Clock: Send + Sync {
    /// Текущее время в миллисекундах от `UNIX_EPOCH`.
    fn now_millis(&self) -> i64;
}

/// Системные часы (значение по умолчанию в [`JobOptions`](crate::JobOptions)).
#[derive(Debug, Default, Clone, Copy)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now_millis(&self) -> i64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |duration| i64::try_from(duration.as_millis()).unwrap_or(i64::MAX))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_clock__now__returns_positive_epoch_millis() {
        assert!(SystemClock.now_millis() > 0);
    }
}
