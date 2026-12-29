//! Запущенный внешний процесс (`AbstractProcess`/`LocalProcess`) и его
//! фоновый монитор вывода (`ProcessOutputMonitor`).

use std::io::{self, Read, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, Command, ExitStatus, Stdio};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use mc_vfs::IO_BUFFER_SIZE;

use crate::env::ProcessEnv;
use crate::error::ProcessError;
use crate::limits::ProcessLimits;
use crate::listener::{AsyncProcessListener, ProcessListener};

/// Интервал опроса процесса, закрывшего свои потоки вывода раньше
/// завершения (`try_wait` + `Condvar::wait_timeout`): в обычном случае процесс
/// к моменту EOF уже завершён и опрос не нужен.
const REAP_POLL_INTERVAL: Duration = Duration::from_millis(10);

/// Параметры запуска внешнего процесса (расширение Java-оригинала: слушатель,
/// лимиты и окружение передаются явно).
#[derive(Clone, Default)]
pub struct ProcessOptions {
    /// Слушатель событий процесса; `None` — вывод вычитывается и
    /// отбрасывается (поток всё равно опустошается, чтобы процесс не встал на
    /// трубе).
    pub listener: Option<Arc<dyn ProcessListener>>,
    /// Лимиты времени работы и объёма вывода.
    pub limits: ProcessLimits,
    /// Окружение дочернего процесса.
    pub env: ProcessEnv,
}

struct Inner {
    pid: u32,
    state: Mutex<State>,
    changed: Condvar,
}

struct State {
    child: Option<Child>,
    exit_code: Option<i32>,
    cancelled: bool,
    timed_out: bool,
    output_truncated: bool,
}

impl Inner {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn wait_changed<'a>(&self, guard: MutexGuard<'a, State>) -> MutexGuard<'a, State> {
        self.changed.wait(guard).unwrap_or_else(PoisonError::into_inner)
    }

    fn wait_timeout<'a>(&self, guard: MutexGuard<'a, State>) -> MutexGuard<'a, State> {
        self.changed
            .wait_timeout(guard, REAP_POLL_INTERVAL)
            .unwrap_or_else(PoisonError::into_inner)
            .0
    }
}

/// Запущенный внешний процесс.
///
/// Аналог `AbstractProcess`/`LocalProcess`: stdout и stderr объединены в один
/// поток (как `redirectErrorStream(true)` в `LocalProcess`), вывод вычитывается
/// в фоновом потоке-мониторе (защита от взаимной блокировки на трубах),
/// поддерживаются ожидание кода возврата, отмена, лимиты и запись в stdin.
#[derive(Clone)]
pub struct Process {
    inner: Arc<Inner>,
    stdin: Arc<Mutex<Option<ChildStdin>>>,
}

impl Process {
    /// Запускает процесс `tokens[0] tokens[1..]` в каталоге
    /// `working_directory` (аналог конструктора `LocalProcess`).
    ///
    /// # Errors
    ///
    /// [`ProcessError::EmptyCommand`] для пустого списка токенов,
    /// [`ProcessError::Io`] при создании каналов или запуске процесса.
    pub fn spawn(
        tokens: &[String],
        working_directory: &Path,
        options: &ProcessOptions,
    ) -> Result<Self, ProcessError> {
        let [program, args @ ..] = tokens else {
            return Err(ProcessError::EmptyCommand);
        };
        let (reader, writer) = io::pipe()?;
        let stderr_writer = writer.try_clone()?;
        // std::process::Command хранит Stdio-хэндлы до своего Drop: родительские
        // концы трубы должны закрыться до старта монитора, иначе он не увидит EOF.
        let mut child = {
            let mut command = Command::new(program);
            command
                .args(args)
                .current_dir(working_directory)
                .stdin(Stdio::piped())
                .stdout(Stdio::from(writer))
                .stderr(Stdio::from(stderr_writer));
            options.env.apply(&mut command);
            command.spawn()?
        };
        let stdin = child.stdin.take();
        let inner = Arc::new(Inner {
            pid: child.id(),
            state: Mutex::new(State {
                child: Some(child),
                exit_code: None,
                cancelled: false,
                timed_out: false,
                output_truncated: false,
            }),
            changed: Condvar::new(),
        });
        spawn_monitor(
            reader,
            Arc::clone(&inner),
            options.listener.clone(),
            options.limits.max_output,
        );
        if let Some(timeout) = options.limits.timeout {
            spawn_timeout_watchdog(Arc::clone(&inner), timeout);
        }
        Ok(Self { inner, stdin: Arc::new(Mutex::new(stdin)) })
    }

    /// Идентификатор процесса (`LocalProcess` его не отдаёт; нужен для
    /// диагностики и платформенных интеграций).
    #[must_use]
    pub fn pid(&self) -> u32 {
        self.inner.pid
    }

    /// Блокирующее ожидание завершения процесса; возвращает код возврата
    /// (`AbstractProcess.waitFor`). Для убитого сигналом процесса — `128 +
    /// сигнал` (как `Process.exitValue()` в Java).
    #[must_use]
    pub fn wait(&self) -> i32 {
        let mut state = self.inner.lock();
        loop {
            if let Some(code) = state.exit_code {
                return code;
            }
            state = self.inner.wait_changed(state);
        }
    }

    /// Уже известный код возврата (`None`, пока процесс жив; в Java
    /// `exitValue()` бросал `IllegalThreadStateException`).
    #[must_use]
    pub fn exit_code(&self) -> Option<i32> {
        self.inner.lock().exit_code
    }

    /// Отменяет процесс: убивает его (`Child::kill`, `SIGKILL`) и помечает
    /// `cancelled`. Для уже завершившегося процесса — без эффекта.
    pub fn cancel(&self) {
        let mut state = self.inner.lock();
        if state.exit_code.is_some() {
            return;
        }
        if let Some(child) = state.child.as_mut()
            && child.kill().is_ok()
        {
            state.cancelled = true;
        }
        drop(state);
        self.inner.changed.notify_all();
    }

    /// Был ли процесс отменён через [`Process::cancel`].
    #[must_use]
    pub fn is_cancelled(&self) -> bool {
        self.inner.lock().cancelled
    }

    /// Сработал ли лимит времени (`ProcessLimits::timeout`).
    #[must_use]
    pub fn timed_out(&self) -> bool {
        self.inner.lock().timed_out
    }

    /// Превышен ли лимит объёма вывода (`ProcessLimits::max_output`).
    #[must_use]
    pub fn output_truncated(&self) -> bool {
        self.inner.lock().output_truncated
    }

    /// Пишет данные в stdin процесса и сбрасывает буфер
    /// (`getOutputStream().write` + `flush`).
    ///
    /// # Errors
    ///
    /// [`ProcessError::Io`], если stdin уже закрыт или запись не удалась.
    pub fn write_stdin(&self, data: &[u8]) -> Result<(), ProcessError> {
        let mut guard = self.stdin.lock().unwrap_or_else(PoisonError::into_inner);
        let stdin = guard
            .as_mut()
            .ok_or_else(|| io::Error::new(io::ErrorKind::BrokenPipe, "process stdin is closed"))?;
        stdin.write_all(data)?;
        stdin.flush()?;
        drop(guard);
        Ok(())
    }

    /// Закрывает stdin процесса (`OutputStream.close`): потомок получает EOF.
    pub fn close_stdin(&self) {
        let mut guard = self.stdin.lock().unwrap_or_else(PoisonError::into_inner);
        *guard = None;
    }
}

/// Результат [`crate::ProcessRunner::execute_async`]: процесс и слушатель,
/// собирающий вывод для сообщения об ошибке.
pub struct AsyncProcess {
    process: Process,
    listener: Arc<AsyncProcessListener>,
}

impl AsyncProcess {
    pub(crate) const fn new(process: Process, listener: Arc<AsyncProcessListener>) -> Self {
        Self { process, listener }
    }

    /// Доступ к запущенному процессу (отмена, ожидание кода возврата).
    #[must_use]
    pub const fn process(&self) -> &Process {
        &self.process
    }

    /// Отменяет процесс (см. [`Process::cancel`]).
    pub fn cancel(&self) {
        self.process.cancel();
    }

    /// Блокирующее ожидание результата (`CompletionStage<Optional<String>>`):
    /// `None` при коде возврата `0`, иначе `Some(вывод)` без крайних символов
    /// `<= U+0020`.
    #[must_use]
    pub fn wait(self) -> Option<String> {
        self.listener.wait()
    }
}

/// Запускает поток-монитор: вычитывает объединённый вывод, дожидается
/// завершения процесса и уведомляет слушателя (`ProcessOutputMonitor`).
fn spawn_monitor(
    mut reader: io::PipeReader,
    inner: Arc<Inner>,
    listener: Option<Arc<dyn ProcessListener>>,
    max_output: Option<usize>,
) {
    thread::spawn(move || {
        let (pump_result, truncated) = pump_output(&mut reader, listener.as_deref(), max_output);
        drop(reader);
        if truncated {
            inner.lock().output_truncated = true;
        }
        // Ошибка чтения (как IOException в Java) не мешает дождаться процесса.
        let _ = pump_result;
        let code = reap_child(&inner);
        if let Some(listener) = listener {
            listener.process_died(code);
        }
    });
}

/// Читает поток вывода до EOF или ошибки и передаёт байты и декодированный
/// текст слушателю (`ProcessOutputMonitor.run`). Возвращает результат чтения
/// и признак усечения по `max_output`.
fn pump_output(
    reader: &mut impl Read,
    listener: Option<&dyn ProcessListener>,
    max_output: Option<usize>,
) -> (io::Result<()>, bool) {
    let mut buffer = vec![0_u8; IO_BUFFER_SIZE];
    let mut delivered = 0_usize;
    let mut truncated = false;
    loop {
        let read = match reader.read(&mut buffer) {
            Ok(0) => return (Ok(()), truncated),
            Ok(read) => read,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return (Err(error), truncated),
        };
        let Some(listener) = listener else {
            continue;
        };
        let allowed = max_output.map_or(read, |limit| read.min(limit.saturating_sub(delivered)));
        if allowed > 0 {
            let chunk = &buffer[..allowed];
            listener.process_output_bytes(chunk);
            listener.process_output(&String::from_utf8_lossy(chunk));
            delivered += allowed;
        }
        if allowed < read {
            truncated = true;
        }
    }
}

/// Дожидается завершения дочернего процесса и публикует код возврата
/// (`ProcessOutputMonitor` вызывает `process.waitFor()` после закрытия потока).
///
/// Опрос через `try_wait` нужен только процессу, закрывшему потоки вывода
/// раньше собственного завершения; отмена и лимит времени будят ожидание
/// через `Condvar`.
fn reap_child(inner: &Inner) -> i32 {
    let mut state = inner.lock();
    loop {
        if let Some(code) = state.exit_code {
            return code;
        }
        let status = state.child.as_mut().and_then(|child| child.try_wait().ok()).flatten();
        if let Some(status) = status {
            let code = exit_code(status);
            state.exit_code = Some(code);
            state.child = None;
            inner.changed.notify_all();
            return code;
        }
        state = inner.wait_timeout(state);
    }
}

/// Код возврата в представлении Java (`Process.exitValue()`): для убитого
/// сигналом процесса — `128 + сигнал`.
fn exit_code(status: ExitStatus) -> i32 {
    if let Some(code) = status.code() {
        return code;
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        status.signal().map_or(-1, |signal| 128 + signal)
    }
    #[cfg(not(unix))]
    {
        -1
    }
}

/// Убивает процесс по истечении лимита времени и помечает `timed_out`.
fn kill_for_timeout(inner: &Inner) {
    let mut state = inner.lock();
    if let Some(child) = state.child.as_mut()
        && child.kill().is_ok()
    {
        state.timed_out = true;
    }
    drop(state);
    inner.changed.notify_all();
}

/// Поток-сторож лимита времени: убивает процесс по истечении `timeout` и
/// помечает `timed_out`; завершается досрочно, когда процесс уже вышел.
fn spawn_timeout_watchdog(inner: Arc<Inner>, timeout: Duration) {
    // Недостижимо далёкий лимит (переполнение Instant) — фактически без таймаута.
    let Some(deadline) = Instant::now().checked_add(timeout) else {
        return;
    };
    thread::spawn(move || {
        let mut state = inner.lock();
        loop {
            if state.exit_code.is_some() {
                return;
            }
            let now = Instant::now();
            if now >= deadline {
                drop(state);
                kill_for_timeout(&inner);
                return;
            }
            let (guard, _) = inner
                .changed
                .wait_timeout(state, deadline - now)
                .unwrap_or_else(PoisonError::into_inner);
            state = guard;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use mc_testkit::TempDir;
    use std::io::Cursor;
    use std::sync::mpsc;

    #[derive(Default)]
    struct Collector {
        state: Mutex<CollectorState>,
        changed: Condvar,
    }

    #[derive(Default)]
    struct CollectorState {
        raw: Vec<u8>,
        text: String,
        died: Option<i32>,
    }

    impl Collector {
        fn raw(&self) -> Vec<u8> {
            self.state.lock().expect("lock").raw.clone()
        }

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

    impl ProcessListener for Collector {
        fn process_died(&self, return_value: i32) {
            self.state.lock().expect("lock").died = Some(return_value);
            self.changed.notify_all();
        }

        fn process_output(&self, output: &str) {
            self.state.lock().expect("lock").text.push_str(output);
            self.changed.notify_all();
        }

        fn process_output_bytes(&self, buffer: &[u8]) {
            self.state.lock().expect("lock").raw.extend_from_slice(buffer);
        }
    }

    fn shell(script: &str) -> Vec<String> {
        vec!["/bin/sh".to_owned(), "-c".to_owned(), script.to_owned()]
    }

    fn program(name: &str, args: &[&str]) -> Vec<String> {
        let mut tokens = vec![name.to_owned()];
        tokens.extend(args.iter().map(|arg| (*arg).to_owned()));
        tokens
    }

    fn temp_cwd() -> TempDir {
        TempDir::new("mc-process").expect("temp dir")
    }

    fn wait_with_timeout(process: &Process, timeout: Duration) -> i32 {
        let process = process.clone();
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            let _ = tx.send(process.wait());
        });
        rx.recv_timeout(timeout).expect("process did not exit in time")
    }

    fn options_with(listener: Arc<dyn ProcessListener>) -> ProcessOptions {
        ProcessOptions { listener: Some(listener), ..ProcessOptions::default() }
    }

    #[test]
    fn default_options__fields__empty() {
        let options = ProcessOptions::default();
        assert!(options.listener.is_none());
        assert_eq!(options.limits, ProcessLimits::default());
        assert_eq!(options.env, ProcessEnv::default());
    }

    #[test]
    fn spawn__empty_tokens__returns_empty_command_error() {
        let dir = temp_cwd();
        let result = Process::spawn(&[], dir.path(), &ProcessOptions::default());
        assert!(matches!(result, Err(ProcessError::EmptyCommand)));
    }

    #[test]
    fn spawn__missing_program__returns_io_error() {
        let dir = temp_cwd();
        let tokens = vec!["/nonexistent/mc-process-missing".to_owned()];
        let result = Process::spawn(&tokens, dir.path(), &ProcessOptions::default());
        match result {
            Err(ProcessError::Io(error)) => assert_eq!(error.kind(), io::ErrorKind::NotFound),
            _ => panic!("expected I/O error"),
        }
    }

    #[test]
    fn spawn__missing_working_directory__returns_io_error() {
        let dir = temp_cwd();
        let missing = dir.path().join("missing");
        let tokens = shell("exit 0");
        let result = Process::spawn(&tokens, &missing, &ProcessOptions::default());
        match result {
            Err(ProcessError::Io(error)) => assert_eq!(error.kind(), io::ErrorKind::NotFound),
            _ => panic!("expected I/O error"),
        }
    }

    #[test]
    fn spawn__output_and_exit__merges_stderr_and_notifies_listener() {
        let dir = temp_cwd();
        let collector = Arc::new(Collector::default());
        let listener: Arc<dyn ProcessListener> = collector.clone();
        let options = options_with(listener);
        let process =
            Process::spawn(&shell("echo out; echo err >&2; exit 3"), dir.path(), &options)
                .expect("spawn");
        assert!(process.pid() > 0);
        assert_eq!(wait_with_timeout(&process, Duration::from_secs(10)), 3);
        assert_eq!(process.exit_code(), Some(3));
        assert_eq!(collector.wait_died(), 3);
        let raw = String::from_utf8(collector.raw()).expect("utf-8");
        assert_eq!(raw, "out\nerr\n");
        assert_eq!(collector.text(), raw);
        assert!(!process.is_cancelled());
        assert!(!process.timed_out());
        assert!(!process.output_truncated());
    }

    #[test]
    fn spawn__no_listener__discards_output_and_reaps() {
        let dir = temp_cwd();
        let process =
            Process::spawn(&shell("printf abc; exit 2"), dir.path(), &ProcessOptions::default())
                .expect("spawn");
        assert_eq!(wait_with_timeout(&process, Duration::from_secs(10)), 2);
        assert_eq!(process.exit_code(), Some(2));
    }

    #[test]
    fn exit_code__while_running__none() {
        let dir = temp_cwd();
        let process =
            Process::spawn(&program("sleep", &["5"]), dir.path(), &ProcessOptions::default())
                .expect("spawn");
        assert_eq!(process.exit_code(), None);
        process.cancel();
        assert_eq!(wait_with_timeout(&process, Duration::from_secs(10)), 137);
        assert_eq!(process.exit_code(), Some(137));
    }

    #[test]
    fn wait__multiple_threads__all_receive_exit_code() {
        let dir = temp_cwd();
        let process =
            Process::spawn(&shell("sleep 0.1; exit 7"), dir.path(), &ProcessOptions::default())
                .expect("spawn");
        thread::scope(|scope| {
            let first = scope.spawn(|| process.wait());
            let second = scope.spawn(|| process.wait());
            assert_eq!(first.join().expect("first"), 7);
            assert_eq!(second.join().expect("second"), 7);
        });
    }

    #[test]
    fn exit_code__signal_terminated__returns_128_plus_signal() {
        let dir = temp_cwd();
        let process =
            Process::spawn(&shell("kill -TERM $$"), dir.path(), &ProcessOptions::default())
                .expect("spawn");
        assert_eq!(wait_with_timeout(&process, Duration::from_secs(10)), 143);
    }

    #[test]
    fn cancel__running_process__kills_and_marks_cancelled() {
        let dir = temp_cwd();
        let process =
            Process::spawn(&program("sleep", &["5"]), dir.path(), &ProcessOptions::default())
                .expect("spawn");
        process.cancel();
        assert!(process.is_cancelled());
        assert_eq!(wait_with_timeout(&process, Duration::from_secs(10)), 137);
        assert!(!process.timed_out());
        assert_eq!(process.exit_code(), Some(137));
    }

    #[test]
    fn cancel__twice__idempotent() {
        let dir = temp_cwd();
        let process =
            Process::spawn(&program("sleep", &["5"]), dir.path(), &ProcessOptions::default())
                .expect("spawn");
        process.cancel();
        process.cancel();
        assert!(process.is_cancelled());
        assert_eq!(wait_with_timeout(&process, Duration::from_secs(10)), 137);
    }

    #[test]
    fn cancel__finished_process__has_no_effect() {
        let dir = temp_cwd();
        let process = Process::spawn(&shell("exit 0"), dir.path(), &ProcessOptions::default())
            .expect("spawn");
        assert_eq!(wait_with_timeout(&process, Duration::from_secs(10)), 0);
        process.cancel();
        assert!(!process.is_cancelled());
        assert_eq!(process.exit_code(), Some(0));
    }

    #[test]
    fn write_stdin__data__delivered_to_process() {
        let dir = temp_cwd();
        let collector = Arc::new(Collector::default());
        let listener: Arc<dyn ProcessListener> = collector.clone();
        let process =
            Process::spawn(&program("/bin/cat", &[]), dir.path(), &options_with(listener))
                .expect("spawn");
        process.write_stdin(b"hello stdin\n").expect("write");
        process.close_stdin();
        process.close_stdin();
        assert_eq!(wait_with_timeout(&process, Duration::from_secs(10)), 0);
        assert_eq!(collector.wait_died(), 0);
        assert_eq!(collector.text(), "hello stdin\n");
    }

    #[test]
    fn write_stdin__after_close__returns_broken_pipe_error() {
        let dir = temp_cwd();
        let process = Process::spawn(&shell("exit 0"), dir.path(), &ProcessOptions::default())
            .expect("spawn");
        process.close_stdin();
        match process.write_stdin(b"late") {
            Err(ProcessError::Io(error)) => {
                assert_eq!(error.kind(), io::ErrorKind::BrokenPipe);
            }
            other => panic!("expected broken pipe error, got {other:?}"),
        }
        assert_eq!(wait_with_timeout(&process, Duration::from_secs(10)), 0);
    }

    #[test]
    fn timeout__exceeded__kills_process_and_marks_timed_out() {
        let dir = temp_cwd();
        let options = ProcessOptions {
            limits: ProcessLimits {
                timeout: Some(Duration::from_millis(100)),
                ..Default::default()
            },
            ..ProcessOptions::default()
        };
        let process =
            Process::spawn(&program("sleep", &["5"]), dir.path(), &options).expect("spawn");
        let started = Instant::now();
        let code = wait_with_timeout(&process, Duration::from_secs(10));
        assert_eq!(code, 137);
        assert!(started.elapsed() < Duration::from_secs(5));
        assert!(process.timed_out());
        assert!(!process.is_cancelled());
    }

    #[test]
    fn timeout__not_exceeded__process_finishes_normally() {
        let dir = temp_cwd();
        let options = ProcessOptions {
            limits: ProcessLimits { timeout: Some(Duration::from_secs(10)), ..Default::default() },
            ..ProcessOptions::default()
        };
        let process = Process::spawn(&shell("exit 0"), dir.path(), &options).expect("spawn");
        assert_eq!(wait_with_timeout(&process, Duration::from_secs(10)), 0);
        assert!(!process.timed_out());
    }

    #[test]
    fn timeout__duration_max__acts_as_no_timeout() {
        let dir = temp_cwd();
        let options = ProcessOptions {
            limits: ProcessLimits { timeout: Some(Duration::MAX), ..Default::default() },
            ..ProcessOptions::default()
        };
        let process = Process::spawn(&shell("exit 0"), dir.path(), &options).expect("spawn");
        assert_eq!(wait_with_timeout(&process, Duration::from_secs(10)), 0);
        assert!(!process.timed_out());
    }

    #[test]
    fn limits__max_output_exceeded__delivers_prefix_and_marks_truncated() {
        let dir = temp_cwd();
        let collector = Arc::new(Collector::default());
        let listener: Arc<dyn ProcessListener> = collector.clone();
        let options = ProcessOptions {
            listener: Some(listener),
            limits: ProcessLimits { max_output: Some(4), ..Default::default() },
            ..ProcessOptions::default()
        };
        let process =
            Process::spawn(&shell("printf abcdefghij"), dir.path(), &options).expect("spawn");
        assert_eq!(wait_with_timeout(&process, Duration::from_secs(10)), 0);
        assert_eq!(collector.wait_died(), 0);
        assert_eq!(collector.raw(), b"abcd");
        assert_eq!(collector.text(), "abcd");
        assert!(process.output_truncated());
    }

    #[test]
    fn limits__max_output_exact__not_truncated() {
        let dir = temp_cwd();
        let collector = Arc::new(Collector::default());
        let listener: Arc<dyn ProcessListener> = collector.clone();
        let options = ProcessOptions {
            listener: Some(listener),
            limits: ProcessLimits { max_output: Some(3), ..Default::default() },
            ..ProcessOptions::default()
        };
        let process = Process::spawn(&shell("printf abc"), dir.path(), &options).expect("spawn");
        assert_eq!(wait_with_timeout(&process, Duration::from_secs(10)), 0);
        assert_eq!(collector.wait_died(), 0);
        assert_eq!(collector.raw(), b"abc");
        assert!(!process.output_truncated());
    }

    #[test]
    fn limits__max_output_zero__delivers_nothing_and_truncated() {
        let dir = temp_cwd();
        let collector = Arc::new(Collector::default());
        let listener: Arc<dyn ProcessListener> = collector.clone();
        let options = ProcessOptions {
            listener: Some(listener),
            limits: ProcessLimits { max_output: Some(0), ..Default::default() },
            ..ProcessOptions::default()
        };
        let process = Process::spawn(&shell("printf abc"), dir.path(), &options).expect("spawn");
        assert_eq!(wait_with_timeout(&process, Duration::from_secs(10)), 0);
        assert_eq!(collector.wait_died(), 0);
        assert!(collector.raw().is_empty(), "limit zero delivers nothing");
        assert!(process.output_truncated());
    }

    #[test]
    fn spawn__streams_closed_before_exit__reaps_by_polling() {
        let dir = temp_cwd();
        let collector = Arc::new(Collector::default());
        let listener: Arc<dyn ProcessListener> = collector.clone();
        let options = options_with(listener);
        let process =
            Process::spawn(&shell("exec 1>&- 2>&-; sleep 0.1; exit 4"), dir.path(), &options)
                .expect("spawn");
        assert_eq!(wait_with_timeout(&process, Duration::from_secs(10)), 4);
        assert_eq!(collector.wait_died(), 4);
        assert!(collector.raw().is_empty(), "no output expected");
    }

    fn inert_inner(exit_code: Option<i32>) -> Arc<Inner> {
        Arc::new(Inner {
            pid: 0,
            state: Mutex::new(State {
                child: None,
                exit_code,
                cancelled: false,
                timed_out: false,
                output_truncated: false,
            }),
            changed: Condvar::new(),
        })
    }

    #[test]
    fn reap_child__published_exit_code__returns_it_without_child() {
        let inner = inert_inner(Some(5));
        assert_eq!(reap_child(&inner), 5);
    }

    #[test]
    fn kill_for_timeout__without_child__keeps_timed_out_false() {
        let inner = inert_inner(None);
        kill_for_timeout(&inner);
        assert!(!inner.lock().timed_out);
    }

    struct InterruptOnce {
        data: Vec<u8>,
        position: usize,
        interrupted: bool,
    }

    impl Read for InterruptOnce {
        fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
            if !self.interrupted {
                self.interrupted = true;
                return Err(io::Error::new(io::ErrorKind::Interrupted, "eintr"));
            }
            let remaining = &self.data[self.position..];
            let count = remaining.len().min(buffer.len());
            buffer[..count].copy_from_slice(&remaining[..count]);
            self.position += count;
            Ok(count)
        }
    }

    struct FailingReader;

    impl Read for FailingReader {
        fn read(&mut self, _buffer: &mut [u8]) -> io::Result<usize> {
            Err(io::Error::other("read failed"))
        }
    }

    #[test]
    fn pump_output__chunks__delivers_bytes_then_text() {
        let mut reader = Cursor::new(b"hello".to_vec());
        let collector = Collector::default();
        let (result, truncated) = pump_output(&mut reader, Some(&collector), None);
        assert!(result.is_ok());
        assert!(!truncated);
        assert_eq!(collector.raw(), b"hello");
        assert_eq!(collector.text(), "hello");
    }

    #[test]
    fn pump_output__no_listener__drains_without_callbacks() {
        let mut reader = Cursor::new(b"hello".to_vec());
        let (result, truncated) = pump_output(&mut reader, None, Some(2));
        assert!(result.is_ok());
        assert!(!truncated);
    }

    #[test]
    fn pump_output__max_output__limits_delivery_and_marks_truncated() {
        let mut reader = Cursor::new(b"abcdefghij".to_vec());
        let collector = Collector::default();
        let (result, truncated) = pump_output(&mut reader, Some(&collector), Some(4));
        assert!(result.is_ok());
        assert!(truncated);
        assert_eq!(collector.raw(), b"abcd");
        assert_eq!(collector.text(), "abcd");
    }

    #[test]
    fn pump_output__interrupted_read__retries_until_eof() {
        let mut reader = InterruptOnce { data: b"data".to_vec(), position: 0, interrupted: false };
        let collector = Collector::default();
        let (result, truncated) = pump_output(&mut reader, Some(&collector), None);
        assert!(result.is_ok());
        assert!(!truncated);
        assert_eq!(collector.raw(), b"data");
    }

    #[test]
    fn pump_output__read_error__returns_error() {
        let mut reader = FailingReader;
        let collector = Collector::default();
        let (result, truncated) = pump_output(&mut reader, Some(&collector), None);
        assert!(result.is_err());
        assert!(!truncated);
    }

    #[test]
    fn pump_output__invalid_utf8__text_uses_replacement_char() {
        let mut reader = Cursor::new(vec![0xff, b'a']);
        let collector = Collector::default();
        let (result, _) = pump_output(&mut reader, Some(&collector), None);
        assert!(result.is_ok());
        assert_eq!(collector.raw(), vec![0xff, b'a']);
        assert_eq!(collector.text(), "\u{FFFD}a");
    }
}
