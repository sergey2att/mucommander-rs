//! Типы ошибок `mc-util`.

use std::fmt;
use std::io;

/// Ошибка переполнения кольцевого буфера при неблокирующей записи.
///
/// Порт `BufferOverflowException` из `commons-util`. Конвертируется в
/// [`std::io::Error`] через [`From`], исходное значение доступно через
/// `err.get_ref().and_then(|e| e.downcast_ref::<BufferOverflowException>())`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct BufferOverflowException;

impl fmt::Display for BufferOverflowException {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("CircularByteBuffer is full")
    }
}

impl std::error::Error for BufferOverflowException {}

impl From<BufferOverflowException> for io::Error {
    fn from(error: BufferOverflowException) -> Self {
        Self::other(error)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display__overflow__mentions_buffer() {
        assert!(BufferOverflowException.to_string().contains("CircularByteBuffer is full"));
    }

    #[test]
    fn from__overflow__preserves_value_in_io_error() {
        let error = io::Error::from(BufferOverflowException);
        assert_eq!(
            error.get_ref().and_then(|inner| inner.downcast_ref::<BufferOverflowException>()),
            Some(&BufferOverflowException)
        );
    }
}
