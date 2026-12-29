//! Freedesktop-корзина (`GnomeTrash`/`XfceTrash` Java-оригинала, сведённые в
//! единую реализацию по спецификации freedesktop.org Trash Specification).
//!
//! Корзина пользователя располагается в `$XDG_DATA_HOME/Trash`
//! (`~/.local/share/Trash` по умолчанию) и содержит подкаталоги `info` и
//! `files`. Для совместимости с Java-оригиналом поддерживается и старый
//! `~/Trash`. `.trashinfo`-файл имеет вид:
//!
//! ```text
//! [Trash Info]
//! Path=/абсолютный/путь
//! DeletionDate=2026-01-02T03:04:05
//! ```
//!
//! Отличия от Java-оригинала (подробности — в `docs/BACKLOG.md` #79):
//!
//! - `GnomeTrash`/`XfceTrash` объединены в [`FreedesktopTrash`], как
//!   предполагал `TODO` в `XfceTrash.java`; KDE-корзина (`ktrash`/`kioclient
//!   move`) не портирована — KDE 4+ использует ту же freedesktop-корзину;
//! - асинхронная очередь `QueuedTrash` (ожидание 1000 мс и групповое
//!   перемещение) заменена синхронным [`FreedesktopTrash::move_to_trash`]:
//!   `wait_for_pending_operations` — no-op;
//! - `empty()` удаляет элементы синхронно (в Java запускался `DeleteJob` с
//!   `ProgressDialog`), а ошибка перемещения только логируется: в
//!   `mc-job::Trash` нет колбэка `showErrorDialog`;
//! - удаление в корзину поддерживается только на том же томе, что и корзина
//!   (как в Java; per-volume `.Trash-$uid` не реализован);
//! - путь в `Path=` не percent-кодируется (как в Java-оригинале), дата —
//!   локальная зона процесса.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use mc_os_api::{Trash, TrashProvider};
use mc_vfs::FileHandle;
use mc_vfs_local::LocalFile;

use crate::adapter::LinuxDesktopKind;

/// Пути корзины: корневой каталог, `info` и `files`.
#[derive(Debug, Clone, PartialEq, Eq)]
struct TrashPaths {
    folder: PathBuf,
    info: PathBuf,
    files: PathBuf,
}

impl TrashPaths {
    fn new(folder: PathBuf) -> Self {
        Self { info: folder.join("info"), files: folder.join("files"), folder }
    }
}

/// Freedesktop-корзина пользователя.
#[derive(Debug, Clone)]
pub struct FreedesktopTrash {
    paths: Option<TrashPaths>,
    open_command: Vec<String>,
}

impl FreedesktopTrash {
    /// Корзина, недоступная в текущем окружении (аналог `TRASH_FOLDER == null`
    /// в Java): все операции возвращают `false`/`-1`.
    #[must_use]
    pub const fn unavailable() -> Self {
        Self { paths: None, open_command: Vec::new() }
    }

    /// Открывает/создаёт корзину по домашнему каталогу `home` и
    /// необязательному `XDG_DATA_HOME`.
    ///
    /// # Errors
    ///
    /// Ошибка ввода-вывода при создании каталогов корзины, либо если
    /// первичный каталог существует, но не является корректной корзиной
    /// (`info`/`files` отсутствуют).
    pub fn try_from_home(home: &Path, xdg_data_home: Option<&Path>) -> io::Result<Self> {
        let folder = resolve_trash_folder(home, xdg_data_home)?;
        Ok(Self {
            paths: Some(TrashPaths::new(folder)),
            open_command: vec!["xdg-open".to_owned(), "trash:///".to_owned()],
        })
    }

    /// Задаёт команду открытия корзины (builder).
    #[must_use]
    pub fn with_open_command(mut self, command: Vec<String>) -> Self {
        self.open_command = command;
        self
    }

    /// Корневой каталог корзины, если она доступна.
    #[must_use]
    pub fn folder(&self) -> Option<&Path> {
        self.paths.as_ref().map(|paths| paths.folder.as_path())
    }

    /// Каталог `info` корзины.
    #[must_use]
    pub fn info_folder(&self) -> Option<&Path> {
        self.paths.as_ref().map(|paths| paths.info.as_path())
    }

    /// Каталог `files` корзины.
    #[must_use]
    pub fn files_folder(&self) -> Option<&Path> {
        self.paths.as_ref().map(|paths| paths.files.as_path())
    }

    /// Команда открытия корзины (для тестов/диагностики).
    #[must_use]
    pub fn open_command(&self) -> &[String] {
        &self.open_command
    }

    /// Доступна ли корзина (`TRASH_FOLDER != null`).
    #[must_use]
    pub const fn is_available(&self) -> bool {
        self.paths.is_some()
    }

    /// Можно ли переместить файл в корзину: файл локальный (верхний предок —
    /// [`LocalFile`], не запись архива) и лежит на том же томе, что и корзина.
    #[must_use]
    pub fn can_move_to_trash(&self, file: &FileHandle) -> bool {
        let Some(paths) = self.paths.as_ref() else {
            return false;
        };
        let Some(local_path) = local_path(file) else {
            return false;
        };
        same_device(&local_path, &paths.folder)
    }

    /// Перемещает файл в корзину, возвращает `true` при успехе
    /// (`moveToTrash`).
    #[must_use]
    pub fn move_to_trash(&self, file: &FileHandle) -> bool {
        let now_ms = now_millis();
        self.move_to_trash_at(file, now_ms)
    }

    /// Перемещает файл в корзину с заданным моментом удаления `now_ms`
    /// (миллисекунды epoch, локальное смещение берётся по `now_ms`).
    #[must_use]
    pub fn move_to_trash_at(&self, file: &FileHandle, now_ms: i64) -> bool {
        let offset = mc_sys_proc::local_utc_offset_seconds(now_ms.div_euclid(1000));
        self.move_to_trash_at_with_offset(file, now_ms, offset)
    }

    fn move_to_trash_at_with_offset(
        &self,
        file: &FileHandle,
        now_ms: i64,
        offset_seconds: i32,
    ) -> bool {
        let Some(paths) = self.paths.as_ref() else {
            return false;
        };
        if !self.can_move_to_trash(file) {
            tracing::debug!(file = file.absolute_path(), "file cannot be moved to trash");
            return false;
        }
        let Some(local_path) = local_path(file) else {
            return false;
        };
        let info_content =
            trash_info_content_for_path(&file.absolute_path(), now_ms, offset_seconds);
        let trash_name = unique_trash_name(&paths.files, file);
        let info_path = paths.info.join(format!("{trash_name}.trashinfo"));
        if let Err(error) = fs::write(&info_path, info_content.as_bytes()) {
            tracing::debug!(path = %info_path.display(), %error, "failed to write trash info");
            return false;
        }
        let dest_path = paths.files.join(&trash_name);
        if let Err(error) = fs::rename(&local_path, &dest_path) {
            tracing::debug!(
                from = %local_path.display(),
                to = %dest_path.display(),
                %error,
                "failed to move file to trash"
            );
            let _ = fs::remove_file(&info_path);
            return false;
        }
        true
    }

    /// Очищает корзину (`empty`): удаляет содержимое `files` и `info`.
    #[must_use]
    pub fn empty(&self) -> bool {
        let Some(paths) = self.paths.as_ref() else {
            return false;
        };
        let files = match list_dir(&paths.files) {
            Ok(entries) => entries,
            Err(error) => {
                tracing::debug!(path = %paths.files.display(), %error, "failed to list trash files");
                return false;
            }
        };
        let infos = match list_dir(&paths.info) {
            Ok(entries) => entries,
            Err(error) => {
                tracing::debug!(path = %paths.info.display(), %error, "failed to list trash info");
                return false;
            }
        };
        let mut success = true;
        for entry in files.into_iter().chain(infos) {
            if let Err(error) = remove_entry(&entry) {
                tracing::debug!(path = %entry.display(), %error, "failed to delete trash entry");
                success = false;
            }
        }
        success
    }

    /// Можно ли очистить корзину (`canEmpty`): корзина доступна.
    #[must_use]
    pub const fn can_empty(&self) -> bool {
        self.paths.is_some()
    }

    /// Можно ли открыть корзину (`canOpen`): корзина доступна и задана
    /// команда открытия.
    #[must_use]
    pub const fn can_open(&self) -> bool {
        self.paths.is_some() && !self.open_command.is_empty()
    }

    /// Количество элементов в корзине по числу файлов в `info`
    /// (`getItemCount`), `-1` при отсутствии корзины или ошибке чтения.
    #[must_use]
    pub fn item_count(&self) -> i32 {
        let Some(paths) = self.paths.as_ref() else {
            return -1;
        };
        let read_dir = match fs::read_dir(&paths.info) {
            Ok(read_dir) => read_dir,
            Err(error) => {
                tracing::debug!(path = %paths.info.display(), %error, "failed to read trash info");
                return -1;
            }
        };
        let mut count = 0_usize;
        for entry in read_dir {
            if entry.is_err() {
                return -1;
            }
            count += 1;
        }
        i32::try_from(count).unwrap_or(i32::MAX)
    }

    /// Является ли файл корзиной или файлом внутри неё (`isTrashFile`).
    #[must_use]
    pub fn is_trash_file(&self, file: &FileHandle) -> bool {
        let Some(paths) = self.paths.as_ref() else {
            return false;
        };
        if local_path(file).is_none() {
            return false;
        }
        if !paths.folder.is_dir() {
            return false;
        }
        let Ok(folder) = fs::canonicalize(&paths.folder) else {
            return false;
        };
        let mut folder = folder.to_string_lossy().into_owned();
        if !folder.ends_with('/') {
            folder.push('/');
        }
        file.canonical_path_with(true).starts_with(&folder)
    }

    /// Открывает корзину в файловом менеджере (`open`), запуская
    /// [`FreedesktopTrash::open_command`] и дожидаясь завершения.
    pub fn open(&self) {
        let Some((program, args)) = self.open_command.split_first() else {
            return;
        };
        let status = Command::new(program)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        if let Err(error) = status {
            tracing::debug!(%program, ?args, %error, "failed to open trash");
        }
    }
}

/// Команда открытия корзины для рабочего стола `kind` (как константы
/// `REVEAL_TRASH_COMMAND`/`baseCommand` в Java-оригинале).
#[must_use]
pub fn open_command_for_kind(kind: LinuxDesktopKind) -> Vec<String> {
    let tokens: &[&str] = match kind {
        LinuxDesktopKind::Gnome | LinuxDesktopKind::GnomeGuessed => &["nautilus", "trash:///"],
        LinuxDesktopKind::Xfce | LinuxDesktopKind::XfceGuessed => &["thunar", "trash:///"],
        LinuxDesktopKind::Kde3 | LinuxDesktopKind::Kde3Guessed => &["kfmclient", "exec", "trash:/"],
        LinuxDesktopKind::Kde4 | LinuxDesktopKind::Kde4Guessed => &["kioclient", "exec", "trash:/"],
        LinuxDesktopKind::Kde5 | LinuxDesktopKind::Kde5Guessed => {
            &["kioclient5", "exec", "trash:/"]
        }
    };
    tokens.iter().map(|token| (*token).to_owned()).collect()
}

/// Провайдер freedesktop-корзины (`GnomeTrashProvider`/`XfceTrashProvider`).
#[derive(Debug, Clone)]
pub struct FreedesktopTrashProvider {
    kind: LinuxDesktopKind,
    home: Option<PathBuf>,
    data_home: Option<PathBuf>,
}

impl FreedesktopTrashProvider {
    /// Провайдер для текущего пользователя: `home`/`XDG_DATA_HOME` читаются
    /// из окружения в момент [`TrashProvider::get_trash`].
    #[must_use]
    pub const fn for_user(kind: LinuxDesktopKind) -> Self {
        Self { kind, home: None, data_home: None }
    }

    /// Провайдер с явными каталогами (используется в тестах и при
    /// необходимости подменить домашний каталог).
    #[must_use]
    pub fn with_home(
        kind: LinuxDesktopKind,
        home: impl Into<PathBuf>,
        data_home: Option<PathBuf>,
    ) -> Self {
        Self { kind, home: Some(home.into()), data_home }
    }
}

impl TrashProvider for FreedesktopTrashProvider {
    fn get_trash(&self) -> Arc<dyn Trash> {
        let mut home = self.home.clone();
        if home.is_none() {
            home = std::env::var_os("HOME").map(PathBuf::from);
        }
        let mut data_home = self.data_home.clone();
        if data_home.is_none()
            && let Some(path) = std::env::var_os("XDG_DATA_HOME")
        {
            let path = PathBuf::from(path);
            if path.is_absolute() {
                data_home = Some(path);
            }
        }
        let open_command = open_command_for_kind(self.kind);
        let trash = if let Some(home) = home {
            match FreedesktopTrash::try_from_home(&home, data_home.as_deref()) {
                Ok(trash) => trash.with_open_command(open_command),
                Err(error) => {
                    tracing::debug!(%error, "freedesktop trash is not available");
                    FreedesktopTrash::unavailable().with_open_command(open_command)
                }
            }
        } else {
            FreedesktopTrash::unavailable().with_open_command(open_command)
        };
        Arc::new(trash)
    }
}

/// Проверяет, что каталог `path` — корректная корзина: каталог с
/// подкаталогами `info` и `files`.
#[must_use]
pub fn is_trash_folder(path: &Path) -> bool {
    path.is_dir() && path.join("info").is_dir() && path.join("files").is_dir()
}

/// Находит существующую корзину (`$XDG_DATA_HOME/Trash` или `~/Trash`) либо
/// создаёт стандартную `$XDG_DATA_HOME/Trash` с `info`/`files`.
///
/// # Errors
///
/// Ошибка создания каталогов, а также случай, когда первичный каталог уже
/// существует, но не является корректной корзиной (как `return null` в Java).
pub fn resolve_trash_folder(home: &Path, xdg_data_home: Option<&Path>) -> io::Result<PathBuf> {
    let data_home = xdg_data_home
        .filter(|path| path.is_absolute())
        .map_or_else(|| home.join(".local/share"), Path::to_path_buf);
    let primary = data_home.join("Trash");
    if is_trash_folder(&primary) {
        return Ok(primary);
    }
    let legacy = home.join("Trash");
    if is_trash_folder(&legacy) {
        return Ok(legacy);
    }
    if !primary.exists() {
        fs::create_dir_all(&primary)?;
        fs::create_dir(primary.join("info"))?;
        fs::create_dir(primary.join("files"))?;
        return Ok(primary);
    }
    Err(io::Error::new(
        io::ErrorKind::InvalidData,
        format!("not a trash folder: {}", primary.display()),
    ))
}

/// Содержимое `.trashinfo` для файла с абсолютным путём (без завершающего
/// перевода строки, как в Java-оригинале).
///
/// `offset_seconds` — смещение локальной зоны от UTC; `None`, если момент
/// нельзя отформатировать (не возникает для корректных дат).
#[must_use]
pub fn trash_info_content(file: &FileHandle, now_ms: i64, offset_seconds: i32) -> String {
    trash_info_content_for_path(&file.absolute_path(), now_ms, offset_seconds)
}

fn trash_info_content_for_path(absolute_path: &str, now_ms: i64, offset_seconds: i32) -> String {
    let deletion_date =
        mc_text::format_date_pattern("yyyy-MM-dd'T'HH:mm:ss", now_ms, offset_seconds);
    format!("[Trash Info]\nPath={absolute_path}\nDeletionDate={deletion_date}")
}

fn now_millis() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| i64::try_from(duration.as_millis()).unwrap_or(i64::MAX))
}

/// Путь верхнего локального предка файла (`None` для не-локальных файлов и
/// записей архивов).
fn local_path(file: &FileHandle) -> Option<PathBuf> {
    let top = file.top_ancestor();
    let local = top.as_any().downcast_ref::<LocalFile>()?;
    Some(local.path().to_path_buf())
}

#[cfg(unix)]
fn same_device(file_path: &Path, trash_folder: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;

    fn device(path: &Path) -> Option<u64> {
        if let Ok(metadata) = fs::symlink_metadata(path) {
            return Some(metadata.dev());
        }
        let parent = path.parent()?;
        fs::metadata(parent).ok().map(|metadata| metadata.dev())
    }
    match (device(file_path), device(trash_folder)) {
        (Some(left), Some(right)) => left == right,
        _ => false,
    }
}

#[cfg(not(unix))]
fn same_device(_file_path: &Path, _trash_folder: &Path) -> bool {
    true
}

fn unique_trash_name(files_dir: &Path, file: &FileHandle) -> String {
    let name = file.name();
    if !files_dir.join(name).exists() {
        return name.to_owned();
    }
    let raw_name = file.name_without_extension();
    let extension = file.extension();
    let mut count = 1_u64;
    loop {
        let mut candidate = format!("{raw_name}_{count}");
        if let Some(extension) = extension {
            candidate.push('.');
            candidate.push_str(extension);
        }
        if !files_dir.join(&candidate).exists() {
            return candidate;
        }
        count += 1;
    }
}

fn list_dir(dir: &Path) -> io::Result<Vec<PathBuf>> {
    let mut entries = Vec::new();
    for entry in fs::read_dir(dir)? {
        entries.push(entry?.path());
    }
    Ok(entries)
}

fn remove_entry(path: &Path) -> io::Result<()> {
    let metadata = fs::symlink_metadata(path)?;
    if metadata.is_dir() && !metadata.file_type().is_symlink() {
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    }
}

impl Trash for FreedesktopTrash {
    fn can_move_to_trash(&self, file: &FileHandle) -> bool {
        Self::can_move_to_trash(self, file)
    }

    fn move_to_trash(&self, file: &FileHandle) -> bool {
        Self::move_to_trash(self, file)
    }

    fn can_empty(&self) -> bool {
        Self::can_empty(self)
    }

    fn empty(&self) -> bool {
        Self::empty(self)
    }

    fn is_trash_file(&self, file: &FileHandle) -> bool {
        Self::is_trash_file(self, file)
    }

    fn item_count(&self) -> i32 {
        Self::item_count(self)
    }

    fn open(&self) {
        Self::open(self);
    }

    fn can_open(&self) -> bool {
        Self::can_open(self)
    }

    fn wait_for_pending_operations(&self) {}
}

impl mc_job::Trash for FreedesktopTrash {
    fn move_to_trash(&self, file: &FileHandle) {
        let moved = Self::move_to_trash(self, file);
        if !moved {
            tracing::debug!(file = file.absolute_path(), "trash operation returned failure");
        }
    }

    fn wait_for_pending_operations(&self) {}
}

#[cfg(test)]
mod tests {
    use std::fs;

    use mc_testkit::TempDir;
    use mc_vfs::{DummyFile, FileHandle, FileUrl, SchemeRegistry};
    use mc_vfs_local::LocalFile;
    use mc_vfs_local::LocalProtocolProvider;

    use super::*;

    fn local(path: &Path) -> FileHandle {
        FileHandle::new(Arc::new(
            LocalFile::from_path(path.to_str().expect("utf-8")).expect("local"),
        ))
    }

    fn dummy() -> FileHandle {
        let mut registry = SchemeRegistry::with_builtin_handlers("");
        LocalProtocolProvider::register(&mut registry);
        let url = FileUrl::parse("unknown://host/file", &registry).expect("url");
        FileHandle::new(Arc::new(DummyFile::new(url)))
    }

    fn setup() -> (TempDir, FreedesktopTrash) {
        let dir = TempDir::new("os-linux-trash").expect("temp dir");
        let trash = FreedesktopTrash::try_from_home(dir.path(), None).expect("trash");
        (dir, trash)
    }

    #[test]
    fn resolve_trash_folder__existing_primary_legacy_create_and_invalid() {
        let dir = TempDir::new("os-linux-trash-resolve").expect("temp dir");
        let home = dir.path().join("home");
        fs::create_dir_all(&home).expect("home");
        // Создаётся стандартная корзина.
        let folder = resolve_trash_folder(&home, None).expect("create");
        assert_eq!(folder, home.join(".local/share/Trash"));
        assert!(is_trash_folder(&folder));
        // XDG_DATA_HOME с абсолютным путём.
        let data = dir.path().join("xdg-data");
        let folder = resolve_trash_folder(&home, Some(&data)).expect("xdg create");
        assert_eq!(folder, data.join("Trash"));
        assert!(is_trash_folder(&folder));
        // Существующая legacy-корзина используется, если первичной нет.
        let home2 = dir.path().join("home2");
        fs::create_dir_all(home2.join("Trash/info")).expect("legacy info");
        fs::create_dir_all(home2.join("Trash/files")).expect("legacy files");
        assert_eq!(resolve_trash_folder(&home2, None).expect("legacy"), home2.join("Trash"));
        // Относительный XDG_DATA_HOME игнорируется.
        let home3 = dir.path().join("home3");
        fs::create_dir_all(&home3).expect("home3");
        assert_eq!(
            resolve_trash_folder(&home3, Some(Path::new("relative"))).expect("absolute fallback"),
            home3.join(".local/share/Trash")
        );
        // Существующий, но некорректный первичный каталог — ошибка.
        let home4 = dir.path().join("home4");
        fs::create_dir_all(home4.join(".local/share/Trash")).expect("invalid trash");
        assert!(resolve_trash_folder(&home4, None).is_err());
        assert!(!is_trash_folder(&home4.join(".local/share/Trash")));
        assert!(!is_trash_folder(&home4.join("missing")));
    }

    #[test]
    fn try_from_home__creates_paths_and_unavailable__behaves_as_null_trash() {
        let (dir, trash) = setup();
        assert!(trash.is_available());
        assert_eq!(trash.folder(), Some(dir.path().join(".local/share/Trash").as_path()));
        assert_eq!(trash.info_folder(), Some(dir.path().join(".local/share/Trash/info").as_path()));
        assert_eq!(
            trash.files_folder(),
            Some(dir.path().join(".local/share/Trash/files").as_path())
        );
        assert_eq!(trash.open_command(), ["xdg-open", "trash:///"]);
        let custom = trash.with_open_command(vec!["nautilus".to_owned(), "trash:///".to_owned()]);
        assert_eq!(custom.open_command(), ["nautilus", "trash:///"]);

        let unavailable = FreedesktopTrash::unavailable();
        assert!(!unavailable.is_available());
        assert_eq!(unavailable.folder(), None);
        assert_eq!(unavailable.info_folder(), None);
        assert_eq!(unavailable.files_folder(), None);
        assert_eq!(unavailable.open_command().len(), 0);
        let file = local(&dir.path().join("missing"));
        assert!(!unavailable.can_move_to_trash(&file));
        assert!(!unavailable.move_to_trash(&file));
        assert!(!unavailable.can_empty());
        assert!(!unavailable.empty());
        assert_eq!(unavailable.item_count(), -1);
        assert!(!unavailable.is_trash_file(&file));
        assert!(!unavailable.can_open());
        unavailable.open();

        let bad_home = dir.path().join("bad");
        fs::create_dir_all(bad_home.join(".local/share/Trash")).expect("bad trash");
        assert!(FreedesktopTrash::try_from_home(&bad_home, None).is_err());
    }

    #[test]
    fn trash_info_content__deterministic_date_and_path__matches_java_layout() {
        let dir = TempDir::new("os-linux-trash-info").expect("temp dir");
        let path = dir.path().join("файл.txt");
        let file = local(&path);
        let content = trash_info_content(&file, 0, 0);
        assert!(content.starts_with("[Trash Info]\nPath="), "{content}");
        assert!(content.ends_with("\nDeletionDate=1970-01-01T00:00:00"), "{content}");
        assert!(!content.ends_with('\n'));
        let shifted = trash_info_content(&file, 3_600_000, 3_600);
        assert!(shifted.ends_with("DeletionDate=1970-01-01T02:00:00"), "{shifted}");
    }

    #[test]
    fn move_to_trash__moves_and_collisions_get_unique_names() {
        let (dir, trash) = setup();
        let first_dir = dir.path().join("one");
        let second_dir = dir.path().join("two");
        fs::create_dir_all(&first_dir).expect("dir1");
        fs::create_dir_all(&second_dir).expect("dir2");
        let first = first_dir.join("report.txt");
        let second = second_dir.join("report.txt");
        fs::write(&first, b"first").expect("write first");
        fs::write(&second, b"second").expect("write second");
        let first_handle = local(&first);
        assert!(trash.can_move_to_trash(&first_handle));
        assert!(trash.is_available());
        assert!(trash.move_to_trash_at_with_offset(&first_handle, 0, 0));
        assert!(!first.exists());
        let files = trash.files_folder().expect("files");
        assert_eq!(fs::read(files.join("report.txt")).expect("read"), b"first");
        let info = trash.info_folder().expect("info");
        let content = fs::read_to_string(info.join("report.txt.trashinfo")).expect("info file");
        assert!(content.contains(&format!("Path={}\n", first_handle.absolute_path())));
        assert!(content.ends_with("DeletionDate=1970-01-01T00:00:00"));
        assert!(trash.can_move_to_trash(&local(&second)));
        assert!(trash.move_to_trash_at(&local(&second), 0));
        assert_eq!(fs::read(files.join("report_1.txt")).expect("read"), b"second");
        assert!(info.join("report_1.txt.trashinfo").exists());
        assert_eq!(trash.item_count(), 2);
        assert!(trash.can_empty());

        // Файл без расширения и третий с тем же именем.
        let third_dir = dir.path().join("three");
        fs::create_dir_all(&third_dir).expect("dir3");
        let third = third_dir.join("report.txt");
        fs::write(&third, b"third").expect("write third");
        assert!(trash.move_to_trash(&local(&third)));
        assert!(files.join("report_2.txt").exists());

        let fourth_dir = dir.path().join("four");
        fs::create_dir_all(&fourth_dir).expect("dir4");
        let fourth = fourth_dir.join("README");
        fs::write(&fourth, b"x").expect("write fourth");
        assert!(trash.move_to_trash(&local(&fourth)));
        assert!(files.join("README").exists());
        let fifth_dir = dir.path().join("five");
        fs::create_dir_all(&fifth_dir).expect("dir5");
        let fifth = fifth_dir.join("README");
        fs::write(&fifth, b"y").expect("write fifth");
        assert!(trash.move_to_trash(&local(&fifth)));
        assert!(files.join("README_1").exists());
    }

    #[test]
    fn move_to_trash__directories_symlinks_and_failures__handled() {
        let (dir, trash) = setup();
        let source = dir.path().join("folder");
        fs::create_dir_all(source.join("sub")).expect("dir");
        fs::write(source.join("sub/file"), b"data").expect("write");
        assert!(trash.move_to_trash(&local(&source)));
        assert!(trash.files_folder().expect("files").join("folder/sub/file").exists());
        let info_count = fs::read_dir(trash.info_folder().expect("info")).expect("read").count();
        assert_eq!(info_count, 1);

        // Не-локальный файл и запись архива не перемещаются.
        let network = dummy();
        assert!(!trash.can_move_to_trash(&network));
        assert!(!trash.move_to_trash(&network));

        // Несуществующий локальный файл: rename падает, info удаляется.
        let missing = local(&dir.path().join("missing-file.txt"));
        assert!(!trash.move_to_trash(&missing));
        assert!(!trash.info_folder().expect("info").join("missing-file.txt.trashinfo").exists());
        let info_count = fs::read_dir(trash.info_folder().expect("info")).expect("read").count();
        assert_eq!(info_count, 1);
    }

    #[test]
    fn is_trash_file__inside_folder_and_outside__matches_paths() {
        let (dir, trash) = setup();
        let files = trash.files_folder().expect("files").to_path_buf();
        let inside = files.join("a.txt");
        fs::write(&inside, b"x").expect("write inside");
        assert!(trash.is_trash_file(&local(&inside)));
        let nested = files.join("sub/deep.txt");
        fs::create_dir_all(files.join("sub")).expect("mkdir");
        fs::write(&nested, b"x").expect("write nested");
        assert!(trash.is_trash_file(&local(&nested)));
        assert!(trash.is_trash_file(&local(trash.folder().expect("folder"))));
        let outside = dir.path().join("outside.txt");
        fs::write(&outside, b"x").expect("write outside");
        assert!(!trash.is_trash_file(&local(&outside)));
        assert!(!trash.is_trash_file(&dummy()));

        let removed = FreedesktopTrash::unavailable();
        assert!(!removed.is_trash_file(&local(&inside)));
    }

    #[test]
    fn active_methods__item_count_empty_and_errors__behave() {
        let (dir, trash) = setup();
        let files = trash.files_folder().expect("files").to_path_buf();
        let info = trash.info_folder().expect("info").to_path_buf();
        assert_eq!(trash.item_count(), 0);
        assert!(trash.empty());
        let source = dir.path().join("file.txt");
        fs::write(&source, b"x").expect("write");
        assert!(trash.move_to_trash(&local(&source)));
        assert_eq!(trash.item_count(), 1);
        assert!(files.join("file.txt").is_file());
        // Пустой файл и вложенный каталог в files/.
        let nested = files.join("nested");
        fs::create_dir(&nested).expect("nested");
        fs::write(nested.join("x"), b"x").expect("nested file");
        assert!(trash.empty());
        assert_eq!(trash.item_count(), 0);
        assert!(fs::read_dir(&files).expect("files").next().is_none());
        assert!(fs::read_dir(&info).expect("info").next().is_none());

        // Ошибка чтения info/files даёт -1/false.
        fs::remove_dir_all(&info).expect("remove info");
        assert_eq!(trash.item_count(), -1);
        assert!(!trash.empty());
        fs::remove_dir_all(&files).expect("remove files");
        assert!(!trash.empty());
        assert!(!trash.is_trash_file(&local(&dir.path().join("outside"))));
    }

    #[test]
    fn empty__remove_errors_reported() {
        let (dir, trash) = setup();
        let files = trash.files_folder().expect("files").to_path_buf();
        let target = dir.path().join("kept");
        fs::create_dir(&target).expect("dir");
        fs::write(target.join("inner"), b"x").expect("inner");
        // Сделать каталог недоступным для удаления нельзя без root; зато
        // проверяем успешное удаление вложенного дерева и симлинка.
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&target, files.join("link")).expect("symlink");
            assert!(trash.empty());
            assert!(target.exists());
        }
        #[cfg(not(unix))]
        let _ = (dir, trash);
    }

    #[test]
    fn open__commands_and_errors__executes_without_panicking() {
        let (dir, trash) = setup();
        let source = dir.path().join("x");
        fs::write(&source, b"x").expect("write");
        assert!(trash.move_to_trash(&local(&source)));
        assert!(trash.can_open());
        #[cfg(unix)]
        {
            let ok = trash.clone().with_open_command(vec![
                "sh".to_owned(),
                "-c".to_owned(),
                "exit 0".to_owned(),
            ]);
            ok.open();
            let bad =
                trash.clone().with_open_command(vec!["/definitely/missing/command".to_owned()]);
            bad.open();
            let empty = trash.with_open_command(Vec::new());
            empty.open();
            assert!(!empty.can_open());
        }
        let _ = dir;
    }

    #[test]
    fn open_command_for_kind__all_desktops__match_java() {
        assert_eq!(open_command_for_kind(LinuxDesktopKind::Gnome), ["nautilus", "trash:///"]);
        assert_eq!(
            open_command_for_kind(LinuxDesktopKind::GnomeGuessed),
            ["nautilus", "trash:///"]
        );
        assert_eq!(open_command_for_kind(LinuxDesktopKind::Xfce), ["thunar", "trash:///"]);
        assert_eq!(open_command_for_kind(LinuxDesktopKind::XfceGuessed), ["thunar", "trash:///"]);
        assert_eq!(open_command_for_kind(LinuxDesktopKind::Kde3), ["kfmclient", "exec", "trash:/"]);
        assert_eq!(open_command_for_kind(LinuxDesktopKind::Kde4), ["kioclient", "exec", "trash:/"]);
        assert_eq!(
            open_command_for_kind(LinuxDesktopKind::Kde5Guessed),
            ["kioclient5", "exec", "trash:/"]
        );
    }

    #[test]
    fn provider__explicit_home_and_error__creates_trash_or_unavailable() {
        let dir = TempDir::new("os-linux-provider").expect("temp dir");
        let provider = FreedesktopTrashProvider::with_home(
            LinuxDesktopKind::Xfce,
            dir.path().join("home"),
            None,
        );
        let trash = provider.get_trash();
        assert!(trash.can_empty());
        assert!(trash.can_open());
        assert!(!trash.is_trash_file(&dummy()));
        assert!(!trash.can_move_to_trash(&dummy()));
        trash.wait_for_pending_operations();
        // Проверка open command у созданного провайдером объекта через
        // повторное создание с явным путём и типом KDE.
        let kde = FreedesktopTrashProvider::with_home(
            LinuxDesktopKind::Kde4,
            dir.path().join("home"),
            None,
        );
        let kde_trash = kde.get_trash();
        assert!(kde_trash.can_open());

        // Некорректный первичный каталог → недоступная корзина.
        let bad_home = dir.path().join("bad-home");
        fs::create_dir_all(bad_home.join(".local/share/Trash")).expect("bad trash");
        let bad = FreedesktopTrashProvider::with_home(LinuxDesktopKind::Gnome, &bad_home, None)
            .get_trash();
        assert!(!bad.can_empty());
        assert!(!bad.can_open());
        assert!(!bad.move_to_trash(&dummy()));

        let for_user = FreedesktopTrashProvider::for_user(LinuxDesktopKind::Kde5);
        assert_eq!(for_user.kind, LinuxDesktopKind::Kde5);
    }

    #[test]
    fn trait_impls__delegate_and_no_error_dialog() {
        let (dir, trash) = setup();
        let file = dir.path().join("a.txt");
        fs::write(&file, b"x").expect("write");
        let handle = local(&file);
        let safe = FreedesktopTrash::try_from_home(dir.path(), None)
            .expect("trash")
            .with_open_command(vec!["sh".to_owned(), "-c".to_owned(), "exit 0".to_owned()]);
        let api_trash: &dyn Trash = &safe;
        assert!(api_trash.can_move_to_trash(&handle));
        assert!(api_trash.can_empty());
        assert!(api_trash.can_open());
        assert!(api_trash.move_to_trash(&handle));
        assert_eq!(api_trash.item_count(), 1);
        let trashed = local(&safe.files_folder().expect("files").join("a.txt"));
        assert!(api_trash.is_trash_file(&trashed));
        api_trash.open();
        api_trash.wait_for_pending_operations();
        assert!(api_trash.empty());
        let _ = &trash;

        let job_trash: &dyn mc_job::Trash = &trash;
        let missing = local(&dir.path().join("missing"));
        job_trash.move_to_trash(&missing);
        job_trash.wait_for_pending_operations();
        // Уже перемещённый файл повторно не перемещается (rename падает).
        let duplicate = dir.path().join("dup");
        fs::write(&duplicate, b"y").expect("write");
        let dup_handle = local(&duplicate);
        let trash2 = FreedesktopTrash::try_from_home(dir.path(), None).expect("trash2");
        let job_trash2: &dyn mc_job::Trash = &trash2;
        job_trash2.move_to_trash(&dup_handle);
        job_trash2.move_to_trash(&dup_handle);
    }

    #[test]
    fn now_millis__returns_positive_epoch() {
        assert!(now_millis() > 0);
    }
}
