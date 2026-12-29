//! Tar-формат (этап 5.2) поверх крейта [`tar`].
//!
//! Порт `TarArchiveFile`/`TarEntryIterator`/`TarFormatProvider` и
//! `TarArchiver` Java-оригинала. Чтение потоковое: заголовок очередной записи
//! разбирается через `tar::Archive` поверх того же потока, данные
//! пропускаются с учётом выравнивания блоками по 512 байт; содержимое записи
//! в [`Archive::open_entry`] читается с начала архива (как в Java) и
//! ограничивается размером записи. Длинные имена/цели ссылок GNU (`L`/`K`) и
//! PAX-заголовки обрабатывает крейт `tar`. Запись поддерживает GNU long name
//! и long link, права, дату (секунды), владельца/группу не пишет (как
//! `TarArchiver` оригинала).
//!
//! Отличия от Java-оригинала:
//!
//! - владелец/группа читаются как UTF-8 с заменой ошибок (в оригинале —
//!   кодировка commons-compress);
//! - `close()` пишет стандартный маркер конца архива (1024 нулевых байта,
//!   как `TarArchiveOutputStream`).

// Ночной lint option_if_let_else предлагает map_or_else-замыкания, которые llvm-cov считает отдельными функциями.
#![allow(clippy::option_if_let_else)]
use std::io::{self, Read, Write};

use mc_vfs::{
    DEFAULT_DIRECTORY_PERMISSIONS, DEFAULT_FILE_PERMISSIONS, FileError, FileHandle, PermissionBits,
    SimpleFilePermissions,
};

use crate::archive::{Archive, ArchiveFormatProvider, OpenOptions};
use crate::entry::ArchiveEntry;
use crate::error::ArchiveError;
use crate::format::{ArchiverFormat, normalize_entry_path};
use crate::iterator::ArchiveEntryIterator;
use crate::writer::ArchiveWriter;

/// Расширения tar-архивов (`TarFormatProvider.EXTENSIONS`).
pub const TAR_EXTENSIONS: &[&str] = &[".tar", ".cbt", ".ova"];
/// Размер блока tar.
const BLOCK_SIZE: usize = 512;
/// Маркер конца архива: два нулевых блока.
const END_MARKER: [u8; BLOCK_SIZE * 2] = [0; BLOCK_SIZE * 2];

/// Провайдер tar-формата (`TarFormatProvider` Java-оригинала).
#[derive(Debug, Default, Clone, Copy)]
pub struct TarFormatProvider;

impl ArchiveFormatProvider for TarFormatProvider {
    fn name(&self) -> &'static str {
        "tar"
    }

    fn extensions(&self) -> &[&str] {
        TAR_EXTENSIONS
    }

    fn open(
        &self,
        file: FileHandle,
        _options: &OpenOptions,
    ) -> Result<Box<dyn Archive>, ArchiveError> {
        Ok(Box::new(TarArchive::new(file)))
    }
}

/// Открытый tar-архив (реализация [`Archive`] для чтения).
pub struct TarArchive {
    file: FileHandle,
}

impl std::fmt::Debug for TarArchive {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TarArchive").field("file", &self.file.url()).finish_non_exhaustive()
    }
}

impl TarArchive {
    /// Создаёт архив поверх файла `file`.
    #[must_use]
    pub const fn new(file: FileHandle) -> Self {
        Self { file }
    }

    /// Файл VFS, на котором открыт архив.
    #[must_use]
    pub const fn file(&self) -> &FileHandle {
        &self.file
    }

    fn open_input(&self) -> Result<Box<dyn Read + Send>, ArchiveError> {
        match self.file.input_stream() {
            Ok(stream) => Ok(stream),
            Err(FileError::Io(error)) => Err(ArchiveError::Io(error)),
            Err(other) => Err(ArchiveError::Io(io::Error::other(other))),
        }
    }
}

impl Archive for TarArchive {
    fn entries(&self) -> Result<Box<dyn ArchiveEntryIterator>, ArchiveError> {
        let reader = self.open_input()?;
        Ok(Box::new(TarEntryIterator { reader: Some(reader), done: false }))
    }

    fn open_entry(&self, entry: &ArchiveEntry) -> Result<Box<dyn Read + Send>, ArchiveError> {
        if entry.is_directory() {
            return Err(
                io::Error::new(io::ErrorKind::InvalidInput, "tar entry is a directory").into()
            );
        }
        let mut reader = self.open_input()?;
        let target = entry.path();
        loop {
            let Some(header) = read_tar_header(&mut *reader)? else {
                return Err(ArchiveError::EntryNotFound(entry.path().to_owned()));
            };
            if header.name == target {
                return Ok(Box::new(reader.take(header.size)));
            }
            skip_tar_data(&mut *reader, header.size)?;
        }
    }
}

struct TarHeaderMeta {
    name: String,
    size: u64,
    directory: bool,
    symlink: bool,
    link_target: String,
    mode: u32,
    mtime_seconds: u64,
    owner: String,
    group: String,
}

impl TarHeaderMeta {
    fn into_entry(self) -> ArchiveEntry {
        let size = i64::try_from(self.size).unwrap_or(i64::MAX);
        let date = i64::try_from(self.mtime_seconds).unwrap_or(i64::MAX).saturating_mul(1000);
        let mut entry = ArchiveEntry::new(self.name, self.directory, date, size, true);
        entry.set_permissions(SimpleFilePermissions::new(
            i32::try_from(self.mode & 0o777).unwrap_or(0),
        ));
        entry.set_owner(Some(self.owner));
        entry.set_group(Some(self.group));
        entry.set_symlink(self.symlink);
        entry.set_link_target(Some(self.link_target));
        entry
    }
}

/// Читает один заголовок tar, оставляя поток на начале данных записи.
///
/// Расширенные заголовки (GNU long name/link, PAX) обрабатываются крейтом
/// `tar`; имя и цель ссылки декодируются как UTF-8 с заменой ошибок.
fn read_tar_header<R: Read + ?Sized>(
    reader: &mut R,
) -> Result<Option<TarHeaderMeta>, ArchiveError> {
    let mut archive = tar::Archive::new(&mut *reader);
    let mut entries = archive.entries()?;
    let Some(next) = entries.next() else {
        return Ok(None);
    };
    let entry = next?;
    let header = entry.header();
    let name = String::from_utf8_lossy(&entry.path_bytes()).into_owned();
    let link_target = match entry.link_name_bytes() {
        Some(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
        None => String::new(),
    };
    let mode = header.mode()?;
    let mtime_seconds = header.mtime()?;
    let owner = match header.username() {
        Ok(Some(value)) => value.to_owned(),
        _ => String::new(),
    };
    let group = match header.groupname() {
        Ok(Some(value)) => value.to_owned(),
        _ => String::new(),
    };
    let entry_type = header.entry_type();
    Ok(Some(TarHeaderMeta {
        name,
        size: entry.size(),
        directory: entry_type.is_dir(),
        symlink: entry_type.is_symlink(),
        link_target,
        mode,
        mtime_seconds,
        owner,
        group,
    }))
}

fn tar_padded_size(size: u64) -> u64 {
    let block = u64::try_from(BLOCK_SIZE).unwrap_or(512);
    let remainder = size % block;
    if remainder == 0 { size } else { size.saturating_add(block - remainder) }
}

fn skip_tar_data<R: Read + ?Sized>(reader: &mut R, size: u64) -> Result<(), ArchiveError> {
    let total = tar_padded_size(size);
    let mut limited = reader.take(total);
    let copied = io::copy(&mut limited, &mut io::sink())?;
    if copied != total {
        return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "truncated tar entry data").into());
    }
    Ok(())
}

struct TarEntryIterator {
    reader: Option<Box<dyn Read + Send>>,
    done: bool,
}

impl ArchiveEntryIterator for TarEntryIterator {
    fn next_entry(&mut self) -> Result<Option<ArchiveEntry>, ArchiveError> {
        if self.done {
            return Ok(None);
        }
        let Some(reader) = self.reader.as_mut() else {
            return Ok(None);
        };
        let header = match read_tar_header(&mut **reader) {
            Ok(Some(header)) => header,
            Ok(None) => {
                self.done = true;
                return Ok(None);
            }
            Err(error) => {
                self.done = true;
                return Err(error);
            }
        };
        if let Err(error) = skip_tar_data(&mut **reader, header.size) {
            self.done = true;
            return Err(error);
        }
        Ok(Some(header.into_entry()))
    }

    fn close(&mut self) -> Result<(), ArchiveError> {
        self.reader = None;
        self.done = true;
        Ok(())
    }
}

struct TarEntryState {
    remaining: u64,
    written: u64,
}

type TarFinalizer<W> = Box<dyn FnOnce(&mut W) -> io::Result<()>>;

/// Писатель tar-архива (порт `TarArchiver` Java-оригинала).
///
/// Потоковый: заголовок пишется сразу с известным из [`ArchiveEntry::size`]
/// размером, содержимое записи пишется через [`Write`] этого же писателя;
/// следующий `create_entry`/`close` дописывает выравнивание и проверяет, что
/// записано ровно объявленное число байт. Длинные имена и цели ссылок
/// записываются GNU-расширениями (`L`/`K`).
pub struct TarArchiveWriter<W: Write> {
    output: Option<W>,
    format: ArchiverFormat,
    finalizer: Option<TarFinalizer<W>>,
    current: Option<TarEntryState>,
    closed: bool,
}

impl<W: Write> std::fmt::Debug for TarArchiveWriter<W> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TarArchiveWriter")
            .field("format", &self.format)
            .field("closed", &self.closed)
            .field("has_current", &self.current.is_some())
            .finish_non_exhaustive()
    }
}

impl<W: Write> TarArchiveWriter<W> {
    /// Создаёт писатель несжатого tar (`ArchiverFormat::Tar`).
    pub fn new(output: W) -> Self {
        Self {
            output: Some(output),
            format: ArchiverFormat::Tar,
            finalizer: None,
            current: None,
            closed: false,
        }
    }

    /// Внутренний конструктор для `tar.gz`/`tar.bz2`/`tar.xz`: при закрытии
    /// после маркера конца вызывается `finalizer` (завершение компрессора).
    pub(crate) fn with_finalizer(
        output: W,
        format: ArchiverFormat,
        finalizer: TarFinalizer<W>,
    ) -> Self {
        Self {
            output: Some(output),
            format,
            finalizer: Some(finalizer),
            current: None,
            closed: false,
        }
    }

    /// Завершает архив и возвращает приёмник.
    ///
    /// # Errors
    ///
    /// Ошибка ввода-вывода или несоответствие размера записи.
    pub fn into_inner(mut self) -> Result<W, ArchiveError> {
        self.close()?;
        match self.output.take() {
            Some(output) => Ok(output),
            None => Err(ArchiveError::Io(io::Error::other("tar writer has no output"))),
        }
    }

    fn close_entry(&mut self) -> Result<(), ArchiveError> {
        let Some(state) = self.current.take() else {
            return Ok(());
        };
        if state.remaining != 0 {
            return Err(ArchiveError::Io(io::Error::new(
                io::ErrorKind::InvalidInput,
                "tar entry size mismatch",
            )));
        }
        let Some(output) = self.output.as_mut() else {
            return Err(ArchiveError::Io(io::Error::other("tar writer is closed")));
        };
        let remainder = state.written % u64::try_from(BLOCK_SIZE).unwrap_or(512);
        if remainder != 0 {
            let padding = u64::try_from(BLOCK_SIZE).unwrap_or(512) - remainder;
            let zeros = [0_u8; BLOCK_SIZE];
            output.write_all(&zeros[..usize::try_from(padding).unwrap_or(0)])?;
        }
        Ok(())
    }

    fn write_gnu_extension(
        output: &mut W,
        payload: &[u8],
        entry_type: tar::EntryType,
    ) -> io::Result<()> {
        let mut extension = tar::Header::new_gnu();
        extension.set_path("././@LongLink")?;
        extension.set_entry_type(entry_type);
        extension.set_size(u64::try_from(payload.len()).unwrap_or(0).saturating_add(1));
        extension.set_mode(0o644);
        extension.set_mtime(0);
        extension.set_uid(0);
        extension.set_gid(0);
        extension.set_cksum();
        output.write_all(extension.as_bytes())?;
        output.write_all(payload)?;
        output.write_all(&[0])?;
        let data_len = payload.len().saturating_add(1);
        let remainder = data_len % BLOCK_SIZE;
        if remainder != 0 {
            let zeros = [0_u8; BLOCK_SIZE];
            output.write_all(&zeros[..BLOCK_SIZE - remainder])?;
        }
        Ok(())
    }

    fn reset_bytes(field: &mut [u8], bytes: &[u8]) {
        field.fill(0);
        let length = field.len().min(bytes.len());
        field[..length].copy_from_slice(&bytes[..length]);
    }

    /// Пишет заголовок записи; возвращает `true`, если у записи нет
    /// содержимого (каталог или симлинк).
    fn write_header(&mut self, entry: &ArchiveEntry) -> Result<bool, ArchiveError> {
        let directory = entry.is_directory() && !entry.is_symlink();
        let path = normalize_entry_path(entry.path(), directory);
        let size = if directory || entry.is_symlink() {
            0
        } else {
            u64::try_from(entry.size().max(0)).unwrap_or(0)
        };
        let defaults =
            if directory { &DEFAULT_DIRECTORY_PERMISSIONS } else { &DEFAULT_FILE_PERMISSIONS };
        let permissions = SimpleFilePermissions::pad_permissions(entry.permissions(), defaults);
        let mode = u32::try_from(permissions.int_value() & 0o7777).unwrap_or(0);

        let Some(output) = self.output.as_mut() else {
            return Err(ArchiveError::Io(io::Error::other("tar writer is closed")));
        };
        let mut header = tar::Header::new_gnu();
        header.set_mode(mode);
        header.set_mtime(u64::try_from(entry.date().max(0) / 1000).unwrap_or(0));
        header.set_uid(0);
        header.set_gid(0);
        header.set_size(size);
        if directory {
            header.set_entry_type(tar::EntryType::Directory);
        } else if entry.is_symlink() {
            header.set_entry_type(tar::EntryType::Symlink);
        } else {
            header.set_entry_type(tar::EntryType::Regular);
        }

        match header.set_path(&path) {
            Ok(()) => {}
            Err(error) => {
                if path.len() < 100 {
                    return Err(ArchiveError::Io(error));
                }
                let bytes = path.as_bytes();
                Self::write_gnu_extension(output, bytes, tar::EntryType::GNULongName)?;
                let truncated = truncate_utf8(bytes, 100);
                Self::reset_bytes(&mut header.as_old_mut().name, truncated);
            }
        }

        if entry.is_symlink() {
            let target = entry.link_target().unwrap_or("");
            if !target.is_empty() {
                match header.set_link_name(target) {
                    Ok(()) => {}
                    Err(error) => {
                        if target.len() < 100 {
                            return Err(ArchiveError::Io(error));
                        }
                        let bytes = target.as_bytes();
                        Self::write_gnu_extension(output, bytes, tar::EntryType::GNULongLink)?;
                        let truncated = truncate_utf8(bytes, 100);
                        Self::reset_bytes(&mut header.as_old_mut().linkname, truncated);
                    }
                }
            }
        }
        header.set_cksum();
        output.write_all(header.as_bytes())?;
        if directory || entry.is_symlink() {
            return Ok(true);
        }
        self.current = Some(TarEntryState { remaining: size, written: 0 });
        Ok(false)
    }
}

fn truncate_utf8(bytes: &[u8], max: usize) -> &[u8] {
    if bytes.len() <= max {
        return bytes;
    }
    match std::str::from_utf8(&bytes[..max]) {
        Ok(_) => &bytes[..max],
        Err(error) => &bytes[..error.valid_up_to()],
    }
}

impl<W: Write> ArchiveWriter for TarArchiveWriter<W> {
    fn format(&self) -> ArchiverFormat {
        self.format
    }

    fn create_entry(
        &mut self,
        entry: &ArchiveEntry,
    ) -> Result<Option<&mut dyn Write>, ArchiveError> {
        if self.closed {
            return Err(ArchiveError::Io(io::Error::other("tar writer is closed")));
        }
        self.close_entry()?;
        if self.write_header(entry)? { Ok(None) } else { Ok(Some(self)) }
    }

    fn close(&mut self) -> Result<(), ArchiveError> {
        if self.closed {
            return Ok(());
        }
        if let Err(error) = self.close_entry() {
            self.closed = true;
            return Err(error);
        }
        let Some(output) = self.output.as_mut() else {
            self.closed = true;
            return Err(ArchiveError::Io(io::Error::other("tar writer is closed")));
        };
        output.write_all(&END_MARKER)?;
        output.flush()?;
        if let Some(finalizer) = self.finalizer.take() {
            finalizer(output)?;
            output.flush()?;
        }
        self.closed = true;
        Ok(())
    }
}

impl<W: Write> Write for TarArchiveWriter<W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let Some(state) = self.current.as_mut() else {
            return Err(io::Error::new(io::ErrorKind::WriteZero, "no current tar entry"));
        };
        if buf.is_empty() {
            return Ok(0);
        }
        if state.remaining == 0 {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "tar entry size exceeded"));
        }
        let allowed = usize::try_from(state.remaining).unwrap_or(usize::MAX).min(buf.len());
        let Some(output) = self.output.as_mut() else {
            return Err(io::Error::new(io::ErrorKind::BrokenPipe, "tar writer is closed"));
        };
        let written = output.write(&buf[..allowed])?;
        state.remaining = state.remaining.saturating_sub(u64::try_from(written).unwrap_or(0));
        state.written = state.written.saturating_add(u64::try_from(written).unwrap_or(0));
        Ok(written)
    }

    fn flush(&mut self) -> io::Result<()> {
        match self.output.as_mut() {
            Some(output) => output.flush(),
            None => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::writer::write_archive_entry;
    use mc_testkit::TempDir;
    use mc_vfs::{PermissionBits, SimpleFilePermissions};
    use mc_vfs_local::LocalFile;
    use std::fs;
    use std::io::Cursor;
    use std::path::Path;
    use std::sync::Arc;

    fn local_handle(path: &Path) -> FileHandle {
        let location = path.to_str().expect("utf-8 path");
        FileHandle::new(Arc::new(LocalFile::from_absolute_location(location).expect("local")))
    }

    fn build_tar(entries: &[(ArchiveEntry, Vec<u8>)]) -> Vec<u8> {
        let mut writer = TarArchiveWriter::new(Vec::new());
        for (entry, content) in entries {
            write_archive_entry(&mut writer, entry, &mut Cursor::new(content)).expect("write");
        }
        writer.into_inner().expect("finish")
    }

    fn read_archive(dir: &TempDir, name: &str, bytes: &[u8]) -> (FileHandle, TarArchive) {
        let path = dir.path().join(name);
        fs::write(&path, bytes).expect("write tar");
        let handle = local_handle(&path);
        let archive = TarArchive::new(handle.clone());
        (handle, archive)
    }

    fn collect_entries(archive: &TarArchive) -> Vec<ArchiveEntry> {
        let mut iterator = archive.entries().expect("entries");
        let mut entries = Vec::new();
        while let Some(entry) = iterator.next_entry().expect("next") {
            entries.push(entry);
        }
        iterator.close().expect("close");
        entries
    }

    #[test]
    fn tar_padded_size__blocks__rounded_to_512() {
        assert_eq!(tar_padded_size(0), 0);
        assert_eq!(tar_padded_size(1), 512);
        assert_eq!(tar_padded_size(512), 512);
        assert_eq!(tar_padded_size(513), 1024);
    }

    #[test]
    fn tar_archive__roundtrip_files_dirs_symlink_and_metadata() {
        let mut dir = ArchiveEntry::new("dir/", true, 1_700_000_000_000, 0, true);
        dir.set_permissions(SimpleFilePermissions::new(0o750));
        let mut file = ArchiveEntry::new("dir/hello.txt", false, 1_700_000_000_000, 11, true);
        file.set_permissions(SimpleFilePermissions::new(0o640));
        let mut link = ArchiveEntry::new("dir/link", false, 1_700_000_000_000, 0, true);
        link.set_symlink(true);
        link.set_link_target(Some("hello.txt".to_owned()));
        let empty = ArchiveEntry::new("empty.txt", false, 1_700_000_000_000, 0, true);
        let bytes = build_tar(&[
            (dir, Vec::new()),
            (file, b"hello world".to_vec()),
            (link, Vec::new()),
            (empty, Vec::new()),
        ]);
        let temp = TempDir::new("tar-roundtrip").expect("temp");
        let (_handle, archive) = read_archive(&temp, "out.tar", &bytes);
        assert!(format!("{archive:?}").contains("TarArchive"));
        let entries = collect_entries(&archive);
        assert_eq!(entries.len(), 4);
        assert_eq!(entries[0].path(), "dir/");
        assert!(entries[0].is_directory());
        assert_eq!(entries[0].permissions().int_value(), 0o750);
        assert_eq!(entries[0].owner(), Some(""));
        assert_eq!(entries[0].group(), Some(""));
        assert_eq!(entries[0].link_target(), Some(""));
        assert_eq!(entries[1].path(), "dir/hello.txt");
        assert_eq!(entries[1].size(), 11);
        assert_eq!(entries[1].date(), 1_700_000_000_000);
        assert_eq!(entries[1].permissions().int_value(), 0o640);
        assert!(entries[2].is_symlink());
        assert_eq!(entries[2].link_target(), Some("hello.txt"));
        assert_eq!(entries[3].path(), "empty.txt");
        assert_eq!(entries[3].size(), 0);

        let mut content = Vec::new();
        archive.open_entry(&entries[1]).expect("stream").read_to_end(&mut content).expect("read");
        assert_eq!(content, b"hello world");
        let mut empty_content = vec![1_u8];
        empty_content.clear();
        archive
            .open_entry(&entries[3])
            .expect("empty")
            .read_to_end(&mut empty_content)
            .expect("read empty");
        assert_eq!(empty_content.len(), 0);
        let mut link_content = Vec::new();
        archive
            .open_entry(&entries[2])
            .expect("link stream")
            .read_to_end(&mut link_content)
            .expect("read link");
        assert_eq!(link_content.len(), 0);
        assert!(matches!(archive.open_entry(&entries[0]), Err(ArchiveError::Io(_))));
        assert!(matches!(
            archive.open_entry(&ArchiveEntry::new("missing", false, 0, 0, true)),
            Err(ArchiveError::EntryNotFound(_))
        ));
    }

    #[test]
    fn tar_writer__long_paths_and_links__gnu_extensions_roundtrip() {
        let long_path = format!("{}/file.txt", "a".repeat(150));
        let long_target = format!("{}/target", "b".repeat(150));
        let file = ArchiveEntry::new(long_path.clone(), false, 1_700_000_000_000, 3, true);
        let mut link = ArchiveEntry::new("long-link", false, 1_700_000_000_000, 0, true);
        link.set_symlink(true);
        link.set_link_target(Some(long_target.clone()));
        let bytes = build_tar(&[(file, b"abc".to_vec()), (link, Vec::new())]);
        let temp = TempDir::new("tar-long").expect("temp");
        let (_handle, archive) = read_archive(&temp, "long.tar", &bytes);
        let entries = collect_entries(&archive);
        assert_eq!(entries[0].path(), long_path);
        assert_eq!(entries[1].link_target(), Some(long_target.as_str()));
        let mut content = String::new();
        archive
            .open_entry(&entries[0])
            .expect("stream")
            .read_to_string(&mut content)
            .expect("read");
        assert_eq!(content, "abc");
    }

    #[test]
    fn tar_archive__pax_and_gnu_long_names_from_tar_crate__readable() {
        let temp = TempDir::new("tar-pax").expect("temp");
        let path = temp.path().join("builder.tar");
        let mut file = fs::File::create(&path).expect("create");
        {
            let mut builder = tar::Builder::new(&mut file);
            let long_name = format!("{}/data.txt", "long".repeat(30));
            let mut header = tar::Header::new_gnu();
            header.set_size(3);
            header.set_mode(0o644);
            header.set_mtime(1_700_000_000);
            header.set_entry_type(tar::EntryType::Regular);
            builder.append_data(&mut header, &long_name, &b"hey"[..]).expect("append");
            let mut dir_header = tar::Header::new_gnu();
            dir_header.set_entry_type(tar::EntryType::Directory);
            dir_header.set_mode(0o755);
            dir_header.set_size(0);
            dir_header.set_mtime(1_700_000_000);
            builder.append_data(&mut dir_header, "folder/", std::io::empty()).expect("dir");
            builder.finish().expect("finish");
        }
        let archive = TarArchive::new(local_handle(&path));
        assert_eq!(archive.file().name(), "builder.tar");
        let entries = collect_entries(&archive);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].path(), format!("{}/data.txt", "long".repeat(30)));
        assert_eq!(entries[1].path(), "folder/");
        let mut content = String::new();
        archive
            .open_entry(&entries[0])
            .expect("stream")
            .read_to_string(&mut content)
            .expect("read");
        assert_eq!(content, "hey");
    }

    #[test]
    fn tar_writer__size_mismatch_and_closed_errors() {
        let mut writer = TarArchiveWriter::new(Vec::new());
        assert_eq!(writer.format(), ArchiverFormat::Tar);
        assert_eq!(writer.format_name(), "Tar");
        assert!(writer.supports_many_entries());
        assert!(!writer.supports_comment());
        assert!(!writer.supports_password());
        assert!(format!("{writer:?}").contains("TarArchiveWriter"));
        let entry = ArchiveEntry::new("a.bin", false, 0, 4, true);
        let _ = writer.create_entry(&entry).expect("entry").expect("stream");
        writer.write_all(b"ab").expect("partial");
        let error = writer.close().expect_err("mismatch");
        assert!(matches!(error, ArchiveError::Io(e) if e.kind() == io::ErrorKind::InvalidInput));
        assert!(writer.closed);
        writer.close().expect("closed idempotent");
        assert!(writer.create_entry(&entry).is_err());
        assert!(writer.write(b"x").is_err());
        writer.flush().expect("flush");

        let mut writer = TarArchiveWriter::new(Vec::new());
        let entry = ArchiveEntry::new("a.bin", false, 0, 1, true);
        let _ = writer.create_entry(&entry).expect("entry").expect("stream");
        let error = writer.write_all(b"toolong").expect_err("too long");
        assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
        assert_eq!(writer.write(b"").expect("empty write"), 0);

        let mut writer = TarArchiveWriter::new(Vec::new());
        let error = writer.write(b"x").expect_err("no entry");
        assert_eq!(error.kind(), io::ErrorKind::WriteZero);
        writer.flush().expect("flush");

        let mut writer = TarArchiveWriter::new(Vec::new());
        writer.close().expect("empty archive");
        let bytes = writer.into_inner().expect("inner");
        assert_eq!(bytes.len(), BLOCK_SIZE * 2);

        let mut writer = TarArchiveWriter::new(Vec::new());
        writer.close().expect("empty close");
        let _ = writer.into_inner();
    }

    #[test]
    fn tar_writer__long_path_validation_and_symlink_without_target() {
        let mut writer = TarArchiveWriter::new(Vec::new());
        // Путь длиннее 100 байт с невалидным UTF-8 не бывает (String), но
        // проверим границу ровно 99/100 символов и пустую цель ссылки.
        let short = ArchiveEntry::new("a".repeat(99), false, 0, 0, true);
        assert!(writer.create_entry(&short).expect("99").is_some());
        let link = ArchiveEntry::new("link", false, 0, 0, true);
        let mut link = link;
        link.set_symlink(true);
        assert!(writer.create_entry(&link).expect("link").is_none());
        let bytes = writer.into_inner().expect("inner");
        assert_ne!(bytes.len(), 0);

        let mut writer = TarArchiveWriter::new(Vec::new());
        let long_dir = ArchiveEntry::new("директория-".repeat(10), true, 0, 0, true);
        assert!(writer.create_entry(&long_dir).expect("long dir").is_none());
        let _ = writer.close();
    }

    #[test]
    fn tar_provider__metadata_and_factory_errors() {
        let provider = TarFormatProvider;
        assert_eq!(ArchiveFormatProvider::name(&provider), "tar");
        assert_eq!(provider.extensions(), &[".tar", ".cbt", ".ova"]);
        let temp = TempDir::new("tar-provider").expect("temp");
        let path = temp.path().join("data.tar");
        fs::write(&path, build_tar(&[(ArchiveEntry::new("a", false, 0, 1, true), b"x".to_vec())]))
            .expect("write");
        let handle = local_handle(&path);
        let opened = provider.open(handle, &OpenOptions::new()).expect("open");
        let mut iterator = opened.entries().expect("entries");
        assert_eq!(iterator.next_entry().expect("next").expect("entry").path(), "a");
        iterator.close().expect("close");

        let missing = local_handle(&temp.path().join("missing.tar"));
        let archive = TarArchive::new(missing);
        assert!(archive.entries().is_err());

        let bad = temp.path().join("bad.tar");
        fs::write(&bad, b"not a tar archive at all").expect("write bad");
        let archive = TarArchive::new(local_handle(&bad));
        let mut iterator = archive.entries().expect("entries");
        assert!(iterator.next_entry().is_err());
        assert!(iterator.next_entry().expect("done").is_none());
        iterator.close().expect("close");
        let mut iterator = archive.entries().expect("entries again");
        iterator.close().expect("close before next");
        assert!(iterator.next_entry().expect("none").is_none());
    }

    #[test]
    fn tar_writer__into_inner_and_truncated_archive_errors() {
        let mut writer = TarArchiveWriter::new(Vec::new());
        write_archive_entry(
            &mut writer,
            &ArchiveEntry::new("a", false, 0, 1, true),
            &mut Cursor::new(b"x"),
        )
        .expect("write");
        let bytes = writer.into_inner().expect("inner");
        assert!(bytes.len() >= 1024);

        let temp = TempDir::new("tar-truncated").expect("temp");
        let (_handle, archive) = read_archive(&temp, "trunc.tar", &bytes[..1200]);
        let mut iterator = archive.entries().expect("entries");
        let first = iterator.next_entry().expect("first").expect("entry");
        assert_eq!(first.path(), "a");
        assert!(iterator.next_entry().is_err());
        let mut iterator = archive.entries().expect("entries");
        let entry = iterator.next_entry().expect("first").expect("entry");
        let mut reader = archive.open_entry(&entry).expect("stream");
        let mut content = Vec::new();
        let _ = reader.read_to_end(&mut content);
    }
}
