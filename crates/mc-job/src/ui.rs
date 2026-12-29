//! Headless-замена `com.mucommander.job.ui`: результат диалога без Swing/EDT.
//!
//! Java `UserInputHelper` вызывал `DialogResult.getUserInput()` через
//! `SwingUtilities.invokeAndWait` и глотал исключения. В синхронном ядре EDT
//! нет: [`FileJob::wait_for_user_response_object`](crate::FileJob::wait_for_user_response_object)
//! сам вызывает [`DialogResult::get_user_input`] в потоке задания после
//! перевода задания в `PAUSED` (см. `docs/BACKLOG.md`).

/// Диалог, возвращающий результат пользователя (`DialogResult`).
///
/// В отличие от Java `Object getUserInput()`, результат типизирован;
/// `None` соответствует закрытию/отмене диалога (`DIALOG_DISPOSED_ACTION`).
pub trait DialogResult {
    /// Тип ответа пользователя.
    type Output;

    /// Возвращает выбор пользователя (`getUserInput`).
    fn get_user_input(&self) -> Option<Self::Output>;
}
