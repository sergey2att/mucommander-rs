//! Форматы архиватора (`Archiver` Java-оригинала из
//! `mucommander-archiver`).
//!
//! Таблица форматов, их имена и расширения, признаки «много записей»,
//! комментария и пароля повторяют статические методы и константы
//! `com.mucommander.commons.file.archiver.Archiver`. В Rust целочисленные
//! константы заменены перечислением [`ArchiverFormat`]; `getFormats(false)`
//! соответствует [`ArchiverFormat::single_entry_formats`], `getFormats(true)` —
//! [`ArchiverFormat::many_entries_formats`].

use crate::error::ArchiveError;

/// Формат архиватора (Java `Archiver.*_FORMAT`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ArchiverFormat {
    /// Zip (`ZIP_FORMAT = 0`), много записей, комментарий и пароль.
    Zip,
    /// Gzip (`GZ_FORMAT = 1`), одна запись.
    Gzip,
    /// Bzip2 (`BZ2_FORMAT = 2`), одна запись.
    Bzip2,
    /// XZ (`XZ_FORMAT = 3`), одна запись.
    Xz,
    /// Tar (`TAR_FORMAT = 4`), много записей.
    Tar,
    /// Tar/Gzip (`TAR_GZ_FORMAT = 5`), много записей.
    TarGzip,
    /// Tar/Bzip2 (`TAR_BZ2_FORMAT = 6`), много записей.
    TarBzip2,
    /// Tar/XZ (`TAR_XZ_FORMAT = 7`), много записей.
    TarXz,
}

impl ArchiverFormat {
    /// Все форматы в порядке Java-констант (`getFormats(false)`).
    pub const ALL: [Self; 8] = [
        Self::Zip,
        Self::Gzip,
        Self::Bzip2,
        Self::Xz,
        Self::Tar,
        Self::TarGzip,
        Self::TarBzip2,
        Self::TarXz,
    ];

    /// Форматы с несколькими записями (`MANY_ENTRIES_FORMATS`).
    pub const MANY_ENTRIES: [Self; 5] =
        [Self::Zip, Self::Tar, Self::TarGzip, Self::TarBzip2, Self::TarXz];

    /// Идентификатор константы Java (`ZIP_FORMAT` = 0, …).
    #[must_use]
    pub const fn java_id(self) -> i32 {
        match self {
            Self::Zip => 0,
            Self::Gzip => 1,
            Self::Bzip2 => 2,
            Self::Xz => 3,
            Self::Tar => 4,
            Self::TarGzip => 5,
            Self::TarBzip2 => 6,
            Self::TarXz => 7,
        }
    }

    /// Формат по числовому идентификатору Java; `None` для неизвестного
    /// (в Java `getArchiver` возвращает `null`).
    #[must_use]
    pub const fn from_java_id(id: i32) -> Option<Self> {
        match id {
            0 => Some(Self::Zip),
            1 => Some(Self::Gzip),
            2 => Some(Self::Bzip2),
            3 => Some(Self::Xz),
            4 => Some(Self::Tar),
            5 => Some(Self::TarGzip),
            6 => Some(Self::TarBzip2),
            7 => Some(Self::TarXz),
            _ => None,
        }
    }

    /// Отображаемое имя формата (`Archiver.getFormatName`).
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Zip => "Zip",
            Self::Gzip => "Gzip",
            Self::Bzip2 => "Bzip2",
            Self::Xz => "XZ",
            Self::Tar => "Tar",
            Self::TarGzip => "Tar/Gzip",
            Self::TarBzip2 => "Tar/Bzip2",
            Self::TarXz => "Tar/XZ",
        }
    }

    /// Расширение по умолчанию (`Archiver.getFormatExtension`).
    #[must_use]
    pub const fn extension(self) -> &'static str {
        match self {
            Self::Zip => "zip",
            Self::Gzip => "gz",
            Self::Bzip2 => "bz2",
            Self::Xz => "xz",
            Self::Tar => "tar",
            Self::TarGzip => "tar.gz",
            Self::TarBzip2 => "tar.bz2",
            Self::TarXz => "tar.xz",
        }
    }

    /// Может ли формат хранить несколько записей
    /// (`Archiver.formatSupportsManyFiles`).
    #[must_use]
    pub const fn supports_many_entries(self) -> bool {
        matches!(self, Self::Zip | Self::Tar | Self::TarGzip | Self::TarBzip2 | Self::TarXz)
    }

    /// Поддерживает ли формат комментарий архива
    /// (`Archiver.formatSupportsComment`): только Zip.
    #[must_use]
    pub const fn supports_comment(self) -> bool {
        matches!(self, Self::Zip)
    }

    /// Поддерживает ли формат шифрование паролем
    /// (`Archiver.formatSupportsPassword`): только Zip.
    #[must_use]
    pub const fn supports_password(self) -> bool {
        matches!(self, Self::Zip)
    }

    /// Форматы с одной записью (`Archiver.getFormats(false)`); включает и
    /// форматы с несколькими записями, как в Java-оригинале.
    #[must_use]
    pub const fn single_entry_formats() -> &'static [Self] {
        &Self::ALL
    }

    /// Форматы с несколькими записями (`Archiver.getFormats(true)`).
    #[must_use]
    pub const fn many_entries_formats() -> &'static [Self] {
        &Self::MANY_ENTRIES
    }
}

/// Проверяет допустимость пароля для формата
/// (`Archiver.checkPasswordSupported`).
///
/// Пустой/отсутствующий пароль означает отсутствие шифрования и разрешён для
/// любого формата. Возвращает `true`, если нужно шифрование.
///
/// # Errors
///
/// [`ArchiveError::UnsupportedPassword`], если пароль задан для формата, не
/// поддерживающего шифрование.
pub fn check_password(
    format: ArchiverFormat,
    password: Option<&str>,
) -> Result<bool, ArchiveError> {
    let encrypt = password.is_some_and(|value| !value.is_empty());
    if encrypt && !format.supports_password() {
        return Err(ArchiveError::UnsupportedPassword(format));
    }
    Ok(encrypt)
}

/// Нормализует путь записи (`Archiver.normalizePath`): заменяет `\` на `/` и
/// добавляет завершающий `/` для каталога.
#[must_use]
pub fn normalize_entry_path(entry_path: &str, is_directory: bool) -> String {
    let mut normalized = entry_path.replace('\\', "/");
    if is_directory && !normalized.ends_with('/') {
        normalized.push('/');
    }
    normalized
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn archiver_format__java_id_and_from_java_id__roundtrip_all() {
        for (index, format) in ArchiverFormat::ALL.iter().copied().enumerate() {
            assert_eq!(format.java_id(), i32::try_from(index).expect("index"));
            assert_eq!(ArchiverFormat::from_java_id(format.java_id()), Some(format));
        }
        assert_eq!(ArchiverFormat::from_java_id(-1), None);
        assert_eq!(ArchiverFormat::from_java_id(8), None);
    }

    #[test]
    fn archiver_format__metadata__matches_java_tables() {
        let expected = [
            (ArchiverFormat::Zip, "Zip", "zip", true, true, true),
            (ArchiverFormat::Gzip, "Gzip", "gz", false, false, false),
            (ArchiverFormat::Bzip2, "Bzip2", "bz2", false, false, false),
            (ArchiverFormat::Xz, "XZ", "xz", false, false, false),
            (ArchiverFormat::Tar, "Tar", "tar", true, false, false),
            (ArchiverFormat::TarGzip, "Tar/Gzip", "tar.gz", true, false, false),
            (ArchiverFormat::TarBzip2, "Tar/Bzip2", "tar.bz2", true, false, false),
            (ArchiverFormat::TarXz, "Tar/XZ", "tar.xz", true, false, false),
        ];
        for (format, name, extension, many, comment, password) in expected {
            assert_eq!(format.name(), name);
            assert_eq!(format.extension(), extension);
            assert_eq!(format.supports_many_entries(), many);
            assert_eq!(format.supports_comment(), comment);
            assert_eq!(format.supports_password(), password);
        }
    }

    #[test]
    fn archiver_format__format_lists__match_java_arrays() {
        assert_eq!(ArchiverFormat::single_entry_formats(), &ArchiverFormat::ALL);
        assert_eq!(
            ArchiverFormat::many_entries_formats(),
            &[
                ArchiverFormat::Zip,
                ArchiverFormat::Tar,
                ArchiverFormat::TarGzip,
                ArchiverFormat::TarBzip2,
                ArchiverFormat::TarXz
            ]
        );
    }

    #[test]
    fn check_password__empty_or_none__allowed_for_every_format() {
        for format in ArchiverFormat::ALL {
            assert!(!check_password(format, None).expect("no password"));
            assert!(!check_password(format, Some("")).expect("empty password"));
        }
    }

    #[test]
    fn check_password__zip__returns_encrypt_flag() {
        assert!(check_password(ArchiverFormat::Zip, Some("secret")).expect("zip password"));
    }

    #[test]
    fn check_password__non_zip__unsupported_password() {
        for format in ArchiverFormat::ALL {
            if format == ArchiverFormat::Zip {
                continue;
            }
            let error = check_password(format, Some("secret")).expect_err("must fail");
            assert!(matches!(error, ArchiveError::UnsupportedPassword(found) if found == format));
        }
    }

    #[test]
    fn normalize_entry_path__backslashes_and_directory_slash__matches_java() {
        assert_eq!(normalize_entry_path("a\\b\\c.txt", false), "a/b/c.txt");
        assert_eq!(normalize_entry_path("dir", true), "dir/");
        assert_eq!(normalize_entry_path("dir/", true), "dir/");
        assert_eq!(normalize_entry_path("dir\\", true), "dir/");
        assert_eq!(normalize_entry_path("plain.txt", false), "plain.txt");
    }
}
