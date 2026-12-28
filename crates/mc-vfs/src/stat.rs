//! Снимок атрибутов файла для листинга: [`FileStat`].
//!
//! В Java-оригинале каждый атрибут запрашивается отдельным геттером, и таблица
//! файлов платит системными вызовами за каждый из них. Здесь провайдер может
//! отдать атрибуты вместе со списком детей
//! ([`File::children_with_stat`](crate::file::File::children_with_stat)).

use crate::file::File;
use crate::permissions::{FilePermissions, SimpleFilePermissions, format_permissions};

/// Атрибуты файла на момент запроса; значения совпадают с одноимёнными
/// геттерами [`File`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileStat {
    /// Существует ли файл (`exists`; для битой ссылки — `false`).
    pub exists: bool,
    /// Является ли каталогом (`isDirectory`, ссылки разыменовываются).
    pub is_directory: bool,
    /// Является ли символической ссылкой (`isSymlink`).
    pub is_symlink: bool,
    /// Размер в байтах (`getSize`).
    pub size: i64,
    /// Дата модификации в миллисекундах эпохи (`getDate`).
    pub date: i64,
    /// Права и маска поддерживаемых битов (`getPermissions`).
    pub permissions: SimpleFilePermissions,
}

impl FileStat {
    /// Собирает снимок по отдельным геттерам файла.
    #[must_use]
    pub fn of<F: File + ?Sized>(file: &F) -> Self {
        let permissions: &dyn FilePermissions = file.permissions();
        Self {
            exists: file.exists(),
            is_directory: file.is_directory(),
            is_symlink: file.is_symlink(),
            size: file.size(),
            date: file.date(),
            permissions: SimpleFilePermissions::from_permissions(permissions),
        }
    }

    /// Строка прав (`getPermissionsString`), например `drwx`.
    #[must_use]
    pub fn permissions_string(&self) -> String {
        format_permissions(&self.permissions, self.is_directory, self.is_symlink)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::file_url::FileUrl;
    use crate::scheme::SchemeRegistry;
    use crate::test_support::CountingFile;

    #[test]
    fn of__file__matches_getters() {
        let registry = SchemeRegistry::with_builtin_handlers("");
        let url = FileUrl::parse("file:///stat", &registry).expect("url");
        let file = CountingFile::new(url, true);
        let stat = FileStat::of(&file);
        assert_eq!(stat.exists, file.exists());
        assert_eq!(stat.is_directory, file.is_directory());
        assert_eq!(stat.is_symlink, file.is_symlink());
        assert_eq!(stat.size, file.size());
        assert_eq!(stat.date, file.date());
        assert_eq!(stat.permissions, SimpleFilePermissions::from_permissions(file.permissions()));
    }

    #[test]
    fn permissions_string__directory_and_link__prefixes_type() {
        let mut stat = FileStat {
            exists: true,
            is_directory: true,
            is_symlink: false,
            size: 0,
            date: 0,
            permissions: SimpleFilePermissions::with_mask(0o500, 0o700),
        };
        assert_eq!(stat.permissions_string(), "dr-x");
        stat.is_symlink = true;
        assert_eq!(stat.permissions_string(), "lr-x");
    }
}
