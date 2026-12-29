//! Лимиты выполнения внешнего процесса.

use std::time::Duration;

/// Лимиты выполнения внешнего процесса (расширение Java-оригинала).
///
/// В Java-оригинале (`AbstractProcess`/`ProcessRunner`) лимитов нет: процесс
/// живёт до самостоятельного завершения, а `AsyncProcessListener` копит вывод
/// без ограничений. Умолчание ([`ProcessLimits::default`]) сохраняет это
/// поведение, лимиты включаются явно.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ProcessLimits {
    /// Предельное время работы: по истечении процесс убивается
    /// (`Child::kill`, `SIGKILL`), а [`crate::Process::timed_out`] становится
    /// `true`.
    pub timeout: Option<Duration>,
    /// Предельный объём вывода в байтах, доставляемый слушателю
    /// (`ProcessListener::process_output`/`process_output_bytes`): лишние
    /// байты вычитываются из трубы и отбрасываются, а
    /// [`crate::Process::output_truncated`] становится `true`.
    pub max_output: Option<usize>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default__limits__none() {
        let limits = ProcessLimits::default();
        assert!(limits.timeout.is_none());
        assert!(limits.max_output.is_none());
    }
}
