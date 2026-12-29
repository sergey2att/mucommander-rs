//! Адаптер рабочего стола macOS (`OSXDesktopAdapter` Java-оригинала).
//!
//! Регистрирует команды открытия (`open $f`, `AppleScript` `open location` для
//! URL, `open -R $f` для Finder, `open -a Terminal $f`), определяет оболочку
//! пользователя через `dscl`, распознаёт `.app`-каталоги, предоставляет
//! корзину [`crate::trash::OSXTrashProvider`], реализует Open With через
//! `duti`/`mdfind` (UTI → bundle id → приложение) и пост-копирование
//! метаданных (теги и комментарий Finder).
//!
//! Отличия от Java-оригинала (подробности — в `docs/BACKLOG.md` #80):
//!
//! - Swing/JNA-части (`ActionShortcuts`, `FullScreenUtilities`,
//!   `Application`-бейдж/прогресс/внимание, `FileManager` type/creator,
//!   `GrowlNotifier`, `TabbedPaneUICustomizer`, `FileIcons`-иконки Open With)
//!   не портированы — GUI-фаза 11; `postCopy` копирует теги и комментарий
//!   Finder, но пропускает устаревшие type/creator;
//! - `ActionShortcuts`/`isOpenWithAppsAvailable`/`getAppsForOpenWith`/
//!   `postCopy`/`getExtendedFileProperties` пока не входят в
//!   [`mc_os_api::DesktopAdapter`], а доступны как методы адаптера;
//!   `runCommand` не ограничен таймаутом 1000 мс, как в Java;
//! - ctrl+click в Java считается правой кнопкой мыши; headless-контракт
//!   `mc-os-api` передаёт только номер кнопки, поэтому модификатор не
//!   учитывается;
//! - `getUtiForExtension` кэширует значения в карте с вытеснением (200/100/100
//!   записей, как `createSizeLimitedMap` в Java).

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::hash::Hash;
use std::path::Path;
use std::sync::Arc;

use mc_command::{
    CMD_OPENER_ALIAS, Command, CommandRegistry, CommandType, FILE_MANAGER_ALIAS, FILE_OPENER_ALIAS,
    URL_OPENER_ALIAS,
};
use mc_os_api::{DEFAULT_MULTI_CLICK_INTERVAL, DesktopAdapter, DesktopError, TrashProvider};
use mc_vfs::FileHandle;
use mc_vfs_local::LocalFile;

use crate::file_utils::{
    COMMENT_PROPERTY_NAME, TAGS_PROPERTY_NAME, parse_binary_plist_string, read_xattr,
    set_file_comment, spotlight_comment, write_xattr,
};
use crate::probe::SystemProbe;
use crate::trash::OSXTrashProvider;

/// Команда открытия файла (`OSXDesktopAdapter.OPENER_COMMAND`).
pub const OPENER_COMMAND: &str = "open $f";

/// Команда открытия URL (`OSXDesktopAdapter.OPENER_LOCATION_COMMAND`).
///
/// `AppleScript` используется вместо `open`, потому что в новых macOS `open`
/// повторно кодирует уже закодированный URL.
pub const OPENER_LOCATION_COMMAND: &str = r#"osascript -e open\ location\ "$f""#;

/// Команда показа файла в Finder (`OSXDesktopAdapter.FINDER_COMMAND`).
pub const FINDER_COMMAND: &str = "open -R $f";

/// Отображаемое имя файлового менеджера (`OSXDesktopAdapter.FINDER_NAME`).
pub const FINDER_NAME: &str = "Finder";

/// Команда открытия терминала в каталоге (`OSXDesktopAdapter.CMD_OPENER_COMMAND`).
pub const CMD_OPENER_COMMAND: &str = "open -a Terminal $f";

/// Оболочка macOS по умолчанию (`DEFAULT_MACOS_SHELL`).
pub const DEFAULT_MACOS_SHELL: &str = "/bin/bash";

/// Аргумент интерактивной оболочки (`DEFAULT_SHELL_INTERACTIVE`).
pub const DEFAULT_SHELL_INTERACTIVE: &str = "--login";

/// Карта с ограничением размера и вытеснением самой старой вставленной
/// записи (`createSizeLimitedMap` Java-оригинала: `LinkedHashMap` с
/// `removeEldestEntry`, порядок вставки, обновление существующего ключа
/// позицию не меняет).
#[derive(Debug, Clone)]
struct SizeLimitedMap<K, V> {
    max_size: usize,
    entries: HashMap<K, V>,
    order: VecDeque<K>,
}

impl<K: Eq + Hash + Clone, V> SizeLimitedMap<K, V> {
    fn new(max_size: usize) -> Self {
        Self { max_size, entries: HashMap::new(), order: VecDeque::new() }
    }

    fn get(&self, key: &K) -> Option<&V> {
        self.entries.get(key)
    }

    fn insert(&mut self, key: K, value: V) {
        if let Some(existing) = self.entries.get_mut(&key) {
            *existing = value;
            return;
        }
        self.entries.insert(key.clone(), value);
        self.order.push_back(key);
        while self.entries.len() > self.max_size {
            let Some(oldest) = self.order.pop_front() else {
                break;
            };
            self.entries.remove(&oldest);
        }
    }
}

/// Адаптер рабочего стола macOS.
pub struct OSXDesktopAdapter {
    probe: Arc<dyn SystemProbe>,
    available: bool,
    default_shell: String,
    duti_checked: bool,
    duti_cmd_path: Option<String>,
    uti_for_ext: SizeLimitedMap<String, String>,
    bundle_ids_for_uti: SizeLimitedMap<String, Vec<String>>,
    app_paths_for_bundle_id: SizeLimitedMap<String, (String, Option<String>)>,
}

impl OSXDesktopAdapter {
    /// Создаёт адаптер поверх заданного опроса окружения.
    ///
    /// Оболочка пользователя запрашивается сразу (как `getDefaultShell` в
    /// Java), чтобы [`DesktopAdapter::default_shell`] мог вернуть `&str`.
    #[must_use]
    pub fn new(probe: Arc<dyn SystemProbe>) -> Self {
        let available = probe.is_macos();
        let default_shell = if available {
            format!("{} {DEFAULT_SHELL_INTERACTIVE}", get_macos_user_shell(probe.as_ref()))
        } else {
            format!("{DEFAULT_MACOS_SHELL} {DEFAULT_SHELL_INTERACTIVE}")
        };
        Self {
            probe,
            available,
            default_shell,
            duti_checked: false,
            duti_cmd_path: None,
            uti_for_ext: SizeLimitedMap::new(200),
            bundle_ids_for_uti: SizeLimitedMap::new(100),
            app_paths_for_bundle_id: SizeLimitedMap::new(100),
        }
    }

    /// Определяет адаптер, если текущая ОС — macOS (`Some`), иначе `None`
    /// (аналог `isAvailable` + `DesktopManager`).
    #[must_use]
    pub fn detect(probe: Arc<dyn SystemProbe>) -> Option<Self> {
        if probe.is_macos() { Some(Self::new(probe)) } else { None }
    }

    /// Можно ли включить Open With (`canEnableOpenWithApps`): всегда `true`.
    #[must_use]
    pub const fn can_enable_open_with_apps(&self) -> bool {
        true
    }

    /// Доступен ли Open With (`isOpenWithAppsAvailable`): найдена команда
    /// `duti`, и её `-h` печатает в stderr строку с `bundle_id`, завершаясь с
    /// кодом 1.
    #[must_use]
    pub fn is_open_with_apps_available(&mut self) -> bool {
        let Some(duti) = self.get_path_of_duti_cmd() else {
            return false;
        };
        let mut found = false;
        command_lines(self.probe.as_ref(), &duti, &["-h"], true, 1, |line| {
            if line.contains("bundle_id") {
                found = true;
                return true;
            }
            false
        });
        tracing::info!(result = found, "checked whether duti command works");
        found
    }

    /// Возвращает команды Open With для файла (`getAppsForOpenWith`).
    ///
    /// Первая команда — приложение по умолчанию (первый bundle id от
    /// `duti -l`), остальные отсортированы по отображаемому имени без учёта
    /// регистра; bundle id с пробелами пропускаются.
    #[must_use]
    pub fn get_apps_for_open_with(&mut self, file: &FileHandle) -> Vec<Command> {
        let mut result = Vec::new();
        if self.get_path_of_duti_cmd().is_none() {
            return result;
        }
        let uti = self.get_uti_for_extension(file.extension());
        let mut sorted: BTreeMap<String, Command> = BTreeMap::new();
        for bundle_id in self.get_app_bundle_ids_for_uti(&uti) {
            if bundle_id.contains(' ') {
                tracing::error!(%bundle_id, "ignoring bundle id with spaces");
                continue;
            }
            let (app_name, _app_path) = self.get_app_name_and_path_for_bundle_id(&bundle_id);
            let command = Command::with_type(
                app_name.clone(),
                format!("open -b {bundle_id} $f"),
                CommandType::Normal,
            )
            .with_display_name(app_name.clone());
            if result.is_empty() {
                result.push(command);
            } else {
                sorted.entry(app_name.to_lowercase()).or_insert(command);
            }
        }
        result.extend(sorted.into_values());
        tracing::info!(file = %file.absolute_path(), "found open-with commands: {}", result.len());
        result
    }

    /// Возвращает UTI для расширения (`getUtiForExtension`, регистр не важен)
    /// или `public.data` для пустого/неизвестного расширения.
    #[must_use]
    pub fn get_uti_for_extension(&mut self, ext: Option<&str>) -> String {
        let default = "public.data".to_owned();
        let Some(ext) = ext else {
            return default;
        };
        if ext.trim().is_empty() {
            return default;
        }
        let Some(duti) = self.get_path_of_duti_cmd() else {
            return default;
        };
        let ext = ext.to_lowercase();
        if let Some(cached) = self.uti_for_ext.get(&ext) {
            return cached.clone();
        }
        let mut result = default;
        command_lines(self.probe.as_ref(), &duti, &["-e", &ext], false, 0, |line| {
            if let Some(index) = line.find("UTTypeIdentifier = ") {
                let uti = line[index + "UTTypeIdentifier = ".len()..].trim();
                if !uti.is_empty() {
                    uti.clone_into(&mut result);
                    return true;
                }
            }
            false
        });
        self.uti_for_ext.insert(ext, result.clone());
        result
    }

    /// Копирует метаданные macOS при копировании файла (`postCopy`): теги
    /// пользователя и комментарий Finder. Type/creator (`FileManager`)
    /// пропущены — API устарел и в порте не портирован.
    pub fn post_copy(&self, source: &FileHandle, dest: &FileHandle) {
        if !source.has_ancestor_of::<LocalFile>() || !dest.has_ancestor_of::<LocalFile>() {
            return;
        }
        let source_path = source.absolute_path();
        let dest_path = dest.absolute_path();
        self.copy_file_user_tags(&source_path, &dest_path);
        self.copy_file_comment(&source_path, &dest_path);
    }

    /// Комментарий Finder/Spotlight файла (`getExtendedFileProperties` без
    /// Swing-пары `JLabel`/`MultiLineLabel`).
    #[must_use]
    pub fn spotlight_comment(&self, file: &FileHandle) -> Option<String> {
        spotlight_comment(self.probe.as_ref(), Path::new(&file.absolute_path()))
    }

    fn copy_file_user_tags(&self, source_path: &str, dest_path: &str) {
        let source = Path::new(source_path);
        let Some(bytes) = read_xattr(self.probe.as_ref(), source, TAGS_PROPERTY_NAME) else {
            return;
        };
        write_xattr(self.probe.as_ref(), Path::new(dest_path), TAGS_PROPERTY_NAME, &bytes);
    }

    fn copy_file_comment(&self, source_path: &str, dest_path: &str) {
        let Some(bytes) =
            read_xattr(self.probe.as_ref(), Path::new(source_path), COMMENT_PROPERTY_NAME)
        else {
            return;
        };
        let Some(comment) = parse_binary_plist_string(&bytes) else {
            tracing::debug!(source = source_path, "error parsing macOS file comment of source");
            return;
        };
        let comment = comment.trim();
        if comment.is_empty() {
            return;
        }
        if !set_file_comment(self.probe.as_ref(), dest_path, comment) {
            tracing::error!(dest = dest_path, "error copying macOS file comment");
        }
    }

    fn get_path_of_duti_cmd(&mut self) -> Option<String> {
        if self.duti_checked {
            return self.duti_cmd_path.clone();
        }
        let user_shell = get_macos_user_shell(self.probe.as_ref());
        let homebrew =
            if self.probe.is_arm64() { "/opt/homebrew/bin/duti" } else { "/usr/local/bin/duti" };
        let commands: [(&str, Vec<&str>); 4] = [
            ("ls", vec![homebrew]),
            (user_shell.as_str(), vec!["-c", "command -v duti"]),
            (user_shell.as_str(), vec!["-l", "-c", "command -v duti"]),
            (user_shell.as_str(), vec!["-i", "-c", "command -v duti"]),
        ];
        let mut found: Option<String> = None;
        for (program, args) in commands {
            let mut matched: Option<String> = None;
            let ran = command_lines(self.probe.as_ref(), program, &args, false, 0, |line| {
                if line.contains("duti") {
                    matched = Some(line.to_owned());
                    return true;
                }
                false
            });
            if let Some(path) = matched {
                found = Some(path);
            }
            if ran {
                break;
            }
        }
        self.duti_cmd_path = found.filter(|path| !path.is_empty());
        self.duti_checked = true;
        if let Some(path) = &self.duti_cmd_path {
            tracing::info!(%path, "found duti command");
        } else {
            tracing::error!("duti command not found");
        }
        self.duti_cmd_path.clone()
    }

    fn get_app_bundle_ids_for_uti(&mut self, uti: &str) -> Vec<String> {
        let key = uti.to_owned();
        if let Some(cached) = self.bundle_ids_for_uti.get(&key) {
            return cached.clone();
        }
        let Some(duti) = self.get_path_of_duti_cmd() else {
            return Vec::new();
        };
        let mut result = Vec::new();
        command_lines(self.probe.as_ref(), &duti, &["-l", uti], false, 0, |line| {
            if line.contains('.') {
                result.push(line.trim().to_owned());
            }
            false
        });
        tracing::info!(%uti, "found bundle ids: {}", result.len());
        self.bundle_ids_for_uti.insert(key, result.clone());
        result
    }

    // Java-оригинал использует регистрозависимое `endsWith(".app")`.
    #[allow(clippy::case_sensitive_file_extension_comparisons)]
    fn get_app_name_and_path_for_bundle_id(&mut self, bundle_id: &str) -> (String, Option<String>) {
        let key = bundle_id.to_owned();
        if let Some(cached) = self.app_paths_for_bundle_id.get(&key) {
            return cached.clone();
        }
        let mut name: Option<String> = None;
        let mut path: Option<String> = None;
        command_lines(
            self.probe.as_ref(),
            "mdfind",
            &["kMDItemCFBundleIdentifier", "=", bundle_id],
            false,
            0,
            |line| {
                if line.ends_with(".app") {
                    let start = line.rfind('/').map_or(0, |index| index + 1);
                    if let Some(end) = line.rfind(".app") {
                        name = Some(line.get(start..end).unwrap_or("").to_owned());
                        path = Some(line.to_owned());
                        return true;
                    }
                }
                false
            },
        );
        let name = name.unwrap_or_else(|| {
            let tail = bundle_id.rsplit('.').next().unwrap_or(bundle_id);
            mc_util::string::capitalize(Some(tail))
        });
        self.app_paths_for_bundle_id.insert(key, (name.clone(), path.clone()));
        (name, path)
    }
}

impl DesktopAdapter for OSXDesktopAdapter {
    fn name(&self) -> &'static str {
        "macOS Desktop"
    }

    fn is_available(&self) -> bool {
        self.available
    }

    fn init(&mut self, registry: &mut CommandRegistry, install: bool) -> Result<(), DesktopError> {
        let _ = install;
        register_command(registry, FILE_OPENER_ALIAS, OPENER_COMMAND, None);
        register_command(registry, URL_OPENER_ALIAS, OPENER_LOCATION_COMMAND, None);
        register_command(registry, FILE_MANAGER_ALIAS, FINDER_COMMAND, Some(FINDER_NAME));
        register_command(registry, CMD_OPENER_ALIAS, CMD_OPENER_COMMAND, None);
        Ok(())
    }

    fn multi_click_interval(&self) -> i32 {
        DEFAULT_MULTI_CLICK_INTERVAL
    }

    fn default_shell(&self) -> &str {
        &self.default_shell
    }

    /// Каталог с расширением `app` (без учёта регистра); проверка
    /// `isDirectory` выполняется последней, как в Java.
    fn is_application(&self, file: &FileHandle) -> bool {
        file.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("app")) && file.is_directory()
    }

    fn trash_provider(&self) -> Option<Arc<dyn TrashProvider>> {
        Some(Arc::new(OSXTrashProvider::new(Arc::clone(&self.probe))))
    }
}

fn register_command(
    registry: &mut CommandRegistry,
    alias: &str,
    command: &str,
    display_name: Option<&str>,
) {
    let mut built = Command::with_type(alias, command, CommandType::System);
    if let Some(display_name) = display_name {
        built = built.with_display_name(display_name);
    }
    registry.register_default_command(built);
}

/// Запускает команду и передаёт строки выбранного потока в `on_line`,
/// останавливаясь, когда `on_line` вернёт `true` (`runCommand` Java).
///
/// Возвращает `true`, если процесс отработал с ожидаемым кодом возврата
/// (независимо от того, нашла ли что-то `on_line`); таймаут 1000 мс из Java
/// не портирован.
fn command_lines(
    probe: &dyn SystemProbe,
    program: &str,
    args: &[&str],
    use_stderr: bool,
    expected_exit_code: i32,
    mut on_line: impl FnMut(&str) -> bool,
) -> bool {
    let Some(output) = probe.command_output(program, args) else {
        tracing::error!(program, ?args, "error executing command");
        return false;
    };
    if output.exit_code != Some(expected_exit_code) {
        tracing::error!(
            program,
            ?args,
            exit_code = ?output.exit_code,
            expected_exit_code,
            "unexpected result from running command"
        );
        tracing::debug!(stdout = %output.stdout, stderr = %output.stderr, "command output");
        return false;
    }
    let stream = if use_stderr { &output.stderr } else { &output.stdout };
    for line in stream.lines() {
        if on_line(line) {
            break;
        }
    }
    true
}

/// Определяет оболочку пользователя через `dscl . -read $HOME UserShell`
/// (`getMacOsUserShell`); при ошибке возвращает [`DEFAULT_MACOS_SHELL`].
fn get_macos_user_shell(probe: &dyn SystemProbe) -> String {
    let home = probe.env("HOME").unwrap_or_default();
    let mut result = DEFAULT_MACOS_SHELL.to_owned();
    let ok = command_lines(probe, "dscl", &[".", "-read", &home, "UserShell"], false, 0, |line| {
        if let Some(shell) = line.strip_prefix("UserShell: ") {
            shell.clone_into(&mut result);
            return true;
        }
        false
    });
    if ok {
        tracing::info!(shell = %result, "going to use the following shell");
    } else {
        tracing::error!("error finding default shell for user, going to use a default one");
    }
    result
}

#[cfg(test)]
mod tests {
    use mc_command::CommandRegistry;
    use mc_os_api::DesktopAdapter;
    use mc_testkit::TempDir;
    use mc_vfs::{DummyFile, FileUrl, SchemeRegistry};
    use mc_vfs_local::LocalFile;

    use super::*;
    use crate::file_utils::set_comment_script;
    use crate::probe::{CommandOutput, ScriptResult};
    use crate::test_support::MockProbe;

    const HOME: &str = "/Users/fixture";

    fn output(stdout: &str, stderr: &str, exit_code: i32) -> CommandOutput {
        CommandOutput {
            stdout: stdout.to_owned(),
            stderr: stderr.to_owned(),
            exit_code: Some(exit_code),
        }
    }

    fn dscl_command() -> Vec<&'static str> {
        vec![".", "-read", HOME, "UserShell"]
    }

    fn local(path: &Path) -> FileHandle {
        FileHandle::new(Arc::new(
            LocalFile::from_path(path.to_str().expect("utf-8")).expect("local"),
        ))
    }

    fn dummy(location: &str) -> FileHandle {
        let registry = SchemeRegistry::with_builtin_handlers("");
        let url = FileUrl::parse(location, &registry).expect("url");
        FileHandle::new(Arc::new(DummyFile::new(url)))
    }

    fn probe_with_shell(shell: &str) -> MockProbe {
        MockProbe::default().env("HOME", HOME).command_output(
            "dscl",
            &dscl_command(),
            Some(output(&format!("UserShell: {shell}\n"), "", 0)),
        )
    }

    fn shell_mock() -> MockProbe {
        probe_with_shell("/bin/zsh")
    }

    #[test]
    fn size_limited_map__insert__evicts_oldest_and_keeps_update_position() {
        let mut map = SizeLimitedMap::new(2);
        map.insert("a".to_owned(), 1);
        map.insert("b".to_owned(), 2);
        assert_eq!(map.get(&"a".to_owned()), Some(&1));
        map.insert("a".to_owned(), 10);
        assert_eq!(map.get(&"a".to_owned()), Some(&10));
        // Обновление существующего ключа не меняет порядок вставки
        // (LinkedHashMap accessOrder=false): вытесняется самый старый «a».
        map.insert("c".to_owned(), 3);
        assert_eq!(map.get(&"a".to_owned()), None);
        assert_eq!(map.get(&"b".to_owned()), Some(&2));
        assert_eq!(map.get(&"c".to_owned()), Some(&3));
        map.insert("a".to_owned(), 11);
        map.insert("d".to_owned(), 4);
        assert_eq!(map.get(&"a".to_owned()), Some(&11));
        assert_eq!(map.get(&"b".to_owned()), None);
        assert_eq!(map.get(&"c".to_owned()), None);
        assert_eq!(map.get(&"d".to_owned()), Some(&4));

        let mut zero = SizeLimitedMap::<String, i32>::new(0);
        zero.insert("x".to_owned(), 1);
        assert_eq!(zero.get(&"x".to_owned()), None);
    }

    #[test]
    fn command_lines__exit_codes_and_streams__match_java() {
        let probe = MockProbe::default()
            .command_output("tool", &["ok"], Some(output("line1\nline2\n", "err1\nerr2\n", 0)))
            .command_output("tool", &["code"], Some(output("", "", 2)))
            .command_output(
                "tool",
                &["empty"],
                Some(CommandOutput {
                    stdout: String::new(),
                    stderr: String::new(),
                    exit_code: None,
                }),
            );

        let mut seen = Vec::new();
        assert!(command_lines(&probe, "tool", &["ok"], false, 0, |line| {
            seen.push(line.to_owned());
            line == "line1"
        }));
        assert_eq!(seen, vec!["line1"]);

        let mut stderr_seen = Vec::new();
        assert!(command_lines(&probe, "tool", &["ok"], true, 0, |line| {
            stderr_seen.push(line.to_owned());
            false
        }));
        assert_eq!(stderr_seen, vec!["err1", "err2"]);

        assert!(!command_lines(&probe, "tool", &["code"], false, 0, |_| true));
        assert!(!command_lines(&probe, "tool", &["empty"], false, 0, |_| true));
        assert!(!command_lines(&probe, "tool", &["missing"], false, 0, |_| true));
        // Ожидаемый код 2 совпадает.
        assert!(command_lines(&probe, "tool", &["code"], false, 2, |_| true));
    }

    #[test]
    fn get_macos_user_shell__dscl_scenarios__parse_or_default() {
        let ok = probe_with_shell("/bin/zsh");
        assert_eq!(get_macos_user_shell(&ok), "/bin/zsh");

        let multi = MockProbe::default().env("HOME", HOME).command_output(
            "dscl",
            &dscl_command(),
            Some(output("NFSHomeDirectory: /Users/fixture\nUserShell: /bin/fish\n", "", 0)),
        );
        assert_eq!(get_macos_user_shell(&multi), "/bin/fish");

        let no_prefix = MockProbe::default().env("HOME", HOME).command_output(
            "dscl",
            &dscl_command(),
            Some(output("NFSHomeDirectory: /Users/fixture\n", "", 0)),
        );
        assert_eq!(get_macos_user_shell(&no_prefix), DEFAULT_MACOS_SHELL);

        let failing = MockProbe::default().env("HOME", HOME).command_output(
            "dscl",
            &dscl_command(),
            Some(output("", "DS Error", 185)),
        );
        assert_eq!(get_macos_user_shell(&failing), DEFAULT_MACOS_SHELL);

        let missing = MockProbe::default().env("HOME", HOME);
        assert_eq!(get_macos_user_shell(&missing), DEFAULT_MACOS_SHELL);

        let no_home = MockProbe::default();
        assert_eq!(get_macos_user_shell(&no_home), DEFAULT_MACOS_SHELL);
    }

    #[test]
    fn adapter__detect_and_defaults__match_java() {
        let probe = Arc::new(probe_with_shell("/bin/zsh"));
        let adapter = OSXDesktopAdapter::detect(probe).expect("mac adapter");
        assert_eq!(adapter.name(), "macOS Desktop");
        assert!(adapter.is_available());
        assert_eq!(adapter.multi_click_interval(), 500);
        assert_eq!(adapter.default_shell(), "/bin/zsh --login");
        assert!(adapter.can_enable_open_with_apps());
        assert!(adapter.is_left_mouse_button(1));
        assert!(adapter.is_right_mouse_button(3));
        assert!(adapter.is_middle_mouse_button(2));
        assert!(adapter.is_forward_mouse_button(5));
        assert!(adapter.is_back_mouse_button(4));
        assert!(!adapter.is_left_mouse_button(2));

        assert!(OSXDesktopAdapter::detect(Arc::new(MockProbe::default().macos(false))).is_none());
        let unavailable = OSXDesktopAdapter::new(Arc::new(MockProbe::default().macos(false)));
        assert!(!unavailable.is_available());
        assert_eq!(unavailable.default_shell(), "/bin/bash --login");
    }

    #[test]
    fn init__registers_commands__matches_java() {
        let dir = TempDir::new("os-macos-adapter").expect("temp dir");
        let mut registry = CommandRegistry::new(dir.path());
        let mut adapter = OSXDesktopAdapter::new(Arc::new(probe_with_shell("/bin/bash")));
        adapter.init(&mut registry, true).expect("init");

        let commands = registry.commands();
        let find = |alias: &str| {
            commands.iter().find(|command| command.alias() == alias).expect("command").clone()
        };
        let open = find(FILE_OPENER_ALIAS);
        assert_eq!(open.command(), "open $f");
        assert_eq!(open.display_name(), "open");
        assert_eq!(open.command_type(), CommandType::System);

        let url = find(URL_OPENER_ALIAS);
        assert_eq!(url.command(), "osascript -e open\\ location\\ \"$f\"");
        assert_eq!(url.command_type(), CommandType::System);

        let fm = find(FILE_MANAGER_ALIAS);
        assert_eq!(fm.command(), "open -R $f");
        assert_eq!(fm.display_name(), "Finder");
        assert_eq!(fm.command_type(), CommandType::System);

        let cmd = find(CMD_OPENER_ALIAS);
        assert_eq!(cmd.command(), "open -a Terminal $f");
        assert_eq!(cmd.command_type(), CommandType::System);
        assert_eq!(commands.len(), 4);
    }

    #[test]
    fn is_application__app_directory__matches_java() {
        let dir = TempDir::new("os-macos-app").expect("temp dir");
        let bundle = dir.path().join("Alpha.app");
        std::fs::create_dir(&bundle).expect("mkdir");
        let file = dir.path().join("fake.app");
        std::fs::write(&file, b"x").expect("write");
        let uppercase = dir.path().join("Beta.APP");
        std::fs::create_dir(&uppercase).expect("mkdir");
        let plain = dir.path().join("notes.txt");
        std::fs::write(&plain, b"x").expect("write");

        let adapter = OSXDesktopAdapter::new(Arc::new(probe_with_shell("/bin/zsh")));
        assert!(adapter.is_application(&local(&bundle)));
        assert!(adapter.is_application(&local(&uppercase)));
        assert!(!adapter.is_application(&local(&file)));
        assert!(!adapter.is_application(&local(&plain)));
        assert!(!adapter.is_application(&dummy("unknown://host/app.app")));
    }

    #[test]
    fn is_open_with_apps_available__duti_scenarios__match_java() {
        let duti = "/fixture/bin/duti";
        // duti найден через `ls` (arm64 путь), -h печатает bundle_id в stderr и выходит с кодом 1.
        let available = Arc::new(
            shell_mock()
                .command_output(
                    "ls",
                    &["/opt/homebrew/bin/duti"],
                    Some(output("/fixture/bin/duti\n", "", 0)),
                )
                .command_output(duti, &["-h"], Some(output("", "usage: duti [-a] bundle_id\n", 1))),
        );
        let mut adapter = OSXDesktopAdapter::new(available);
        assert!(adapter.is_open_with_apps_available());

        // x86_64: проверяется /usr/local/bin/duti и затем команды оболочки.
        let x86 = Arc::new(
            shell_mock()
                .arm64(false)
                .command_output("ls", &["/usr/local/bin/duti"], Some(output("", "No such file", 1)))
                .command_output(
                    "/bin/zsh",
                    &["-c", "command -v duti"],
                    Some(output("/fixture/bin/duti\n", "", 0)),
                )
                .command_output(duti, &["-h"], Some(output("", "usage: duti bundle_id\n", 1))),
        );
        let mut adapter_x86 = OSXDesktopAdapter::new(x86);
        assert!(adapter_x86.is_open_with_apps_available());

        // duti есть, но -h завершился с кодом 0 или без bundle_id.
        let bad_help = Arc::new(
            shell_mock()
                .command_output(
                    "ls",
                    &["/opt/homebrew/bin/duti"],
                    Some(output("/fixture/bin/duti\n", "", 0)),
                )
                .command_output(duti, &["-h"], Some(output("", "usage without key\n", 1))),
        );
        assert!(!OSXDesktopAdapter::new(bad_help).is_open_with_apps_available());

        let zero_exit = Arc::new(
            shell_mock()
                .command_output(
                    "ls",
                    &["/opt/homebrew/bin/duti"],
                    Some(output("/fixture/bin/duti\n", "", 0)),
                )
                .command_output(duti, &["-h"], Some(output("", "bundle_id\n", 0))),
        );
        assert!(!OSXDesktopAdapter::new(zero_exit).is_open_with_apps_available());

        // duti не найден ни одним способом.
        let missing = Arc::new(
            shell_mock()
                .command_output("ls", &["/opt/homebrew/bin/duti"], Some(output("", "missing", 1)))
                .command_output("/bin/zsh", &["-c", "command -v duti"], Some(output("", "", 1)))
                .command_output(
                    "/bin/zsh",
                    &["-l", "-c", "command -v duti"],
                    Some(output("", "", 1)),
                )
                .command_output(
                    "/bin/zsh",
                    &["-i", "-c", "command -v duti"],
                    Some(output("", "", 1)),
                ),
        );
        assert!(!OSXDesktopAdapter::new(missing).is_open_with_apps_available());

        // `ls` не запускается (нет в PATH), затем login- и interactive-ветки.
        let interactive = Arc::new(
            shell_mock()
                .command_output("/bin/zsh", &["-c", "command -v duti"], Some(output("", "", 1)))
                .command_output(
                    "/bin/zsh",
                    &["-l", "-c", "command -v duti"],
                    Some(output("", "", 1)),
                )
                .command_output(
                    "/bin/zsh",
                    &["-i", "-c", "command -v duti"],
                    Some(output("/fixture/bin/duti\n", "", 0)),
                )
                .command_output(duti, &["-h"], Some(output("", "bundle_id", 1))),
        );
        assert!(OSXDesktopAdapter::new(interactive).is_open_with_apps_available());
    }

    #[test]
    fn get_uti_for_extension__cache_and_fallbacks__match_java() {
        let duti = "/fixture/bin/duti";
        let probe = Arc::new(
            shell_mock()
                .command_output(
                    "ls",
                    &["/opt/homebrew/bin/duti"],
                    Some(output("/fixture/bin/duti\n", "", 0)),
                )
                .command_output(
                    duti,
                    &["-e", "txt"],
                    Some(output("UTTypeIdentifier = public.plain-text\n", "", 0)),
                )
                .command_output(
                    duti,
                    &["-e", "xyz"],
                    Some(output("UTTypeIdentifier = \nnoise\n", "", 0)),
                )
                .command_output(duti, &["-e", "err"], None),
        );
        let mut adapter = OSXDesktopAdapter::new(probe.clone());
        assert_eq!(adapter.get_uti_for_extension(Some("txt")), "public.plain-text");
        assert_eq!(adapter.get_uti_for_extension(Some("TXT")), "public.plain-text");
        // Второй вызов с тем же расширением берётся из кэша.
        let txt_calls = probe
            .command_calls()
            .into_iter()
            .filter(|(program, args)| {
                program == duti && args == &["-e".to_owned(), "txt".to_owned()]
            })
            .count();
        assert_eq!(txt_calls, 1);

        assert_eq!(adapter.get_uti_for_extension(Some("xyz")), "public.data");
        assert_eq!(adapter.get_uti_for_extension(Some("err")), "public.data");
        assert_eq!(adapter.get_uti_for_extension(Some("  ")), "public.data");
        assert_eq!(adapter.get_uti_for_extension(Some("")), "public.data");
        assert_eq!(adapter.get_uti_for_extension(None), "public.data");

        // Без duti сразу public.data.
        let mut missing = OSXDesktopAdapter::new(Arc::new(probe_with_shell("/bin/zsh")));
        assert_eq!(missing.get_uti_for_extension(Some("txt")), "public.data");
    }

    #[test]
    fn get_apps_for_open_with__ordering_skip_and_fallbacks__match_java() {
        let duti = "/fixture/bin/duti";
        let probe = Arc::new(
            shell_mock()
                .command_output("ls", &["/opt/homebrew/bin/duti"], Some(output("/fixture/bin/duti\n", "", 0)))
                .command_output(duti, &["-e", "txt"], Some(output("UTTypeIdentifier = public.plain-text\n", "", 0)))
                .command_output(
                    duti,
                    &["-l", "public.plain-text"],
                    Some(output(
                        "com.apple.TextEdit\ncom.microsoft.VSCode\ncom.example.with space\ncom.example.Zed\ncom.unknown.notes\n",
                        "",
                        0,
                    )),
                )
                .command_output(
                    "mdfind",
                    &["kMDItemCFBundleIdentifier", "=", "com.apple.TextEdit"],
                    Some(output("/System/Applications/TextEdit.app\n", "", 0)),
                )
                .command_output(
                    "mdfind",
                    &["kMDItemCFBundleIdentifier", "=", "com.microsoft.VSCode"],
                    Some(output("/Applications/Visual Studio Code.app\n", "", 0)),
                )
                .command_output(
                    "mdfind",
                    &["kMDItemCFBundleIdentifier", "=", "com.example.Zed"],
                    Some(output("/Applications/Zed.app\n", "", 0)),
                )
                .command_output(
                    "mdfind",
                    &["kMDItemCFBundleIdentifier", "=", "com.unknown.notes"],
                    Some(output("", "", 0)),
                ),
        );
        let mut adapter = OSXDesktopAdapter::new(probe.clone());
        let dir = TempDir::new("os-macos-openwith").expect("temp dir");
        let file = local(&dir.path().join("doc.txt"));
        let commands = adapter.get_apps_for_open_with(&file);
        let rows: Vec<(&str, &str, &str, CommandType)> = commands
            .iter()
            .map(|command| {
                (command.display_name(), command.alias(), command.command(), command.command_type())
            })
            .collect();
        assert_eq!(
            rows,
            vec![
                ("TextEdit", "TextEdit", "open -b com.apple.TextEdit $f", CommandType::Normal),
                ("Notes", "Notes", "open -b com.unknown.notes $f", CommandType::Normal),
                (
                    "Visual Studio Code",
                    "Visual Studio Code",
                    "open -b com.microsoft.VSCode $f",
                    CommandType::Normal
                ),
                ("Zed", "Zed", "open -b com.example.Zed $f", CommandType::Normal),
            ]
        );
        assert_eq!(
            probe.command_calls().into_iter().filter(|(program, _)| program == "mdfind").count(),
            4
        );
        // Повторный вызов: bundle ids и имена приложений из кэша, mdfind не вызывается.
        let again = adapter.get_apps_for_open_with(&file);
        assert_eq!(again.len(), 4);
        assert_eq!(
            probe.command_calls().into_iter().filter(|(program, _)| program == "mdfind").count(),
            4
        );

        // Без duti команд нет.
        let mut missing = OSXDesktopAdapter::new(Arc::new(probe_with_shell("/bin/zsh")));
        assert!(missing.get_apps_for_open_with(&file).is_empty(), "no duti means no commands");

        // bundle ids не найдены (duti -l выходит с ошибкой) — пустой список.
        let empty_lists = Arc::new(
            shell_mock()
                .command_output(
                    "ls",
                    &["/opt/homebrew/bin/duti"],
                    Some(output("/fixture/bin/duti\n", "", 0)),
                )
                .command_output(
                    duti,
                    &["-e", "txt"],
                    Some(output("UTTypeIdentifier = public.plain-text\n", "", 0)),
                )
                .command_output(duti, &["-l", "public.plain-text"], Some(output("", "error", 1))),
        );
        let mut empty_adapter = OSXDesktopAdapter::new(empty_lists);
        assert!(
            empty_adapter.get_apps_for_open_with(&file).is_empty(),
            "duti -l error means no commands"
        );
    }

    #[test]
    fn get_app_name_and_path__mdfind_and_fallback__match_java() {
        let probe = Arc::new(
            MockProbe::default()
                .command_output(
                    "mdfind",
                    &["kMDItemCFBundleIdentifier", "=", "com.example.Foo"],
                    Some(output("noise\n/Applications/Foo.app\n", "", 0)),
                )
                .command_output(
                    "mdfind",
                    &["kMDItemCFBundleIdentifier", "=", "com.example.multi"],
                    Some(output("/Applications/Foo.app\n/Applications/Bar.app\n", "", 0)),
                ),
        );
        let mut adapter = OSXDesktopAdapter::new(probe.clone());
        let (name, path) = adapter.get_app_name_and_path_for_bundle_id("com.example.Foo");
        assert_eq!(name, "Foo");
        assert_eq!(path.as_deref(), Some("/Applications/Foo.app"));
        // Первый подходящий путь берётся, остальные строки не читаются.
        let (name, path) = adapter.get_app_name_and_path_for_bundle_id("com.example.multi");
        assert_eq!(name, "Foo");
        assert_eq!(path.as_deref(), Some("/Applications/Foo.app"));
        // mdfind ничего не нашёл — имя из bundle id с заглавной буквы.
        let (name, path) = adapter.get_app_name_and_path_for_bundle_id("com.example.myApp");
        assert_eq!(name, "Myapp");
        assert_eq!(path, None);
        // Кэш: повторный вызов не запускает mdfind.
        let calls_before = probe.command_calls().len();
        let (cached_name, cached_path) =
            adapter.get_app_name_and_path_for_bundle_id("com.example.Foo");
        assert_eq!(cached_name, "Foo");
        assert_eq!(cached_path.as_deref(), Some("/Applications/Foo.app"));
        assert_eq!(probe.command_calls().len(), calls_before);
    }

    #[test]
    fn post_copy__local_files__copies_tags_and_comment() {
        let dir = TempDir::new("os-macos-postcopy").expect("temp dir");
        let source_path = dir.path().join("source.txt");
        let dest_path = dir.path().join("dest.txt");
        std::fs::write(&source_path, b"src").expect("write src");
        std::fs::write(&dest_path, b"dst").expect("write dst");
        let source = local(&source_path);
        let dest = local(&dest_path);

        // Комментарий — бинарный plist со строкой "hello".
        let mut comment_plist = Vec::new();
        comment_plist.extend_from_slice(b"bplist00");
        comment_plist.extend_from_slice(&[0x50 | 5]);
        comment_plist.extend_from_slice(b"hello");
        let offset_table = comment_plist.len();
        comment_plist.push(8);
        let mut trailer = [0_u8; 32];
        trailer[6] = 1;
        trailer[7] = 1;
        trailer[8..16].copy_from_slice(&1_u64.to_be_bytes());
        trailer[24..32].copy_from_slice(&(offset_table as u64).to_be_bytes());
        comment_plist.extend_from_slice(&trailer);

        let script = set_comment_script(dest_path.to_str().expect("utf8"), "hello");
        let probe = Arc::new(
            MockProbe::default()
                .xattr(&source_path, TAGS_PROPERTY_NAME, b"tag-bytes")
                .xattr(&source_path, COMMENT_PROPERTY_NAME, &comment_plist)
                .apple_script(&script, Some(ScriptResult::ok(""))),
        );
        let adapter = OSXDesktopAdapter::new(probe.clone());
        adapter.post_copy(&source, &dest);
        assert_eq!(
            probe.xattr_value(&dest_path, TAGS_PROPERTY_NAME).as_deref(),
            Some(&b"tag-bytes"[..])
        );
        assert_eq!(
            probe.xattr_value(&dest_path, COMMENT_PROPERTY_NAME),
            None,
            "комментарий ставится через Finder AppleScript, а не копированием xattr"
        );
        assert_eq!(probe.apple_calls(), vec![(script.clone(), false)]);

        // Комментарий с пробелами вокруг обрезается; пустой — не ставится.
        let trimmed_script = set_comment_script(dest_path.to_str().expect("utf8"), "trimmed");
        let trimmed_plist = {
            let mut bytes = Vec::new();
            bytes.extend_from_slice(b"bplist00");
            bytes.extend_from_slice(&[0x50 | 9]);
            bytes.extend_from_slice(b"  trimmed ");
            let offset_table = bytes.len();
            bytes.push(8);
            let mut trailer = [0_u8; 32];
            trailer[6] = 1;
            trailer[7] = 1;
            trailer[8..16].copy_from_slice(&1_u64.to_be_bytes());
            trailer[24..32].copy_from_slice(&(offset_table as u64).to_be_bytes());
            bytes.extend_from_slice(&trailer);
            bytes
        };
        let trimmed_probe = Arc::new(
            MockProbe::default()
                .xattr(&source_path, COMMENT_PROPERTY_NAME, &trimmed_plist)
                .apple_script(&trimmed_script, Some(ScriptResult::ok(""))),
        );
        OSXDesktopAdapter::new(trimmed_probe.clone()).post_copy(&source, &dest);
        assert_eq!(trimmed_probe.apple_calls(), vec![(trimmed_script, false)]);

        // Пустой/пробельный комментарий и ошибка парсинга не вызывают Finder.
        let empty_comment = {
            let mut bytes = Vec::new();
            bytes.extend_from_slice(b"bplist00");
            bytes.extend_from_slice(&[0x50 | 2, b' ', b' ']);
            let offset_table = bytes.len();
            bytes.push(8);
            let mut trailer = [0_u8; 32];
            trailer[6] = 1;
            trailer[7] = 1;
            trailer[8..16].copy_from_slice(&1_u64.to_be_bytes());
            trailer[24..32].copy_from_slice(&(offset_table as u64).to_be_bytes());
            bytes.extend_from_slice(&trailer);
            bytes
        };
        let no_comment_probe = Arc::new(MockProbe::default().xattr(
            &source_path,
            COMMENT_PROPERTY_NAME,
            &empty_comment,
        ));
        OSXDesktopAdapter::new(no_comment_probe.clone()).post_copy(&source, &dest);
        assert!(no_comment_probe.apple_calls().is_empty(), "blank comment must be skipped");

        let invalid_probe = Arc::new(MockProbe::default().xattr(
            &source_path,
            COMMENT_PROPERTY_NAME,
            b"not a plist",
        ));
        OSXDesktopAdapter::new(invalid_probe.clone()).post_copy(&source, &dest);
        assert!(invalid_probe.apple_calls().is_empty(), "invalid plist must not call Finder");
        assert!(invalid_probe.xattr_writes().is_empty(), "invalid plist must not write xattr");

        // Ошибка установки комментария логируется, но не паникует.
        let failing = Arc::new(
            MockProbe::default()
                .xattr(&source_path, COMMENT_PROPERTY_NAME, &comment_plist)
                .apple_script(&script, Some(ScriptResult::failure("finder error"))),
        );
        OSXDesktopAdapter::new(failing).post_copy(&source, &dest);
    }

    #[test]
    fn post_copy__non_local_files__does_nothing() {
        let probe = Arc::new(MockProbe::default());
        let adapter = OSXDesktopAdapter::new(probe.clone());
        adapter.post_copy(&dummy("unknown://host/a"), &dummy("unknown://host/b"));
        assert!(probe.xattr_writes().is_empty(), "non-local files must be skipped");
        assert!(probe.apple_calls().is_empty(), "non-local files must be skipped");
    }

    #[test]
    fn spotlight_comment__local_file__reads_xattr() {
        let dir = TempDir::new("os-macos-comment").expect("temp dir");
        let path = dir.path().join("file.txt");
        std::fs::write(&path, b"x").expect("write");
        let valid = {
            let mut bytes = Vec::new();
            bytes.extend_from_slice(b"bplist00");
            bytes.extend_from_slice(&[0x50 | 2]);
            bytes.extend_from_slice(b"hi");
            let offset_table = bytes.len();
            bytes.push(8);
            let mut trailer = [0_u8; 32];
            trailer[6] = 1;
            trailer[7] = 1;
            trailer[8..16].copy_from_slice(&1_u64.to_be_bytes());
            trailer[24..32].copy_from_slice(&(offset_table as u64).to_be_bytes());
            bytes.extend_from_slice(&trailer);
            bytes
        };
        let probe = Arc::new(MockProbe::default().xattr(&path, COMMENT_PROPERTY_NAME, &valid));
        let adapter = OSXDesktopAdapter::new(probe);
        assert_eq!(adapter.spotlight_comment(&local(&path)).as_deref(), Some("hi"));
        assert_eq!(adapter.spotlight_comment(&local(&dir.path().join("other"))), None);
    }

    #[test]
    fn trash_provider__returns_osx_trash__implements_provider() {
        let adapter = OSXDesktopAdapter::new(Arc::new(probe_with_shell("/bin/zsh")));
        let provider = adapter.trash_provider().expect("trash provider");
        let trash = provider.get_trash();
        assert!(trash.can_empty());
        assert!(trash.can_open());
    }
}
