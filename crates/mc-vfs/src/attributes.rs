//! Атрибуты файла: `FileAttributes`, `MutableFileAttributes`,
//! `SimpleFileAttributes` и `SyncedFileAttributes`.
//!
//! Атрибуты — снимок метаданных файла: путь, существование, дата, размер,
//! признак каталога, права, владелец, группа и признак символической ссылки.
//! [`SimpleFileAttributes`] хранит значения в полях, а
//! [`SyncedFileAttributes`] обновляет их по истечении `ttl` при обращении к
//! геттерам (типично для удалённых файловых систем).
//!
//! Отличия от Java-оригинала:
//!
//! - геттеры [`FileAttributes`] возвращают снимки значений (`String`,
//!   [`SimpleFilePermissions`]), а не ссылки на Java-объекты: так
//!   `SyncedFileAttributes` может обновлять поля под `&self` через мьютекс без
//!   `unsafe`;
//! - `SyncedFileAttributes` получает обновляющий callback в конструкторе
//!   вместо абстрактного метода `updateAttributes()`; callback вызывается под
//!   мьютексом и получает `&mut SimpleFileAttributes`, поэтому реентерабельный
//!   вызов геттеров из обновления невозможен (в Java его предотвращал флаг
//!   `isUpdating`);
//! - как и в Java, `is_symlink` у `SyncedFileAttributes` не запускает
//!   обновление (оригинал не переопределяет `isSymlink`); сеттеры
//!   `MutableFileAttributes` также не сбрасывают срок истечения — для этого
//!   нужно вызвать [`SyncedFileAttributes::update_expiration_date`].

use std::fmt;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::file::FileHandle;
use crate::permissions::SimpleFilePermissions;

/// Атрибуты файла (`FileAttributes` Java-оригинала).
pub trait FileAttributes {
    /// Путь файла (`getPath`), `None` по умолчанию.
    fn path(&self) -> Option<String>;

    /// Существует ли файл физически (`exists`).
    fn exists(&self) -> bool;

    /// Дата в миллисекундах эпохи (`getDate`), `0` по умолчанию.
    fn date(&self) -> i64;

    /// Размер в байтах (`getSize`).
    fn size(&self) -> i64;

    /// Является ли файл каталогом (`isDirectory`).
    fn is_directory(&self) -> bool;

    /// Права файла (`getPermissions`), `None` по умолчанию.
    fn permissions(&self) -> Option<SimpleFilePermissions>;

    /// Владелец файла (`getOwner`), `None` по умолчанию.
    fn owner(&self) -> Option<String>;

    /// Группа файла (`getGroup`), `None` по умолчанию.
    fn group(&self) -> Option<String>;

    /// Является ли файл символической ссылкой (`isSymlink`).
    fn is_symlink(&self) -> bool;
}

/// Изменяемые атрибуты файла (`MutableFileAttributes` Java-оригинала).
pub trait MutableFileAttributes: FileAttributes {
    /// Устанавливает путь (`setPath`).
    fn set_path(&mut self, path: Option<String>);

    /// Устанавливает признак существования (`setExists`).
    fn set_exists(&mut self, exists: bool);

    /// Устанавливает дату (`setDate`).
    fn set_date(&mut self, date: i64);

    /// Устанавливает размер (`setSize`).
    fn set_size(&mut self, size: i64);

    /// Устанавливает признак каталога (`setDirectory`).
    fn set_directory(&mut self, directory: bool);

    /// Устанавливает права (`setPermissions`).
    fn set_permissions(&mut self, permissions: Option<SimpleFilePermissions>);

    /// Устанавливает владельца (`setOwner`).
    fn set_owner(&mut self, owner: Option<String>);

    /// Устанавливает группу (`setGroup`).
    fn set_group(&mut self, group: Option<String>);
}

/// Простые атрибуты в полях (`SimpleFileAttributes` Java-оригинала).
///
/// Значения по умолчанию совпадают с Java: `path`/`permissions`/`owner`/
/// `group` — `None`, `exists`/`is_directory`/`is_symlink` — `false`,
/// `date`/`size` — `0`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SimpleFileAttributes {
    path: Option<String>,
    exists: bool,
    date: i64,
    size: i64,
    directory: bool,
    permissions: Option<SimpleFilePermissions>,
    owner: Option<String>,
    group: Option<String>,
    symlink: bool,
}

impl SimpleFileAttributes {
    /// Создаёт атрибуты из файла (`SimpleFileAttributes(AbstractFile)`):
    /// путь берётся из абсолютного пути файла, права — снимок значений и маски.
    #[must_use]
    pub fn from_file(file: &FileHandle) -> Self {
        Self {
            path: Some(file.absolute_path()),
            exists: file.exists(),
            date: file.date(),
            size: file.size(),
            directory: file.is_directory(),
            permissions: Some(SimpleFilePermissions::from_permissions(file.permissions())),
            owner: file.owner().map(str::to_owned),
            group: file.group().map(str::to_owned),
            symlink: file.is_symlink(),
        }
    }

    /// Устанавливает признак символической ссылки (`setSymlink`);
    /// в интерфейс `MutableFileAttributes` Java-оригинала этот сеттер не входит.
    pub const fn set_symlink(&mut self, symlink: bool) {
        self.symlink = symlink;
    }
}

impl FileAttributes for SimpleFileAttributes {
    fn path(&self) -> Option<String> {
        self.path.clone()
    }

    fn exists(&self) -> bool {
        self.exists
    }

    fn date(&self) -> i64 {
        self.date
    }

    fn size(&self) -> i64 {
        self.size
    }

    fn is_directory(&self) -> bool {
        self.directory
    }

    fn permissions(&self) -> Option<SimpleFilePermissions> {
        self.permissions
    }

    fn owner(&self) -> Option<String> {
        self.owner.clone()
    }

    fn group(&self) -> Option<String> {
        self.group.clone()
    }

    fn is_symlink(&self) -> bool {
        self.symlink
    }
}

impl MutableFileAttributes for SimpleFileAttributes {
    fn set_path(&mut self, path: Option<String>) {
        self.path = path;
    }

    fn set_exists(&mut self, exists: bool) {
        self.exists = exists;
    }

    fn set_date(&mut self, date: i64) {
        self.date = date;
    }

    fn set_size(&mut self, size: i64) {
        self.size = size;
    }

    fn set_directory(&mut self, directory: bool) {
        self.directory = directory;
    }

    fn set_permissions(&mut self, permissions: Option<SimpleFilePermissions>) {
        self.permissions = permissions;
    }

    fn set_owner(&mut self, owner: Option<String>) {
        self.owner = owner;
    }

    fn set_group(&mut self, group: Option<String>) {
        self.group = group;
    }
}

type UpdateCallback = Box<dyn FnMut(&mut SimpleFileAttributes) + Send>;

struct SyncedInner {
    ttl: i64,
    expiration_date: i64,
    attributes: SimpleFileAttributes,
    update_attributes: UpdateCallback,
}

impl SyncedInner {
    fn invoke_updater(&mut self) {
        let Self { attributes, update_attributes, .. } = self;
        update_attributes(attributes);
    }

    fn refresh(&mut self) {
        self.invoke_updater();
        self.expiration_date = expiration_after(self.ttl, now_millis());
    }

    const fn has_expired(&self, now: i64) -> bool {
        self.ttl >= 0 && now > self.expiration_date
    }
}

const fn expiration_after(ttl: i64, now: i64) -> i64 {
    if ttl < 0 { i64::MAX } else { now.saturating_add(ttl) }
}

fn now_millis() -> i64 {
    let duration = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    i64::try_from(duration.as_millis()).unwrap_or(i64::MAX)
}

/// Атрибуты с автоматическим обновлением по истечении `ttl`
/// (`SyncedFileAttributes` Java-оригинала).
///
/// Если `ttl < 0`, автоматическое обновление отключено и поведение совпадает с
/// [`SimpleFileAttributes`]. Иначе при обращении к геттеру (кроме
/// [`FileAttributes::is_symlink`], см. документацию модуля) просроченные
/// атрибуты обновляются, после чего срок истечения переносится на `now + ttl`.
pub struct SyncedFileAttributes {
    inner: Mutex<SyncedInner>,
}

impl fmt::Debug for SyncedFileAttributes {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let inner = self.lock_inner();
        f.debug_struct("SyncedFileAttributes")
            .field("ttl", &inner.ttl)
            .field("expiration_date", &inner.expiration_date)
            .field("attributes", &inner.attributes)
            .finish()
    }
}

impl SyncedFileAttributes {
    /// Создаёт синхронизируемые атрибуты (`SyncedFileAttributes(long, boolean)`).
    ///
    /// `update_attributes_now == true` принудительно вызывает обновление сразу
    /// после установки `ttl` (как Java `checkForExpiration(true)`); callback
    /// получает текущие атрибуты и должен записать в них свежие значения.
    pub fn new<F>(ttl: i64, update_attributes_now: bool, update_attributes: F) -> Self
    where
        F: FnMut(&mut SimpleFileAttributes) + Send + 'static,
    {
        let mut inner = SyncedInner {
            ttl,
            expiration_date: 0,
            attributes: SimpleFileAttributes::default(),
            update_attributes: Box::new(update_attributes),
        };
        inner.expiration_date = expiration_after(ttl, now_millis());
        let synced = Self { inner: Mutex::new(inner) };
        if update_attributes_now {
            synced.check_for_expiration(true);
        }
        synced
    }

    /// `ttl` в миллисекундах (`getTtl`); отрицательное значение отключает
    /// автоматическое обновление.
    #[must_use]
    pub fn ttl(&self) -> i64 {
        self.lock_inner().ttl
    }

    /// Устанавливает `ttl` и пересчитывает срок истечения (`setTtl`).
    pub fn set_ttl(&mut self, ttl: i64) {
        let mut inner = self.lock_inner();
        inner.ttl = ttl;
        inner.expiration_date = expiration_after(ttl, now_millis());
    }

    /// Срок истечения в миллисекундах эпохи (`getExpirationDate`).
    #[must_use]
    pub fn expiration_date(&self) -> i64 {
        self.lock_inner().expiration_date
    }

    /// Устанавливает срок истечения (`setExpirationDate`).
    pub fn set_expiration_date(&mut self, expiration_date: i64) {
        self.lock_inner().expiration_date = expiration_date;
    }

    /// Пересчитывает срок истечения как `now + ttl` или `i64::MAX` при
    /// `ttl < 0` (`updateExpirationDate`).
    pub fn update_expiration_date(&mut self) {
        let mut inner = self.lock_inner();
        inner.expiration_date = expiration_after(inner.ttl, now_millis());
    }

    /// Истёк ли срок атрибутов (`hasExpired`); `false` при `ttl < 0`.
    #[must_use]
    pub fn has_expired(&self) -> bool {
        self.lock_inner().has_expired(now_millis())
    }

    /// Немедленно вызывает обновляющий callback (`updateAttributes`).
    ///
    /// В отличие от ленивого обновления в геттерах, срок истечения при этом не
    /// меняется — для этого есть [`Self::update_expiration_date`], как в Java.
    pub fn update_attributes(&mut self) {
        self.lock_inner().invoke_updater();
    }

    /// Устанавливает признак символической ссылки (`setSymlink`).
    pub fn set_symlink(&mut self, symlink: bool) {
        self.lock_inner().attributes.set_symlink(symlink);
    }

    fn lock_inner(&self) -> std::sync::MutexGuard<'_, SyncedInner> {
        self.inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn check_for_expiration(&self, force: bool) {
        let mut inner = self.lock_inner();
        if force || inner.has_expired(now_millis()) {
            inner.refresh();
        }
    }

    fn check_and_read<T>(&self, read: impl FnOnce(&SimpleFileAttributes) -> T) -> T {
        self.check_for_expiration(false);
        let inner = self.lock_inner();
        read(&inner.attributes)
    }
}

impl FileAttributes for SyncedFileAttributes {
    fn path(&self) -> Option<String> {
        self.check_and_read(SimpleFileAttributes::path)
    }

    fn exists(&self) -> bool {
        self.check_and_read(SimpleFileAttributes::exists)
    }

    fn date(&self) -> i64 {
        self.check_and_read(SimpleFileAttributes::date)
    }

    fn size(&self) -> i64 {
        self.check_and_read(SimpleFileAttributes::size)
    }

    fn is_directory(&self) -> bool {
        self.check_and_read(SimpleFileAttributes::is_directory)
    }

    fn permissions(&self) -> Option<SimpleFilePermissions> {
        self.check_and_read(SimpleFileAttributes::permissions)
    }

    fn owner(&self) -> Option<String> {
        self.check_and_read(SimpleFileAttributes::owner)
    }

    fn group(&self) -> Option<String> {
        self.check_and_read(SimpleFileAttributes::group)
    }

    fn is_symlink(&self) -> bool {
        // Как в Java-оригинале: SyncedFileAttributes не переопределяет isSymlink().
        self.lock_inner().attributes.is_symlink()
    }
}

impl MutableFileAttributes for SyncedFileAttributes {
    fn set_path(&mut self, path: Option<String>) {
        self.lock_inner().attributes.set_path(path);
    }

    fn set_exists(&mut self, exists: bool) {
        self.lock_inner().attributes.set_exists(exists);
    }

    fn set_date(&mut self, date: i64) {
        self.lock_inner().attributes.set_date(date);
    }

    fn set_size(&mut self, size: i64) {
        self.lock_inner().attributes.set_size(size);
    }

    fn set_directory(&mut self, directory: bool) {
        self.lock_inner().attributes.set_directory(directory);
    }

    fn set_permissions(&mut self, permissions: Option<SimpleFilePermissions>) {
        self.lock_inner().attributes.set_permissions(permissions);
    }

    fn set_owner(&mut self, owner: Option<String>) {
        self.lock_inner().attributes.set_owner(owner);
    }

    fn set_group(&mut self, group: Option<String>) {
        self.lock_inner().attributes.set_group(group);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::file::DummyFile;
    use crate::file_url::FileUrl;
    use crate::scheme::SchemeRegistry;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    type Counters = (Arc<AtomicUsize>, Arc<Mutex<Option<String>>>);

    fn updater(
        count: &Arc<AtomicUsize>,
        seen: &Arc<Mutex<Option<String>>>,
    ) -> impl FnMut(&mut SimpleFileAttributes) + Send + 'static {
        let count = Arc::clone(count);
        let seen = Arc::clone(seen);
        move |attributes| {
            count.fetch_add(1, Ordering::SeqCst);
            *seen.lock().expect("seen lock") = attributes.path();
            attributes.set_path(Some("updated/path".to_owned()));
            attributes.set_exists(true);
            attributes.set_date(1_700_000_000_000);
            attributes.set_size(42);
            attributes.set_directory(true);
            attributes.set_permissions(Some(SimpleFilePermissions::with_mask(0o750, 0o770)));
            attributes.set_owner(Some("alice".to_owned()));
            attributes.set_group(Some("staff".to_owned()));
            attributes.set_symlink(true);
        }
    }

    fn counters() -> Counters {
        (Arc::new(AtomicUsize::new(0)), Arc::new(Mutex::new(None)))
    }

    fn assert_updated(attributes: &SyncedFileAttributes, count: &Arc<AtomicUsize>) {
        assert_eq!(count.load(Ordering::SeqCst), 1);
        assert_eq!(attributes.path().as_deref(), Some("updated/path"));
        assert!(attributes.exists());
        assert_eq!(attributes.date(), 1_700_000_000_000);
        assert_eq!(attributes.size(), 42);
        assert!(attributes.is_directory());
        assert_eq!(attributes.permissions(), Some(SimpleFilePermissions::with_mask(0o750, 0o770)));
        assert_eq!(attributes.owner().as_deref(), Some("alice"));
        assert_eq!(attributes.group().as_deref(), Some("staff"));
        assert!(attributes.is_symlink());
    }

    #[test]
    fn simple_file_attributes__default__match_java_defaults() {
        let attributes = SimpleFileAttributes::default();
        assert_eq!(attributes.path(), None);
        assert!(!attributes.exists());
        assert_eq!(attributes.date(), 0);
        assert_eq!(attributes.size(), 0);
        assert!(!attributes.is_directory());
        assert_eq!(attributes.permissions(), None);
        assert_eq!(attributes.owner(), None);
        assert_eq!(attributes.group(), None);
        assert!(!attributes.is_symlink());
    }

    #[test]
    fn simple_file_attributes__setters__roundtrip_values() {
        let mut attributes = SimpleFileAttributes::default();
        attributes.set_path(Some("/tmp/file".to_owned()));
        attributes.set_exists(true);
        attributes.set_date(123);
        attributes.set_size(456);
        attributes.set_directory(true);
        let permissions = SimpleFilePermissions::with_mask(0o644, 0o777);
        attributes.set_permissions(Some(permissions));
        attributes.set_owner(Some("bob".to_owned()));
        attributes.set_group(Some("users".to_owned()));
        attributes.set_symlink(true);
        assert_eq!(attributes.path().as_deref(), Some("/tmp/file"));
        assert!(attributes.exists());
        assert_eq!(attributes.date(), 123);
        assert_eq!(attributes.size(), 456);
        assert!(attributes.is_directory());
        assert_eq!(attributes.permissions(), Some(permissions));
        assert_eq!(attributes.owner().as_deref(), Some("bob"));
        assert_eq!(attributes.group().as_deref(), Some("users"));
        assert!(attributes.is_symlink());

        attributes.set_path(None);
        attributes.set_permissions(None);
        attributes.set_owner(None);
        attributes.set_group(None);
        attributes.set_symlink(false);
        assert_eq!(attributes.clone().path(), None);
        assert_eq!(attributes.path(), None);
        assert_eq!(attributes.permissions(), None);
        assert_eq!(attributes.owner(), None);
        assert_eq!(attributes.group(), None);
        assert!(!attributes.is_symlink());
        assert!(format!("{attributes:?}").contains("SimpleFileAttributes"));
    }

    #[test]
    fn simple_file_attributes__from_file__snapshots_dummy_defaults() {
        let registry = SchemeRegistry::with_builtin_handlers("");
        let url = FileUrl::parse("http://host/dir/file.txt", &registry).expect("parse url");
        let file = FileHandle::new(Arc::new(DummyFile::new(url)));
        let attributes = SimpleFileAttributes::from_file(&file);
        assert_eq!(attributes.path().as_deref(), Some("http://host/dir/file.txt"));
        assert!(!attributes.exists());
        assert_eq!(attributes.date(), 0);
        assert_eq!(attributes.size(), -1);
        assert!(!attributes.is_directory());
        assert_eq!(
            attributes.permissions(),
            Some(SimpleFilePermissions::from_permissions(&crate::EMPTY_FILE_PERMISSIONS))
        );
        assert_eq!(attributes.owner(), None);
        assert_eq!(attributes.group(), None);
        assert!(!attributes.is_symlink());
    }

    #[test]
    fn synced_file_attributes__update_now__fills_all_fields() {
        let (count, seen) = counters();
        let attributes = SyncedFileAttributes::new(10_000, true, updater(&count, &seen));
        assert_updated(&attributes, &count);
        assert_eq!(*seen.lock().expect("seen lock"), None);
        assert!(!attributes.has_expired());
        assert_eq!(attributes.ttl(), 10_000);
        assert!(attributes.expiration_date() > 0);
        assert!(format!("{attributes:?}").contains("SyncedFileAttributes"));
    }

    #[test]
    fn synced_file_attributes__fresh_attributes__do_not_update_on_getters() {
        let (count, seen) = counters();
        let attributes = SyncedFileAttributes::new(10_000, false, updater(&count, &seen));
        assert_eq!(count.load(Ordering::SeqCst), 0);
        assert_eq!(attributes.path(), None);
        assert!(!attributes.exists());
        assert_eq!(attributes.date(), 0);
        assert_eq!(attributes.size(), 0);
        assert!(!attributes.is_directory());
        assert_eq!(attributes.permissions(), None);
        assert_eq!(attributes.owner(), None);
        assert_eq!(attributes.group(), None);
        assert!(!attributes.is_symlink());
        assert_eq!(count.load(Ordering::SeqCst), 0);
        assert!(!attributes.has_expired());
    }

    #[test]
    fn synced_file_attributes__expired_getter__updates_and_resets_expiration() {
        let (count, seen) = counters();
        let mut attributes = SyncedFileAttributes::new(10_000, false, updater(&count, &seen));
        attributes.set_expiration_date(0);
        assert!(attributes.has_expired());
        assert!(!attributes.is_symlink());
        assert_eq!(count.load(Ordering::SeqCst), 0);

        assert_eq!(attributes.path().as_deref(), Some("updated/path"));
        assert_updated(&attributes, &count);
        assert_eq!(*seen.lock().expect("seen lock"), None);
        assert!(!attributes.has_expired());
    }

    #[test]
    fn synced_file_attributes__negative_ttl__disables_automatic_updates() {
        let (count, seen) = counters();
        let mut attributes = SyncedFileAttributes::new(-1, false, updater(&count, &seen));
        assert_eq!(attributes.ttl(), -1);
        assert_eq!(attributes.expiration_date(), i64::MAX);
        assert!(!attributes.has_expired());
        attributes.set_expiration_date(0);
        assert!(!attributes.has_expired());
        assert_eq!(attributes.path(), None);
        assert_eq!(count.load(Ordering::SeqCst), 0);

        attributes.set_ttl(10_000);
        assert_eq!(attributes.ttl(), 10_000);
        assert!(attributes.expiration_date() > 0);
        assert!(!attributes.has_expired());

        attributes.set_ttl(-1);
        assert_eq!(attributes.expiration_date(), i64::MAX);
        attributes.set_expiration_date(0);
        assert!(!attributes.has_expired());

        attributes.set_ttl(10_000);
        attributes.set_expiration_date(0);
        assert!(attributes.has_expired());
        assert_eq!(attributes.path().as_deref(), Some("updated/path"));
        assert_eq!(count.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn synced_file_attributes__mutable_setters__set_values_without_resetting_expiration() {
        let (count, seen) = counters();
        let mut attributes = SyncedFileAttributes::new(10_000, false, updater(&count, &seen));
        attributes.set_path(Some("manual".to_owned()));
        attributes.set_exists(true);
        attributes.set_date(7);
        attributes.set_size(9);
        attributes.set_directory(true);
        let manual_permissions = SimpleFilePermissions::with_mask(0o600, 0o700);
        attributes.set_permissions(Some(manual_permissions));
        attributes.set_owner(Some("manual-owner".to_owned()));
        attributes.set_group(Some("manual-group".to_owned()));
        attributes.set_symlink(true);
        assert_eq!(attributes.path().as_deref(), Some("manual"));
        assert!(attributes.exists());
        assert_eq!(attributes.date(), 7);
        assert_eq!(attributes.size(), 9);
        assert!(attributes.is_directory());
        assert_eq!(attributes.permissions(), Some(manual_permissions));
        assert_eq!(attributes.owner().as_deref(), Some("manual-owner"));
        assert_eq!(attributes.group().as_deref(), Some("manual-group"));
        assert!(attributes.is_symlink());
        assert_eq!(count.load(Ordering::SeqCst), 0);

        attributes.set_expiration_date(0);
        attributes.set_path(Some("manual-again".to_owned()));
        assert!(attributes.has_expired());
        assert_eq!(attributes.path().as_deref(), Some("updated/path"));
        assert_eq!(count.load(Ordering::SeqCst), 1);
        assert_eq!(*seen.lock().expect("seen lock"), Some("manual-again".to_owned()));
    }

    #[test]
    fn synced_file_attributes__manual_update_and_expiration__match_java() {
        let (count, seen) = counters();
        let mut attributes = SyncedFileAttributes::new(10_000, false, updater(&count, &seen));
        attributes.set_expiration_date(0);
        attributes.update_attributes();
        assert_eq!(count.load(Ordering::SeqCst), 1);
        assert_eq!(attributes.expiration_date(), 0);
        assert!(attributes.has_expired());
        assert_eq!(*seen.lock().expect("seen lock"), None);

        assert_eq!(attributes.path().as_deref(), Some("updated/path"));
        assert_eq!(count.load(Ordering::SeqCst), 2);
        assert_eq!(*seen.lock().expect("seen lock"), Some("updated/path".to_owned()));
        assert!(!attributes.has_expired());

        attributes.set_expiration_date(0);
        assert!(attributes.has_expired());
        attributes.update_expiration_date();
        assert!(attributes.expiration_date() > 0);
        assert!(!attributes.has_expired());
        assert_eq!(count.load(Ordering::SeqCst), 2);
    }
}
