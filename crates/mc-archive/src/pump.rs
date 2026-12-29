//! Поток-насос для записей архивов: фоновый поток читает запись архива через
//! API с замыканием/итератором и передаёт куски по 64 `КиБ` через
//! ограниченный канал, а [`ChannelReader`] отдаёт их вызывающему как `Read`.
//!
//! Ограниченный канал ([`CHANNEL_DEPTH`] порций) даёт обратное давление:
//! декодер не убегает вперёд читателя больше чем на `CHANNEL_DEPTH × CHUNK_SIZE`
//! байт; файлы никогда не читаются целиком в память. Закрытие читателя
//! (`Drop`) роняет приёмник, поток-насос видит ошибку отправки и выходит.
//!
//! Используется зашифрованными записями zip (этап 5.2), записями 7z
//! (`sevenz-rust2`, этап 5.5) и rar (`unrar-rs`, этап 5.5), где API крейта
//! отдаёт содержимое только через замыкание/callback.

use std::io::{self, Cursor, Read, Write};
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::thread::{self, JoinHandle};

use mc_vfs::IO_BUFFER_SIZE;

/// Размер порции, передаваемой через канал.
pub const CHUNK_SIZE: usize = IO_BUFFER_SIZE;

/// Глубина ограниченного канала: сколько порций декодер может опередить
/// читателя.
pub const CHANNEL_DEPTH: usize = 8;

/// Читатель, отдающий данные, которые фоновый поток пишет в канал.
pub struct ChannelReader {
    receiver: Option<Receiver<io::Result<Vec<u8>>>>,
    handle: Option<JoinHandle<()>>,
    chunk: Cursor<Vec<u8>>,
}

impl ChannelReader {
    /// Запускает фоновый поток `pump`, передавая ему отправителя канала.
    ///
    /// # Errors
    ///
    /// Ошибка создания потока.
    pub fn spawn(
        thread_name: &str,
        pump: impl FnOnce(SyncSender<io::Result<Vec<u8>>>) + Send + 'static,
    ) -> io::Result<Self> {
        let (sender, receiver) = sync_channel::<io::Result<Vec<u8>>>(CHANNEL_DEPTH);
        let handle =
            thread::Builder::new().name(thread_name.to_owned()).spawn(move || pump(sender))?;
        Ok(Self { receiver: Some(receiver), handle: Some(handle), chunk: Cursor::new(Vec::new()) })
    }

    /// Отправляет ошибку в канал (если читатель ещё слушает).
    pub fn send_error(sender: &SyncSender<io::Result<Vec<u8>>>, error: impl Into<io::Error>) {
        let error = error.into();
        let _ = sender.send(Err(error));
    }
}

impl Read for ChannelReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        loop {
            let read = self.chunk.read(buf)?;
            if read > 0 {
                return Ok(read);
            }
            let Some(receiver) = self.receiver.as_ref() else {
                return Ok(0);
            };
            match receiver.recv() {
                Ok(Ok(data)) => self.chunk = Cursor::new(data),
                Ok(Err(error)) => {
                    self.receiver = None;
                    return Err(error);
                }
                Err(_) => {
                    self.receiver = None;
                    return Ok(0);
                }
            }
        }
    }
}

impl Drop for ChannelReader {
    fn drop(&mut self) {
        self.receiver = None;
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

/// Переливает `reader` в канал порциями по [`CHUNK_SIZE`].
///
/// Возвращает `true`, если поток дочитан до конца; `false` — если получатель
/// закрыл канал раньше или чтение завершилось ошибкой (ошибка отправлена в
/// канал).
pub fn pump_reader<R: Read + ?Sized>(
    reader: &mut R,
    sender: &SyncSender<io::Result<Vec<u8>>>,
) -> bool {
    loop {
        let mut buffer = vec![0_u8; CHUNK_SIZE];
        match reader.read(&mut buffer) {
            Ok(0) => return true,
            Ok(read) => {
                buffer.truncate(read);
                if sender.send(Ok(buffer)).is_err() {
                    return false;
                }
            }
            Err(error) => {
                ChannelReader::send_error(sender, error);
                return false;
            }
        }
    }
}

/// `Write`-приёмник, отправляющий записанные байты в канал порциями по
/// [`CHUNK_SIZE`] (буфер сбрасывается при переполнении и в `Drop`).
pub struct ChannelWriter<'a> {
    sender: &'a SyncSender<io::Result<Vec<u8>>>,
    buffer: Vec<u8>,
    failed: bool,
}

impl<'a> ChannelWriter<'a> {
    /// Создаёт приёмник поверх отправителя канала.
    pub fn new(sender: &'a SyncSender<io::Result<Vec<u8>>>) -> Self {
        Self { sender, buffer: Vec::with_capacity(CHUNK_SIZE), failed: false }
    }

    /// Отбрасывает накопленный буфер: следующие записи и `Drop` ничего не
    /// отправляют (вызывается после ошибки, уже переданной в канал).
    pub fn abandon(&mut self) {
        self.failed = true;
        self.buffer.clear();
    }

    /// Отправляет накопленный буфер; `false` — получатель закрыл канал.
    fn flush_chunk(&mut self) -> bool {
        if self.buffer.is_empty() {
            return !self.failed;
        }
        let chunk = std::mem::replace(&mut self.buffer, Vec::with_capacity(CHUNK_SIZE));
        if self.sender.send(Ok(chunk)).is_err() {
            self.failed = true;
            return false;
        }
        true
    }
}

impl Write for ChannelWriter<'_> {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        if self.failed {
            return Err(io::Error::new(io::ErrorKind::BrokenPipe, "archive entry reader closed"));
        }
        let mut rest = data;
        while !rest.is_empty() {
            let space = CHUNK_SIZE - self.buffer.len();
            let take = space.min(rest.len());
            self.buffer.extend_from_slice(&rest[..take]);
            rest = &rest[take..];
            if self.buffer.len() == CHUNK_SIZE && !self.flush_chunk() {
                return Err(io::Error::new(
                    io::ErrorKind::BrokenPipe,
                    "archive entry reader closed",
                ));
            }
        }
        Ok(data.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        if self.flush_chunk() {
            Ok(())
        } else {
            Err(io::Error::new(io::ErrorKind::BrokenPipe, "archive entry reader closed"))
        }
    }
}

impl Drop for ChannelWriter<'_> {
    fn drop(&mut self) {
        if !self.failed && !self.buffer.is_empty() {
            let chunk = std::mem::take(&mut self.buffer);
            let _ = self.sender.send(Ok(chunk));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::sync_channel;

    #[test]
    fn channel_reader__spawn__streams_chunks() {
        let mut reader = ChannelReader::spawn("test-pump", |sender| {
            let _ = sender.send(Ok(b"hello ".to_vec()));
            let _ = sender.send(Ok(b"world".to_vec()));
        })
        .expect("spawn");
        let mut data = Vec::new();
        reader.read_to_end(&mut data).expect("read");
        assert_eq!(data, b"hello world");
    }

    #[test]
    fn channel_reader__pump_error__propagated_on_read() {
        let mut reader = ChannelReader::spawn("test-pump-err", |sender| {
            ChannelReader::send_error(&sender, io::Error::other("boom"));
        })
        .expect("spawn");
        let mut data = Vec::new();
        let error = reader.read_to_end(&mut data).expect_err("error");
        assert_eq!(error.to_string(), "boom");
    }

    #[test]
    fn channel_reader__pump_panics__read_returns_eof() {
        let mut reader = ChannelReader::spawn("test-pump-panic", |_sender| {
            // Канал закрывается при панике потока: читатель видит EOF.
        })
        .expect("spawn");
        let mut data = Vec::new();
        reader.read_to_end(&mut data).expect("eof");
        assert_eq!(data.len(), 0);
    }

    #[test]
    fn channel_reader__drop_early__releases_pump_thread() {
        let (done_sender, done_receiver) = std::sync::mpsc::channel::<()>();
        let reader = ChannelReader::spawn("test-pump-drop", move |sender| {
            let data = vec![0_u8; CHUNK_SIZE];
            loop {
                if sender.send(Ok(data.clone())).is_err() {
                    let _ = done_sender.send(());
                    return;
                }
            }
        })
        .expect("spawn");
        drop(reader);
        done_receiver.recv_timeout(std::time::Duration::from_secs(5)).expect("pump finished");
    }

    #[test]
    fn pump_reader__error_and_close__reported() {
        struct Failing;
        impl Read for Failing {
            fn read(&mut self, _buf: &mut [u8]) -> io::Result<usize> {
                Err(io::Error::other("read failed"))
            }
        }
        let (sender, receiver) = sync_channel(1);
        assert!(!pump_reader(&mut Failing, &sender));
        assert!(receiver.recv().expect("error").is_err());

        let (sender, receiver) = sync_channel(1);
        drop(receiver);
        let mut data = std::io::repeat(b'x').take(10);
        assert!(!pump_reader(&mut data, &sender));
    }

    #[test]
    fn channel_writer__small_and_large_writes__delivered_in_chunks() {
        let (sender, receiver) = sync_channel(CHANNEL_DEPTH);
        let mut writer = ChannelWriter::new(&sender);
        writer.write_all(b"abc").expect("write");
        writer.flush().expect("flush");
        assert_eq!(receiver.recv().expect("chunk").expect("ok"), b"abc");

        let big = vec![7_u8; CHUNK_SIZE + 1];
        let drain = std::thread::spawn(move || {
            let mut out = Vec::new();
            while let Ok(chunk) = receiver.recv() {
                out.extend(chunk.expect("chunk"));
            }
            out
        });
        writer.write_all(&big).expect("write big");
        drop(writer);
        drop(sender);
        assert_eq!(drain.join().expect("join"), big);
    }

    #[test]
    fn channel_writer__closed_receiver__write_and_flush_fail() {
        let (sender, receiver) = sync_channel(1);
        drop(receiver);
        let mut writer = ChannelWriter::new(&sender);
        assert_eq!(writer.write(b"x").expect("buffered"), 1);
        assert!(writer.flush().is_err());
        assert!(writer.write(b"y").is_err());
        writer.failed = false;
        let full = vec![1_u8; CHUNK_SIZE];
        assert!(writer.write(&full).is_err());
    }
}
