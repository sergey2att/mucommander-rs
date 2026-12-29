//! Слушатели заданий (`FileJobListener`) и прогресса (`JobListener`).

use crate::{FileJob, FileJobState};

/// Слушатель состояния конкретного [`FileJob`] (`FileJobListener`).
///
/// Java хранит таких слушателей в `WeakHashMap`, поэтому [`FileJob`] держит
/// только слабые ссылки; вызывающий код должен владеть `Arc`-ссылкой, пока
/// слушатель нужен.
pub trait FileJobListener: Send + Sync {
    /// Состояние задания изменилось (`jobStateChanged`).
    fn job_state_changed(&self, source: &FileJob, old_state: FileJobState, new_state: FileJobState);

    /// Изменился режим выполнения (блокирующий/фоновый) (`jobExecutionModeChanged`).
    fn job_execution_mode_changed(&self, _source: &FileJob, _background: bool) {}
}

/// Слушатель менеджера заданий (`JobListener`).
pub trait JobListener: Send + Sync {
    /// Задание начало выполняться в фоне (`jobAdded`).
    fn job_added(&self, _source: &FileJob) {}

    /// Задание перестало выполняться в фоне / удалено (`jobRemoved`).
    fn job_removed(&self, _source: &FileJob) {}

    /// Прогресс задания обновился (`jobProgress`).
    ///
    /// `full_update == false` означает, что обновилась только строка статуса.
    fn job_progress(&self, _source: &FileJob, _full_update: bool) {}
}
