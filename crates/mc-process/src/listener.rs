//! Слушатели процессов (`ProcessListener` и реализации).

use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};

/// Слушатель состояния и вывода процесса (`ProcessListener` Java-оригинала).
///
/// События приходят из потока-монитора процесса: сначала
/// [`process_output_bytes`](ProcessListener::process_output_bytes), затем
/// [`process_output`](ProcessListener::process_output) для того же куска
/// вывода (как в `ProcessOutputMonitor` Java). После последней порции вывода
/// вызывается [`process_died`](ProcessListener::process_died).
pub trait ProcessListener: Send + Sync {
    /// Процесс завершился с кодом `return_value`; после этого вызовов
    /// `process_output*` не будет.
    fn process_died(&self, _return_value: i32) {}

    /// Очередная порция вывода, декодированная как UTF-8 (невалидные
    /// последовательности заменяются на `U+FFFD`).
    fn process_output(&self, _output: &str) {}

    /// Очередная порция сырых байтов вывода (stdout и stderr вместе, как
    /// `redirectErrorStream(true)` в `LocalProcess`).
    fn process_output_bytes(&self, _buffer: &[u8]) {}
}

/// Набор слушателей, транслирующий события всем (`ProcessListenerList`).
#[derive(Default)]
pub struct ProcessListenerList {
    listeners: Mutex<Vec<Arc<dyn ProcessListener>>>,
}

impl ProcessListenerList {
    /// Создаёт пустой список слушателей.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Добавляет слушателя.
    pub fn add(&self, listener: Arc<dyn ProcessListener>) {
        self.lock().push(listener);
    }

    /// Удаляет слушателя по идентичности (`Arc::ptr_eq`, как `Vector.remove`
    /// с `equals` по умолчанию); возвращает `true`, если он был в списке.
    pub fn remove(&self, listener: &Arc<dyn ProcessListener>) -> bool {
        let mut guard = self.lock();
        let before = guard.len();
        guard.retain(|item| !Arc::ptr_eq(item, listener));
        guard.len() != before
    }

    fn lock(&self) -> MutexGuard<'_, Vec<Arc<dyn ProcessListener>>> {
        self.listeners.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Копия списка: обратные вызовы не выполняются под блокировкой, поэтому
    /// слушатель может добавить/удалить слушателя из своего обработчика.
    fn snapshot(&self) -> Vec<Arc<dyn ProcessListener>> {
        self.lock().clone()
    }
}

impl ProcessListener for ProcessListenerList {
    fn process_died(&self, return_value: i32) {
        for listener in self.snapshot() {
            listener.process_died(return_value);
        }
    }

    fn process_output(&self, output: &str) {
        for listener in self.snapshot() {
            listener.process_output(output);
        }
    }

    fn process_output_bytes(&self, buffer: &[u8]) {
        for listener in self.snapshot() {
            listener.process_output_bytes(buffer);
        }
    }
}

/// Слушатель для [`crate::ProcessRunner::execute_async`]: копит декодированный
/// вывод и по завершении процесса отдаёт его, если код возврата ненулевой
/// (`AsyncProcessListener` Java-оригинала).
#[derive(Debug, Default)]
pub struct AsyncProcessListener {
    state: Mutex<AsyncState>,
    changed: Condvar,
}

#[derive(Debug, Default)]
struct AsyncState {
    buffer: String,
    result: AsyncResult,
}

#[derive(Debug, Default)]
enum AsyncResult {
    #[default]
    Pending,
    Done(Option<String>),
}

impl AsyncProcessListener {
    /// Создаёт слушателя без накопленного вывода.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Блокирующее ожидание результата (замена
    /// `CompletionStage<Optional<String>>`): `None` при коде возврата `0`,
    /// иначе `Some(вывод)` с обрезанными по краям символами `<= U+0020`
    /// (как `String.trim()` в Java).
    #[must_use]
    pub fn wait(&self) -> Option<String> {
        let mut guard = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        loop {
            if let AsyncResult::Done(result) = &guard.result {
                return result.clone();
            }
            guard = self.changed.wait(guard).unwrap_or_else(PoisonError::into_inner);
        }
    }
}

impl ProcessListener for AsyncProcessListener {
    fn process_output(&self, output: &str) {
        let mut guard = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        guard.buffer.push_str(output);
    }

    fn process_died(&self, return_value: i32) {
        let mut guard = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        let result =
            if return_value == 0 { None } else { Some(java_trim(&guard.buffer).to_owned()) };
        guard.result = AsyncResult::Done(result);
        drop(guard);
        self.changed.notify_all();
    }
}

/// `String.trim()` Java: обрезает символы с кодом `<= U+0020`; в отличие от
/// `str::trim()` Rust не трогает остальную Unicode-пробельную категорию
/// (например, неразрывный пробел `U+00A0`).
fn java_trim(value: &str) -> &str {
    value.trim_matches(|ch: char| u32::from(ch) <= 0x20)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use std::thread;

    #[derive(Default)]
    struct Recorder {
        events: Mutex<Vec<String>>,
    }

    impl Recorder {
        fn events(&self) -> Vec<String> {
            self.events.lock().expect("lock").clone()
        }
    }

    impl ProcessListener for Recorder {
        fn process_died(&self, return_value: i32) {
            self.push(format!("died:{return_value}"));
        }

        fn process_output(&self, output: &str) {
            self.push(format!("text:{output}"));
        }

        fn process_output_bytes(&self, buffer: &[u8]) {
            self.push(format!("bytes:{}", String::from_utf8_lossy(buffer)));
        }
    }

    impl Recorder {
        fn push(&self, event: String) {
            self.events.lock().expect("lock").push(event);
        }
    }

    struct Silent;

    impl ProcessListener for Silent {}

    #[test]
    fn process_listener__default_methods__are_noops() {
        let listener = Silent;
        listener.process_output("ignored");
        listener.process_output_bytes(b"ignored");
        listener.process_died(1);
    }

    #[test]
    fn listener_list__add__propagates_all_events_to_every_listener() {
        let list = ProcessListenerList::new();
        let first = Arc::new(Recorder::default());
        let second = Arc::new(Recorder::default());
        list.add(first.clone());
        list.add(second.clone());
        list.process_output_bytes(b"hi");
        list.process_output("hi");
        list.process_died(3);
        let expected = vec!["bytes:hi".to_owned(), "text:hi".to_owned(), "died:3".to_owned()];
        assert_eq!(first.events(), expected);
        assert_eq!(second.events(), expected);
    }

    #[test]
    fn listener_list__remove__stops_delivery_and_reports_presence() {
        let list = ProcessListenerList::new();
        let first = Arc::new(Recorder::default());
        let first_dyn: Arc<dyn ProcessListener> = first.clone();
        let stranger: Arc<dyn ProcessListener> = Arc::new(Recorder::default());
        list.add(first_dyn.clone());
        assert!(!list.remove(&stranger));
        assert!(list.remove(&first_dyn));
        assert!(!list.remove(&first_dyn));
        list.process_output("after-remove");
        list.process_died(0);
        assert!(first.events().is_empty(), "removed listener must not receive events");
    }

    #[test]
    fn async_listener__exit_zero__returns_none_even_with_output() {
        let listener = AsyncProcessListener::new();
        listener.process_output("some output");
        listener.process_died(0);
        assert_eq!(listener.wait(), None);
    }

    #[test]
    fn async_listener__exit_nonzero__trims_output_like_java() {
        let listener = AsyncProcessListener::new();
        listener.process_output("  first");
        listener.process_output(" second \t\n");
        listener.process_died(1);
        assert_eq!(listener.wait().as_deref(), Some("first second"));
    }

    #[test]
    fn async_listener__empty_output_nonzero__returns_empty_string() {
        let listener = AsyncProcessListener::new();
        listener.process_output_bytes(b"ignored");
        listener.process_died(2);
        assert_eq!(listener.wait(), Some(String::new()));
    }

    #[test]
    fn async_listener__non_java_whitespace__not_trimmed() {
        let listener = AsyncProcessListener::new();
        listener.process_output("\u{00A0}x\u{0001}");
        listener.process_died(1);
        assert_eq!(listener.wait().as_deref(), Some("\u{00A0}x"));
    }

    #[test]
    fn wait__called_before_death__blocks_until_result() {
        let listener = Arc::new(AsyncProcessListener::default());
        let waiting = Arc::clone(&listener);
        let (tx, rx) = mpsc::channel();
        let handle = thread::spawn(move || {
            tx.send(waiting.wait()).expect("send");
        });
        thread::sleep(std::time::Duration::from_millis(50));
        listener.process_output("late");
        listener.process_died(1);
        let result = rx.recv_timeout(std::time::Duration::from_secs(10)).expect("wait result");
        handle.join().expect("join waiter");
        assert_eq!(result.as_deref(), Some("late"));
    }

    #[test]
    fn java_trim__control_and_space_chars__trimmed() {
        assert_eq!(java_trim(" \t\n ok \r\n\u{0001}"), "ok");
        assert_eq!(java_trim("\u{00A0}keep\u{00A0}"), "\u{00A0}keep\u{00A0}");
        assert_eq!(java_trim(""), "");
    }
}
