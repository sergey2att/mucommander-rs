//! Хендл файла (`AbstractFile` Java-оригинала): трейт [`File`] и клонируемая
//! обёртка [`FileHandle`].
//!
//! Трейт повторяет контракт `AbstractFile`: обязательные методы реализует
//! конкретная файловая система (локальная, архив, протокол), а производные
//! методы (`name`, `extension`, `absolute_path`, `root`, `copy_stream`, …)
//! имеют реализации по умолчанию. [`FileHandle`] — клонируемая обёртка над
//! `Arc<dyn File>` с состоянием экземпляра (`custom_extension`) и финальными
//! методами оригинала (`copy_to`, `move_to`, `get_child`, `mkdirs`, …).
//!
//! Отличия от Java-оригинала:
//!
//! - фабрика файлов не глобальная: провайдер реализует
//!   [`File::resolve_url`] (аналог `FileFactory.getFile(FileURL)`) и
//!   [`File::resolve_canonical`] (аналог `FileFactory.getFile` из
//!   `getCanonicalFile`);
//! - `copyStream(InputStream, OutputStream)` заменён на [`File::copy_stream`] с
//!   `std::io::Read`/`Write`; закрытие потока — `Drop`/`flush`, а не `close()`;
//! - `equals`/`hashCode` представлены [`PartialEq`]/[`Hash`]/[`FileHandle::java_hash_code`];
//! - `compareTo` в `AbstractFile` отсутствует; порядок Java `String.compareTo`
//!   (UTF-16 code units), используемый интерфейсом и фильтрами, даёт
//!   [`java_string_compare`] и [`FileHandle::compare_paths`];
//! - `getJavaNetURL`/`compat` и иконки не портированы (Java/Swing-специфика;
//!   `FileIconProvider`/`IconCache` получит аналог в GUI на `egui`, фаза 11),
//!   `getParentArchive` реализован в 5.1 (`File::parent_archive`/`FileHandle::parent_archive`,
//!   архивные обёртки — `mc-archive`); утилиты VFS — этап 4.8
//!   ([`crate::util`], [`crate::mime_types`],
//!   [`crate::mac_os_system_folder`]);
//!   `MonitoredFile` реализован в 4.5, перегрузки
//!   `ls(FileFilter)`/`ls(FilenameFilter)` заменены `mc_filter::ls` (4.7);
//!   `getAncestor*` реализованы через
//!   [`FileHandle::ancestor`]/[`FileHandle::ancestor_of`] и
//!   [`File::proxied_file`] (`ProxyFile`/`CachedFile`);
//! - перегрузка `changePermissions(FilePermissions)` названа
//!   [`FileHandle::change_permissions_with`] (в Rust нет перегрузок методов), а
//!   `importPermissions(AbstractFile[, FilePermissions])` —
//!   [`FileHandle::import_permissions`]/[`FileHandle::import_permissions_with`].

use std::any::Any;
use std::cmp::Ordering;
use std::fmt;
use std::hash::{Hash, Hasher};
use std::io::{self, Read, Write};
use std::ops::Deref;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError, RwLock};

use mc_io::{
    Digest, FileTransferError, FileTransferException, RandomAccessRead, RandomAccessWrite,
    copy_stream_with_buffer_size, skip_fully, to_hex_string,
};

use crate::error::FileError;
use crate::file_url::FileUrl;
use crate::monitor::{FileMonitor, ModificationDateMonitor, MonitoredFile};
use crate::permissions::{
    DEFAULT_DIRECTORY_PERMISSIONS, DEFAULT_FILE_PERMISSIONS, EMPTY_FILE_PERMISSIONS,
    EMPTY_PERMISSION_BITS, FilePermissions, PermissionAccess, PermissionBits, PermissionType,
    SimpleFilePermissions, format_permissions,
};
use crate::scheme::SchemeRegistry;
use crate::stat::FileStat;

/// Разделитель пути по умолчанию (`AbstractFile.DEFAULT_SEPARATOR`).
pub const DEFAULT_SEPARATOR: &str = "/";

/// Размер буфера чтения/записи (`AbstractFile.IO_BUFFER_SIZE`).
pub const IO_BUFFER_SIZE: usize = 65_536;

/// Операции над файлом (`FileOperation` Java-оригинала).
///
/// В Rust поддержка операции объявляется провайдером явно через
/// [`File::is_file_operation_supported`] вместо Java-аннотаций и рефлексии.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum FileOperation {
    /// Чтение файла (`getInputStream`).
    ReadFile,
    /// Чтение с произвольным доступом (`getRandomAccessInputStream`).
    RandomReadFile,
    /// Запись файла (`getOutputStream`).
    WriteFile,
    /// Дозапись файла (`getAppendOutputStream`).
    AppendFile,
    /// Запись с произвольным доступом (`getRandomAccessOutputStream`).
    RandomWriteFile,
    /// Создание каталога (`mkdir`).
    CreateDirectory,
    /// Листинг каталога (`ls`).
    ListChildren,
    /// Удаление файла (`delete`).
    Delete,
    /// Серверное копирование (`copyRemotelyTo`).
    CopyRemotely,
    /// Переименование (`renameTo`).
    Rename,
    /// Изменение даты (`changeDate`).
    ChangeDate,
    /// Изменение прав (`changePermission`).
    ChangePermission,
    /// Свободное место (`getFreeSpace`).
    GetFreeSpace,
    /// Полный размер (`getTotalSpace`).
    GetTotalSpace,
}

impl FileOperation {
    /// Имя константы Java-оригинала (`READ_FILE`, …).
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ReadFile => "READ_FILE",
            Self::RandomReadFile => "RANDOM_READ_FILE",
            Self::WriteFile => "WRITE_FILE",
            Self::AppendFile => "APPEND_FILE",
            Self::RandomWriteFile => "RANDOM_WRITE_FILE",
            Self::CreateDirectory => "CREATE_DIRECTORY",
            Self::ListChildren => "LIST_CHILDREN",
            Self::Delete => "DELETE",
            Self::CopyRemotely => "COPY_REMOTELY",
            Self::Rename => "RENAME",
            Self::ChangeDate => "CHANGE_DATE",
            Self::ChangePermission => "CHANGE_PERMISSION",
            Self::GetFreeSpace => "GET_FREE_SPACE",
            Self::GetTotalSpace => "GET_TOTAL_SPACE",
        }
    }
}

/// Файл VFS: порт абстрактного класса `AbstractFile`.
///
/// Трейт объект-безопасный; конкретные провайдеры реализуют обязательные
/// методы, а производные методы `AbstractFile` наследуют из значений по
/// умолчанию. Методы, которым нужен `AbstractFile`-хендл (копирование,
/// порождение детей), находятся в [`FileHandle`], как `final`-методы Java.
pub trait File: Send + Sync + fmt::Debug {
    /// Приведение к `Any` для типизированного поиска предков
    /// (`AbstractFile.getAncestor(Class)`/`hasAncestor(Class)`).
    fn as_any(&self) -> &dyn Any;

    /// URL файла (`getURL`).
    fn url(&self) -> &FileUrl;

    /// Проксируемый файл (`ProxyFile.getProxiedFile`): `Some` для
    /// `ProxyFile`/`CachedFile`, `None` для обычных файлов
    /// (`AbstractFile.hasAncestor()`).
    fn proxied_file(&self) -> Option<FileHandle> {
        None
    }

    /// Родительский архив, содержащий этот файл
    /// (`AbstractFile.getParentArchive`): `Some` для файла архива и записи
    /// внутри архива, `None` для обычных файлов. Реализации архивных файлов
    /// переопределяют метод, возвращая `Some(архив)`; [`FileHandle::parent_archive`]
    /// обходит цепочку прокси.
    fn parent_archive(&self) -> Option<FileHandle> {
        None
    }

    /// Создаёт файл для другого URL того же провайдера
    /// (`FileFactory.getFile(FileURL)`).
    ///
    /// # Errors
    ///
    /// Ошибка провайдера (неизвестная схема, отсутствующий обработчик и т.п.).
    fn resolve_url(&self, url: FileUrl) -> Result<FileHandle, FileError>;

    /// Создаёт файл по строковой локации с переносом credentials и properties
    /// текущего URL — для [`FileHandle::canonical_file`]
    /// (`FileURL.getFileURL` + `FileFactory.getFile` в `getCanonicalFile`).
    ///
    /// # Errors
    ///
    /// Ошибка разбора локации или создания файла.
    fn resolve_canonical(&self, canonical_location: &str) -> Result<FileHandle, FileError>;

    /// Имя файла (`getName`): filename URL, иначе host, иначе пустая строка.
    fn name(&self) -> &str {
        self.url().filename().or_else(|| self.url().host()).unwrap_or("")
    }

    /// Расширение файла (`getExtension`) без точки; `None`, если его нет.
    fn extension(&self) -> Option<&str> {
        extension_of(self.name())
    }

    /// Базовое имя файла без расширения (`getBaseName`).
    fn base_name(&self) -> &str {
        strip_extension(self.name())
    }

    /// Абсолютный путь без credentials (`getAbsolutePath` по умолчанию —
    /// `FileURL.toString(false)`).
    fn absolute_path(&self) -> String {
        self.url().to_string_with(false, false)
    }

    /// Канонический путь (`getCanonicalPath`); по умолчанию равен
    /// абсолютному, провайдеры с симлинками его переопределяют.
    fn canonical_path(&self) -> String {
        self.absolute_path()
    }

    /// Разделитель пути (`getSeparator`); по умолчанию `/`.
    fn separator(&self) -> &str {
        DEFAULT_SEPARATOR
    }

    /// Скрытый ли файл (`isHidden`); по умолчанию имя начинается с `.`.
    fn is_hidden(&self) -> bool {
        self.name().starts_with('.')
    }

    /// Можно ли прочитать файл (`canRead`); по умолчанию `true`.
    fn can_read(&self) -> bool {
        true
    }

    /// Корень файловой системы (`getRoot`): тот же URL с путём `/`.
    ///
    /// # Errors
    ///
    /// Ошибка [`File::resolve_url`].
    fn root(&self) -> Result<FileHandle, FileError> {
        let mut root_url = self.url().clone();
        root_url.set_path(DEFAULT_SEPARATOR);
        self.resolve_url(root_url)
    }

    /// Корневой каталог (`isRoot`): путь URL равен `/`.
    fn is_root(&self) -> bool {
        self.url().path() == DEFAULT_SEPARATOR
    }

    /// Том файла (`getVolume`); по умолчанию корень.
    ///
    /// # Errors
    ///
    /// Ошибка [`File::root`].
    fn volume(&self) -> Result<FileHandle, FileError> {
        self.root()
    }

    /// Поток чтения начиная со смещения `offset` (`getInputStream(long)`).
    ///
    /// При поддержке [`FileOperation::RandomReadFile`] используется поток
    /// произвольного доступа с `seek`, иначе — `skip_fully`.
    ///
    /// # Errors
    ///
    /// Ошибка открытия/позиционирования потока.
    fn input_stream_at(&self, offset: u64) -> Result<Box<dyn Read + Send>, FileError> {
        if self.is_file_operation_supported(FileOperation::RandomReadFile) {
            let mut stream = self.random_access_input_stream()?;
            stream.seek(offset)?;
            Ok(stream)
        } else {
            let mut stream = self.input_stream()?;
            skip_fully(&mut *stream, offset)?;
            Ok(stream)
        }
    }

    /// Копирует содержимое `input` в этот файл (`copyStream`).
    ///
    /// `append == false` перезаписывает файл, `true` дописывает в конец.
    /// Возвращает число скопированных байт. `length` в базовой реализации не
    /// используется (как в Java-оригинале) и оставлен для переопределений.
    ///
    /// # Errors
    ///
    /// [`FileError::Transfer`] с причинами `OPENING_DESTINATION`,
    /// `READING_SOURCE`/`WRITING_DESTINATION` и `CLOSING_DESTINATION`.
    fn copy_stream(
        &self,
        input: &mut dyn Read,
        append: bool,
        _length: Option<i64>,
    ) -> Result<u64, FileError> {
        let mut output = if append { self.append_output_stream() } else { self.output_stream() }
            .map_err(|_| transfer_error(FileTransferError::OpeningDestination))?;

        let copy_result = copy_stream_with_buffer_size(input, &mut *output, IO_BUFFER_SIZE);
        let close_result = output.flush();
        if close_result.is_err() {
            return Err(transfer_error(FileTransferError::ClosingDestination));
        }
        match copy_result {
            Ok(copied) => Ok(copied),
            Err(error) => Err(FileError::Transfer(error)),
        }
    }

    /// Поддерживается ли операция (`isFileOperationSupported`).
    ///
    /// В Java поддержка выводится из аннотаций `@UnsupportedFileOperation`;
    /// в Rust провайдер объявляет её явно (`true` — все операции, как
    /// отсутствие аннотации).
    fn is_file_operation_supported(&self, operation: FileOperation) -> bool;

    /// Создаёт стратегию слежения за изменениями файла для
    /// [`FileHandle::to_monitored_file`] (`AbstractFile.toMonitoredFile`).
    ///
    /// По умолчанию — сравнение даты модификации
    /// ([`ModificationDateMonitor`]); локальная ФС подменяет её наблюдением за
    /// каталогом.
    fn monitor(&self) -> Box<dyn FileMonitor> {
        Box::new(ModificationDateMonitor::new())
    }

    /// Создаёт пустой файл (`mkfile`).
    ///
    /// # Errors
    ///
    /// Если файл уже существует или открыть/записать его не удалось.
    fn mkfile(&self) -> Result<(), FileError> {
        if self.exists() {
            return Err(io::Error::new(io::ErrorKind::AlreadyExists, "file already exists").into());
        }
        if self.is_file_operation_supported(FileOperation::WriteFile) {
            let mut output = self.output_stream()?;
            output.flush()?;
            Ok(())
        } else {
            let mut empty = io::empty();
            self.copy_stream(&mut empty, false, Some(0)).map(|_| ())
        }
    }

    /// Хук после копирования (`postCopyHook`); по умолчанию ничего не делает.
    fn post_copy_hook(&self) {}

    /// Поддерживает ли ФС миллисекундные метки времени
    /// (`supportsMillisecondTimestamps`); по умолчанию `true`.
    fn supports_millisecond_timestamps(&self) -> bool {
        true
    }

    /// Копирует файл в `dest` нативным быстрым путём файловой системы
    /// ([`crate::ops::copy_file`]).
    ///
    /// `None` — быстрый путь не предоставляется, и `ops::copy_file`
    /// использует потоковое копирование; `Some(result)` — результат попытки
    /// (локальная ФС подменяет его реализацией `mc-vfs-local::copy`).
    /// По умолчанию `None`.
    fn copy_file_fast(
        &self,
        _dest: &FileHandle,
        _options: &crate::ops::CopyOptions,
        _monitor: &mut dyn crate::ops::CopyMonitor,
    ) -> Option<Result<crate::ops::CopyStats, FileError>> {
        None
    }

    /// Последняя модификация в миллисекундах эпохи (`getDate`).
    fn date(&self) -> i64;

    /// Изменяет дату модификации (`changeDate`).
    ///
    /// # Errors
    ///
    /// Ошибка ввода-вывода или [`FileError::UnsupportedOperation`].
    fn change_date(&self, last_modified_ms: i64) -> Result<(), FileError>;

    /// Размер в байтах (`getSize`): `0` если файла нет, `-1` если неизвестен.
    fn size(&self) -> i64;

    /// Родитель (`getParent`), `None` для корня.
    fn parent(&self) -> Option<FileHandle>;

    /// Запоминает родителя (`setParent`).
    fn set_parent(&self, parent: Option<FileHandle>);

    /// Существует ли файл (`exists`).
    fn exists(&self) -> bool;

    /// Владелец файла (`getOwner`), если известен.
    fn owner(&self) -> Option<&str>;

    /// Может ли провайдер сообщать владельца (`canGetOwner`).
    fn can_get_owner(&self) -> bool;

    /// Группа файла (`getGroup`), если известна.
    fn group(&self) -> Option<&str>;

    /// Может ли провайдер сообщать группу (`canGetGroup`).
    fn can_get_group(&self) -> bool;

    /// Права файла (`getPermissions`); маска прав сообщает, какие биты
    /// поддерживаются файловой системой.
    fn permissions(&self) -> &dyn FilePermissions;

    /// Маска бит, которые можно изменить (`getChangeablePermissions`).
    fn changeable_permissions(&self) -> &dyn PermissionBits;

    /// Изменяет один бит прав (`changePermission`).
    ///
    /// # Errors
    ///
    /// Ошибка ввода-вывода или [`FileError::UnsupportedOperation`].
    fn change_permission(
        &self,
        access: PermissionAccess,
        permission: PermissionType,
        enabled: bool,
    ) -> Result<(), FileError>;

    /// Меняет права целиком (`changePermissions(int)`): для каждого бита,
    /// разрешённого [`File::changeable_permissions`], вызывает
    /// [`File::change_permission`].
    ///
    /// # Errors
    ///
    /// Ошибка [`File::change_permission`].
    fn change_permissions(&self, permissions: i32) -> Result<(), FileError> {
        let mask = self.changeable_permissions();
        let mut bit_shift = 0_i32;
        for access in PermissionAccess::values() {
            for permission in PermissionType::values() {
                if mask.bit_value(access, permission) {
                    self.change_permission(
                        access,
                        permission,
                        (permissions & (1_i32 << bit_shift)) != 0,
                    )?;
                }
                bit_shift += 1;
            }
        }
        Ok(())
    }

    /// Строковое представление прав (`getPermissionsString`).
    ///
    /// Первый символ — `l` для ссылки, `d` для каталога, `-` иначе; затем до
    /// трёх троек `rwx` для `user`/`group`/`other`. Тройка `user` выводится
    /// всегда, `group` и `other` — только если маска прав содержит хотя бы
    /// один бит соответствующей тройки.
    fn permissions_string(&self) -> String {
        format_permissions(self.permissions(), self.is_directory(), self.is_symlink())
    }

    /// Является ли файл каталогом (`isDirectory`).
    fn is_directory(&self) -> bool;

    /// Является ли файл архивом (`isArchive`).
    fn is_archive(&self) -> bool;

    /// Является ли файл символической ссылкой (`isSymlink`).
    fn is_symlink(&self) -> bool;

    /// Поддерживает ли провайдер чтение и создание символических ссылок.
    ///
    /// Аналог проверки `hasAncestor(LocalFile.class)` в Java `CopyJob`:
    /// ссылки копируются только между провайдерами, которые это умеют.
    fn supports_symlinks(&self) -> bool {
        false
    }

    /// Читает цель символической ссылки (`Files.readSymbolicLink`).
    ///
    /// Цель возвращается как [`PathBuf`], чтобы не терять не-UTF-8 имена.
    ///
    /// # Errors
    ///
    /// [`FileError::Io`] с `Unsupported`, если провайдер не поддерживает
    /// символические ссылки, либо ошибка файловой системы.
    fn read_link(&self) -> Result<PathBuf, FileError> {
        Err(io::Error::new(io::ErrorKind::Unsupported, "symbolic links are not supported").into())
    }

    /// Создаёт символическую ссылку на `target` (`Files.createSymbolicLink`).
    ///
    /// # Errors
    ///
    /// [`FileError::Io`] с `Unsupported`, если провайдер не поддерживает
    /// символические ссылки, либо ошибка файловой системы.
    fn create_symlink(&self, _target: &Path) -> Result<(), FileError> {
        Err(io::Error::new(io::ErrorKind::Unsupported, "symbolic links are not supported").into())
    }

    /// Является ли файл системным (`isSystem`).
    fn is_system(&self) -> bool;

    /// Дети каталога/архива (`ls`).
    ///
    /// # Errors
    ///
    /// Ошибка ввода-вывода или [`FileError::UnsupportedOperation`].
    fn children(&self) -> Result<Vec<FileHandle>, FileError>;

    /// Дети вместе с атрибутами. По умолчанию опрашивает геттеры каждого
    /// ребёнка; провайдер, умеющий получать атрибуты пакетно, переопределяет
    /// метод.
    ///
    /// # Errors
    ///
    /// Ошибка [`File::children`].
    fn children_with_stat(&self) -> Result<Vec<(FileHandle, FileStat)>, FileError> {
        Ok(self
            .children()?
            .into_iter()
            .map(|child| {
                let stat = FileStat::of(&*child);
                (child, stat)
            })
            .collect())
    }

    /// Создаёт каталог (`mkdir`).
    ///
    /// # Errors
    ///
    /// Если файл уже существует или создать каталог не удалось.
    fn mkdir(&self) -> Result<(), FileError>;

    /// Открывает поток чтения (`getInputStream`).
    ///
    /// # Errors
    ///
    /// Ошибка ввода-вывода или [`FileError::UnsupportedOperation`].
    fn input_stream(&self) -> Result<Box<dyn Read + Send>, FileError>;

    /// Открывает поток перезаписи (`getOutputStream`).
    ///
    /// # Errors
    ///
    /// Ошибка ввода-вывода или [`FileError::UnsupportedOperation`].
    fn output_stream(&self) -> Result<Box<dyn Write + Send>, FileError>;

    /// Открывает поток дозаписи (`getAppendOutputStream`).
    ///
    /// # Errors
    ///
    /// Ошибка ввода-вывода или [`FileError::UnsupportedOperation`].
    fn append_output_stream(&self) -> Result<Box<dyn Write + Send>, FileError>;

    /// Открывает поток произвольного чтения (`getRandomAccessInputStream`).
    ///
    /// # Errors
    ///
    /// Ошибка ввода-вывода или [`FileError::UnsupportedOperation`].
    fn random_access_input_stream(&self) -> Result<Box<dyn RandomAccessRead + Send>, FileError>;

    /// Открывает поток произвольной записи (`getRandomAccessOutputStream`).
    ///
    /// # Errors
    ///
    /// Ошибка ввода-вывода или [`FileError::UnsupportedOperation`].
    fn random_access_output_stream(&self) -> Result<Box<dyn RandomAccessWrite + Send>, FileError>;

    /// Удаляет файл или пустой каталог (`delete`).
    ///
    /// # Errors
    ///
    /// Если файл не существует, каталог не пуст или удалить не удалось.
    fn delete(&self) -> Result<(), FileError>;

    /// Переименовывает файл (`renameTo`).
    ///
    /// # Errors
    ///
    /// Ошибка ввода-вывода или [`FileError::UnsupportedOperation`].
    fn rename_to(&self, dest: &FileHandle) -> Result<(), FileError>;

    /// Серверное копирование (`copyRemotelyTo`).
    ///
    /// # Errors
    ///
    /// Ошибка ввода-вывода или [`FileError::UnsupportedOperation`].
    fn copy_remotely_to(&self, dest: &FileHandle) -> Result<(), FileError>;

    /// Свободное место в байтах (`getFreeSpace`), `-1` если неизвестно.
    ///
    /// # Errors
    ///
    /// Ошибка ввода-вывода или [`FileError::UnsupportedOperation`].
    fn free_space(&self) -> Result<i64, FileError>;

    /// Полный размер в байтах (`getTotalSpace`).
    ///
    /// # Errors
    ///
    /// Ошибка ввода-вывода или [`FileError::UnsupportedOperation`].
    fn total_space(&self) -> Result<i64, FileError>;
}

const fn transfer_error(reason: FileTransferError) -> FileError {
    FileError::Transfer(FileTransferException::new(reason))
}

fn strip_extension(name: &str) -> &str {
    match name.rfind('.') {
        Some(position) if position > 0 && position < name.len() - 1 => &name[..position],
        _ => name,
    }
}

/// Расширение имени файла без точки (`AbstractFile.getExtension(String)`).
///
/// Расширение есть, если последняя точка не первая и не последняя в имени.
#[must_use]
pub fn extension_of(filename: &str) -> Option<&str> {
    let position = filename.rfind('.')?;
    if position == 0 || position == filename.len() - 1 {
        return None;
    }
    filename.get(position + 1..)
}

/// Сравнивает строки в порядке Java `String.compareTo`: по кодовым единицам
/// UTF-16 без учёта локали.
#[must_use]
pub fn java_string_compare(left: &str, right: &str) -> Ordering {
    let mut left_units = left.encode_utf16();
    let mut right_units = right.encode_utf16();
    loop {
        match (left_units.next(), right_units.next()) {
            (Some(a), Some(b)) if a != b => return a.cmp(&b),
            (Some(_), Some(_)) => {}
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (None, None) => return Ordering::Equal,
        }
    }
}

/// Считает hex-дайджест потока `input` (`AbstractFile.calculateChecksum(InputStream, MessageDigest)`).
///
/// Поток не закрывается, дайджест завершается и сбрасывается (`Digest::digest`).
///
/// # Errors
///
/// [`FileError::Transfer`] с причиной `READING_SOURCE` при ошибке чтения.
pub fn calculate_checksum(
    input: &mut dyn Read,
    digest: &mut dyn Digest,
) -> Result<String, FileError> {
    let mut buffer = vec![0_u8; IO_BUFFER_SIZE];
    loop {
        match input.read(&mut buffer) {
            Ok(0) => break,
            Ok(read) => digest.update(&buffer[..read]),
            Err(error) => {
                return Err(FileError::Transfer(FileTransferException::with_source(
                    FileTransferError::ReadingSource,
                    0,
                    error,
                )));
            }
        }
    }
    Ok(to_hex_string(&digest.digest()))
}

/// Файл-заглушка (`DummyFile` Java-оригинала): все обязательные методы
/// возвращают значения по умолчанию или [`FileError::UnsupportedOperation`].
///
/// Используется для проверки производных методов `AbstractFile` и как база
/// для простых файлов. Права — [`EMPTY_FILE_PERMISSIONS`] (значения и маска
/// нулевые), изменяемых бит нет, [`File::change_permission`] возвращает
/// [`FileError::UnsupportedOperation`].
#[derive(Debug)]
pub struct DummyFile {
    url: FileUrl,
    parent: Mutex<Option<FileHandle>>,
}

impl DummyFile {
    /// Создаёт заглушку для URL.
    #[must_use]
    pub const fn new(url: FileUrl) -> Self {
        Self { url, parent: Mutex::new(None) }
    }
}

impl File for DummyFile {
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn url(&self) -> &FileUrl {
        &self.url
    }

    fn resolve_url(&self, url: FileUrl) -> Result<FileHandle, FileError> {
        Ok(FileHandle::new(Arc::new(Self::new(url))))
    }

    fn resolve_canonical(&self, canonical_location: &str) -> Result<FileHandle, FileError> {
        let registry = SchemeRegistry::with_builtin_handlers("");
        let mut url = FileUrl::parse(canonical_location, &registry)?;
        url.set_credentials(self.url.credentials().cloned());
        url.import_properties(&self.url);
        self.resolve_url(url)
    }

    fn change_date(&self, _last_modified_ms: i64) -> Result<(), FileError> {
        Err(FileError::UnsupportedOperation(FileOperation::ChangeDate))
    }

    fn date(&self) -> i64 {
        0
    }

    fn size(&self) -> i64 {
        -1
    }

    fn parent(&self) -> Option<FileHandle> {
        self.parent.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    fn set_parent(&self, parent: Option<FileHandle>) {
        *self.parent.lock().unwrap_or_else(PoisonError::into_inner) = parent;
    }

    fn exists(&self) -> bool {
        false
    }

    fn owner(&self) -> Option<&str> {
        None
    }

    fn can_get_owner(&self) -> bool {
        false
    }

    fn group(&self) -> Option<&str> {
        None
    }

    fn can_get_group(&self) -> bool {
        false
    }

    fn permissions(&self) -> &dyn FilePermissions {
        &EMPTY_FILE_PERMISSIONS
    }

    fn changeable_permissions(&self) -> &dyn PermissionBits {
        &EMPTY_PERMISSION_BITS
    }

    fn change_permission(
        &self,
        _access: PermissionAccess,
        _permission: PermissionType,
        _enabled: bool,
    ) -> Result<(), FileError> {
        Err(FileError::UnsupportedOperation(FileOperation::ChangePermission))
    }

    fn is_directory(&self) -> bool {
        false
    }

    fn is_archive(&self) -> bool {
        false
    }

    fn is_symlink(&self) -> bool {
        false
    }

    fn is_system(&self) -> bool {
        false
    }

    fn children(&self) -> Result<Vec<FileHandle>, FileError> {
        Err(FileError::UnsupportedOperation(FileOperation::ListChildren))
    }

    fn mkdir(&self) -> Result<(), FileError> {
        Err(FileError::UnsupportedOperation(FileOperation::CreateDirectory))
    }

    fn input_stream(&self) -> Result<Box<dyn Read + Send>, FileError> {
        Err(FileError::UnsupportedOperation(FileOperation::ReadFile))
    }

    fn output_stream(&self) -> Result<Box<dyn Write + Send>, FileError> {
        Err(FileError::UnsupportedOperation(FileOperation::WriteFile))
    }

    fn append_output_stream(&self) -> Result<Box<dyn Write + Send>, FileError> {
        Err(FileError::UnsupportedOperation(FileOperation::AppendFile))
    }

    fn random_access_input_stream(&self) -> Result<Box<dyn RandomAccessRead + Send>, FileError> {
        Err(FileError::UnsupportedOperation(FileOperation::RandomReadFile))
    }

    fn random_access_output_stream(&self) -> Result<Box<dyn RandomAccessWrite + Send>, FileError> {
        Err(FileError::UnsupportedOperation(FileOperation::RandomWriteFile))
    }

    fn delete(&self) -> Result<(), FileError> {
        Err(FileError::UnsupportedOperation(FileOperation::Delete))
    }

    fn rename_to(&self, _dest: &FileHandle) -> Result<(), FileError> {
        Err(FileError::UnsupportedOperation(FileOperation::Rename))
    }

    fn copy_remotely_to(&self, _dest: &FileHandle) -> Result<(), FileError> {
        Err(FileError::UnsupportedOperation(FileOperation::CopyRemotely))
    }

    fn free_space(&self) -> Result<i64, FileError> {
        Err(FileError::UnsupportedOperation(FileOperation::GetFreeSpace))
    }

    fn total_space(&self) -> Result<i64, FileError> {
        Err(FileError::UnsupportedOperation(FileOperation::GetTotalSpace))
    }

    fn is_file_operation_supported(&self, _operation: FileOperation) -> bool {
        false
    }
}

struct FileHandleInner {
    file: Arc<dyn File>,
    custom_extension: RwLock<Option<String>>,
}

/// Клонируемая обёртка файла (`Arc`) с финальными методами `AbstractFile`.
#[derive(Clone)]
pub struct FileHandle(Arc<FileHandleInner>);

impl FileHandle {
    /// Создаёт хендл вокруг реализации [`File`].
    #[must_use]
    pub fn new(file: Arc<dyn File>) -> Self {
        Self(Arc::new(FileHandleInner { file, custom_extension: RwLock::new(None) }))
    }

    /// Пользовательское расширение (`getCustomExtension`).
    #[must_use]
    pub fn custom_extension(&self) -> Option<String> {
        self.0.custom_extension.read().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// Устанавливает пользовательское расширение (`setCustomExtension`).
    pub fn set_custom_extension(&self, extension: Option<&str>) {
        *self.0.custom_extension.write().unwrap_or_else(PoisonError::into_inner) =
            extension.map(str::to_owned);
    }

    /// Является ли файл просматриваемым (`isBrowsable`): каталог или архив.
    #[must_use]
    pub fn is_browsable(&self) -> bool {
        self.is_directory() || self.is_archive()
    }

    /// Непосредственный предок файла (`AbstractFile.getAncestor`): для
    /// `ProxyFile`/`CachedFile` — проксируемый файл, иначе сам файл.
    #[must_use]
    pub fn ancestor(&self) -> Self {
        self.proxied_file().unwrap_or_else(|| self.clone())
    }

    /// Родительский архив файла (`AbstractFile.getParentArchive`): архив для
    /// файла архива или записи архива, `None`, если файл не относится к
    /// архиву. Для прокси обходит цепочку `proxied_file`.
    #[must_use]
    pub fn parent_archive(&self) -> Option<Self> {
        let mut current = self.clone();
        loop {
            if let Some(archive) = current.deref().parent_archive() {
                return Some(archive);
            }
            current = current.proxied_file()?;
        }
    }

    /// Есть ли у файла предок (`AbstractFile.hasAncestor`), т.е. является ли
    /// он `ProxyFile`/`CachedFile`.
    #[must_use]
    pub fn has_ancestor(&self) -> bool {
        self.proxied_file().is_some()
    }

    /// Самый верхний предок (`AbstractFile.getTopAncestor`); без предков —
    /// сам файл.
    #[must_use]
    pub fn top_ancestor(&self) -> Self {
        let mut top = self.clone();
        loop {
            let Some(next) = top.proxied_file() else {
                return top;
            };
            if Arc::ptr_eq(&top.0.file, &next.0.file) {
                return top;
            }
            top = next;
        }
    }

    /// Первый предок (начиная с самого файла), являющийся экземпляром `T`
    /// (`AbstractFile.getAncestor(Class)`).
    ///
    /// В отличие от Java `Class.isAssignableFrom`, проверяется точный
    /// конкретный тип (`Any::is::<T>`).
    #[must_use]
    pub fn ancestor_of<T: Any>(&self) -> Option<Self> {
        let mut current = self.clone();
        loop {
            if current.as_any().is::<T>() {
                return Some(current);
            }
            current = current.proxied_file()?;
        }
    }

    /// Есть ли среди предков (включая сам файл) экземпляр `T`
    /// (`AbstractFile.hasAncestor(Class)`).
    #[must_use]
    pub fn has_ancestor_of<T: Any>(&self) -> bool {
        self.ancestor_of::<T>().is_some()
    }

    /// Имя без расширения (`getNameWithoutExtension`).
    #[must_use]
    pub fn name_without_extension(&self) -> &str {
        strip_extension(self.name())
    }

    /// Синоним [`File::absolute_path`] (`getPath`).
    #[must_use]
    pub fn path(&self) -> String {
        self.absolute_path()
    }

    /// Абсолютный путь с завершающим разделителем или без
    /// (`getAbsolutePath(boolean)`).
    #[must_use]
    pub fn absolute_path_with(&self, append_separator: bool) -> String {
        let path = self.absolute_path();
        if append_separator {
            self.add_trailing_separator(&path)
        } else {
            self.remove_trailing_separator(&path)
        }
    }

    /// Канонический путь с завершающим разделителем или без
    /// (`getCanonicalPath(boolean)`).
    #[must_use]
    pub fn canonical_path_with(&self, append_separator: bool) -> String {
        let path = self.canonical_path();
        if append_separator {
            self.add_trailing_separator(&path)
        } else {
            self.remove_trailing_separator(&path)
        }
    }

    /// Возвращает канонический файл (`getCanonicalFile`): `self`, если
    /// канонический путь совпадает с абсолютным, иначе файл по каноническому
    /// пути с credentials/properties исходного URL.
    ///
    /// # Errors
    ///
    /// Ошибка [`File::resolve_canonical`].
    pub fn canonical_file(&self) -> Result<Self, FileError> {
        let canonical = self.canonical_path_with(false);
        if canonical == self.absolute_path_with(false) {
            return Ok(self.clone());
        }
        self.resolve_canonical(&canonical)
    }

    /// Создаёт объект мониторинга изменений файла (`toMonitoredFile`).
    ///
    /// Цепочка `ProxyFile`/`CachedFile` разворачивается до реального файла
    /// (как `ProxyFile.toMonitoredFile` в Java), чтобы проверка изменений не
    /// читала закэшированные значения прокси.
    #[must_use]
    pub fn to_monitored_file(&self) -> MonitoredFile {
        let mut target = self.clone();
        while let Some(proxied) = target.proxied_file() {
            target = proxied;
        }
        let monitor = target.monitor();
        MonitoredFile::new(target, monitor)
    }

    /// Дочерний файл по относительному пути (`getChild`).
    ///
    /// # Errors
    ///
    /// Ошибка [`File::resolve_url`].
    pub fn get_child(&self, relative_path: &str) -> Result<Self, FileError> {
        let mut child_url = self.url().clone();
        let base = self.add_trailing_separator(child_url.path());
        child_url.set_path(&format!("{base}{relative_path}"));
        self.resolve_url(child_url)
    }

    /// [`FileHandle::get_child`], возвращающий `None` при ошибке
    /// (`getChildSilently`).
    #[must_use]
    pub fn get_child_silently(&self, relative_path: &str) -> Option<Self> {
        self.get_child(relative_path).ok()
    }

    /// Прямой дочерний файл по имени (`getDirectChild`).
    ///
    /// # Errors
    ///
    /// [`FileError::Io`] с `InvalidInput`, если имя содержит разделитель,
    /// иначе ошибка [`FileHandle::get_child`].
    pub fn get_direct_child(&self, filename: &str) -> Result<Self, FileError> {
        if filename.contains(self.separator()) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "filename contains path separator",
            )
            .into());
        }
        let child = self.get_child(filename)?;
        child.set_parent(Some(self.clone()));
        Ok(child)
    }

    /// Создаёт каталог-ребёнка с именем `name` (`mkdir(String)`).
    ///
    /// # Errors
    ///
    /// Ошибка [`FileHandle::get_child`] или [`File::mkdir`].
    pub fn mkdir_child(&self, name: &str) -> Result<(), FileError> {
        self.get_child(name)?.mkdir()
    }

    /// Создаёт файл-ребёнка с именем `name` (`mkfile(String)`).
    ///
    /// # Errors
    ///
    /// Ошибка [`FileHandle::get_child`] или [`File::mkfile`].
    pub fn mkfile_child(&self, name: &str) -> Result<(), FileError> {
        self.get_child(name)?.mkfile()
    }

    /// Создаёт каталог и отсутствующих родителей (`mkdirs`).
    ///
    /// # Errors
    ///
    /// Ошибка [`File::mkdir`] у файла или родителя.
    pub fn mkdirs(&self) -> Result<(), FileError> {
        if let Some(parent) = self.parent()
            && !parent.exists()
        {
            parent.mkdirs()?;
        }
        self.mkdir()
    }

    /// Является ли этот файл родителем `file` (или равен ему)
    /// (`isParentOf`).
    #[must_use]
    pub fn is_parent_of(&self, file: &Self) -> bool {
        self.is_browsable()
            && file.canonical_path_with(true).starts_with(&self.canonical_path_with(true))
    }

    /// Копирует этот файл в `dest` (`copyTo`).
    ///
    /// Сначала пробует [`File::copy_remotely_to`] при поддержке операции,
    /// затем ручное рекурсивное копирование.
    ///
    /// # Errors
    ///
    /// [`FileError::Transfer`] с причинами `SOURCE_AND_DESTINATION_IDENTICAL`,
    /// `SOURCE_PARENT_OF_DESTINATION`, `FILE_NOT_FOUND`, а также ошибки
    /// чтения/записи.
    pub fn copy_to(&self, dest: &Self) -> Result<(), FileError> {
        if self.is_file_operation_supported(FileOperation::CopyRemotely)
            && self.copy_remotely_to(dest).is_ok()
        {
            return Ok(());
        }
        self.check_copy_prerequisites(dest, false)?;
        copy_recursively(self, dest)
    }

    /// Перемещает этот файл в `dest` (`moveTo`).
    ///
    /// Сначала пробует [`File::rename_to`], затем копирует и удаляет источник.
    ///
    /// # Errors
    ///
    /// Ошибки [`FileHandle::copy_to`] или `DELETING_SOURCE`.
    pub fn move_to(&self, dest: &Self) -> Result<(), FileError> {
        if self.is_file_operation_supported(FileOperation::Rename) && self.rename_to(dest).is_ok() {
            return Ok(());
        }
        self.copy_to(dest)?;
        self.delete_recursively().map_err(|_| transfer_error(FileTransferError::DeletingSource))
    }

    /// Удаляет файл или каталог рекурсивно (`deleteRecursively`).
    ///
    /// # Errors
    ///
    /// Ошибка [`File::children`] или [`File::delete`].
    pub fn delete_recursively(&self) -> Result<(), FileError> {
        delete_recursively_inner(self)
    }

    /// Меняет права файла значениями из [`FilePermissions`]
    /// (`changePermissions(FilePermissions)`).
    ///
    /// # Errors
    ///
    /// Ошибка [`File::change_permissions`].
    pub fn change_permissions_with(
        &self,
        permissions: &dyn FilePermissions,
    ) -> Result<(), FileError> {
        self.change_permissions(permissions.int_value())
    }

    /// Импортирует права источника с дополнением по умолчанию
    /// (`importPermissions(AbstractFile)`): для каталога —
    /// [`DEFAULT_DIRECTORY_PERMISSIONS`], для файла —
    /// [`DEFAULT_FILE_PERMISSIONS`].
    ///
    /// # Errors
    ///
    /// Ошибка [`File::change_permissions`].
    pub fn import_permissions(&self, source_file: &Self) -> Result<(), FileError> {
        if self.is_directory() {
            self.import_permissions_with(source_file, &DEFAULT_DIRECTORY_PERMISSIONS)
        } else {
            self.import_permissions_with(source_file, &DEFAULT_FILE_PERMISSIONS)
        }
    }

    /// Импортирует права источника с явными правами по умолчанию
    /// (`importPermissions(AbstractFile, FilePermissions)`).
    ///
    /// Неподдерживаемые источником биты заменяются значениями из
    /// `default_permissions` (`SimpleFilePermissions.padPermissions`).
    ///
    /// # Errors
    ///
    /// Ошибка [`File::change_permissions`].
    pub fn import_permissions_with(
        &self,
        source_file: &Self,
        default_permissions: &dyn FilePermissions,
    ) -> Result<(), FileError> {
        let padded =
            SimpleFilePermissions::pad_permissions(source_file.permissions(), default_permissions);
        self.change_permissions(padded.int_value())
    }

    /// Сравнивает файлы по каноническому пути (`equalsCanonical`).
    #[must_use]
    pub fn equals_canonical(&self, other: &Self) -> bool {
        self.canonical_path_with(false) == other.canonical_path_with(false)
    }

    /// Сравнивает абсолютные пути в порядке Java `String.compareTo`
    /// (UTF-16 code units).
    #[must_use]
    pub fn compare_paths(&self, other: &Self) -> Ordering {
        java_string_compare(&self.absolute_path(), &other.absolute_path())
    }

    /// Java-совместимый `hashCode` файла (`AbstractFile.hashCode`).
    #[must_use]
    pub fn java_hash_code(&self) -> i32 {
        self.url().java_hash_code()
    }

    /// Добавляет завершающий разделитель, если его нет
    /// (`addTrailingSeparator`).
    #[must_use]
    pub fn add_trailing_separator(&self, path: &str) -> String {
        let separator = self.separator();
        if path.ends_with(separator) { path.to_owned() } else { format!("{path}{separator}") }
    }

    /// Убирает завершающий разделитель, кроме корня `/` и диска `C:\`
    /// (`removeTrailingSeparator`).
    #[must_use]
    pub fn remove_trailing_separator(&self, path: &str) -> String {
        let separator = self.separator();
        if separator.is_empty() || !path.ends_with(separator) {
            return path.to_owned();
        }
        if (separator == DEFAULT_SEPARATOR && path.len() == 1)
            || (separator == "\\"
                && (path == "\\" || (path.len() >= 2 && path.as_bytes()[path.len() - 2] == b':')))
        {
            return path.to_owned();
        }
        path.strip_suffix(separator).unwrap_or(path).to_owned()
    }

    /// Считает контрольную сумму содержимого файла
    /// (`calculateChecksum(MessageDigest)`).
    ///
    /// # Errors
    ///
    /// Ошибка [`File::input_stream`] или чтения (`READING_SOURCE`).
    pub fn calculate_checksum(&self, digest: &mut dyn Digest) -> Result<String, FileError> {
        let mut input = self.input_stream()?;
        calculate_checksum(&mut *input, digest)
    }

    /// Проверяет предусловия копирования/перемещения (`checkCopyPrerequisites`).
    ///
    /// # Errors
    ///
    /// [`FileError::Transfer`] с причинами `SOURCE_AND_DESTINATION_IDENTICAL`,
    /// `SOURCE_PARENT_OF_DESTINATION` или `FILE_NOT_FOUND`.
    pub fn check_copy_prerequisites(
        &self,
        dest: &Self,
        allow_case_variations: bool,
    ) -> Result<(), FileError> {
        check_copy_prerequisites(&**self, dest, allow_case_variations)
    }

    /// Проверяет предусловия серверного копирования/переименования
    /// (`checkCopyRemotelyPrerequisites`).
    ///
    /// Сравнивает схемы и (если `allow_different_hosts == false`) хосты,
    /// затем вызывает [`FileHandle::check_copy_prerequisites`].
    ///
    /// # Errors
    ///
    /// [`FileError::Io`] при разных схемах/хостах и ошибки
    /// [`FileHandle::check_copy_prerequisites`].
    pub fn check_copy_remotely_prerequisites(
        &self,
        dest: &Self,
        allow_case_variations: bool,
        allow_different_hosts: bool,
    ) -> Result<(), FileError> {
        check_copy_remotely_prerequisites(
            &**self,
            dest,
            allow_case_variations,
            allow_different_hosts,
        )
    }

    /// Синоним [`FileHandle::check_copy_remotely_prerequisites`]
    /// (`checkRenamePrerequisites`).
    ///
    /// # Errors
    ///
    /// См. [`FileHandle::check_copy_remotely_prerequisites`].
    pub fn check_rename_prerequisites(
        &self,
        dest: &Self,
        allow_case_variations: bool,
        allow_different_hosts: bool,
    ) -> Result<(), FileError> {
        check_rename_prerequisites(&**self, dest, allow_case_variations, allow_different_hosts)
    }
}

fn copy_recursively(source: &FileHandle, dest: &FileHandle) -> Result<(), FileError> {
    if source.is_symlink() {
        return Ok(());
    }
    if source.is_directory() {
        dest.mkdir().map_err(|_| transfer_error(FileTransferError::WritingDestination))?;
        let children =
            source.children().map_err(|_| transfer_error(FileTransferError::ReadingSource))?;
        for child in children {
            let dest_child = dest
                .get_direct_child(child.name())
                .map_err(|_| transfer_error(FileTransferError::OpeningDestination))?;
            copy_recursively(&child, &dest_child)?;
        }
    } else {
        crate::ops::copy_file(
            source,
            dest,
            &crate::ops::CopyOptions::default(),
            &mut crate::ops::NoopMonitor,
        )?;
    }
    Ok(())
}

fn delete_recursively_inner(file: &FileHandle) -> Result<(), FileError> {
    if file.is_directory() && !file.is_symlink() {
        let children = file.children()?;
        for child in children {
            delete_recursively_inner(&child)?;
        }
    }
    file.delete()
}

/// Проверяет предусловия переименования (`checkRenamePrerequisites`)
/// для реализации [`File::rename_to`], у которой нет [`FileHandle`] источника.
///
/// # Errors
///
/// [`FileError::Io`] при разных схемах/хостах и ошибки
/// [`check_copy_prerequisites`].
pub fn check_rename_prerequisites(
    source: &dyn File,
    dest: &FileHandle,
    allow_case_variations: bool,
    allow_different_hosts: bool,
) -> Result<(), FileError> {
    check_copy_remotely_prerequisites(source, dest, allow_case_variations, allow_different_hosts)
}

fn check_copy_remotely_prerequisites(
    source: &dyn File,
    dest: &FileHandle,
    allow_case_variations: bool,
    allow_different_hosts: bool,
) -> Result<(), FileError> {
    if !source.url().scheme_equals(dest.url())
        || (!allow_different_hosts && !source.url().host_equals(dest.url()))
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "files are on different schemes or hosts",
        )
        .into());
    }
    check_copy_prerequisites(source, dest, allow_case_variations)
}

fn check_copy_prerequisites(
    source: &dyn File,
    dest: &FileHandle,
    allow_case_variations: bool,
) -> Result<(), FileError> {
    let mut allowed_case_variation = false;
    let files_equal = canonical_without_trailing(source) == dest.canonical_path_with(false);
    if files_equal {
        if allow_case_variations {
            let source_name = source.name();
            let dest_name = dest.name();
            if source_name.to_lowercase() == dest_name.to_lowercase() && source_name != dest_name {
                allowed_case_variation = true;
            }
        }
        if !allowed_case_variation {
            return Err(transfer_error(FileTransferError::SourceAndDestinationIdentical));
        }
    }
    if !files_equal && is_parent_of(source, dest) {
        return Err(transfer_error(FileTransferError::SourceParentOfDestination));
    }
    if !source.exists() {
        return Err(transfer_error(FileTransferError::FileNotFound));
    }
    Ok(())
}

fn canonical_without_trailing(file: &dyn File) -> String {
    let path = file.canonical_path();
    let separator = file.separator();
    if separator.is_empty() || !path.ends_with(separator) {
        return path;
    }
    if (separator == DEFAULT_SEPARATOR && path.len() == 1)
        || (separator == "\\"
            && (path == "\\" || (path.len() >= 2 && path.as_bytes()[path.len() - 2] == b':')))
    {
        return path;
    }
    path.strip_suffix(separator).unwrap_or(&path).to_owned()
}

fn path_with_trailing_separator(path: &str, separator: &str) -> String {
    if separator.is_empty() || path.ends_with(separator) {
        path.to_owned()
    } else {
        format!("{path}{separator}")
    }
}

fn is_parent_of(source: &dyn File, dest: &FileHandle) -> bool {
    if !(source.is_directory() || source.is_archive()) {
        return false;
    }
    let source_path = path_with_trailing_separator(&source.canonical_path(), source.separator());
    dest.canonical_path_with(true).starts_with(&source_path)
}

impl Deref for FileHandle {
    type Target = dyn File;

    fn deref(&self) -> &Self::Target {
        self.0.file.as_ref()
    }
}

impl PartialEq for FileHandle {
    fn eq(&self, other: &Self) -> bool {
        self.url().equals_with(other.url(), true, true)
    }
}

impl Eq for FileHandle {}

impl Hash for FileHandle {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.url().hash(state);
    }
}

impl fmt::Display for FileHandle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.absolute_path())
    }
}

impl fmt::Debug for FileHandle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FileHandle")
            .field("url", &self.url())
            .field("custom_extension", &self.custom_extension())
            .finish()
    }
}

#[cfg(test)]
#[allow(clippy::err_expect, clippy::significant_drop_tightening, clippy::struct_excessive_bools)] // тестовый мок и проверки ошибок на Result<_, FileError> без Debug у Ok-типа
mod tests {
    use super::*;
    use crate::attributes::FileAttributes;
    use crate::error::UrlError;
    use crate::permissions::GroupedPermissionBits;
    use crate::scheme::SchemeRegistry;
    use mc_io::{Crc32, FileTransferException};
    use std::collections::BTreeMap;
    use std::io::Cursor;
    use std::sync::MutexGuard;

    fn registry() -> SchemeRegistry {
        SchemeRegistry::with_builtin_handlers("/home/fixture")
    }

    fn parse_url(location: &str) -> FileUrl {
        FileUrl::parse(location, &registry()).expect("parse test url")
    }

    fn dummy(location: &str) -> FileHandle {
        FileHandle::new(Arc::new(DummyFile::new(parse_url(location))))
    }

    fn transfer_reason(error: &FileError) -> Option<FileTransferError> {
        match error {
            FileError::Transfer(transfer) => Some(transfer.reason()),
            _ => None,
        }
    }

    fn io_kind(error: &FileError) -> Option<io::ErrorKind> {
        match error {
            FileError::Io(io_error) => Some(io_error.kind()),
            _ => None,
        }
    }

    #[derive(Debug, Clone)]
    struct Node {
        exists: bool,
        is_dir: bool,
        is_symlink: bool,
        is_archive: bool,
        is_system: bool,
        date: i64,
        content: Vec<u8>,
        children: Vec<String>,
        canonical_path: Option<String>,
        separator: Option<String>,
        name_override: Option<String>,
        owner: Option<String>,
        group: Option<String>,
        parent: Option<FileHandle>,
        supports: BTreeMap<FileOperation, bool>,
        fail_open_input: bool,
        fail_open_output: bool,
        fail_open_append: bool,
        fail_random_read: bool,
        fail_random_write: bool,
        fail_mkdir: bool,
        fail_delete: bool,
        fail_rename: bool,
        fail_copy_remotely: bool,
        fail_children: bool,
        fail_change_date: bool,
        fail_free_space: bool,
        fail_total_space: bool,
        fail_flush: bool,
        fail_write: bool,
        fail_read: bool,
        fail_resolve: bool,
        fail_change_permission: bool,
        permissions: i32,
        permissions_mask: i32,
        changeable_permissions: i32,
        free_space: i64,
        total_space: i64,
    }

    impl Default for Node {
        fn default() -> Self {
            Self {
                exists: false,
                is_dir: false,
                is_symlink: false,
                is_archive: false,
                is_system: false,
                date: 0,
                content: Vec::new(),
                children: Vec::new(),
                canonical_path: None,
                separator: None,
                name_override: None,
                owner: None,
                group: None,
                parent: None,
                supports: BTreeMap::new(),
                fail_open_input: false,
                fail_open_output: false,
                fail_open_append: false,
                fail_random_read: false,
                fail_random_write: false,
                fail_mkdir: false,
                fail_delete: false,
                fail_rename: false,
                fail_copy_remotely: false,
                fail_children: false,
                fail_change_date: false,
                fail_free_space: false,
                fail_total_space: false,
                fail_flush: false,
                fail_write: false,
                fail_read: false,
                fail_resolve: false,
                fail_change_permission: false,
                permissions: 0o644,
                permissions_mask: 0o777,
                changeable_permissions: 0o777,
                free_space: 100,
                total_space: 200,
            }
        }
    }

    #[derive(Debug, Default)]
    struct MockFs {
        nodes: BTreeMap<String, Node>,
    }

    fn normalize_path(path: &str) -> String {
        let trimmed = path.trim_end_matches('/');
        if trimmed.is_empty() { "/".to_owned() } else { trimmed.to_owned() }
    }

    impl MockFs {
        fn key(url: &FileUrl) -> String {
            normalize_path(url.path())
        }

        fn node_mut(&mut self, url: &FileUrl) -> &mut Node {
            self.nodes.entry(Self::key(url)).or_default()
        }

        fn node_mut_key(&mut self, key: &str) -> &mut Node {
            self.nodes.entry(key.to_owned()).or_default()
        }

        fn add_file(&mut self, path: &str, content: &[u8]) {
            let mut node =
                Node { exists: true, date: 42, content: content.to_vec(), ..Node::default() };
            node.free_space = 100;
            self.nodes.insert(normalize_path(path), node);
        }

        fn add_dir(&mut self, path: &str, children: &[&str]) {
            self.nodes.insert(
                normalize_path(path),
                Node {
                    exists: true,
                    is_dir: true,
                    children: children.iter().map(|name| (*name).to_owned()).collect(),
                    ..Node::default()
                },
            );
        }

        fn add_symlink_dir(&mut self, path: &str, children: &[&str]) {
            let mut node = Node {
                exists: true,
                is_dir: true,
                is_symlink: true,
                children: children.iter().map(|name| (*name).to_owned()).collect(),
                ..Node::default()
            };
            node.is_symlink = true;
            self.nodes.insert(normalize_path(path), node);
        }

        fn exists(&self, path: &str) -> bool {
            self.nodes.get(&normalize_path(path)).is_some_and(|node| node.exists)
        }

        fn content(&self, path: &str) -> Vec<u8> {
            self.nodes.get(&normalize_path(path)).map_or_else(Vec::new, |node| node.content.clone())
        }
    }

    #[derive(Debug)]
    struct MockPermissions {
        fs: Arc<Mutex<MockFs>>,
        url: FileUrl,
        mask: GroupedPermissionBits,
    }

    impl PermissionBits for MockPermissions {
        fn int_value(&self) -> i32 {
            let guard = self.fs.lock().unwrap_or_else(PoisonError::into_inner);
            guard.nodes.get(&MockFs::key(&self.url)).map_or(0, |node| node.permissions)
        }

        fn bit_value(&self, access: PermissionAccess, permission: PermissionType) -> bool {
            let bit = permission.as_int() << (access.as_int() * 3);
            (self.int_value() & bit) != 0
        }
    }

    impl FilePermissions for MockPermissions {
        fn mask(&self) -> &dyn PermissionBits {
            &self.mask
        }
    }

    #[derive(Debug)]
    struct MockFile {
        url: FileUrl,
        fs: Arc<Mutex<MockFs>>,
        owner: Option<String>,
        group: Option<String>,
        separator: Option<String>,
        name_override: Option<String>,
        permissions: MockPermissions,
        changeable_permissions: GroupedPermissionBits,
    }

    type Fs = Arc<Mutex<MockFs>>;

    fn new_fs() -> Fs {
        Arc::new(Mutex::new(MockFs::default()))
    }

    fn mock_handle(fs: &Fs, url: FileUrl) -> FileHandle {
        let (owner, group, separator, name_override, permissions_mask, changeable_permissions) = {
            let guard = fs.lock().unwrap_or_else(PoisonError::into_inner);
            guard.nodes.get(&MockFs::key(&url)).map_or(
                (None, None, None, None, 0o777, 0o777),
                |node| {
                    (
                        node.owner.clone(),
                        node.group.clone(),
                        node.separator.clone(),
                        node.name_override.clone(),
                        node.permissions_mask,
                        node.changeable_permissions,
                    )
                },
            )
        };
        let permissions = MockPermissions {
            fs: Arc::clone(fs),
            url: url.clone(),
            mask: GroupedPermissionBits::new(permissions_mask),
        };
        FileHandle::new(Arc::new(MockFile {
            url,
            fs: Arc::clone(fs),
            owner,
            group,
            separator,
            name_override,
            permissions,
            changeable_permissions: GroupedPermissionBits::new(changeable_permissions),
        }))
    }

    fn handle(fs: &Fs, path: &str) -> FileHandle {
        mock_handle(fs, parse_url(&format!("http://host{path}")))
    }

    #[derive(Debug)]
    struct MockReader {
        data: Vec<u8>,
        position: usize,
        fail: bool,
    }

    impl Read for MockReader {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            if self.fail {
                return Err(io::Error::other("mock read failure"));
            }
            if self.position >= self.data.len() || buf.is_empty() {
                return Ok(0);
            }
            let available = self.data.len() - self.position;
            let count = available.min(buf.len());
            buf[..count].copy_from_slice(&self.data[self.position..self.position + count]);
            self.position += count;
            Ok(count)
        }
    }

    #[derive(Debug)]
    struct MockWriter {
        fs: Fs,
        key: String,
        fail_write: bool,
        fail_flush: bool,
    }

    impl Write for MockWriter {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            if self.fail_write {
                return Err(io::Error::other("mock write failure"));
            }
            let mut guard = self.fs.lock().unwrap_or_else(PoisonError::into_inner);
            guard.node_mut_key(&self.key).content.extend_from_slice(buf);
            Ok(buf.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            if self.fail_flush { Err(io::Error::other("mock flush failure")) } else { Ok(()) }
        }
    }

    #[derive(Debug)]
    struct MockRandom {
        data: Vec<u8>,
        position: usize,
    }

    impl Read for MockRandom {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            if self.position >= self.data.len() || buf.is_empty() {
                return Ok(0);
            }
            let available = self.data.len() - self.position;
            let count = available.min(buf.len());
            buf[..count].copy_from_slice(&self.data[self.position..self.position + count]);
            self.position += count;
            Ok(count)
        }
    }

    impl mc_io::RandomAccess for MockRandom {
        fn get_offset(&mut self) -> io::Result<u64> {
            Ok(u64::try_from(self.position).unwrap_or(u64::MAX))
        }

        fn get_length(&mut self) -> io::Result<u64> {
            Ok(u64::try_from(self.data.len()).unwrap_or(u64::MAX))
        }

        fn seek(&mut self, offset: u64) -> io::Result<()> {
            self.position = usize::try_from(offset).unwrap_or(usize::MAX).min(self.data.len());
            Ok(())
        }
    }

    #[derive(Debug, Default)]
    struct MockRandomWrite {
        data: Vec<u8>,
        position: usize,
    }

    impl Write for MockRandomWrite {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            let end = self.position + buf.len();
            if end > self.data.len() {
                self.data.resize(end, 0);
            }
            self.data[self.position..end].copy_from_slice(buf);
            self.position = end;
            Ok(buf.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    impl mc_io::RandomAccess for MockRandomWrite {
        fn get_offset(&mut self) -> io::Result<u64> {
            Ok(u64::try_from(self.position).unwrap_or(u64::MAX))
        }

        fn get_length(&mut self) -> io::Result<u64> {
            Ok(u64::try_from(self.data.len()).unwrap_or(u64::MAX))
        }

        fn seek(&mut self, offset: u64) -> io::Result<()> {
            self.position = usize::try_from(offset).unwrap_or(usize::MAX);
            Ok(())
        }
    }

    impl RandomAccessWrite for MockRandomWrite {
        fn set_length(&mut self, new_length: u64) -> io::Result<()> {
            let new_length = usize::try_from(new_length).unwrap_or(usize::MAX);
            self.data.resize(new_length, 0);
            Ok(())
        }
    }

    impl MockFile {
        fn node<T>(&self, f: impl FnOnce(&Node) -> T, default: T) -> T {
            let guard = self.fs.lock().unwrap_or_else(PoisonError::into_inner);
            guard.nodes.get(&MockFs::key(&self.url)).map_or(default, f)
        }

        fn node_mut(&self) -> MutexGuard<'_, MockFs> {
            self.fs.lock().unwrap_or_else(PoisonError::into_inner)
        }
    }

    impl File for MockFile {
        fn as_any(&self) -> &dyn Any {
            self
        }

        fn url(&self) -> &FileUrl {
            &self.url
        }

        fn resolve_url(&self, url: FileUrl) -> Result<FileHandle, FileError> {
            if self.node(|node| node.fail_resolve, false) {
                return Err(io::Error::other("resolve failure").into());
            }
            Ok(mock_handle(&self.fs, url))
        }

        fn resolve_canonical(&self, canonical_location: &str) -> Result<FileHandle, FileError> {
            let mut url =
                FileUrl::parse(canonical_location, &SchemeRegistry::with_builtin_handlers(""))?;
            url.set_credentials(self.url.credentials().cloned());
            url.import_properties(&self.url);
            self.resolve_url(url)
        }

        fn name(&self) -> &str {
            self.name_override
                .as_deref()
                .unwrap_or_else(|| self.url.filename().or_else(|| self.url.host()).unwrap_or(""))
        }

        fn canonical_path(&self) -> String {
            self.node(|node| node.canonical_path.clone(), None)
                .unwrap_or_else(|| self.absolute_path())
        }

        fn separator(&self) -> &str {
            self.separator.as_deref().unwrap_or(DEFAULT_SEPARATOR)
        }

        fn date(&self) -> i64 {
            self.node(|node| node.date, 0)
        }

        fn change_date(&self, last_modified_ms: i64) -> Result<(), FileError> {
            let mut guard = self.node_mut();
            let node = guard.node_mut(&self.url);
            if node.fail_change_date {
                return Err(io::Error::other("change date failure").into());
            }
            node.date = last_modified_ms;
            Ok(())
        }

        fn size(&self) -> i64 {
            self.node(
                |node| {
                    if node.exists {
                        i64::try_from(node.content.len()).unwrap_or(i64::MAX)
                    } else {
                        0
                    }
                },
                0,
            )
        }

        fn parent(&self) -> Option<FileHandle> {
            let stored = self.node(|node| node.parent.clone(), None);
            if stored.is_some() {
                return stored;
            }
            if self.url.path() == DEFAULT_SEPARATOR {
                return None;
            }
            let parent_url = self.url.parent()?;
            self.resolve_url(parent_url).ok()
        }

        fn set_parent(&self, parent: Option<FileHandle>) {
            self.node_mut().node_mut(&self.url).parent = parent;
        }

        fn exists(&self) -> bool {
            self.node(|node| node.exists, false)
        }

        fn owner(&self) -> Option<&str> {
            self.owner.as_deref()
        }

        fn can_get_owner(&self) -> bool {
            self.owner.is_some()
        }

        fn group(&self) -> Option<&str> {
            self.group.as_deref()
        }

        fn can_get_group(&self) -> bool {
            self.group.is_some()
        }

        fn permissions(&self) -> &dyn FilePermissions {
            &self.permissions
        }

        fn changeable_permissions(&self) -> &dyn PermissionBits {
            &self.changeable_permissions
        }

        fn change_permission(
            &self,
            access: PermissionAccess,
            permission: PermissionType,
            enabled: bool,
        ) -> Result<(), FileError> {
            let mut guard = self.node_mut();
            let node = guard.node_mut(&self.url);
            if node.fail_change_permission {
                return Err(io::Error::other("change permission failure").into());
            }
            let bit = permission.as_int() << (access.as_int() * 3);
            if enabled {
                node.permissions |= bit;
            } else {
                node.permissions &= !bit;
            }
            Ok(())
        }

        fn is_directory(&self) -> bool {
            self.node(|node| node.is_dir, false)
        }

        fn is_archive(&self) -> bool {
            self.node(|node| node.is_archive, false)
        }

        fn is_symlink(&self) -> bool {
            self.node(|node| node.is_symlink, false)
        }

        fn is_system(&self) -> bool {
            self.node(|node| node.is_system, false)
        }

        fn children(&self) -> Result<Vec<FileHandle>, FileError> {
            let (fail, exists, is_dir, names) = self.node(
                |node| (node.fail_children, node.exists, node.is_dir, node.children.clone()),
                (false, false, false, Vec::new()),
            );
            if fail {
                return Err(io::Error::other("children failure").into());
            }
            if !exists || !is_dir {
                return Err(io::Error::new(io::ErrorKind::NotFound, "not a directory").into());
            }
            let base = if self.url.path().ends_with('/') {
                self.url.path().to_owned()
            } else {
                format!("{}/", self.url.path())
            };
            let mut children = Vec::with_capacity(names.len());
            for name in names {
                let mut child_url = self.url.clone();
                child_url.set_path(&format!("{base}{name}"));
                children.push(self.resolve_url(child_url)?);
            }
            Ok(children)
        }

        fn mkdir(&self) -> Result<(), FileError> {
            let mut guard = self.node_mut();
            let node = guard.node_mut(&self.url);
            if node.fail_mkdir {
                return Err(io::Error::other("mkdir failure").into());
            }
            if node.exists {
                return Err(io::Error::new(io::ErrorKind::AlreadyExists, "already exists").into());
            }
            node.exists = true;
            node.is_dir = true;
            Ok(())
        }

        fn input_stream(&self) -> Result<Box<dyn Read + Send>, FileError> {
            let (fail_open, exists, data, fail_read) = self.node(
                |node| (node.fail_open_input, node.exists, node.content.clone(), node.fail_read),
                (false, false, Vec::new(), false),
            );
            if fail_open || !exists {
                return Err(io::Error::new(io::ErrorKind::NotFound, "no input").into());
            }
            Ok(Box::new(MockReader { data, position: 0, fail: fail_read }))
        }

        fn output_stream(&self) -> Result<Box<dyn Write + Send>, FileError> {
            let mut guard = self.node_mut();
            let key = MockFs::key(&self.url);
            let node = guard.node_mut_key(&key);
            if node.fail_open_output {
                return Err(io::Error::other("open output failure").into());
            }
            node.exists = true;
            node.content.clear();
            let fail_write = node.fail_write;
            let fail_flush = node.fail_flush;
            Ok(Box::new(MockWriter { fs: Arc::clone(&self.fs), key, fail_write, fail_flush }))
        }

        fn append_output_stream(&self) -> Result<Box<dyn Write + Send>, FileError> {
            let mut guard = self.node_mut();
            let key = MockFs::key(&self.url);
            let node = guard.node_mut_key(&key);
            if node.fail_open_append {
                return Err(io::Error::other("open append failure").into());
            }
            node.exists = true;
            let fail_write = node.fail_write;
            let fail_flush = node.fail_flush;
            Ok(Box::new(MockWriter { fs: Arc::clone(&self.fs), key, fail_write, fail_flush }))
        }

        fn random_access_input_stream(
            &self,
        ) -> Result<Box<dyn RandomAccessRead + Send>, FileError> {
            let (fail, exists, data) = self.node(
                |node| (node.fail_random_read, node.exists, node.content.clone()),
                (false, false, Vec::new()),
            );
            if fail || !exists {
                return Err(io::Error::other("random read failure").into());
            }
            Ok(Box::new(MockRandom { data, position: 0 }))
        }

        fn random_access_output_stream(
            &self,
        ) -> Result<Box<dyn RandomAccessWrite + Send>, FileError> {
            let mut guard = self.node_mut();
            let node = guard.node_mut(&self.url);
            if node.fail_random_write {
                return Err(io::Error::other("random write failure").into());
            }
            node.exists = true;
            Ok(Box::new(MockRandomWrite::default()))
        }

        fn delete(&self) -> Result<(), FileError> {
            let mut guard = self.node_mut();
            let key = MockFs::key(&self.url);
            let node = guard.node_mut_key(&key);
            if node.fail_delete {
                return Err(io::Error::other("delete failure").into());
            }
            if !node.exists {
                return Err(io::Error::new(io::ErrorKind::NotFound, "not found").into());
            }
            guard.nodes.remove(&key);
            Ok(())
        }

        fn rename_to(&self, dest: &FileHandle) -> Result<(), FileError> {
            let mut guard = self.node_mut();
            let source_key = MockFs::key(&self.url);
            if guard.nodes.get(&source_key).is_some_and(|node| node.fail_rename) {
                return Err(io::Error::other("rename failure").into());
            }
            let mut node = guard
                .nodes
                .remove(&source_key)
                .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "not found"))?;
            if !node.exists {
                return Err(io::Error::new(io::ErrorKind::NotFound, "not found").into());
            }
            node.fail_rename = false;
            guard.nodes.insert(MockFs::key(dest.url()), node);
            Ok(())
        }

        fn copy_remotely_to(&self, dest: &FileHandle) -> Result<(), FileError> {
            let mut guard = self.node_mut();
            let source_key = MockFs::key(&self.url);
            let source = guard.node_mut_key(&source_key).clone();
            if source.fail_copy_remotely {
                return Err(io::Error::other("remote copy failure").into());
            }
            if !source.exists {
                return Err(io::Error::new(io::ErrorKind::NotFound, "not found").into());
            }
            guard.nodes.insert(MockFs::key(dest.url()), source);
            Ok(())
        }

        fn free_space(&self) -> Result<i64, FileError> {
            let (fail, value) =
                self.node(|node| (node.fail_free_space, node.free_space), (false, 100));
            if fail { Err(io::Error::other("free space failure").into()) } else { Ok(value) }
        }

        fn total_space(&self) -> Result<i64, FileError> {
            let (fail, value) =
                self.node(|node| (node.fail_total_space, node.total_space), (false, 200));
            if fail { Err(io::Error::other("total space failure").into()) } else { Ok(value) }
        }

        fn is_file_operation_supported(&self, operation: FileOperation) -> bool {
            self.node(|node| node.supports.get(&operation).copied().unwrap_or(true), true)
        }
    }

    fn set_node(fs: &Fs, path: &str, change: impl FnOnce(&mut Node)) {
        let mut guard = fs.lock().unwrap_or_else(PoisonError::into_inner);
        let node = guard.node_mut_key(&normalize_path(path));
        change(node);
    }

    #[test]
    fn file_operation__as_str__matches_java_names() {
        let cases = [
            (FileOperation::ReadFile, "READ_FILE"),
            (FileOperation::RandomReadFile, "RANDOM_READ_FILE"),
            (FileOperation::WriteFile, "WRITE_FILE"),
            (FileOperation::AppendFile, "APPEND_FILE"),
            (FileOperation::RandomWriteFile, "RANDOM_WRITE_FILE"),
            (FileOperation::CreateDirectory, "CREATE_DIRECTORY"),
            (FileOperation::ListChildren, "LIST_CHILDREN"),
            (FileOperation::Delete, "DELETE"),
            (FileOperation::CopyRemotely, "COPY_REMOTELY"),
            (FileOperation::Rename, "RENAME"),
            (FileOperation::ChangeDate, "CHANGE_DATE"),
            (FileOperation::ChangePermission, "CHANGE_PERMISSION"),
            (FileOperation::GetFreeSpace, "GET_FREE_SPACE"),
            (FileOperation::GetTotalSpace, "GET_TOTAL_SPACE"),
        ];
        for (operation, expected) in cases {
            assert_eq!(operation.as_str(), expected);
        }
    }

    #[test]
    fn extension_of__edge_cases__match_java_rules() {
        assert_eq!(extension_of("file.txt"), Some("txt"));
        assert_eq!(extension_of(".bashrc"), None);
        assert_eq!(extension_of("a.b.c"), Some("c"));
        assert_eq!(extension_of("trailing."), None);
        assert_eq!(extension_of("."), None);
        assert_eq!(extension_of(".."), None);
        assert_eq!(extension_of(""), None);
        assert_eq!(extension_of("файл.текст"), Some("текст"));
        assert_eq!(strip_extension("file.txt"), "file");
        assert_eq!(strip_extension(".bashrc"), ".bashrc");
        assert_eq!(strip_extension("noext"), "noext");
        assert_eq!(strip_extension("trailing."), "trailing.");
        assert_eq!(strip_extension("a.b.c"), "a.b");
    }

    #[test]
    fn java_string_compare__utf16_order__handles_non_bmp() {
        assert_eq!(java_string_compare("a", "a"), Ordering::Equal);
        assert_eq!(java_string_compare("a", "b"), Ordering::Less);
        assert_eq!(java_string_compare("b", "a"), Ordering::Greater);
        assert_eq!(java_string_compare("a", "aa"), Ordering::Less);
        assert_eq!(java_string_compare("aa", "a"), Ordering::Greater);
        assert_eq!(java_string_compare("😀", "�"), Ordering::Less);
        assert_eq!(java_string_compare("�", "😀"), Ordering::Greater);
        assert_eq!(java_string_compare("Z", "a"), Ordering::Less);
    }

    #[test]
    fn dummy_file__required_methods__return_defaults_and_unsupported_errors() {
        let url = parse_url("http://user:pass@host/dir/file.txt");
        let file = Arc::new(DummyFile::new(url.clone()));
        assert_eq!(file.url(), &url);
        assert_eq!(file.date(), 0);
        assert_eq!(file.size(), -1);
        assert!(!file.exists());
        assert_eq!(file.owner(), None);
        assert!(!file.can_get_owner());
        assert_eq!(file.group(), None);
        assert!(!file.can_get_group());
        assert!(!file.is_directory());
        assert!(!file.is_archive());
        assert!(!file.is_symlink());
        assert!(!file.supports_symlinks());
        assert!(file.read_link().is_err());
        assert!(file.create_symlink(Path::new("target")).is_err());
        assert!(!file.is_system());
        assert_eq!(file.permissions().int_value(), 0);
        assert_eq!(file.permissions().mask().int_value(), 0);
        assert_eq!(file.changeable_permissions().int_value(), 0);
        assert_eq!(file.permissions_string(), "----");
        assert!(file.change_permissions(0o777).is_ok());
        assert!(!file.is_file_operation_supported(FileOperation::ReadFile));
        assert!(file.parent().is_none());
        file.set_parent(None);
        file.set_parent(Some(dummy("http://host/other")));
        assert_eq!(file.parent(), Some(dummy("http://host/other")));
        file.set_parent(None);
        assert!(file.parent().is_none());

        let unsupported = [
            file.change_date(1).err(),
            file.children().err(),
            file.mkdir().err(),
            file.input_stream().err(),
            file.output_stream().err(),
            file.append_output_stream().err(),
            file.random_access_input_stream().err(),
            file.random_access_output_stream().err(),
            file.delete().err(),
            file.rename_to(&dummy("http://host/x")).err(),
            file.copy_remotely_to(&dummy("http://host/x")).err(),
            file.free_space().err(),
            file.total_space().err(),
            file.change_permission(PermissionAccess::User, PermissionType::Write, true).err(),
        ];
        let expected_ops = [
            FileOperation::ChangeDate,
            FileOperation::ListChildren,
            FileOperation::CreateDirectory,
            FileOperation::ReadFile,
            FileOperation::WriteFile,
            FileOperation::AppendFile,
            FileOperation::RandomReadFile,
            FileOperation::RandomWriteFile,
            FileOperation::Delete,
            FileOperation::Rename,
            FileOperation::CopyRemotely,
            FileOperation::GetFreeSpace,
            FileOperation::GetTotalSpace,
            FileOperation::ChangePermission,
        ];
        for (error, expected) in unsupported.into_iter().zip(expected_ops) {
            let error = error.expect("dummy should fail");
            assert!(matches!(error, FileError::UnsupportedOperation(op) if op == expected));
        }

        let resolved = file.resolve_url(parse_url("http://host/other")).expect("resolve");
        assert_eq!(resolved.url(), &parse_url("http://host/other"));
        let canonical = file.resolve_canonical("http://other/real.path").expect("canonical");
        assert_eq!(canonical.url().host(), Some("other"));
        assert_eq!(canonical.url().login(), Some("user"));
        assert_eq!(canonical.url().password(), Some("pass"));
        let invalid = file.resolve_canonical("relative").err().expect("invalid canonical");
        assert!(matches!(invalid, FileError::Url(UrlError::NotAbsolute(_))));
        assert!(file.resolve_canonical("http://host/ok").is_ok());
    }

    #[test]
    fn dummy_file__produces_default_handle_behavior() {
        let file = dummy("http://user:pass@host/dir/.hidden.txt");
        file.post_copy_hook();
        assert!(file.supports_millisecond_timestamps());
        assert_eq!(file.name(), ".hidden.txt");
        assert_eq!(file.extension(), Some("txt"));
        assert_eq!(file.base_name(), ".hidden");
        assert_eq!(file.name_without_extension(), ".hidden");
        assert_eq!(file.absolute_path(), "http://host/dir/.hidden.txt");
        assert_eq!(file.canonical_path(), "http://host/dir/.hidden.txt");
        assert_eq!(file.path(), "http://host/dir/.hidden.txt");
        assert_eq!(file.separator(), DEFAULT_SEPARATOR);
        assert!(file.is_hidden());
        assert!(file.can_read());
        assert!(!file.is_root());
        assert!(!file.is_browsable());
        let with_ext = dummy("http://host/noext");
        assert_eq!(with_ext.extension(), None);
        assert_eq!(with_ext.base_name(), "noext");
        assert!(!with_ext.is_hidden());
        let host_name = dummy("http://host");
        assert_eq!(host_name.name(), "host");
        assert_eq!(host_name.extension(), None);
        assert!(host_name.is_root());
        let root = file.root().expect("root");
        assert_eq!(root.url().path(), "/");
        assert_eq!(root.url().login(), Some("user"));
        assert_eq!(root.volume().expect("volume").url().path(), "/");
        assert_eq!(file.canonical_file().expect("canonical file"), file);
    }

    #[test]
    fn file_handle__custom_extension_display_debug_equality_and_hash__work() {
        let file = dummy("http://host/path");
        file.set_custom_extension(None);
        assert_eq!(file.custom_extension(), None);
        file.set_custom_extension(Some("txt"));
        assert_eq!(file.custom_extension(), Some("txt".to_owned()));
        let clone = file.clone();
        assert_eq!(clone.custom_extension(), Some("txt".to_owned()));
        assert_eq!(file.to_string(), "http://host/path");
        let debug = format!("{file:?}");
        assert!(debug.contains("FileHandle"));
        assert!(debug.contains("custom_extension"));
        let same = dummy("HTTP://HOST:80/path/");
        assert_eq!(file, same);
        assert_eq!(file.java_hash_code(), same.java_hash_code());
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        file.hash(&mut hasher);
        let mut other_hasher = std::collections::hash_map::DefaultHasher::new();
        same.hash(&mut other_hasher);
        assert_eq!(hasher.finish(), other_hasher.finish());
        assert_ne!(file, dummy("http://host/other"));
        assert_eq!(file.compare_paths(&dummy("http://host/path")), Ordering::Equal);
        assert_eq!(file.compare_paths(&dummy("http://host/other")), Ordering::Greater);
        assert_eq!(
            file.clone().canonical_file().expect("canonical").custom_extension(),
            Some("txt".to_owned())
        );
    }

    #[test]
    fn dummy_file__get_child_and_named_operations__delegate() {
        let parent = dummy("http://host/dir");
        let child = parent.get_child("sub/file.txt").expect("child");
        assert_eq!(child.url().path(), "/dir/sub/file.txt");
        assert_eq!(parent.get_child_silently("sub").expect("silent").url().path(), "/dir/sub");
        let direct = parent.get_direct_child("file").expect("direct");
        assert_eq!(direct.url().path(), "/dir/file");
        assert_eq!(direct.parent(), Some(parent.clone()));
        let error = parent.get_direct_child("bad/name").err().expect("separator");
        assert_eq!(io_kind(&error), Some(io::ErrorKind::InvalidInput));
        let mkdir_error = parent.mkdir_child("new").err().expect("dummy mkdir");
        assert!(matches!(
            mkdir_error,
            FileError::UnsupportedOperation(FileOperation::CreateDirectory)
        ));
        let mkfile_error = parent.mkfile_child("new.txt").err().expect("dummy mkfile");
        assert_eq!(transfer_reason(&mkfile_error), Some(FileTransferError::OpeningDestination));
        let mkfile_direct = parent.mkfile().err().expect("dummy mkfile direct");
        assert_eq!(transfer_reason(&mkfile_direct), Some(FileTransferError::OpeningDestination));
    }

    #[test]
    fn mock_file__metadata_and_properties__delegate() {
        let fs = new_fs();
        {
            let mut guard = fs.lock().expect("lock");
            guard.add_file("/file", b"abc");
            let node = guard.node_mut(&parse_url("http://host/file"));
            node.date = 123;
            node.owner = Some("bob".to_owned());
            node.group = Some("staff".to_owned());
            node.is_archive = true;
            node.is_system = true;
            node.canonical_path = Some("http://host/real".to_owned());
            node.supports.insert(FileOperation::Delete, false);
        }
        let file = handle(&fs, "/file");
        assert_eq!(file.date(), 123);
        assert_eq!(file.size(), 3);
        assert!(file.exists());
        assert_eq!(file.owner(), Some("bob"));
        assert!(file.can_get_owner());
        assert_eq!(file.group(), Some("staff"));
        assert!(file.can_get_group());
        assert!(!file.is_directory());
        assert!(file.is_archive());
        assert!(!file.is_symlink());
        assert!(file.is_system());
        assert!(file.is_browsable());
        assert_eq!(file.canonical_path(), "http://host/real");
        assert!(!file.is_file_operation_supported(FileOperation::Delete));
        assert!(file.is_file_operation_supported(FileOperation::ReadFile));
        file.change_date(456).expect("change date");
        assert_eq!(file.date(), 456);
        assert_eq!(file.free_space().expect("free"), 100);
        assert_eq!(file.total_space().expect("total"), 200);
        assert_eq!(file.parent().expect("parent").url().path(), "/");
        assert_eq!(file.root().expect("root").url().path(), "/");
        assert_eq!(file.volume().expect("volume").url().path(), "/");
        file.set_parent(Some(dummy("http://host/custom")));
        assert_eq!(file.parent(), Some(dummy("http://host/custom")));
        file.post_copy_hook();
        assert!(file.supports_millisecond_timestamps());
        assert_eq!(file.name(), "file");
        assert_eq!(file.separator(), "/");
        assert_eq!(file.base_name(), "file");
        assert_eq!(file.extension(), None);
        assert!(!file.is_hidden());
        assert!(file.can_read());

        let missing = handle(&fs, "/missing");
        assert_eq!(missing.date(), 0);
        assert_eq!(missing.size(), 0);
        set_node(&fs, "/empty-node", |node| node.exists = false);
        assert_eq!(handle(&fs, "/empty-node").size(), 0);
        assert!(!missing.exists());
        assert_eq!(missing.owner(), None);
        assert!(!missing.can_get_owner());
        assert_eq!(missing.group(), None);
        assert!(!missing.can_get_group());
        assert!(!missing.is_directory());
        assert!(!missing.is_archive());
        assert!(!missing.is_symlink());
        assert!(!missing.is_system());
        assert_eq!(missing.free_space().expect("default free"), 100);
        assert_eq!(missing.total_space().expect("default total"), 200);
    }

    #[test]
    fn mock_file__failure_flags__return_errors() {
        let fs = new_fs();
        {
            let mut guard = fs.lock().expect("lock");
            guard.add_file("/f", b"data");
            let node = guard.node_mut(&parse_url("http://host/f"));
            node.fail_change_date = true;
            node.fail_free_space = true;
            node.fail_total_space = true;
            node.fail_open_input = true;
            node.fail_open_output = true;
            node.fail_open_append = true;
            node.fail_random_read = true;
            node.fail_random_write = true;
            node.fail_delete = true;
            node.fail_rename = true;
            node.fail_copy_remotely = true;
            node.fail_resolve = true;
        }
        let file = handle(&fs, "/f");
        assert!(io_kind(&file.change_date(1).err().expect("date")).is_some());
        assert!(io_kind(&file.free_space().err().expect("free")).is_some());
        assert!(io_kind(&file.total_space().err().expect("total")).is_some());
        assert!(io_kind(&file.input_stream().err().expect("input")).is_some());
        assert!(io_kind(&file.output_stream().err().expect("output")).is_some());
        assert!(io_kind(&file.append_output_stream().err().expect("append")).is_some());
        assert!(io_kind(&file.random_access_input_stream().err().expect("random read")).is_some());
        assert!(
            io_kind(&file.random_access_output_stream().err().expect("random write")).is_some()
        );
        assert!(io_kind(&file.delete().err().expect("delete")).is_some());
        assert!(io_kind(&file.rename_to(&dummy("http://host/g")).err().expect("rename")).is_some());
        assert!(
            io_kind(&file.copy_remotely_to(&dummy("http://host/g")).err().expect("copy")).is_some()
        );
        assert!(file.get_child("x").is_err());
        assert!(file.get_child_silently("x").is_none());
        assert!(io_kind(&file.children().err().expect("children")).is_some());

        let missing = handle(&fs, "/not-there");
        assert_eq!(
            io_kind(&missing.input_stream().err().expect("missing input")),
            Some(io::ErrorKind::NotFound)
        );
        assert_eq!(
            io_kind(&missing.children().err().expect("missing children")),
            Some(io::ErrorKind::NotFound)
        );
        assert_eq!(
            io_kind(&missing.delete().err().expect("missing delete")),
            Some(io::ErrorKind::NotFound)
        );
        assert_eq!(
            io_kind(&missing.rename_to(&handle(&fs, "/g")).err().expect("missing rename")),
            Some(io::ErrorKind::NotFound)
        );
        assert_eq!(
            io_kind(&missing.copy_remotely_to(&handle(&fs, "/g")).err().expect("missing copy")),
            Some(io::ErrorKind::NotFound)
        );
    }

    #[test]
    fn mock_file__streams_and_random_access__work() {
        let fs = new_fs();
        fs.lock().expect("lock").add_file("/f", b"abcdef");
        let file = handle(&fs, "/f");
        let mut input = file.input_stream().expect("input");
        let mut content = String::new();
        input.read_to_string(&mut content).expect("read");
        assert_eq!(content, "abcdef");

        let mut random = file.random_access_input_stream().expect("random read");
        random.seek(2).expect("seek");
        assert_eq!(mc_io::RandomAccess::get_offset(&mut *random).expect("offset"), 2);
        assert_eq!(mc_io::RandomAccess::get_length(&mut *random).expect("length"), 6);
        let mut buf = [0_u8; 2];
        random.read_exact(&mut buf).expect("read random");
        assert_eq!(&buf, b"cd");
        assert_eq!(random.skip(1).expect("skip"), 1);
        assert_eq!(mc_io::RandomAccess::get_offset(&mut *random).expect("offset2"), 5);
        random.seek(100).expect("seek clamp");
        assert_eq!(random.read(&mut buf).expect("eof"), 0);

        let mut random_write = file.random_access_output_stream().expect("random write");
        random_write.seek(1).expect("seek write");
        random_write.write_all(b"XY").expect("write");
        assert_eq!(mc_io::RandomAccess::get_offset(&mut *random_write).expect("offset w"), 3);
        assert_eq!(mc_io::RandomAccess::get_length(&mut *random_write).expect("length w"), 3);
        random_write.set_length(2).expect("set length");
        assert_eq!(mc_io::RandomAccess::get_length(&mut *random_write).expect("length2"), 2);
        random_write.seek(0).expect("seek within");
        random_write.write_all(b"a").expect("write within");
        random_write.flush().expect("flush");
        random_write.seek(5).expect("seek grow");
        random_write.write_all(b"Z").expect("grow");
        assert_eq!(mc_io::RandomAccess::get_length(&mut *random_write).expect("length3"), 6);

        set_node(&fs, "/f", |node| node.fail_read = true);
        let mut failing = handle(&fs, "/f").input_stream().expect("input");
        let mut one = [0_u8; 1];
        assert!(failing.read(&mut one).is_err());
    }

    #[test]
    fn file_handle__input_stream_at__random_and_skip_branches() {
        let fs = new_fs();
        fs.lock().expect("lock").add_file("/f", b"abcdef");
        let file = handle(&fs, "/f");
        let mut input = file.input_stream_at(2).expect("random at");
        let mut content = String::new();
        input.read_to_string(&mut content).expect("read");
        assert_eq!(content, "cdef");
        set_node(&fs, "/f", |node| {
            node.supports.insert(FileOperation::RandomReadFile, false);
        });
        let mut input = handle(&fs, "/f").input_stream_at(2).expect("skip at");
        let mut content = String::new();
        input.read_to_string(&mut content).expect("read skip");
        assert_eq!(content, "cdef");
        let error = handle(&fs, "/f").input_stream_at(100).err().expect("skip past eof");
        assert_eq!(io_kind(&error), Some(io::ErrorKind::UnexpectedEof));
        set_node(&fs, "/f", |node| {
            node.fail_random_read = true;
            node.supports.insert(FileOperation::RandomReadFile, true);
        });
        let error = handle(&fs, "/f").input_stream_at(1).err().expect("random open");
        assert!(io_kind(&error).is_some());
    }

    #[test]
    fn mock_file__copy_stream_and_mkfile__handle_modes_and_errors() {
        let fs = new_fs();
        fs.lock().expect("lock").add_file("/f", b"old");
        let file = handle(&fs, "/f");
        let mut source = Cursor::new(b"hello".to_vec());
        assert_eq!(file.copy_stream(&mut source, false, Some(5)).expect("overwrite"), 5);
        assert_eq!(fs.lock().expect("lock").content("/f"), b"hello");
        let mut source = Cursor::new(b" world".to_vec());
        assert_eq!(file.copy_stream(&mut source, true, None).expect("append"), 6);
        assert_eq!(fs.lock().expect("lock").content("/f"), b"hello world");

        set_node(&fs, "/f", |node| node.fail_open_output = true);
        let mut source = Cursor::new(Vec::<u8>::new());
        let error =
            handle(&fs, "/f").copy_stream(&mut source, false, None).err().expect("open output");
        assert_eq!(transfer_reason(&error), Some(FileTransferError::OpeningDestination));
        set_node(&fs, "/f", |node| {
            node.fail_open_output = false;
            node.fail_open_append = true;
        });
        let error =
            handle(&fs, "/f").copy_stream(&mut source, true, None).err().expect("open append");
        assert_eq!(transfer_reason(&error), Some(FileTransferError::OpeningDestination));
        set_node(&fs, "/f", |node| {
            node.fail_open_append = false;
            node.fail_write = true;
        });
        let mut source = Cursor::new(b"x".to_vec());
        let error = handle(&fs, "/f").copy_stream(&mut source, false, None).err().expect("write");
        assert_eq!(transfer_reason(&error), Some(FileTransferError::WritingDestination));
        set_node(&fs, "/f", |node| {
            node.fail_write = false;
            node.fail_flush = true;
        });
        let mut source = Cursor::new(b"x".to_vec());
        let error = handle(&fs, "/f").copy_stream(&mut source, false, None).err().expect("flush");
        assert_eq!(transfer_reason(&error), Some(FileTransferError::ClosingDestination));

        let fs2 = new_fs();
        let new_file = handle(&fs2, "/new");
        new_file.mkfile().expect("mkfile");
        assert!(fs2.lock().expect("lock").exists("/new"));
        assert_eq!(fs2.lock().expect("lock").content("/new"), Vec::<u8>::new());
        let error = handle(&fs2, "/new").mkfile().err().expect("exists");
        assert_eq!(io_kind(&error), Some(io::ErrorKind::AlreadyExists));
        let unsupported_fs = new_fs();
        set_node(&unsupported_fs, "/u", |node| {
            node.supports.insert(FileOperation::WriteFile, false);
        });
        handle(&unsupported_fs, "/u").mkfile().expect("unsupported fallback");
        assert!(unsupported_fs.lock().expect("lock").exists("/u"));
        let fail_fs = new_fs();
        set_node(&fail_fs, "/u", |node| {
            node.supports.insert(FileOperation::WriteFile, false);
            node.fail_open_output = true;
        });
        let error = handle(&fail_fs, "/u").mkfile().err().expect("fallback fail");
        assert_eq!(transfer_reason(&error), Some(FileTransferError::OpeningDestination));
    }

    #[test]
    fn mock_file__mkdir_and_mkdirs__create_tree() {
        let fs = new_fs();
        handle(&fs, "/dir").mkdir().expect("mkdir");
        assert!(fs.lock().expect("lock").exists("/dir"));
        let error = handle(&fs, "/dir").mkdir().err().expect("exists");
        assert_eq!(io_kind(&error), Some(io::ErrorKind::AlreadyExists));
        set_node(&fs, "/bad", |node| node.fail_mkdir = true);
        assert!(io_kind(&handle(&fs, "/bad").mkdir().err().expect("fail")).is_some());

        let fs2 = new_fs();
        handle(&fs2, "/a/b/c").mkdirs().expect("mkdirs");
        for path in ["/", "/a", "/a/b", "/a/b/c"] {
            assert!(fs2.lock().expect("lock").exists(path), "{path}");
        }
        handle(&fs2, "/a").mkdir_child("sub").expect("mkdir child");
        assert!(fs2.lock().expect("lock").exists("/a/sub"));
        handle(&fs2, "/a").mkfile_child("file").expect("mkfile child");
        assert!(fs2.lock().expect("lock").exists("/a/file"));
    }

    #[test]
    fn mock_file__children_and_delete_recursively__work() {
        let fs = new_fs();
        {
            let mut guard = fs.lock().expect("lock");
            guard.add_dir("/dir", &["one", "two"]);
            guard.add_file("/dir/one", b"1");
            guard.add_file("/dir/two", b"2");
        }
        let dir = handle(&fs, "/dir");
        let mut names: Vec<String> =
            dir.children().expect("children").iter().map(|child| child.name().to_owned()).collect();
        names.sort();
        assert_eq!(names, vec!["one", "two"]);
        let trailing_dir = mock_handle(&fs, parse_url("http://host/dir/"));
        assert_eq!(trailing_dir.children().expect("trailing children").len(), 2);
        dir.delete_recursively().expect("delete recursively");
        assert!(!fs.lock().expect("lock").exists("/dir"));
        assert!(!fs.lock().expect("lock").exists("/dir/one"));

        let fs2 = new_fs();
        {
            let mut guard = fs2.lock().expect("lock");
            guard.add_symlink_dir("/link", &["child"]);
            guard.add_file("/link/child", b"keep");
        }
        handle(&fs2, "/link").delete_recursively().expect("delete symlink");
        assert!(!fs2.lock().expect("lock").exists("/link"));
        assert!(fs2.lock().expect("lock").exists("/link/child"));

        let fs3 = new_fs();
        fs3.lock().expect("lock").add_dir("/broken", &[]);
        set_node(&fs3, "/broken", |node| node.fail_children = true);
        assert!(
            io_kind(&handle(&fs3, "/broken").delete_recursively().err().expect("children fail"))
                .is_some()
        );

        let fs4 = new_fs();
        fs4.lock().expect("lock").add_file("/file", b"x");
        handle(&fs4, "/file").delete().expect("delete file");
        assert!(!fs4.lock().expect("lock").exists("/file"));
        assert_eq!(
            io_kind(&handle(&fs4, "/file").delete().err().expect("missing")),
            Some(io::ErrorKind::NotFound)
        );
    }

    #[test]
    fn mock_file__copy_to__remote_and_recursive() {
        let fs = new_fs();
        fs.lock().expect("lock").add_file("/src", b"payload");
        let src = handle(&fs, "/src");
        let dst = handle(&fs, "/dst");
        src.copy_to(&dst).expect("remote copy");
        assert_eq!(fs.lock().expect("lock").content("/dst"), b"payload");
        assert!(fs.lock().expect("lock").exists("/src"));

        let fs2 = new_fs();
        fs2.lock().expect("lock").add_file("/src", b"payload");
        set_node(&fs2, "/src", |node| node.fail_copy_remotely = true);
        handle(&fs2, "/src").copy_to(&handle(&fs2, "/dst")).expect("manual copy");
        assert_eq!(fs2.lock().expect("lock").content("/dst"), b"payload");

        let fs3 = new_fs();
        {
            let mut guard = fs3.lock().expect("lock");
            guard.add_dir("/src", &["a.txt", "sub", "link"]);
            guard.add_file("/src/a.txt", b"a");
            guard.add_dir("/src/sub", &["b"]);
            guard.add_file("/src/sub/b", b"b");
            guard.add_file("/src/link", b"link");
            guard.nodes.get_mut("/src/link").expect("link node").is_symlink = true;
            guard.nodes.get_mut("/src").expect("src node").fail_copy_remotely = true;
        }
        handle(&fs3, "/src").copy_to(&handle(&fs3, "/dst")).expect("recursive copy");
        assert!(fs3.lock().expect("lock").exists("/dst"));
        assert_eq!(fs3.lock().expect("lock").content("/dst/a.txt"), b"a");
        assert_eq!(fs3.lock().expect("lock").content("/dst/sub/b"), b"b");
        assert!(!fs3.lock().expect("lock").exists("/dst/link"));

        let fs4 = new_fs();
        let error = handle(&fs4, "/missing").copy_to(&handle(&fs4, "/dst")).err().expect("missing");
        assert_eq!(transfer_reason(&error), Some(FileTransferError::FileNotFound));
        let fs5 = new_fs();
        fs5.lock().expect("lock").add_file("/same", b"x");
        set_node(&fs5, "/same", |node| node.fail_copy_remotely = true);
        let same = handle(&fs5, "/same");
        let error = same.copy_to(&same).err().expect("identical");
        assert_eq!(transfer_reason(&error), Some(FileTransferError::SourceAndDestinationIdentical));
        let fs6 = new_fs();
        fs6.lock().expect("lock").add_dir("/parent", &[]);
        set_node(&fs6, "/parent", |node| node.fail_copy_remotely = true);
        let error =
            handle(&fs6, "/parent").copy_to(&handle(&fs6, "/parent/child")).err().expect("parent");
        assert_eq!(transfer_reason(&error), Some(FileTransferError::SourceParentOfDestination));

        let fs7 = new_fs();
        fs7.lock().expect("lock").add_dir("/src", &["x"]);
        fs7.lock().expect("lock").add_file("/src/x", b"x");
        set_node(&fs7, "/src", |node| node.fail_copy_remotely = true);
        set_node(&fs7, "/dst", |node| node.fail_mkdir = true);
        let error = handle(&fs7, "/src").copy_to(&handle(&fs7, "/dst")).err().expect("mkdir");
        assert_eq!(transfer_reason(&error), Some(FileTransferError::WritingDestination));

        let fs8 = new_fs();
        fs8.lock().expect("lock").add_dir("/src", &[]);
        set_node(&fs8, "/src", |node| {
            node.fail_copy_remotely = true;
            node.fail_children = true;
        });
        let error = handle(&fs8, "/src").copy_to(&handle(&fs8, "/dst")).err().expect("children");
        assert_eq!(transfer_reason(&error), Some(FileTransferError::ReadingSource));

        let fs9 = new_fs();
        {
            let mut guard = fs9.lock().expect("lock");
            guard.add_dir("/src", &["bad"]);
            guard.add_file("/src/bad", b"x");
            guard.nodes.get_mut("/src/bad").expect("bad").name_override = Some("a/b".to_owned());
            guard.nodes.get_mut("/src").expect("src").fail_copy_remotely = true;
        }
        let error =
            handle(&fs9, "/src").copy_to(&handle(&fs9, "/dst")).err().expect("direct child");
        assert_eq!(transfer_reason(&error), Some(FileTransferError::OpeningDestination));

        let fs10 = new_fs();
        fs10.lock().expect("lock").add_file("/src", b"x");
        set_node(&fs10, "/src", |node| {
            node.fail_copy_remotely = true;
            node.fail_open_input = true;
        });
        let error = handle(&fs10, "/src").copy_to(&handle(&fs10, "/dst")).err().expect("input");
        assert_eq!(transfer_reason(&error), Some(FileTransferError::OpeningSource));
    }

    #[test]
    fn mock_file__move_to__rename_and_fallback() {
        let fs = new_fs();
        fs.lock().expect("lock").add_file("/src", b"data");
        handle(&fs, "/src").move_to(&handle(&fs, "/dst")).expect("rename");
        assert!(!fs.lock().expect("lock").exists("/src"));
        assert_eq!(fs.lock().expect("lock").content("/dst"), b"data");

        let fs2 = new_fs();
        fs2.lock().expect("lock").add_file("/src", b"data");
        set_node(&fs2, "/src", |node| {
            node.fail_rename = true;
            node.fail_copy_remotely = true;
        });
        handle(&fs2, "/src").move_to(&handle(&fs2, "/dst")).expect("fallback");
        assert!(!fs2.lock().expect("lock").exists("/src"));
        assert_eq!(fs2.lock().expect("lock").content("/dst"), b"data");

        let fs3 = new_fs();
        fs3.lock().expect("lock").add_file("/src", b"data");
        set_node(&fs3, "/src", |node| {
            node.fail_rename = true;
            node.fail_copy_remotely = true;
            node.fail_delete = true;
        });
        let error = handle(&fs3, "/src").move_to(&handle(&fs3, "/dst")).err().expect("delete");
        assert_eq!(transfer_reason(&error), Some(FileTransferError::DeletingSource));
        assert_eq!(fs3.lock().expect("lock").content("/dst"), b"data");
    }

    #[test]
    fn mock_file__prerequisites__all_branches() {
        let fs = new_fs();
        fs.lock().expect("lock").add_file("/same", b"x");
        let same = handle(&fs, "/same");
        let error = same.check_copy_prerequisites(&same, false).err().expect("identical");
        assert_eq!(transfer_reason(&error), Some(FileTransferError::SourceAndDestinationIdentical));
        let error = same.check_copy_prerequisites(&same, true).err().expect("same name");
        assert_eq!(transfer_reason(&error), Some(FileTransferError::SourceAndDestinationIdentical));

        let fs_case = new_fs();
        fs_case.lock().expect("lock").add_file("/dir/File", b"x");
        set_node(&fs_case, "/dir/File", |node| node.canonical_path = Some("/canon".to_owned()));
        set_node(&fs_case, "/dir/file", |node| node.canonical_path = Some("/canon".to_owned()));
        let left = handle(&fs_case, "/dir/File");
        let right = handle(&fs_case, "/dir/file");
        left.check_copy_prerequisites(&right, true).expect("case variation");
        let error = left.check_copy_prerequisites(&right, false).err().expect("case not allowed");
        assert_eq!(transfer_reason(&error), Some(FileTransferError::SourceAndDestinationIdentical));

        let fs_parent = new_fs();
        fs_parent.lock().expect("lock").add_dir("/dir", &[]);
        let error = handle(&fs_parent, "/dir")
            .check_copy_prerequisites(&handle(&fs_parent, "/dir/child"), false)
            .err()
            .expect("parent");
        assert_eq!(transfer_reason(&error), Some(FileTransferError::SourceParentOfDestination));

        let fs_missing = new_fs();
        let error = handle(&fs_missing, "/dir/a")
            .check_copy_prerequisites(&handle(&fs_missing, "/dir/b"), false)
            .err()
            .expect("missing");
        assert_eq!(transfer_reason(&error), Some(FileTransferError::FileNotFound));

        let fs_ok = new_fs();
        fs_ok.lock().expect("lock").add_file("/a", b"x");
        handle(&fs_ok, "/a").check_copy_prerequisites(&handle(&fs_ok, "/b"), false).expect("ok");

        let fs_remote = new_fs();
        fs_remote.lock().expect("lock").add_file("/a", b"x");
        let http_a = handle(&fs_remote, "/a");
        let http_b = handle(&fs_remote, "/b");
        let smb_b = mock_handle(&fs_remote, parse_url("smb://host/b"));
        let other_host = mock_handle(&fs_remote, parse_url("http://other/b"));
        let error =
            http_a.check_copy_remotely_prerequisites(&smb_b, false, false).err().expect("scheme");
        assert_eq!(io_kind(&error), Some(io::ErrorKind::InvalidInput));
        let error = http_a
            .check_copy_remotely_prerequisites(&other_host, false, false)
            .err()
            .expect("host");
        assert_eq!(io_kind(&error), Some(io::ErrorKind::InvalidInput));
        http_a
            .check_copy_remotely_prerequisites(&other_host, false, true)
            .expect("different host allowed");
        http_a.check_copy_remotely_prerequisites(&http_b, false, false).expect("same host");
        http_a.check_rename_prerequisites(&http_b, false, false).expect("rename same");
        let error = http_a
            .check_rename_prerequisites(&other_host, false, false)
            .err()
            .expect("rename host");
        assert_eq!(io_kind(&error), Some(io::ErrorKind::InvalidInput));

        let fs_parent_of = new_fs();
        fs_parent_of.lock().expect("lock").add_dir("/dir", &[]);
        assert!(handle(&fs_parent_of, "/dir").is_parent_of(&handle(&fs_parent_of, "/dir/child")));
        assert!(!handle(&fs_parent_of, "/dir").is_parent_of(&handle(&fs_parent_of, "/other")));
        assert!(handle(&fs_parent_of, "/dir").is_parent_of(&handle(&fs_parent_of, "/dir")));
        let file = handle(&fs_parent_of, "/dir/child");
        assert!(!file.is_parent_of(&handle(&fs_parent_of, "/dir/child/grand")));
    }

    #[test]
    fn file_handle__trailing_separators__follow_java_rules() {
        let file = dummy("http://host/dir");
        assert_eq!(file.add_trailing_separator("a"), "a/");
        assert_eq!(file.add_trailing_separator("a/"), "a/");
        assert_eq!(file.add_trailing_separator("/"), "/");
        assert_eq!(file.remove_trailing_separator("/"), "/");
        assert_eq!(file.remove_trailing_separator("/a/"), "/a");
        assert_eq!(file.remove_trailing_separator("/a"), "/a");
        assert_eq!(file.absolute_path_with(true), "http://host/dir/");
        assert_eq!(file.absolute_path_with(false), "http://host/dir");
        assert_eq!(file.canonical_path_with(true), "http://host/dir/");
        assert_eq!(file.canonical_path_with(false), "http://host/dir");

        let fs = new_fs();
        set_node(&fs, "/win", |node| node.separator = Some("\\".to_owned()));
        let win = handle(&fs, "/win");
        assert_eq!(win.separator(), "\\");
        assert_eq!(win.remove_trailing_separator("C:\\"), "C:\\");
        assert_eq!(win.remove_trailing_separator("C:\\dir\\"), "C:\\dir");
        assert_eq!(win.add_trailing_separator("C:\\dir"), "C:\\dir\\");

        set_node(&fs, "/empty", |node| node.separator = Some(String::new()));
        let empty = handle(&fs, "/empty");
        assert_eq!(empty.add_trailing_separator("a"), "a");
        assert_eq!(empty.remove_trailing_separator("a"), "a");
    }

    #[test]
    fn mock_file__canonical_file__resolves_and_preserves_credentials() {
        let fs = new_fs();
        fs.lock().expect("lock").add_file("/alias", b"x");
        set_node(&fs, "/alias", |node| {
            node.canonical_path = Some("http://host/real/path".to_owned());
        });
        let mut url = parse_url("http://user:pass@host/alias");
        url.set_property("k", Some("v"));
        let file = mock_handle(&fs, url);
        file.set_custom_extension(Some("tmp"));
        let canonical = file.canonical_file().expect("canonical");
        assert_eq!(canonical.url().path(), "/real/path");
        assert_eq!(canonical.url().login(), Some("user"));
        assert_eq!(canonical.url().password(), Some("pass"));
        assert_eq!(canonical.url().property("k"), Some("v"));
        assert_eq!(canonical.custom_extension(), None);

        set_node(&fs, "/alias", |node| node.canonical_path = Some("relative".to_owned()));
        let error = mock_handle(&fs, parse_url("http://host/alias"))
            .canonical_file()
            .err()
            .expect("bad canonical");
        assert!(matches!(error, FileError::Url(UrlError::NotAbsolute(_))));
    }

    #[test]
    fn calculate_checksum__streams_and_errors() {
        let mut digest = Crc32::new();
        let mut input = Cursor::new(b"123456789".to_vec());
        assert_eq!(calculate_checksum(&mut input, &mut digest).expect("checksum"), "cbf43926");
        let mut empty = Cursor::new(Vec::<u8>::new());
        assert_eq!(
            calculate_checksum(&mut empty, &mut digest).expect("empty after reset"),
            "00000000"
        );

        let mut failing = MockReader { data: b"abc".to_vec(), position: 0, fail: true };
        let error =
            calculate_checksum(&mut failing, &mut Crc32::new()).err().expect("read failure");
        assert_eq!(transfer_reason(&error), Some(FileTransferError::ReadingSource));
        assert!(std::error::Error::source(&error).is_some());

        let fs = new_fs();
        fs.lock().expect("lock").add_file("/file", b"123456789");
        let file = handle(&fs, "/file");
        let mut digest = Crc32::new();
        assert_eq!(file.calculate_checksum(&mut digest).expect("file checksum"), "cbf43926");
        let missing = handle(&fs, "/missing");
        let error = missing.calculate_checksum(&mut Crc32::new()).err().expect("missing input");
        assert_eq!(io_kind(&error), Some(io::ErrorKind::NotFound));
    }

    #[test]
    fn mock_file__rename_and_copy_remote_direct__cover_resolver_errors() {
        let missing_fs = new_fs();
        let missing_error = handle(&missing_fs, "/missing")
            .rename_to(&handle(&missing_fs, "/dest"))
            .err()
            .expect("missing rename");
        assert_eq!(io_kind(&missing_error), Some(io::ErrorKind::NotFound));
        let fs = new_fs();
        fs.lock().expect("lock").add_file("/a", b"a");
        let dest = handle(&fs, "/b");
        handle(&fs, "/a").rename_to(&dest).expect("rename");
        assert_eq!(fs.lock().expect("lock").content("/b"), b"a");
        let copy_dest = handle(&fs, "/c");
        handle(&fs, "/b").copy_remotely_to(&copy_dest).expect("copy remote");
        assert_eq!(fs.lock().expect("lock").content("/c"), b"a");
        let child = handle(&fs, "/b").get_child("x").expect("child");
        assert_eq!(child.url().path(), "/b/x");

        let fs2 = new_fs();
        set_node(&fs2, "/b", |node| node.parent = None);
        fs2.lock().expect("lock").add_file("/b", b"b");
        let orphan = handle(&fs2, "/b");
        let parent = orphan.parent().expect("derived parent");
        assert_eq!(parent.url().path(), "/");
    }

    #[test]
    fn mock_file__default_trait_methods__use_mock_implementations() {
        let fs = new_fs();
        fs.lock().expect("lock").add_file("/f", b"x");
        let file = handle(&fs, "/f");
        assert!(file.as_any().is::<tests::MockFile>());
        assert!(file.proxied_file().is_none());
        assert!(!file.has_ancestor());
        assert_eq!(file.ancestor(), file);
        assert_eq!(file.top_ancestor(), file);
        assert!(file.has_ancestor_of::<tests::MockFile>());
        assert_eq!(file.canonical_path(), "http://host/f");
        assert_eq!(file.absolute_path(), "http://host/f");
        assert_eq!(file.name(), "f");
        let root_handle = mock_handle(&fs, parse_url("http://host/"));
        assert_eq!(root_handle.name(), "host");
        assert_eq!(file.base_name(), "f");
        assert_eq!(file.extension(), None);
        assert!(!file.is_hidden());
        assert!(file.can_read());
        assert!(!file.is_root());
        assert!(!file.is_browsable());
        assert!(!file.is_parent_of(&handle(&fs, "/g")));
        assert_eq!(file.compare_paths(&handle(&fs, "/g")), Ordering::Less);
        let mut source = Cursor::new(b"".to_vec());
        let _ = file.copy_stream(&mut source, false, None);
    }

    #[test]
    fn mock_file__custom_name_and_empty_metadata__are_exposed() {
        let fs = new_fs();
        fs.lock().expect("lock").add_file("/f", b"");
        set_node(&fs, "/f", |node| node.name_override = Some(".Hidden.TXT".to_owned()));
        let file = handle(&fs, "/f");
        assert_eq!(file.name(), ".Hidden.TXT");
        assert!(file.is_hidden());
        assert_eq!(file.extension(), Some("TXT"));
        assert_eq!(file.base_name(), ".Hidden");
        assert_eq!(file.name_without_extension(), ".Hidden");
        assert_eq!(file.size(), 0);
    }

    #[test]
    fn file_handle__trailing_separator_remove_short_backslash_path__does_not_panic() {
        let fs = new_fs();
        set_node(&fs, "/win", |node| node.separator = Some("\\".to_owned()));
        let win = handle(&fs, "/win");
        assert_eq!(win.remove_trailing_separator("\\"), "\\");
    }

    #[test]
    fn mock_file__permissions__read_and_change_bits() {
        let fs = new_fs();
        fs.lock().expect("lock").add_file("/f", b"x");
        set_node(&fs, "/f", |node| {
            node.permissions = 0o644;
            node.permissions_mask = 0o700;
            node.changeable_permissions = 0o700;
        });
        let file = handle(&fs, "/f");
        assert_eq!(file.permissions().int_value(), 0o644);
        assert_eq!(file.permissions().mask().int_value(), 0o700);
        assert!(file.permissions().bit_value(PermissionAccess::User, PermissionType::Read));
        assert!(file.permissions().bit_value(PermissionAccess::Group, PermissionType::Read));
        assert_eq!(file.permissions_string(), "-rw-");

        file.change_permission(PermissionAccess::User, PermissionType::Write, false)
            .expect("clear write");
        assert_eq!(file.permissions().int_value(), 0o444);
        file.change_permission(PermissionAccess::User, PermissionType::Execute, true)
            .expect("set execute");
        assert_eq!(file.permissions().int_value(), 0o544);
        let error = {
            set_node(&fs, "/f", |node| node.fail_change_permission = true);
            handle(&fs, "/f")
                .change_permission(PermissionAccess::User, PermissionType::Write, true)
                .err()
                .expect("failure")
        };
        assert_eq!(io_kind(&error), Some(io::ErrorKind::Other));
    }

    #[test]
    fn file_handle__change_permissions__respects_changeable_mask_and_errors() {
        let fs = new_fs();
        fs.lock().expect("lock").add_file("/f", b"x");
        set_node(&fs, "/f", |node| {
            node.permissions = 0o600;
            node.changeable_permissions = 0o700;
        });
        let file = handle(&fs, "/f");
        file.change_permissions(0o777).expect("change permissions");
        assert_eq!(handle(&fs, "/f").permissions().int_value(), 0o700);

        let target = SimpleFilePermissions::with_mask(0o755, 0o777);
        file.change_permissions_with(&target).expect("change with FilePermissions");
        assert_eq!(handle(&fs, "/f").permissions().int_value(), 0o700);

        set_node(&fs, "/f", |node| node.fail_change_permission = true);
        let error = handle(&fs, "/f").change_permissions(0o700).err().expect("failure");
        assert_eq!(io_kind(&error), Some(io::ErrorKind::Other));
    }

    #[test]
    fn file_handle__import_permissions__pads_with_file_or_directory_defaults() {
        let fs = new_fs();
        fs.lock().expect("lock").add_file("/source", b"x");
        set_node(&fs, "/source", |node| {
            node.permissions = 0o700;
            node.permissions_mask = 0o700;
            node.changeable_permissions = 0o777;
        });
        fs.lock().expect("lock").add_file("/file", b"x");
        set_node(&fs, "/file", |node| {
            node.permissions = 0;
            node.changeable_permissions = 0o777;
        });
        fs.lock().expect("lock").add_dir("/dir", &[]);
        set_node(&fs, "/dir", |node| {
            node.permissions = 0;
            node.changeable_permissions = 0o777;
        });
        let source = handle(&fs, "/source");
        let dest_file = handle(&fs, "/file");
        let dest_dir = handle(&fs, "/dir");
        dest_file.import_permissions(&source).expect("import file");
        assert_eq!(handle(&fs, "/file").permissions().int_value(), 0o744);
        dest_dir.import_permissions(&source).expect("import dir");
        assert_eq!(handle(&fs, "/dir").permissions().int_value(), 0o755);

        let custom_default = SimpleFilePermissions::with_mask(0o644, 0o700);
        dest_file.import_permissions_with(&source, &custom_default).expect("import custom");
        assert_eq!(handle(&fs, "/file").permissions().int_value(), 0o744);
    }

    #[test]
    fn simple_file_attributes__from_file__matches_mock_attributes() {
        let fs = new_fs();
        fs.lock().expect("lock").add_file("/probe/file.txt", &[0; 7]);
        set_node(&fs, "/probe/file.txt", |node| {
            node.date = 1_700_000_000_123;
            node.is_symlink = true;
            node.permissions = 0o750;
            node.permissions_mask = 0o770;
            node.owner = Some("owner-имя".to_owned());
            node.group = Some("group".to_owned());
        });
        let file = handle(&fs, "/probe/file.txt");
        let attributes = crate::SimpleFileAttributes::from_file(&file);
        assert_eq!(attributes.path().as_deref(), Some("http://host/probe/file.txt"));
        assert!(attributes.exists());
        assert_eq!(attributes.date(), 1_700_000_000_123);
        assert_eq!(attributes.size(), 7);
        assert!(!attributes.is_directory());
        assert_eq!(attributes.permissions(), Some(SimpleFilePermissions::with_mask(0o750, 0o770)));
        assert_eq!(attributes.owner().as_deref(), Some("owner-имя"));
        assert_eq!(attributes.group().as_deref(), Some("group"));
        assert!(attributes.is_symlink());
    }

    #[test]
    fn permissions_string__prefixes_and_masks__match_java_format() {
        let fs = new_fs();
        fs.lock().expect("lock").add_file("/f", b"x");
        set_node(&fs, "/f", |node| {
            node.permissions = 0o755;
            node.permissions_mask = 0o777;
        });
        assert_eq!(handle(&fs, "/f").permissions_string(), "-rwxr-xr-x");

        fs.lock().expect("lock").add_dir("/d", &[]);
        set_node(&fs, "/d", |node| {
            node.permissions = 0o700;
            node.permissions_mask = 0o700;
        });
        assert_eq!(handle(&fs, "/d").permissions_string(), "drwx");

        fs.lock().expect("lock").add_symlink_dir("/link", &[]);
        set_node(&fs, "/link", |node| {
            node.permissions = 0;
            node.permissions_mask = 0;
        });
        assert_eq!(handle(&fs, "/link").permissions_string(), "l---");
    }

    #[test]
    fn transfer_error__helper__builds_transfer_variant() {
        let error = transfer_error(FileTransferError::Unknown);
        assert_eq!(transfer_reason(&error), Some(FileTransferError::Unknown));
        let transfer = FileTransferException::new(FileTransferError::Unknown);
        let from = FileError::from(transfer);
        assert_eq!(transfer_reason(&from), Some(FileTransferError::Unknown));
        let unsupported = FileError::UnsupportedOperation(FileOperation::Delete);
        assert_eq!(transfer_reason(&unsupported), None);
        assert_eq!(io_kind(&unsupported), None);
        assert_eq!(
            io_kind(&FileError::Transfer(FileTransferException::new(FileTransferError::Unknown))),
            None
        );
    }
}
