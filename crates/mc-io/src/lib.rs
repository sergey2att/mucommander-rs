//! Потоки ввода-вывода порта muCommander — порт `commons-io` (этап 3.1).
//!
//! Крейт переносит то, чего нет в `std::io`:
//!
//! - [`bounded`] — [`BoundedInputStream`] и [`BoundedOutputStream`] с
//!   пределами, счётчиками и ошибкой выхода за границу;
//! - [`counter`] — потокобезопасный [`ByteCounter`] и обёртки
//!   [`CounterInputStream`]/[`CounterOutputStream`] для прогресса;
//! - [`checksum`] — `Digest`, `Crc32`/`Adler32` и потоки
//!   [`ChecksumInputStream`]/[`ChecksumOutputStream`];
//! - [`buffer_pool`] — [`BufferPool`] для переиспользования `Vec<u8>`;
//! - [`stream_utils`] — копирование, копирование блока и пропуск байт;
//! - [`random_access`] — трейты произвольного доступа,
//!   [`BlockRandomInputStream`] и [`BufferedRandomOutputStream`];
//! - [`file_utils`] — [`normalize_with_nfd`] для путей macOS;
//! - [`multi_output`] — [`MultiOutputStream`].
//!
//! Что сознательно не портировано (см. `docs/STAGES.md`, журнал этапа 3.1):
//!
//! - `BoundedReader` — Java `Reader<char>` не имеет аналога в `std::io`;
//! - `FilteredOutputStream`, `FilteredRandomOutputStream`,
//!   `FilterRandomAccessInputStream` — делегирующие базы для наследования;
//!   в Rust нужные трейты реализуются напрямую;
//! - `RandomGeneratorInputStream` — тестовый генератор, заменён
//!   `mc_testkit::deterministic_bytes`;
//! - `StreamUtils::{transcode, read_fully, read_until_eof, read_as_string,
//!   fill_with_constant}` — `transcode` отложен до charset-слоя (3.2/6),
//!   остальные покрывает `std::io`;
//! - варианты `BufferPool` для `char[]`/`ByteBuffer`/`CharBuffer` — в Rust
//!   остаётся `Vec<u8>`; глобального статического пула нет;
//! - `mark`/`reset`/`available`/`close` потоков — у `std::io::Read`/`Write`
//!   таких методов нет, `close` заменён на `Drop`.
#![forbid(unsafe_code)]
// R3: имена тестов вида `метод__условие__ожидание` (не snake_case).
#![cfg_attr(test, allow(non_snake_case))]

pub mod bounded;
pub mod buffer_pool;
pub mod checksum;
pub mod counter;
pub mod error;
pub mod file_utils;
pub mod multi_output;
pub mod random_access;
pub mod stream_utils;

pub use bounded::{Bounded, BoundedInputStream, BoundedOutputStream};
pub use buffer_pool::BufferPool;
pub use checksum::{Adler32, ChecksumInputStream, ChecksumOutputStream, Crc32, Digest};
pub use counter::{ByteCounter, CounterInputStream, CounterOutputStream};
pub use error::{FileTransferError, FileTransferException, StreamOutOfBoundException};
pub use file_utils::normalize_with_nfd;
pub use multi_output::MultiOutputStream;
pub use random_access::{
    BlockRandomInputStream, BlockSource, BufferedRandomOutputStream, RandomAccess,
    RandomAccessRead, RandomAccessWrite,
};
pub use stream_utils::{
    copy_chunk, copy_chunk_buffered, copy_stream, copy_stream_limited, copy_stream_with_buffer,
    copy_stream_with_buffer_size, read_up_to, skip_fully,
};
