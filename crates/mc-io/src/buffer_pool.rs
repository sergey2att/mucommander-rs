//! Пул переиспользуемых байтовых буферов (`BufferPool`).
//!
//! Отличия от Java-оригинала:
//!
//! - нет статического глобального пула: [`BufferPool`] — обычный объект,
//!   которым владеет вызывающий код (тесты и параллельные сценарии не делят
//!   глобальное состояние);
//! - пул хранит только `Vec<u8>`: Java-варианты `ByteBuffer`/`char[]`/`CharBuffer`
//!   в Rust сводятся к `Vec<u8>` (`char`-потоков в stdlib нет);
//! - проверка «буфер уже в пуле» и `containsBuffer` не нужны: в safe Rust
//!   владение буфером передаётся в [`BufferPool::release_byte_array`], и один
//!   и тот же экземпляр нельзя передать дважды.

use std::sync::{Mutex, MutexGuard, PoisonError};

/// Начальный размер буфера по умолчанию — 64 `КиБ`.
pub const INITIAL_DEFAULT_BUFFER_SIZE: usize = 65_536;

/// Начальный предел суммарного размера пула — 10 `МиБ`.
pub const INITIAL_POOL_LIMIT: u64 = 10_485_760;

#[derive(Debug)]
struct State {
    buffers: Vec<Vec<u8>>,
    default_buffer_size: usize,
    max_pool_size: Option<u64>,
    pool_size: u64,
}

/// Потокобезопасный пул байтовых буферов (`BufferPool`).
#[derive(Debug)]
pub struct BufferPool {
    state: Mutex<State>,
}

impl Default for BufferPool {
    fn default() -> Self {
        Self::new()
    }
}

impl BufferPool {
    /// Создаёт пустой пул с размером буфера по умолчанию
    /// [`INITIAL_DEFAULT_BUFFER_SIZE`] и пределом [`INITIAL_POOL_LIMIT`].
    #[must_use]
    pub const fn new() -> Self {
        Self {
            state: Mutex::new(State {
                buffers: Vec::new(),
                default_buffer_size: INITIAL_DEFAULT_BUFFER_SIZE,
                max_pool_size: Some(INITIAL_POOL_LIMIT),
                pool_size: 0,
            }),
        }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn take_buffer(state: &mut State, length: usize) -> Vec<u8> {
        let mut index = 0;
        while index < state.buffers.len() {
            if state.buffers[index].len() == length {
                let buffer = state.buffers.swap_remove(index);
                let size = u64::try_from(buffer.len()).unwrap_or(u64::MAX);
                state.pool_size = state.pool_size.saturating_sub(size);
                return buffer;
            }
            index += 1;
        }
        vec![0_u8; length]
    }

    /// Возвращает буфер размера по умолчанию: из пула или новый
    /// (заполненный нулями).
    #[must_use]
    pub fn get_byte_array(&self) -> Vec<u8> {
        let mut state = self.lock();
        let length = state.default_buffer_size;
        let buffer = Self::take_buffer(&mut state, length);
        drop(state);
        buffer
    }

    /// Возвращает буфер указанной длины: из пула или новый (заполненный
    /// нулями).
    #[must_use]
    pub fn get_byte_array_sized(&self, length: usize) -> Vec<u8> {
        let mut state = self.lock();
        Self::take_buffer(&mut state, length)
    }

    /// Возвращает буфер в пул. Возвращает `false`, если добавление превысило
    /// бы `max_pool_size` (буфер в этом случае не сохраняется).
    pub fn release_byte_array(&self, buffer: Vec<u8>) -> bool {
        let mut state = self.lock();
        let size = u64::try_from(buffer.len()).unwrap_or(u64::MAX);
        if let Some(max) = state.max_pool_size
            && state.pool_size.saturating_add(size) > max
        {
            return false;
        }
        state.pool_size = state.pool_size.saturating_add(size);
        state.buffers.push(buffer);
        true
    }

    /// Число буферов, сейчас находящихся в пуле.
    #[must_use]
    pub fn buffer_count(&self) -> usize {
        self.lock().buffers.len()
    }

    /// Размер буфера по умолчанию.
    #[must_use]
    pub fn default_buffer_size(&self) -> usize {
        self.lock().default_buffer_size
    }

    /// Устанавливает размер буфера по умолчанию.
    pub fn set_default_buffer_size(&self, size: usize) {
        self.lock().default_buffer_size = size;
    }

    /// Суммарный размер буферов в пуле, в байтах.
    #[must_use]
    pub fn pool_size(&self) -> u64 {
        self.lock().pool_size
    }

    /// Предел суммарного размера пула; `None` — без предела.
    #[must_use]
    pub fn max_pool_size(&self) -> Option<u64> {
        self.lock().max_pool_size
    }

    /// Устанавливает предел суммарного размера пула (`None` — без предела).
    pub fn set_max_pool_size(&self, max_pool_size: Option<u64>) {
        self.lock().max_pool_size = max_pool_size;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new__defaults__match_java_constants() {
        let pool = BufferPool::new();
        assert_eq!(pool.default_buffer_size(), INITIAL_DEFAULT_BUFFER_SIZE);
        assert_eq!(pool.max_pool_size(), Some(INITIAL_POOL_LIMIT));
        assert_eq!(pool.pool_size(), 0);
        assert_eq!(pool.buffer_count(), 0);
        assert_eq!(BufferPool::default().default_buffer_size(), INITIAL_DEFAULT_BUFFER_SIZE);
    }

    #[test]
    fn get_byte_array__released_buffer__reused() {
        let pool = BufferPool::new();
        let mut buffer = pool.get_byte_array();
        assert_eq!(buffer.len(), INITIAL_DEFAULT_BUFFER_SIZE);
        buffer[0] = 42;
        assert!(pool.release_byte_array(buffer));
        assert_eq!(pool.buffer_count(), 1);
        assert_eq!(pool.pool_size(), u64::try_from(INITIAL_DEFAULT_BUFFER_SIZE).unwrap());

        let reused = pool.get_byte_array();
        assert_eq!(reused.len(), INITIAL_DEFAULT_BUFFER_SIZE);
        assert_eq!(reused[0], 42);
        assert_eq!(pool.buffer_count(), 0);
        assert_eq!(pool.pool_size(), 0);
    }

    #[test]
    fn get_byte_array_sized__different_lengths__kept_separate() {
        let pool = BufferPool::new();
        assert!(pool.release_byte_array(vec![1, 2, 3]));
        assert!(pool.release_byte_array(vec![4, 5]));
        assert_eq!(pool.buffer_count(), 2);
        assert_eq!(pool.pool_size(), 5);

        let three = pool.get_byte_array_sized(3);
        assert_eq!(three, vec![1, 2, 3]);
        assert_eq!(pool.buffer_count(), 1);
        assert_eq!(pool.pool_size(), 2);

        let fresh = pool.get_byte_array_sized(7);
        assert_eq!(fresh, vec![0; 7]);
        assert_eq!(pool.buffer_count(), 1);
    }

    #[test]
    fn release_byte_array__max_pool_size__rejects_overflow() {
        let pool = BufferPool::new();
        pool.set_max_pool_size(Some(5));
        assert_eq!(pool.max_pool_size(), Some(5));
        assert!(pool.release_byte_array(vec![0; 3]));
        assert!(pool.release_byte_array(vec![0; 2]));
        assert!(!pool.release_byte_array(vec![0; 1]));
        assert_eq!(pool.pool_size(), 5);
        assert_eq!(pool.buffer_count(), 2);
    }

    #[test]
    fn release_byte_array__unlimited__accepts_any_size() {
        let pool = BufferPool::new();
        pool.set_max_pool_size(None);
        assert_eq!(pool.max_pool_size(), None);
        assert!(pool.release_byte_array(vec![0; 4096]));
        assert!(pool.release_byte_array(vec![0; 4096]));
        assert_eq!(pool.pool_size(), 8192);
    }

    #[test]
    fn set_default_buffer_size__changes_get_byte_array_length() {
        let pool = BufferPool::new();
        pool.set_default_buffer_size(27);
        assert_eq!(pool.default_buffer_size(), 27);
        assert_eq!(pool.get_byte_array().len(), 27);
    }
}
