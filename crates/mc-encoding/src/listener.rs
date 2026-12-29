//! Слушатель смены кодировки (`EncodingListener`).

/// Уведомление о смене выбранной кодировки.
///
/// В Java в метод передаётся ещё и `source` (компонент меню/списка); в
/// headless-моделях порта слушатель один и получает только старое и новое
/// значения. Реализация дана и для замыканий `Fn(Option<&str>, Option<&str>)`.
pub trait EncodingListener: Send + Sync {
    /// Вызван при изменении выбранной кодировки.
    ///
    /// `old_encoding` — прежнее значение (в Java могло быть `null`, когда
    /// кодировка ещё не выбрана), `new_encoding` — новое.
    fn encoding_changed(&self, old_encoding: Option<&str>, new_encoding: Option<&str>);
}

impl<F> EncodingListener for F
where
    F: Fn(Option<&str>, Option<&str>) + Send + Sync,
{
    fn encoding_changed(&self, old_encoding: Option<&str>, new_encoding: Option<&str>) {
        self(old_encoding, new_encoding);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    #[test]
    fn encoding_changed__closure_impl__forwards_arguments() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&seen);
        let listener: Arc<dyn EncodingListener> =
            Arc::new(move |old: Option<&str>, new: Option<&str>| {
                sink.lock().expect("lock").push((old.map(str::to_owned), new.map(str::to_owned)));
            });
        listener.encoding_changed(None, Some("UTF-8"));
        listener.encoding_changed(Some("UTF-8"), Some("KOI8-R"));
        assert_eq!(
            *seen.lock().expect("lock"),
            vec![
                (None, Some("UTF-8".to_owned())),
                (Some("UTF-8".to_owned()), Some("KOI8-R".to_owned())),
            ]
        );
    }
}
