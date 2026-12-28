//! Счётчики байт (`ByteCounter`, `CounterInputStream`, `CounterOutputStream`).
//!
//! Отличия от Java-оригинала:
//!
//! - счётчики беззнаковые (`u64`), поэтому ветка «отрицательное значение
//!   игнорируется» в `ByteCounter.add` исчезла на уровне типа;
//! - `CounterInputStream.read()` в Java не учитывал байт `0x00` из-за проверки
//!   `i > 0`; в Rust счётчик считает все фактически прочитанные байты;
//! - `mark`/`reset`/`available`/`close` не портированы: у [`std::io::Read`]
//!   их нет, закрытие — это `Drop`.

use std::io::{self, Read, Write};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// Потокобезопасный счётчик байт (`ByteCounter`).
///
/// Может включать в себя другой счётчик: `get_byte_count` возвращает сумму
/// собственного значения и значения добавленного счётчика. Это позволяет
/// считать как общий прогресс, так и прогресс текущего файла.
#[derive(Debug, Default)]
pub struct ByteCounter {
    count: Mutex<u64>,
    added: Option<Arc<Self>>,
}

impl ByteCounter {
    /// Создаёт счётчик с нулевым значением.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Создаёт счётчик, прибавляющий к своему значению живое значение
    /// `added` (как `ByteCounter(ByteCounter)` в Java).
    #[must_use]
    pub const fn with_added(added: Arc<Self>) -> Self {
        Self { count: Mutex::new(0), added: Some(added) }
    }

    fn lock(&self) -> MutexGuard<'_, u64> {
        self.count.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Возвращает число учтённых байт (с учётом добавленного счётчика).
    #[must_use]
    pub fn get_byte_count(&self) -> u64 {
        let own = *self.lock();
        self.added.as_ref().map_or(own, |added| own.wrapping_add(added.get_byte_count()))
    }

    /// Увеличивает счётчик на `nb_bytes`; ноль игнорируется.
    pub fn add(&self, nb_bytes: u64) {
        if nb_bytes == 0 {
            return;
        }
        let mut count = self.lock();
        *count = count.wrapping_add(nb_bytes);
    }

    /// Прибавляет значение `counter` (с его добавленными счётчиками) к
    /// собственному значению; при `reset_after` сбрасывает `counter`.
    pub fn add_counter(&self, counter: &Self, reset_after: bool) {
        // Значение читается до захвата собственной блокировки: так
        // самоприбавление `counter.add_counter(&counter, ...)` не берёт
        // один и тот же `Mutex` дважды.
        let value = counter.get_byte_count();
        if value > 0 {
            let mut count = self.lock();
            *count = count.wrapping_add(value);
        }
        if reset_after {
            counter.reset();
        }
    }

    /// Сбрасывает собственное значение счётчика в ноль (добавленный счётчик
    /// не затрагивается).
    pub fn reset(&self) {
        *self.lock() = 0;
    }
}

/// Поток чтения, считающий прочитанные байты (`CounterInputStream`).
#[derive(Debug)]
pub struct CounterInputStream<R> {
    inner: R,
    counter: Arc<ByteCounter>,
    count_skipped_bytes: bool,
}

impl<R> CounterInputStream<R> {
    /// Оборачивает `inner` с новым счётчиком.
    pub fn new(inner: R) -> Self {
        Self { inner, counter: Arc::new(ByteCounter::new()), count_skipped_bytes: true }
    }

    /// Оборачивает `inner` с существующим счётчиком (не сбрасывается).
    pub const fn with_counter(inner: R, counter: Arc<ByteCounter>) -> Self {
        Self { inner, counter, count_skipped_bytes: true }
    }

    /// Счётчик прочитанных байт.
    #[must_use]
    pub fn counter(&self) -> &ByteCounter {
        &self.counter
    }

    /// Возвращает внутренний поток и дескриптор счётчика.
    #[must_use]
    pub fn into_parts(self) -> (R, Arc<ByteCounter>) {
        (self.inner, self.counter)
    }

    /// Включает/выключает учёт пропущенных байт (`skip`); по умолчанию включён.
    pub const fn set_count_skipped_bytes(&mut self, count_skipped_bytes: bool) {
        self.count_skipped_bytes = count_skipped_bytes;
    }

    /// Учитываются ли пропущенные байты.
    #[must_use]
    pub const fn get_count_skipped_bytes(&self) -> bool {
        self.count_skipped_bytes
    }
}

impl<R: Read> CounterInputStream<R> {
    /// Пропускает до `n` байт, вычитывая их; пропущенные байты учитываются,
    /// если включён `count_skipped_bytes`.
    ///
    /// # Errors
    ///
    /// Ошибка внутреннего потока.
    pub fn skip(&mut self, n: u64) -> io::Result<u64> {
        let mut remaining = n;
        let mut skipped = 0u64;
        let mut discard = [0_u8; 8192];
        while remaining > 0 {
            let remaining_u64 = remaining.min(8192);
            let want = usize::try_from(remaining_u64).unwrap_or(discard.len());
            let read = self.inner.read(&mut discard[..want])?;
            if read == 0 {
                break;
            }
            let read_u64 = u64::try_from(read).unwrap_or(u64::MAX);
            skipped = skipped.saturating_add(read_u64);
            remaining -= read_u64;
        }
        if self.count_skipped_bytes && skipped > 0 {
            self.counter.add(skipped);
        }
        Ok(skipped)
    }
}

impl<R: Read> Read for CounterInputStream<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let read = self.inner.read(buf)?;
        if read > 0 {
            self.counter.add(u64::try_from(read).unwrap_or(u64::MAX));
        }
        Ok(read)
    }
}

/// Поток записи, считающий записанные байты (`CounterOutputStream`).
#[derive(Debug)]
pub struct CounterOutputStream<W> {
    inner: W,
    counter: Arc<ByteCounter>,
}

impl<W> CounterOutputStream<W> {
    /// Оборачивает `inner` с новым счётчиком.
    pub fn new(inner: W) -> Self {
        Self { inner, counter: Arc::new(ByteCounter::new()) }
    }

    /// Оборачивает `inner` с существующим счётчиком (не сбрасывается).
    pub const fn with_counter(inner: W, counter: Arc<ByteCounter>) -> Self {
        Self { inner, counter }
    }

    /// Счётчик записанных байт.
    #[must_use]
    pub fn counter(&self) -> &ByteCounter {
        &self.counter
    }

    /// Возвращает внутренний поток и дескриптор счётчика.
    #[must_use]
    pub fn into_parts(self) -> (W, Arc<ByteCounter>) {
        (self.inner, self.counter)
    }
}

impl<W: Write> Write for CounterOutputStream<W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let written = self.inner.write(buf)?;
        if written > 0 {
            self.counter.add(u64::try_from(written).unwrap_or(u64::MAX));
        }
        Ok(written)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    struct PartialWriter {
        out: Vec<u8>,
        max_chunk: usize,
    }

    impl Write for PartialWriter {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            let n = buf.len().min(self.max_chunk);
            self.out.extend_from_slice(&buf[..n]);
            Ok(n)
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn byte_counter__new__starts_at_zero() {
        let counter = ByteCounter::new();
        assert_eq!(counter.get_byte_count(), 0);
    }

    #[test]
    fn byte_counter__add__ignores_zero_and_accumulates() {
        let counter = ByteCounter::new();
        counter.add(0);
        assert_eq!(counter.get_byte_count(), 0);
        counter.add(5);
        counter.add(7);
        assert_eq!(counter.get_byte_count(), 12);
    }

    #[test]
    fn byte_counter__reset__zeroes_own_count() {
        let counter = ByteCounter::new();
        counter.add(9);
        counter.reset();
        assert_eq!(counter.get_byte_count(), 0);
    }

    #[test]
    fn byte_counter__with_added__sums_live_and_reset_keeps_added() {
        let current = Arc::new(ByteCounter::new());
        let total = ByteCounter::with_added(Arc::clone(&current));
        current.add(3);
        assert_eq!(total.get_byte_count(), 3);
        total.add(2);
        assert_eq!(total.get_byte_count(), 5);
        current.reset();
        assert_eq!(total.get_byte_count(), 2);
        total.reset();
        assert_eq!(total.get_byte_count(), 0);
    }

    #[test]
    fn byte_counter__add_counter__moves_value_and_optionally_resets() {
        let source = ByteCounter::new();
        let target = ByteCounter::new();
        source.add(4);
        target.add_counter(&source, false);
        assert_eq!(target.get_byte_count(), 4);
        assert_eq!(source.get_byte_count(), 4);
        target.add_counter(&source, true);
        assert_eq!(target.get_byte_count(), 8);
        assert_eq!(source.get_byte_count(), 0);
        target.add_counter(&source, true);
        assert_eq!(target.get_byte_count(), 8);
    }

    #[test]
    fn counter_input__read__counts_bytes_and_ignores_empty_reads() {
        let mut stream = CounterInputStream::new(Cursor::new(b"abcdef"));
        assert!(stream.get_count_skipped_bytes());
        let mut buffer = [0_u8; 2];
        assert_eq!(stream.read(&mut buffer).unwrap(), 2);
        assert_eq!(stream.counter().get_byte_count(), 2);
        assert_eq!(stream.read(&mut []).unwrap(), 0);
        assert_eq!(stream.counter().get_byte_count(), 2);
        let mut rest = Vec::new();
        stream.read_to_end(&mut rest).unwrap();
        assert_eq!(stream.counter().get_byte_count(), 6);
    }

    #[test]
    fn counter_input__skip__counts_only_when_enabled() {
        let mut stream = CounterInputStream::new(Cursor::new(b"0123456789"));
        assert_eq!(stream.skip(3).unwrap(), 3);
        assert_eq!(stream.counter().get_byte_count(), 3);

        stream.set_count_skipped_bytes(false);
        assert!(!stream.get_count_skipped_bytes());
        assert_eq!(stream.skip(2).unwrap(), 2);
        assert_eq!(stream.counter().get_byte_count(), 3);

        assert_eq!(stream.skip(0).unwrap(), 0);
        let mut rest = Vec::new();
        stream.read_to_end(&mut rest).unwrap();
        assert_eq!(rest, b"56789");
        assert_eq!(stream.counter().get_byte_count(), 8);
    }

    #[test]
    fn counter_input__skip_zero_count__does_not_add() {
        let mut stream = CounterInputStream::new(Cursor::new(b"ab"));
        assert_eq!(stream.skip(5).unwrap(), 2);
        assert_eq!(stream.skip(1).unwrap(), 0);
        assert_eq!(stream.counter().get_byte_count(), 2);
    }

    #[test]
    fn counter_input__with_counter_and_into_parts__keep_shared_counter() {
        let shared = Arc::new(ByteCounter::new());
        let mut stream = CounterInputStream::with_counter(Cursor::new(b"xy"), Arc::clone(&shared));
        assert_eq!(stream.read(&mut [0_u8; 1]).unwrap(), 1);
        assert_eq!(shared.get_byte_count(), 1);
        let (inner, counter) = stream.into_parts();
        assert_eq!(inner.position(), 1);
        assert_eq!(counter.get_byte_count(), 1);
    }

    #[test]
    fn counter_output__write__counts_actual_bytes_and_flushes() {
        let mut stream = CounterOutputStream::new(PartialWriter { out: Vec::new(), max_chunk: 2 });
        assert_eq!(stream.write(b"abcde").unwrap(), 2);
        assert_eq!(stream.counter().get_byte_count(), 2);
        stream.write_all(b"cde").unwrap();
        stream.flush().unwrap();
        assert_eq!(stream.counter().get_byte_count(), 5);
        assert_eq!(stream.into_parts().0.out, b"abcde");
    }

    #[test]
    fn counter_output__write_empty__does_not_add() {
        let mut stream = CounterOutputStream::new(Vec::new());
        assert_eq!(stream.write(&[]).unwrap(), 0);
        assert_eq!(stream.counter().get_byte_count(), 0);
    }

    #[test]
    fn counter_output__with_counter__increments_shared() {
        let shared = Arc::new(ByteCounter::new());
        let mut stream = CounterOutputStream::with_counter(Vec::new(), Arc::clone(&shared));
        stream.write_all(b"hello").unwrap();
        assert_eq!(shared.get_byte_count(), 5);
        let (inner, counter) = stream.into_parts();
        assert_eq!(inner, b"hello");
        assert_eq!(counter.get_byte_count(), 5);
    }
}
