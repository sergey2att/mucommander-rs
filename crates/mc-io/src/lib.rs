//! Потоки ввода-вывода и кодировки порта muCommander — порт `commons-io`
//! (этапы 3.1–3.3).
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
//! - [`multi_output`] — [`MultiOutputStream`];
//! - [`base64`] — таблицы, кодирование/декодирование и потоки Base64;
//! - [`bom`] — BOM-константы, определение и потоки чтения/записи BOM;
//! - [`byte_utils`] — [`set_bit`] и [`to_hex_string`];
//! - [`binary_detector`] — [`guess_binary`] и [`guess_binary_reader`];
//! - [`encoding_detector`] — минимальный детектор Unicode-кодировок
//!   [`detect_encoding`] (ICU не используется);
//! - [`throughput`] — ограничение пропускной способности чтения
//!   [`ThroughputLimitInputStream`] и разделяемый [`ThroughputLimiter`].
//!
//! Что сознательно не портировано (см. `docs/STAGES.md`, журнал этапов
//! 3.1–3.3):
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
//!   таких методов нет, `close` заменён на `Drop`;
//! - `security/*` (`ChecksumMessageDigest`, `CRC32MessageDigest`,
//!   `Adler32MessageDigest`, `MuProvider`) заменены трейтом [`Digest`] и
//!   [`Crc32`]/[`Adler32`] ещё на этапе 3.1;
//! - полноценный ICU-детектор кодировок — заменён минимальным
//!   [`encoding_detector`] (BOM, UTF-16 по нулевым байтам, валидный UTF-8);
//! - `SinkOutputStream` — `std::io::sink()`, `FixedByteArrayOutputStream` —
//!   запись в `&mut [u8]`; `SilenceableOutputStream` нужен только
//!   Swing-иконкам, `FailSafePipedInputStream` в оригинале никем не
//!   используется (подробности — в журнале этапа 3.3).
#![forbid(unsafe_code)]
// R3: имена тестов вида `метод__условие__ожидание` (не snake_case).
#![cfg_attr(test, allow(non_snake_case))]

pub mod base64;
pub mod binary_detector;
pub mod bom;
pub mod bounded;
pub mod buffer_pool;
pub mod byte_utils;
pub mod checksum;
pub mod counter;
pub mod encoding_detector;
pub mod error;
pub mod file_utils;
pub mod multi_output;
pub mod random_access;
pub mod stream_utils;
pub mod throughput;

pub use base64::{
    Base64Error, Base64InputStream, Base64OutputStream, Base64Table, decode, decode_as_bytes,
    decode_as_bytes_with_table, decode_with_table, encode, encode_string, encode_string_with_table,
    encode_with_table,
};
pub use binary_detector::{guess_binary, guess_binary_reader};
pub use bom::{
    Bom, BomInputStream, BomReader, BomWriter, SUPPORTED_BOMS, UTF8_BOM, UTF16_BE_BOM,
    UTF16_LE_BOM, UTF32_BE_BOM, UTF32_LE_BOM, detect_bom,
};
pub use bounded::{Bounded, BoundedInputStream, BoundedOutputStream};
pub use buffer_pool::BufferPool;
pub use byte_utils::{set_bit, to_hex_string};
pub use checksum::{Adler32, ChecksumInputStream, ChecksumOutputStream, Crc32, Digest};
pub use counter::{ByteCounter, CounterInputStream, CounterOutputStream};
pub use encoding_detector::{detect_encoding, detect_encoding_reader};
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
pub use throughput::{ThroughputLimitInputStream, ThroughputLimiter};
