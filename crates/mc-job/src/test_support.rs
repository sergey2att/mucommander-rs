//! Тестовые хелперы `mc-job`: управляемые часы.

use std::sync::{Mutex, PoisonError};

use crate::clock::Clock;

/// Часы с ручным управлением временем.
pub struct FakeClock {
    now: Mutex<i64>,
}

impl FakeClock {
    pub(crate) fn new(now: i64) -> Self {
        Self { now: Mutex::new(now) }
    }

    pub(crate) fn set(&self, now: i64) {
        *self.now.lock().unwrap_or_else(PoisonError::into_inner) = now;
    }

    pub(crate) fn advance(&self, delta: i64) {
        *self.now.lock().unwrap_or_else(PoisonError::into_inner) += delta;
    }
}

impl Clock for FakeClock {
    fn now_millis(&self) -> i64 {
        *self.now.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
