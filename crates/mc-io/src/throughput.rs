//! Ограничение пропускной способности чтения (`ThroughputLimitInputStream`).
//!
//! Отличия от Java-оригинала:
//!
//! - предел задаётся `Option<u64>`: `None` — без ограничения (Java `-1`),
//!   `Some(0)` — блокировать чтение до смены лимита, `Some(n)` — не более `n`
//!   байт в секунду;
//! - окно ограничения — секунда по монотонным часам [`Instant`] от создания
//!   [`ThroughputLimiter`], а не календарная секунда `System.currentTimeMillis`;
//! - `setThroughputLimit` из другого потока вызывается через разделяемый
//!   [`ThroughputLimiter`] (клон, полученный у потока): `read` занимает `&mut self`,
//!   поэтому передать сам поток другому потоку нельзя;
//! - `read`/`skip` с пустым буфером/`0` не блокируют даже при лимите `Some(0)`
//!   (в Java `read(byte[0])` при лимите `0` ждал бы вечно);
//! - `read()` учитывает все фактически прочитанные байты, включая `0x00`
//!   (в Java проверка `if (i > 0)` пропускала нулевой байт и EOF);
//! - `skip` вычитывает и отбрасывает байты: у [`std::io::Read`] нет `skip`;
//! - `set_underlying_input_stream` возвращает прежний поток: закрытие в Rust —
//!   это `Drop`, поэтому вызывающий сам решает, когда его освободить;
//! - `available`/`mark`/`reset`/`close` не портированы: у [`std::io::Read`]
//!   таких методов нет, закрытие — `Drop`.

use std::io::{self, Read};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

const NANOS_PER_SECOND: u64 = 1_000_000_000;
const SKIP_BUFFER_SIZE: usize = 8192;

#[derive(Debug)]
struct Counter {
    limit: Option<u64>,
    second: u64,
    bytes_in_second: u64,
}

#[derive(Debug)]
struct LimiterState {
    counter: Mutex<Counter>,
    condvar: Condvar,
    start: Instant,
}

/// Разделяемый ограничитель пропускной способности.
///
/// Один экземпляр можно клонировать и передавать в другой поток, чтобы менять
/// лимит во время блокирующего чтения (аналог `setThroughputLimit` Java).
/// Несколько [`ThroughputLimitInputStream`] могут делить один ограничитель
/// (общий счётчик байт в текущей секунде).
#[derive(Debug, Clone)]
pub struct ThroughputLimiter {
    state: Arc<LimiterState>,
}

impl ThroughputLimiter {
    /// Создаёт ограничитель с лимитом `limit` (`None` — без ограничения).
    #[must_use]
    pub fn new(limit: Option<u64>) -> Self {
        Self {
            state: Arc::new(LimiterState {
                counter: Mutex::new(Counter { limit, second: 0, bytes_in_second: 0 }),
                condvar: Condvar::new(),
                start: Instant::now(),
            }),
        }
    }

    /// Текущий лимит.
    #[must_use]
    pub fn limit(&self) -> Option<u64> {
        self.lock_counter().limit
    }

    /// Меняет лимит и будит ожидающих читателей (`setThroughputLimit`).
    pub fn set_limit(&self, limit: Option<u64>) {
        let mut counter = self.lock_counter();
        counter.limit = limit;
        drop(counter);
        self.state.condvar.notify_all();
    }

    fn lock_counter(&self) -> MutexGuard<'_, Counter> {
        self.state.counter.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Сбрасывает счётчик при смене секунды; возвращает `elapsed`.
    const fn update_window(counter: &mut Counter, elapsed: Duration) -> Duration {
        let second = elapsed.as_secs();
        if counter.second != second {
            counter.second = second;
            counter.bytes_in_second = 0;
        }
        elapsed
    }

    /// Блокируется, пока в текущем окне не появится квота; возвращает число
    /// байт, которые можно прочитать/пропустить без превышения лимита.
    fn allowed_bytes(&self) -> u64 {
        let mut counter = self.lock_counter();
        loop {
            let elapsed = Self::update_window(&mut counter, self.state.start.elapsed());
            let Some(limit) = counter.limit else {
                return u64::MAX;
            };
            if counter.bytes_in_second < limit {
                return limit - counter.bytes_in_second;
            }
            let timeout = if limit == 0 {
                None
            } else {
                Some(Duration::from_nanos(NANOS_PER_SECOND - u64::from(elapsed.subsec_nanos())))
            };
            counter = match timeout {
                None => self.state.condvar.wait(counter).unwrap_or_else(PoisonError::into_inner),
                Some(duration) => {
                    self.state
                        .condvar
                        .wait_timeout(counter, duration)
                        .unwrap_or_else(PoisonError::into_inner)
                        .0
                }
            };
        }
    }

    /// Учитывает `nb_bytes` прочитанных или пропущенных байт.
    fn add_read(&self, nb_bytes: u64) {
        if nb_bytes == 0 {
            return;
        }
        let mut counter = self.lock_counter();
        Self::update_window(&mut counter, self.state.start.elapsed());
        counter.bytes_in_second = counter.bytes_in_second.saturating_add(nb_bytes);
    }
}

/// Поток чтения с ограничением пропускной способности
/// (`ThroughputLimitInputStream`).
///
/// Пока квота текущей секунды исчерпана, `read`/`skip` ждут начала следующего
/// окна или изменения лимита через [`ThroughputLimitInputStream::limiter`].
#[derive(Debug)]
pub struct ThroughputLimitInputStream<R> {
    inner: R,
    limiter: ThroughputLimiter,
}

impl<R> ThroughputLimitInputStream<R> {
    /// Оборачивает `inner` без ограничения пропускной способности.
    pub fn new(inner: R) -> Self {
        Self { inner, limiter: ThroughputLimiter::new(None) }
    }

    /// Оборачивает `inner` с лимитом `limit` (`None` — без ограничения).
    pub fn with_limit(inner: R, limit: Option<u64>) -> Self {
        Self { inner, limiter: ThroughputLimiter::new(limit) }
    }

    /// Оборачивает `inner` существующим ограничителем (счётчик сохраняется).
    pub const fn with_limiter(inner: R, limiter: ThroughputLimiter) -> Self {
        Self { inner, limiter }
    }

    /// Ссылка на внутренний поток.
    pub const fn get_ref(&self) -> &R {
        &self.inner
    }

    /// Изменяемая ссылка на внутренний поток.
    pub const fn get_mut(&mut self) -> &mut R {
        &mut self.inner
    }

    /// Возвращает внутренний поток.
    pub fn into_inner(self) -> R {
        self.inner
    }

    /// Возвращает клон разделяемого ограничителя — через него можно менять
    /// лимит из другого потока, пока этот поток заблокирован в `read`/`skip`.
    #[must_use]
    pub fn limiter(&self) -> ThroughputLimiter {
        self.limiter.clone()
    }

    /// Текущий лимит байт в секунду (`None` — без ограничения).
    #[must_use]
    pub fn throughput_limit(&self) -> Option<u64> {
        self.limiter.limit()
    }

    /// Меняет лимит (`setThroughputLimit`); будит заблокированных читателей.
    pub fn set_throughput_limit(&self, limit: Option<u64>) {
        self.limiter.set_limit(limit);
    }

    /// Заменяет внутренний поток, сохраняя счётчик текущей секунды
    /// (`setUnderlyingInputStream`). Возвращает прежний поток.
    pub const fn set_underlying_input_stream(&mut self, inner: R) -> R {
        std::mem::replace(&mut self.inner, inner)
    }
}

impl<R: Read> ThroughputLimitInputStream<R> {
    /// Пропускает до `n` байт с учётом лимита; возвращает число фактически
    /// пропущенных байт.
    ///
    /// У [`Read`] нет метода пропуска, поэтому байты вычитываются и
    /// отбрасываются.
    ///
    /// # Errors
    ///
    /// Ошибка внутреннего потока.
    pub fn skip(&mut self, n: u64) -> io::Result<u64> {
        if n == 0 {
            return Ok(0);
        }
        let allowed = self.limiter.allowed_bytes();
        let mut remaining = n.min(allowed);
        let mut skipped = 0u64;
        let mut discard = [0_u8; SKIP_BUFFER_SIZE];
        while remaining > 0 {
            let want =
                usize::try_from(remaining.min(SKIP_BUFFER_SIZE as u64)).unwrap_or(SKIP_BUFFER_SIZE);
            let read = self.inner.read(&mut discard[..want])?;
            if read == 0 {
                break;
            }
            let read_u64 = u64::try_from(read).unwrap_or(u64::MAX);
            skipped = skipped.saturating_add(read_u64);
            remaining -= read_u64;
        }
        if skipped > 0 {
            self.limiter.add_read(skipped);
        }
        Ok(skipped)
    }
}

impl<R: Read> Read for ThroughputLimitInputStream<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        let allowed = self.limiter.allowed_bytes();
        let cap = usize::try_from(allowed).unwrap_or(buf.len()).min(buf.len());
        let read = self.inner.read(&mut buf[..cap])?;
        if read > 0 {
            self.limiter.add_read(u64::try_from(read).unwrap_or(u64::MAX));
        }
        Ok(read)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;
    use std::sync::mpsc;
    use std::thread;

    struct FailingReader;

    impl Read for FailingReader {
        fn read(&mut self, _buf: &mut [u8]) -> io::Result<usize> {
            Err(io::Error::other("read failed"))
        }
    }

    fn rewind_limiter(limiter: &mut ThroughputLimiter, by: Duration) {
        let state = Arc::get_mut(&mut limiter.state).unwrap();
        state.start = Instant::now().checked_sub(by).unwrap();
    }

    fn bytes_in_current_window(limiter: &ThroughputLimiter) -> u64 {
        limiter.lock_counter().bytes_in_second
    }

    #[test]
    fn limiter__new__stores_limit_and_allows_full_quota() {
        let unlimited = ThroughputLimiter::new(None);
        assert_eq!(unlimited.limit(), None);
        assert_eq!(unlimited.allowed_bytes(), u64::MAX);
        unlimited.add_read(5);
        assert_eq!(unlimited.allowed_bytes(), u64::MAX);

        let limited = ThroughputLimiter::new(Some(10));
        assert_eq!(limited.limit(), Some(10));
        assert_eq!(limited.allowed_bytes(), 10);
        limited.add_read(4);
        assert_eq!(limited.allowed_bytes(), 6);
        limited.add_read(0);
        assert_eq!(limited.allowed_bytes(), 6);
        limited.add_read(6);
        assert_eq!(bytes_in_current_window(&limited), 10);
    }

    #[test]
    fn limiter__set_limit__updates_value_and_wakes_waiter() {
        let limiter = ThroughputLimiter::new(Some(0));
        assert_eq!(limiter.limit(), Some(0));
        let reader = limiter.clone();
        let (started_tx, started_rx) = mpsc::channel();
        let handle = thread::spawn(move || {
            let mut stream = ThroughputLimitInputStream::with_limiter(Cursor::new(b"abc"), reader);
            started_tx.send(()).unwrap();
            let mut buf = [0_u8; 1];
            let read = stream.read(&mut buf).unwrap();
            (read, buf[0])
        });
        started_rx.recv().unwrap();
        thread::sleep(Duration::from_millis(50));
        limiter.set_limit(Some(1000));
        assert_eq!(handle.join().unwrap(), (1, b'a'));
        assert_eq!(limiter.limit(), Some(1000));
    }

    #[test]
    fn limiter__window_change__resets_quota() {
        let mut limiter = ThroughputLimiter::new(Some(3));
        assert_eq!(limiter.allowed_bytes(), 3);
        limiter.add_read(3);
        rewind_limiter(&mut limiter, Duration::from_secs(2));
        assert_eq!(limiter.allowed_bytes(), 3);
        assert_eq!(bytes_in_current_window(&limiter), 0);
    }

    #[test]
    fn limiter__quota_exhausted__waits_for_next_second() {
        let mut stream = ThroughputLimitInputStream::with_limit(Cursor::new(b"abcd"), Some(2));
        let mut first = [0_u8; 2];
        stream.read_exact(&mut first).unwrap();
        assert_eq!(&first, b"ab");
        rewind_limiter(&mut stream.limiter, Duration::from_millis(700));
        let start = Instant::now();
        let mut second = [0_u8; 2];
        stream.read_exact(&mut second).unwrap();
        assert_eq!(&second, b"cd");
        assert!(start.elapsed() < Duration::from_secs(2));
    }

    #[test]
    fn stream__new_and_accessors__expose_inner_and_limiter() {
        let mut stream = ThroughputLimitInputStream::new(Cursor::new(b"hello"));
        assert_eq!(stream.throughput_limit(), None);
        assert_eq!(stream.get_ref().position(), 0);
        stream.get_mut().set_position(1);
        let mut byte = [0_u8; 1];
        assert_eq!(stream.read(&mut byte).unwrap(), 1);
        assert_eq!(byte, [b'e']);
        assert_eq!(stream.limiter().limit(), None);
        assert_eq!(stream.into_inner().position(), 2);
    }

    #[test]
    fn stream__read__unlimited_returns_all_data() {
        let mut stream = ThroughputLimitInputStream::new(Cursor::new(b"abcdef"));
        let mut out = Vec::new();
        stream.read_to_end(&mut out).unwrap();
        assert_eq!(out, b"abcdef");
    }

    #[test]
    fn stream__read__caps_single_read_to_quota() {
        let data: Vec<u8> = (0_u8..16).collect();
        let mut stream = ThroughputLimitInputStream::with_limit(Cursor::new(data), Some(4));
        let mut buf = [0_u8; 16];
        let read = stream.read(&mut buf).unwrap();
        assert_eq!(read, 4);
        assert_eq!(&buf[..4], [0, 1, 2, 3]);
        assert_eq!(stream.throughput_limit(), Some(4));
    }

    #[test]
    fn stream__read__empty_buffer__returns_zero_without_blocking() {
        let mut stream = ThroughputLimitInputStream::with_limit(Cursor::new(b"abc"), Some(0));
        assert_eq!(stream.read(&mut []).unwrap(), 0);
        assert_eq!(stream.skip(0).unwrap(), 0);
        assert_eq!(stream.throughput_limit(), Some(0));
    }

    #[test]
    fn stream__read__counts_nul_bytes() {
        let mut stream = ThroughputLimitInputStream::with_limit(Cursor::new([0_u8]), Some(1));
        let mut buf = [1_u8; 1];
        assert_eq!(stream.read(&mut buf).unwrap(), 1);
        assert_eq!(buf, [0]);
        assert_eq!(bytes_in_current_window(&stream.limiter), 1);
    }

    #[test]
    fn stream__read__set_limit_between_reads__changes_effective_quota() {
        let mut stream = ThroughputLimitInputStream::with_limit(Cursor::new(b"abcdef"), Some(2));
        let mut buf = [0_u8; 6];
        assert_eq!(stream.read(&mut buf).unwrap(), 2);
        stream.set_throughput_limit(Some(100));
        assert_eq!(stream.throughput_limit(), Some(100));
        assert_eq!(stream.read(&mut buf[2..]).unwrap(), 4);
        stream.set_throughput_limit(None);
        assert_eq!(stream.throughput_limit(), None);
        assert_eq!(stream.read(&mut buf[..]).unwrap(), 0);
    }

    #[test]
    fn stream__skip__respects_quota_and_counts_bytes() {
        let data: Vec<u8> = (0_u8..16).collect();
        let mut stream = ThroughputLimitInputStream::with_limit(Cursor::new(data.clone()), Some(5));
        assert_eq!(stream.skip(3).unwrap(), 3);
        assert_eq!(bytes_in_current_window(&stream.limiter), 3);
        assert_eq!(stream.skip(10).unwrap(), 2);
        assert_eq!(bytes_in_current_window(&stream.limiter), 5);
        rewind_limiter(&mut stream.limiter, Duration::from_secs(2));
        assert_eq!(stream.skip(10).unwrap(), 5);
        let mut rest = Vec::new();
        stream.set_throughput_limit(None);
        stream.read_to_end(&mut rest).unwrap();
        assert_eq!(rest, data[10..]);

        let mut unlimited = ThroughputLimitInputStream::new(Cursor::new(b"abc"));
        assert_eq!(unlimited.skip(100).unwrap(), 3);
        assert_eq!(unlimited.skip(1).unwrap(), 0);
    }

    #[test]
    fn stream__skip__inner_error__propagates() {
        let mut stream = ThroughputLimitInputStream::new(FailingReader);
        let error = stream.skip(1).unwrap_err();
        assert_eq!(error.to_string(), "read failed");
    }

    #[test]
    fn stream__read__inner_error__propagates_without_counting() {
        let mut stream = ThroughputLimitInputStream::with_limit(FailingReader, Some(10));
        let error = stream.read(&mut [0_u8; 1]).unwrap_err();
        assert_eq!(error.to_string(), "read failed");
        assert_eq!(bytes_in_current_window(&stream.limiter), 0);
    }

    #[test]
    fn stream__set_underlying_input_stream__keeps_quota_counter() {
        let mut stream =
            ThroughputLimitInputStream::with_limit(Cursor::new(b"abcdef".to_vec()), Some(4));
        let mut buf = [0_u8; 2];
        stream.read_exact(&mut buf).unwrap();
        assert_eq!(&buf, b"ab");
        let old = stream.set_underlying_input_stream(Cursor::new(b"XYZ".to_vec()));
        assert_eq!(old.position(), 2);
        let mut next = [0_u8; 4];
        assert_eq!(stream.read(&mut next).unwrap(), 2);
        assert_eq!(&next[..2], b"XY");
        assert_eq!(bytes_in_current_window(&stream.limiter), 4);
    }

    #[test]
    fn stream__with_limiter__shares_quota_between_streams() {
        let limiter = ThroughputLimiter::new(Some(4));
        let mut first =
            ThroughputLimitInputStream::with_limiter(Cursor::new(b"ab"), limiter.clone());
        let mut second = ThroughputLimitInputStream::with_limiter(Cursor::new(b"cd"), limiter);
        let mut buf = [0_u8; 2];
        first.read_exact(&mut buf).unwrap();
        assert_eq!(&buf, b"ab");
        second.read_exact(&mut buf).unwrap();
        assert_eq!(&buf, b"cd");
        assert_eq!(bytes_in_current_window(&second.limiter), 4);
    }
}
