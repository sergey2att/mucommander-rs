//! Ядро и реализация заданий порта muCommander — порт `com.mucommander.job`
//! (этапы 8.4–8.5).
//!
//! Крейт переносит:
//!
//! - [`state`] — [`FileJobState`] (жизненный цикл задания);
//! - [`job`] — [`FileJob`] и [`JobBehaviour`]: состояние, запуск в отдельном
//!   потоке, пауза/возобновление, отмена, слабые слушатели, текущий файл,
//!   статус, диалоги ошибок и хук окончания;
//! - [`progress`] — [`JobProgress`] и [`TransferProgress`]: проценты, скорость,
//!   ETA, строка статуса;
//! - [`jobs_manager`] — [`JobsManager`]: список наблюдаемых заданий, события
//!   `jobAdded`/`jobRemoved`/`jobProgress`, детерминированный `tick` вместо
//!   Swing-таймера;
//! - [`listener`] — [`FileJobListener`] и [`JobListener`];
//! - [`collision`] — [`FileCollision`] и [`check_for_collision`]
//!   (`FileCollisionChecker`);
//! - [`action`] — [`FileJobAction`] (`FileJobAction`);
//! - [`error`] — [`FileJobException`];
//! - [`duration`] — [`format_duration`] (`DurationFormat`, временно здесь до
//!   `mc-text` этапа 8.9);
//! - [`clock`] — [`Clock`] и [`SystemClock`] для инъекции времени;
//! - [`ui`] — [`DialogResult`] без Swing/EDT;
//! - [`collision_action`]/[`collision_dialog`] — [`FileCollisionAction`],
//!   headless-модель [`CollisionDialog`] и [`CollisionDialogHandler`];
//! - [`transfer`] — [`TransferState`] (`TransferFileJob`): счётчики байт,
//!   лимит скорости, пауза, пропуск файла, Adler32-проверка целостности,
//!   копирование файлов и символических ссылок;
//! - [`copy_job`]/[`move_job`]/[`delete_job`]/[`mkdir_job`] — конкретные
//!   задания с рекурсивным копированием/перемещением/удалением, коллизиями
//!   имён и `Trash`-трейтом.
//!
//! Отличия от Java-оригинала (подробности — в `docs/BACKLOG.md` #75–#76):
//!
//! - нет статического синглтона `JobsManager.getInstance()` и Swing-таймера:
//!   менеджер создаётся явно, клонируется как хендл и обновляется `tick()`;
//! - нет `MainFrame`/`ProgressDialog`/`FileTable`/уведомлений ОС и EDT:
//!   `ProgressDialog` в API заменён снимком [`JobProgress`], отметка
//!   `autoUnmark` в таблице не выполняется, диалог ошибки задаётся
//!   [`ErrorDialogHandler`], а `UserInputHelper` заменён прямым вызовом
//!   [`DialogResult`] в потоке задания;
//! - `FileJob` — композиция хендла и [`JobBehaviour`] вместо наследования;
//!   `processFile` принимает `Option<&FileHandle>` вместо `Object`;
//! - `JobProgress::calc_job_progress` вызывается через
//!   [`FileJob::refresh_progress`] (или standalone), слушателям передаётся
//!   фактический результат пересчёта;
//! - время берётся из [`Clock`], а статусы/действия — из явного `Translator`
//!   (без глобального `Translator.get`);
//! - `SearchFile`-особенность `baseSourceFolder`/`hasFolderChanged` не
//!   портирована до этапа 8.8 (`mc-search`);
//! - конкретные задания 8.5 — клонируемые обёртки над [`FileJob`] с `Deref`
//!   (как наследники `FileJob` в Java), коллизии и переименование идут через
//!   [`CollisionDialogHandler`], корзина — через [`Trash`]; остальные задания
//!   `core/job/impl/*` отложены (#76).
#![forbid(unsafe_code)]
// R3: имена тестов вида `метод__условие__ожидание` (не snake_case).
#![cfg_attr(test, allow(non_snake_case))]

mod abstract_copy;
pub mod action;
pub mod clock;
pub mod collision;
pub mod collision_action;
pub mod collision_dialog;
pub mod copy_job;
pub mod delete_job;
pub mod duration;
pub mod error;
pub mod job;
pub mod jobs_manager;
pub mod listener;
pub mod mkdir_job;
pub mod move_job;
pub mod progress;
pub mod state;
pub mod transfer;
pub mod ui;

#[cfg(test)]
pub(crate) mod test_support;

#[cfg(test)]
mod fixture_tests;

pub use action::FileJobAction;
pub use clock::{Clock, SystemClock};
pub use collision::{FileCollision, check_for_collision};
pub use collision_action::FileCollisionAction;
pub use collision_dialog::{CollisionChoice, CollisionDialog, CollisionDialogHandler};
pub use copy_job::{CopyJob, CopyMode};
pub use delete_job::{DeleteJob, Trash};
pub use duration::{format_duration, infinite_symbol};
pub use error::FileJobException;
pub use job::{ErrorDialogHandler, FileJob, JobBehaviour, JobOptions};
pub use jobs_manager::{
    CURRENT_FILE_LABEL_REFRESH_RATE, FINISHED_JOB_REMOVE_TIME, JobsManager, MAIN_REFRESH_RATE,
};
pub use listener::{FileJobListener, JobListener};
pub use mkdir_job::MkdirJob;
pub use move_job::MoveJob;
pub use progress::{JobProgress, TransferProgress};
pub use state::FileJobState;
pub use transfer::TransferState;
pub use ui::DialogResult;
