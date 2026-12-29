//! Состояния задания (`FileJobState`).

/// Внутреннее состояние [`FileJob`](crate::FileJob).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FileJobState {
    /// Задание ещё не запущено (временное состояние).
    NotStarted,
    /// Задание обрабатывает файлы (временное состояние).
    Running,
    /// Задание приостановлено в ожидании действия пользователя (временное состояние).
    Paused,
    /// Задание прервано пользователем (постоянное состояние).
    Interrupted,
    /// Задание естественно завершилось (постоянное состояние).
    Finished,
}

impl FileJobState {
    /// Является ли состояние постоянным (`INTERRUPTED` или `FINISHED`).
    #[must_use]
    pub const fn is_terminal(self) -> bool {
        matches!(self, Self::Interrupted | Self::Finished)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn is_terminal__states__distinguishes_temporary_and_permanent() {
        assert!(!FileJobState::NotStarted.is_terminal());
        assert!(!FileJobState::Running.is_terminal());
        assert!(!FileJobState::Paused.is_terminal());
        assert!(FileJobState::Interrupted.is_terminal());
        assert!(FileJobState::Finished.is_terminal());
    }
}
