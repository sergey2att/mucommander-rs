//! Запуск процессов: выбор рабочего каталога, разбор строки команды и
//! обёртки `ProcessRunner`.

use std::env;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use mc_vfs::FileHandle;
use mc_vfs_local::LocalFile;

use crate::error::ProcessError;
use crate::listener::{AsyncProcessListener, ProcessListener, ProcessListenerList};
use crate::process::{AsyncProcess, Process, ProcessOptions};

/// Разделители `StringTokenizer` Java по умолчанию (`" \t\n\r\f"`).
const TOKENIZER_DELIMITERS: [char; 5] = [' ', '\t', '\n', '\r', '\u{000C}'];

/// Разбивает строку команды как `new StringTokenizer(command)` в
/// `ProcessRunner.execute(String, ...)`: по символам `" \t\n\r\f"`, без
/// кавычек и экранирования, пустые токены пропускаются.
#[must_use]
pub fn split_command(command: &str) -> Vec<String> {
    command
        .split(|ch| TOKENIZER_DELIMITERS.contains(&ch))
        .filter(|token| !token.is_empty())
        .map(str::to_owned)
        .collect()
}

/// Запуск внешних процессов (`ProcessRunner` Java-оригинала).
///
/// В отличие от Java, где это набор статических перегрузок, здесь три
/// функции: приём готовых токенов, разбор строки команды и асинхронный
/// вариант `executeAsync`.
pub struct ProcessRunner;

impl ProcessRunner {
    /// Запускает процесс (`ProcessRunner.execute(String[] tokens,
    /// AbstractFile currentDirectory, ProcessListener listener, String
    /// encoding)`).
    ///
    /// Рабочий каталог выбирается как в Java: `None` — текущий каталог
    /// процесса; не-локальный файл — домашний каталог; локальный
    /// файл-не-каталог — первый каталог среди его предков; локальный каталог —
    /// он сам.
    ///
    /// # Errors
    ///
    /// [`ProcessError::EmptyCommand`] для пустого `tokens` или
    /// [`ProcessError::Io`] при ошибке запуска/чтения текущего каталога.
    pub fn execute(
        tokens: &[String],
        current_directory: Option<&FileHandle>,
        options: &ProcessOptions,
    ) -> Result<Process, ProcessError> {
        let working_directory = resolve_working_directory(current_directory)?;
        Process::spawn(tokens, &working_directory, options)
    }

    /// Разбивает строку команды [`split_command`] и запускает процесс
    /// (`ProcessRunner.execute(String command, AbstractFile currentDirectory,
    /// ProcessListener listener, String encoding)`).
    ///
    /// # Errors
    ///
    /// [`ProcessError::EmptyCommand`] для пустой строки или
    /// [`ProcessError::Io`] при ошибке запуска/чтения текущего каталога.
    pub fn execute_command(
        command: &str,
        current_directory: Option<&FileHandle>,
        options: &ProcessOptions,
    ) -> Result<Process, ProcessError> {
        Self::execute(&split_command(command), current_directory, options)
    }

    /// Запускает процесс и возвращает [`AsyncProcess`] (`executeAsync`): по
    /// завершении [`AsyncProcess::wait`] отдаёт `None` при коде возврата `0`
    /// и `Some(вывод)` иначе; слушатель из `options.listener` (если задан)
    /// продолжает получать события.
    ///
    /// # Errors
    ///
    /// [`ProcessError::EmptyCommand`] для пустого `tokens` или
    /// [`ProcessError::Io`] при ошибке запуска/чтения текущего каталога.
    pub fn execute_async(
        tokens: &[String],
        current_directory: Option<&FileHandle>,
        options: &ProcessOptions,
    ) -> Result<AsyncProcess, ProcessError> {
        let async_listener = Arc::new(AsyncProcessListener::new());
        let listener: Arc<dyn ProcessListener> = match &options.listener {
            Some(user) => {
                let list = Arc::new(ProcessListenerList::new());
                list.add(async_listener.clone());
                list.add(Arc::clone(user));
                list
            }
            None => async_listener.clone(),
        };
        let process_options = ProcessOptions {
            listener: Some(listener),
            limits: options.limits,
            env: options.env.clone(),
        };
        let process = Self::execute(tokens, current_directory, &process_options)?;
        Ok(AsyncProcess::new(process, async_listener))
    }
}

/// Рабочий каталог процесса как в `ProcessRunner.execute` Java: `None` —
/// текущий каталог (`user.dir`), не-локальный файл — домашний каталог
/// (`user.home`).
fn resolve_working_directory(
    current_directory: Option<&FileHandle>,
) -> Result<PathBuf, ProcessError> {
    let user_dir = env::current_dir()?;
    let user_home = env::home_dir();
    Ok(resolve_directory(current_directory, &user_dir, user_home.as_deref()))
}

/// Выбор рабочего каталога по уже известным `user_dir` (`user.dir` Java) и
/// `user_home` (`user.home` Java) — чистая часть
/// [`resolve_working_directory`].
fn resolve_directory(
    current_directory: Option<&FileHandle>,
    user_dir: &Path,
    user_home: Option<&Path>,
) -> PathBuf {
    let Some(file) = current_directory else {
        return user_dir.to_path_buf();
    };
    if !file.has_ancestor_of::<LocalFile>() {
        return user_home.map_or_else(|| user_dir.to_path_buf(), Path::to_path_buf);
    }
    let mut current = Some(file.clone());
    while let Some(candidate) = current {
        if candidate.is_directory()
            && let Some(path) = local_path(&candidate)
        {
            return path;
        }
        current = candidate.parent();
    }
    // Защитный откат: локальный файл всегда имеет каталог-предка (корень —
    // каталог), в Java это ветка «This shouldn't normally happen».
    // coverage: waived: недостижимая защитная ветка (см. docs/waivers.md)
    user_dir.to_path_buf()
}

/// Путь локального файла или прокси над ним (`LocalFile::path`); `None` для
/// не-локального файла.
fn local_path(file: &FileHandle) -> Option<PathBuf> {
    let local = file.ancestor_of::<LocalFile>()?;
    local.as_any().downcast_ref::<LocalFile>().map(|local| local.path().to_path_buf())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::env::ProcessEnv;
    use mc_testkit::TempDir;
    use mc_vfs::{DummyFile, FileUrl, ProxyFile, SchemeRegistry};
    use std::fs;
    use std::sync::{Condvar, Mutex};
    use std::thread;
    use std::time::Duration;

    #[derive(Default)]
    struct Recorder {
        state: Mutex<RecorderState>,
        changed: Condvar,
    }

    #[derive(Default)]
    struct RecorderState {
        text: String,
        died: Option<i32>,
    }

    impl Recorder {
        fn text(&self) -> String {
            self.state.lock().expect("lock").text.clone()
        }

        fn wait_died(&self) -> i32 {
            let mut guard = self.state.lock().expect("lock");
            loop {
                if let Some(code) = guard.died {
                    return code;
                }
                guard = self.changed.wait(guard).expect("condvar");
            }
        }
    }

    impl ProcessListener for Recorder {
        fn process_died(&self, return_value: i32) {
            self.state.lock().expect("lock").died = Some(return_value);
            self.changed.notify_all();
        }

        fn process_output(&self, output: &str) {
            self.state.lock().expect("lock").text.push_str(output);
            self.changed.notify_all();
        }
    }

    fn local_handle(path: &Path) -> FileHandle {
        let local = LocalFile::from_path(path.to_str().expect("utf-8 path")).expect("local file");
        FileHandle::new(Arc::new(local))
    }

    fn dummy(location: &str) -> FileHandle {
        let registry = SchemeRegistry::with_builtin_handlers("");
        let url = FileUrl::parse(location, &registry).expect("url");
        FileHandle::new(Arc::new(DummyFile::new(url)))
    }

    fn options_with(recorder: &Arc<Recorder>) -> ProcessOptions {
        let listener: Arc<dyn ProcessListener> = recorder.clone();
        ProcessOptions { listener: Some(listener), ..ProcessOptions::default() }
    }

    fn wait_with_timeout(process: &Process, timeout: Duration) -> i32 {
        let process = process.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        thread::spawn(move || {
            let _ = tx.send(process.wait());
        });
        rx.recv_timeout(timeout).expect("process did not exit in time")
    }

    fn wait_async_with_timeout(process: AsyncProcess, timeout: Duration) -> Option<String> {
        let (tx, rx) = std::sync::mpsc::channel();
        thread::spawn(move || {
            let _ = tx.send(process.wait());
        });
        rx.recv_timeout(timeout).expect("async process did not finish in time")
    }

    fn assert_same_dir(printed: &str, expected: &Path) {
        let printed = fs::canonicalize(printed.trim()).expect("canonical printed");
        let expected = fs::canonicalize(expected).expect("canonical expected");
        assert_eq!(printed, expected);
    }

    fn run_pwd(directory: Option<&FileHandle>) -> String {
        let recorder = Arc::new(Recorder::default());
        let options = options_with(&recorder);
        let tokens = vec!["/bin/pwd".to_owned(), "-P".to_owned()];
        let process = ProcessRunner::execute(&tokens, directory, &options).expect("spawn pwd");
        assert_eq!(wait_with_timeout(&process, Duration::from_secs(10)), 0);
        recorder.wait_died();
        recorder.text()
    }

    #[test]
    fn split_command__whitespace__splits_like_tokenizer() {
        assert_eq!(
            split_command("  ls\t-la\n/fixture\r\u{000C}"),
            vec!["ls".to_owned(), "-la".to_owned(), "/fixture".to_owned()]
        );
        assert!(split_command("   \t\n").is_empty(), "delimiters only");
        assert!(split_command("").is_empty(), "empty command");
    }

    #[test]
    fn resolve_directory__none__uses_user_dir() {
        let resolved = resolve_directory(None, Path::new("/user/dir"), Some(Path::new("/home/u")));
        assert_eq!(resolved, PathBuf::from("/user/dir"));
    }

    #[test]
    fn resolve_directory__non_local_file__uses_home() {
        let file = dummy("unknown://host/x");
        let resolved =
            resolve_directory(Some(&file), Path::new("/user/dir"), Some(Path::new("/home/u")));
        assert_eq!(resolved, PathBuf::from("/home/u"));
    }

    #[test]
    fn resolve_directory__non_local_file_without_home__uses_user_dir() {
        let file = dummy("unknown://host/x");
        let resolved = resolve_directory(Some(&file), Path::new("/user/dir"), None);
        assert_eq!(resolved, PathBuf::from("/user/dir"));
    }

    #[test]
    fn resolve_directory__local_directory__uses_itself() {
        let dir = TempDir::new("mc-process-dir").expect("temp dir");
        let file = local_handle(dir.path());
        let resolved =
            resolve_directory(Some(&file), Path::new("/user/dir"), Some(Path::new("/h")));
        assert_eq!(resolved, dir.path());
    }

    #[test]
    fn resolve_directory__local_file__uses_parent() {
        let dir = TempDir::new("mc-process-file").expect("temp dir");
        let path = dir.path().join("note.txt");
        fs::write(&path, b"x").expect("write");
        let file = local_handle(&path);
        let resolved =
            resolve_directory(Some(&file), Path::new("/user/dir"), Some(Path::new("/h")));
        assert_eq!(resolved, dir.path());
    }

    #[test]
    fn resolve_directory__proxy_over_local_directory__uses_proxied_path() {
        let dir = TempDir::new("mc-process-proxy").expect("temp dir");
        let proxy = FileHandle::new(Arc::new(ProxyFile::new(local_handle(dir.path()))));
        let resolved =
            resolve_directory(Some(&proxy), Path::new("/user/dir"), Some(Path::new("/h")));
        assert_eq!(resolved, dir.path());
    }

    #[test]
    fn resolve_working_directory__none__uses_current_dir() {
        let resolved = resolve_working_directory(None).expect("dir");
        assert_eq!(resolved, env::current_dir().expect("cwd"));
    }

    #[test]
    fn resolve_working_directory__non_local_file__uses_home() {
        let file = dummy("unknown://host/x");
        let resolved = resolve_working_directory(Some(&file)).expect("dir");
        assert_eq!(resolved, env::home_dir().expect("home"));
    }

    #[test]
    fn execute__no_directory__runs_in_current_dir() {
        let recorder = Arc::new(Recorder::default());
        let options = options_with(&recorder);
        let tokens = vec!["/bin/pwd".to_owned(), "-P".to_owned()];
        let process = ProcessRunner::execute(&tokens, None, &options).expect("spawn");
        assert_eq!(wait_with_timeout(&process, Duration::from_secs(10)), 0);
        recorder.wait_died();
        assert_same_dir(&recorder.text(), &env::current_dir().expect("cwd"));
    }

    #[test]
    fn execute__local_directory__runs_in_it() {
        let dir = TempDir::new("mc-process-exec-dir").expect("temp dir");
        let handle = local_handle(dir.path());
        let printed = run_pwd(Some(&handle));
        assert_same_dir(&printed, dir.path());
    }

    #[test]
    fn execute__non_local_file__runs_in_home() {
        let file = dummy("unknown://host/x");
        let printed = run_pwd(Some(&file));
        assert_same_dir(&printed, &env::home_dir().expect("home"));
    }

    #[test]
    fn execute__local_file__runs_in_parent() {
        let dir = TempDir::new("mc-process-exec-file").expect("temp dir");
        let path = dir.path().join("note.txt");
        fs::write(&path, b"x").expect("write");
        let handle = local_handle(&path);
        let printed = run_pwd(Some(&handle));
        assert_same_dir(&printed, dir.path());
    }

    #[test]
    fn execute__empty_tokens__returns_empty_command_error() {
        let result = ProcessRunner::execute(&[], None, &ProcessOptions::default());
        assert!(matches!(result, Err(ProcessError::EmptyCommand)));
    }

    #[test]
    fn execute__env_option__passed_to_child() {
        let recorder = Arc::new(Recorder::default());
        let listener: Arc<dyn ProcessListener> = recorder.clone();
        let options = ProcessOptions {
            listener: Some(listener),
            env: ProcessEnv::inherit().with("MC_PROCESS_RUNNER", "yes"),
            ..ProcessOptions::default()
        };
        let tokens = vec![
            "/bin/sh".to_owned(),
            "-c".to_owned(),
            "printf '%s' \"$MC_PROCESS_RUNNER\"".to_owned(),
        ];
        let process = ProcessRunner::execute(&tokens, None, &options).expect("spawn");
        assert_eq!(wait_with_timeout(&process, Duration::from_secs(10)), 0);
        recorder.wait_died();
        assert_eq!(recorder.text(), "yes");
    }

    #[test]
    fn execute_command__empty_string__returns_empty_command_error() {
        let result = ProcessRunner::execute_command("   ", None, &ProcessOptions::default());
        assert!(matches!(result, Err(ProcessError::EmptyCommand)));
    }

    #[test]
    fn execute_command__multiple_spaces__splits_and_runs() {
        let recorder = Arc::new(Recorder::default());
        let options = options_with(&recorder);
        let process =
            ProcessRunner::execute_command("/bin/echo  a\tb", None, &options).expect("spawn");
        assert_eq!(wait_with_timeout(&process, Duration::from_secs(10)), 0);
        recorder.wait_died();
        assert_eq!(recorder.text(), "a b\n");
    }

    #[test]
    fn execute_command__quotes_are_not_special__like_string_tokenizer() {
        let recorder = Arc::new(Recorder::default());
        let options = options_with(&recorder);
        let process =
            ProcessRunner::execute_command("/bin/echo 'a b'", None, &options).expect("spawn");
        assert_eq!(wait_with_timeout(&process, Duration::from_secs(10)), 0);
        recorder.wait_died();
        assert_eq!(recorder.text(), "'a b'\n");
    }

    #[test]
    fn execute_async__exit_zero__returns_none() {
        let tokens = vec!["/bin/sh".to_owned(), "-c".to_owned(), "printf ok".to_owned()];
        let process =
            ProcessRunner::execute_async(&tokens, None, &ProcessOptions::default()).expect("spawn");
        assert_eq!(wait_async_with_timeout(process, Duration::from_secs(10)), None);
    }

    #[test]
    fn execute_async__exit_nonzero__returns_trimmed_output() {
        let tokens =
            vec!["/bin/sh".to_owned(), "-c".to_owned(), "echo '  boom  '; exit 2".to_owned()];
        let process =
            ProcessRunner::execute_async(&tokens, None, &ProcessOptions::default()).expect("spawn");
        assert_eq!(
            wait_async_with_timeout(process, Duration::from_secs(10)).as_deref(),
            Some("boom")
        );
    }

    #[test]
    fn execute_async__user_listener__also_receives_events() {
        let recorder = Arc::new(Recorder::default());
        let options = options_with(&recorder);
        let tokens = vec!["/bin/sh".to_owned(), "-c".to_owned(), "printf hi; exit 1".to_owned()];
        let process = ProcessRunner::execute_async(&tokens, None, &options).expect("spawn");
        assert_eq!(
            wait_async_with_timeout(process, Duration::from_secs(10)).as_deref(),
            Some("hi")
        );
        assert_eq!(recorder.wait_died(), 1);
        assert_eq!(recorder.text(), "hi");
    }

    #[test]
    fn execute_async__cancelled__returns_empty_output_for_killed_process() {
        let tokens = vec!["sleep".to_owned(), "5".to_owned()];
        let process =
            ProcessRunner::execute_async(&tokens, None, &ProcessOptions::default()).expect("spawn");
        process.cancel();
        assert!(process.process().is_cancelled());
        let output = wait_async_with_timeout(process, Duration::from_secs(10));
        assert_eq!(output.as_deref(), Some(""));
    }

    #[test]
    fn execute_async__empty_tokens__returns_empty_command_error() {
        let result = ProcessRunner::execute_async(&[], None, &ProcessOptions::default());
        assert!(matches!(result, Err(ProcessError::EmptyCommand)));
    }
}
