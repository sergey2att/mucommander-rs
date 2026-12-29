//! Запуск внешних процессов порта muCommander — порт
//! `mucommander-process` (этап 8.2).
//!
//! Крейт переносит:
//!
//! - [`listener`] — трейт [`ProcessListener`] (`process_died`,
//!   `process_output`, `process_output_bytes`), [`ProcessListenerList`]
//!   (трансляция событий нескольким слушателям) и [`AsyncProcessListener`]
//!   (накопление вывода для `execute_async`);
//! - [`process`] — [`Process`] (`AbstractProcess`/`LocalProcess`): запуск
//!   команды, объединение stdout и stderr в один поток
//!   (`redirectErrorStream(true)`), фоновый поток-монитор вывода, ожидание
//!   кода возврата, запись в stdin и отмена; [`AsyncProcess`] — результат
//!   [`ProcessRunner::execute_async`];
//! - [`runner`] — [`ProcessRunner`]: выбор рабочего каталога как в
//!   Java-оригинале (текущий каталог, домашний для не-локальных файлов,
//!   первый каталог-предок для локального файла), [`split_command`]
//!   (`StringTokenizer` для строкового варианта `execute`), запуск
//!   [`execute`](ProcessRunner::execute),
//!   [`execute_command`](ProcessRunner::execute_command) и
//!   [`execute_async`](ProcessRunner::execute_async);
//! - [`env`] — [`ProcessEnv`]: наследование, очистка, установка и удаление
//!   переменных окружения дочернего процесса;
//! - [`limits`] — [`ProcessLimits`]: лимит времени выполнения и лимит объёма
//!   вывода, доставляемого слушателю;
//! - [`error`] — [`ProcessError`].
//!
//! Отличия от Java-оригинала (подробности — в `docs/BACKLOG.md`):
//!
//! - нет глобального статического API: параметры запуска собраны в
//!   [`ProcessOptions`], рабочий каталог разрешается по [`FileHandle`]
//!   (`mc-vfs`), а сама команда запускается через [`Process`];
//! - вместо `CompletionStage<Optional<String>>` — блокирующий
//!   [`AsyncProcess::wait`] (ядро синхронное, R1);
//! - кодировка вывода всегда UTF-8 с заменой невалидных байтов (в Java —
//!   произвольный `Charset`, параметр `encoding`; charset-слой появится в
//!   `mc-encoding`, этап 8.3);
//! - добавлены отмена ([`Process::cancel`]), лимиты ([`ProcessLimits`]) и
//!   окружение ([`ProcessEnv`]);
//! - `DebugProcessListener` не портирован (в Java закомментирован и не
//!   используется); `UNMONITORED_COMMANDS` (`explorer`) не портирован —
//!   монитор запускается всегда;
//! - [`Process::cancel`] убивает процесс немедленно (`SIGKILL` через
//!   `Child::kill`), в Java `destroy()` посылает `SIGTERM`;
//! - `ProcessOutputMonitor.stopMonitoring()` не нужен: отмена убивает процесс,
//!   и поток вывода закрывается сам.
//!
//! [`FileHandle`]: mc_vfs::FileHandle
#![forbid(unsafe_code)]
// R3: имена тестов вида `метод__условие__ожидание` (не snake_case).
#![cfg_attr(test, allow(non_snake_case))]

pub mod env;
pub mod error;
pub mod limits;
pub mod listener;
pub mod process;
pub mod runner;

#[cfg(test)]
mod fixture_tests;

pub use env::ProcessEnv;
pub use error::ProcessError;
pub use limits::ProcessLimits;
pub use listener::{AsyncProcessListener, ProcessListener, ProcessListenerList};
pub use process::{AsyncProcess, Process, ProcessOptions};
pub use runner::{ProcessRunner, split_command};
