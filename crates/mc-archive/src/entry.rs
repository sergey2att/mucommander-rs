//! Запись архива (`ArchiveEntry` Java-оригинала).
//!
//! Путь записи всегда относителен корня архива и использует `/` как
//! разделитель. Атрибуты (дата, размер, каталог, права, владелец, группа,
//! симлинк) повторяют `SimpleFileAttributes`; права по умолчанию —
//! `0644`/`0755` при отсутствии явных, как в Java. Равенство и хеш учитывают
//! только путь и не зависят от одного завершающего `/`.

use std::hash::{Hash, Hasher};

use mc_vfs::util::path_utils::{get_depth, path_equals};
use mc_vfs::{DEFAULT_DIRECTORY_PERMISSIONS, DEFAULT_FILE_PERMISSIONS, SimpleFilePermissions};

/// Запись архива (`ArchiveEntry` Java-оригинала).
#[derive(Debug, Clone, Default)]
pub struct ArchiveEntry {
    path: String,
    exists: bool,
    date: i64,
    size: i64,
    directory: bool,
    permissions: Option<SimpleFilePermissions>,
    owner: Option<String>,
    group: Option<String>,
    symlink: bool,
    link_target: Option<String>,
}

impl ArchiveEntry {
    /// Разделитель пути записей архива (`ArchiveEntry.SEPARATOR_CHAR`).
    pub const SEPARATOR_CHAR: char = '/';

    /// Создаёт запись с заданными путём, типом, датой, размером и признаком
    /// существования (`new ArchiveEntry(path, directory, date, size, exists)`).
    #[must_use]
    pub fn new(
        path: impl Into<String>,
        directory: bool,
        date: i64,
        size: i64,
        exists: bool,
    ) -> Self {
        Self { path: path.into(), directory, date, size, exists, ..Self::default() }
    }

    /// Путь записи (`getPath`).
    #[must_use]
    pub fn path(&self) -> &str {
        &self.path
    }

    /// Устанавливает путь (`setPath`).
    pub fn set_path(&mut self, path: impl Into<String>) {
        self.path = path.into();
    }

    /// Глубина записи по числу разделителей `/` (`getDepth`).
    #[must_use]
    pub fn depth(&self) -> i32 {
        Self::get_depth(&self.path)
    }

    /// Глубина пути (`ArchiveEntry.getDepth(String)`); верхний уровень — 1.
    #[must_use]
    pub fn get_depth(entry_path: &str) -> i32 {
        get_depth(entry_path, "/")
    }

    /// Имя записи без каталога и завершающего `/` (`getName`).
    #[must_use]
    pub fn name(&self) -> &str {
        let path = self.path.strip_suffix('/').unwrap_or(&self.path);
        path.rsplit_once('/').map_or(path, |(_, name)| name)
    }

    /// Существует ли запись в архиве (`exists`).
    #[must_use]
    pub const fn exists(&self) -> bool {
        self.exists
    }

    /// Устанавливает признак существования (`setExists`).
    pub const fn set_exists(&mut self, exists: bool) {
        self.exists = exists;
    }

    /// Дата записи в миллисекундах эпохи (`getDate`).
    #[must_use]
    pub const fn date(&self) -> i64 {
        self.date
    }

    /// Устанавливает дату записи (`setDate`).
    pub const fn set_date(&mut self, date: i64) {
        self.date = date;
    }

    /// Размер записи в байтах (`getSize`); `-1` — неизвестен.
    #[must_use]
    pub const fn size(&self) -> i64 {
        self.size
    }

    /// Устанавливает размер записи (`setSize`).
    pub const fn set_size(&mut self, size: i64) {
        self.size = size;
    }

    /// Является ли запись каталогом (`isDirectory`).
    #[must_use]
    pub const fn is_directory(&self) -> bool {
        self.directory
    }

    /// Устанавливает признак каталога (`setDirectory`).
    pub const fn set_directory(&mut self, directory: bool) {
        self.directory = directory;
    }

    /// Владелец записи (`getOwner`), если известен.
    #[must_use]
    pub fn owner(&self) -> Option<&str> {
        self.owner.as_deref()
    }

    /// Устанавливает владельца (`setOwner`).
    pub fn set_owner(&mut self, owner: Option<String>) {
        self.owner = owner;
    }

    /// Группа записи (`getGroup`), если известна.
    #[must_use]
    pub fn group(&self) -> Option<&str> {
        self.group.as_deref()
    }

    /// Устанавливает группу (`setGroup`).
    pub fn set_group(&mut self, group: Option<String>) {
        self.group = group;
    }

    /// Права записи (`getPermissions`): явные или `0755` для каталога / `0644`
    /// для файла (`FilePermissions.DEFAULT_*_PERMISSIONS`).
    #[must_use]
    pub fn permissions(&self) -> &SimpleFilePermissions {
        match &self.permissions {
            Some(permissions) => permissions,
            None if self.directory => &DEFAULT_DIRECTORY_PERMISSIONS,
            None => &DEFAULT_FILE_PERMISSIONS,
        }
    }

    /// Устанавливает явные права записи (`setPermissions`).
    pub const fn set_permissions(&mut self, permissions: SimpleFilePermissions) {
        self.permissions = Some(permissions);
    }

    /// Сбрасывает явные права, возвращая умолчание по типу записи.
    pub const fn clear_permissions(&mut self) {
        self.permissions = None;
    }

    /// Является ли запись символической ссылкой (`isSymlink`).
    #[must_use]
    pub const fn is_symlink(&self) -> bool {
        self.symlink
    }

    /// Устанавливает признак символической ссылки (`setSymlink`).
    pub const fn set_symlink(&mut self, symlink: bool) {
        self.symlink = symlink;
    }

    /// Цель символической ссылки (`getLinkTarget`), если задана.
    #[must_use]
    pub fn link_target(&self) -> Option<&str> {
        self.link_target.as_deref()
    }

    /// Устанавливает цель символической ссылки (`setLinkTarget`).
    pub fn set_link_target(&mut self, link_target: Option<String>) {
        self.link_target = link_target;
    }
}

impl PartialEq for ArchiveEntry {
    fn eq(&self, other: &Self) -> bool {
        path_equals(Some(&self.path), Some(&other.path), "/")
    }
}

impl Eq for ArchiveEntry {}

impl Hash for ArchiveEntry {
    fn hash<H: Hasher>(&self, state: &mut H) {
        // `PartialEq` не различает пути с одним завершающим `/`; снимаем все
        // завершающие `/`, чтобы равные пути давали одинаковый хеш.
        self.path.trim_end_matches('/').hash(state);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::hash_map::DefaultHasher;
    use std::hash::Hasher;

    fn hash_of(entry: &ArchiveEntry) -> u64 {
        let mut hasher = DefaultHasher::new();
        entry.hash(&mut hasher);
        hasher.finish()
    }

    #[test]
    fn new__sets_attributes_and_defaults() {
        let entry = ArchiveEntry::new("dir/file.txt", false, 42, 7, true);
        assert_eq!(entry.path(), "dir/file.txt");
        assert!(!entry.is_directory());
        assert_eq!(entry.date(), 42);
        assert_eq!(entry.size(), 7);
        assert!(entry.exists());
        assert!(!entry.is_symlink());
        assert_eq!(entry.owner(), None);
        assert_eq!(entry.group(), None);
        assert_eq!(entry.link_target(), None);
    }

    #[test]
    fn name__paths_with_trailing_slash_and_nested__match_java() {
        assert_eq!(ArchiveEntry::new("top.txt", false, 0, 0, true).name(), "top.txt");
        assert_eq!(ArchiveEntry::new("dir/", true, 0, 0, true).name(), "dir");
        assert_eq!(ArchiveEntry::new("dir/sub/file", false, 0, 0, true).name(), "file");
        assert_eq!(ArchiveEntry::new("", false, 0, 0, false).name(), "");
        assert_eq!(ArchiveEntry::new("/", false, 0, 0, false).name(), "");
    }

    #[test]
    fn depth__uses_slash_separator__matches_java() {
        assert_eq!(ArchiveEntry::new("top", false, 0, 0, true).depth(), 1);
        assert_eq!(ArchiveEntry::new("dir/file", false, 0, 0, true).depth(), 2);
        assert_eq!(ArchiveEntry::new("dir/", true, 0, 0, true).depth(), 1);
        assert_eq!(ArchiveEntry::get_depth("/a/b/"), 2);
    }

    #[test]
    fn permissions__explicit_and_defaults__match_java() {
        let mut file = ArchiveEntry::new("f", false, 0, 0, true);
        assert_eq!(file.permissions(), &DEFAULT_FILE_PERMISSIONS);
        let mut dir = ArchiveEntry::new("d/", true, 0, 0, true);
        assert_eq!(dir.permissions(), &DEFAULT_DIRECTORY_PERMISSIONS);
        let custom = SimpleFilePermissions::with_mask(0o600, 0o700);
        file.set_permissions(custom);
        assert_eq!(file.permissions(), &custom);
        file.clear_permissions();
        assert_eq!(file.permissions(), &DEFAULT_FILE_PERMISSIONS);
        dir.clear_permissions();
        assert_eq!(dir.permissions(), &DEFAULT_DIRECTORY_PERMISSIONS);
    }

    #[test]
    fn setters__all_fields__update() {
        let mut entry = ArchiveEntry::default();
        entry.set_path("p");
        entry.set_directory(true);
        entry.set_date(9);
        entry.set_size(10);
        entry.set_exists(true);
        entry.set_owner(Some("u".to_owned()));
        entry.set_group(Some("g".to_owned()));
        entry.set_symlink(true);
        entry.set_link_target(Some("target".to_owned()));
        assert_eq!(entry.path(), "p");
        assert!(entry.is_directory());
        assert_eq!(entry.date(), 9);
        assert_eq!(entry.size(), 10);
        assert!(entry.exists());
        assert_eq!(entry.owner(), Some("u"));
        assert_eq!(entry.group(), Some("g"));
        assert!(entry.is_symlink());
        assert_eq!(entry.link_target(), Some("target"));
        assert_eq!(ArchiveEntry::SEPARATOR_CHAR, '/');
    }

    #[test]
    fn equality_and_hash__trailing_slash_insensitive__match_java() {
        let plain = ArchiveEntry::new("dir", false, 1, 1, true);
        let slash = ArchiveEntry::new("dir/", true, 2, 2, true);
        assert_eq!(plain, slash);
        assert_eq!(hash_of(&plain), hash_of(&slash));
        let double = ArchiveEntry::new("dir//", true, 0, 0, true);
        assert_eq!(slash, double);
        assert_eq!(hash_of(&slash), hash_of(&double));
        assert_ne!(plain, ArchiveEntry::new("other", false, 0, 0, true));
        assert_eq!(hash_of(&plain), {
            let mut hasher = DefaultHasher::new();
            "dir".hash(&mut hasher);
            hasher.finish()
        });
    }
}
