//! Тестовые хелперы `mc-job`: управляемые часы, локальные хендлы, ожидание
//! заданий, фейковые обработчики диалогов.

use std::collections::VecDeque;
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use mc_translator::{Locale, Translator};
use mc_vfs::FileHandle;
use mc_vfs_local::LocalFile;

use crate::FileJob;
use crate::action::FileJobAction;
use crate::clock::Clock;
use crate::collision_dialog::{CollisionChoice, CollisionDialog, CollisionDialogHandler};
use crate::job::ErrorDialogHandler;

/// Часы с ручным управлением временем.
pub struct FakeClock {
    now: Mutex<i64>,
}

impl FakeClock {
    pub fn new(now: i64) -> Self {
        Self { now: Mutex::new(now) }
    }

    pub fn set(&self, now: i64) {
        *self.now.lock().unwrap_or_else(PoisonError::into_inner) = now;
    }

    pub fn advance(&self, delta: i64) {
        *self.now.lock().unwrap_or_else(PoisonError::into_inner) += delta;
    }
}

impl Clock for FakeClock {
    fn now_millis(&self) -> i64 {
        *self.now.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Английский переводчик по умолчанию для тестов.
pub fn english() -> Arc<Translator> {
    Arc::new(Translator::bundled(&Locale::english()).expect("translator"))
}

/// Локальный хендл для пути.
pub fn local_handle(path: &Path) -> FileHandle {
    FileHandle::new(Arc::new(LocalFile::from_path(&path.to_string_lossy()).expect("local file")))
}

/// Ждёт завершения задания (до 5 секунд).
pub fn wait_terminal(job: &FileJob) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !job.state().is_terminal() {
        assert!(Instant::now() < deadline, "job did not finish: {:?}", job.state());
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// Фейковый обработчик диалогов коллизии и переименования.
#[derive(Default)]
pub struct FakeCollisionHandler {
    /// Очередь ответов диалога коллизии.
    pub choices: Mutex<VecDeque<CollisionChoice>>,
    /// Очередь ответов диалога переименования.
    pub renames: Mutex<VecDeque<Option<String>>>,
    /// Запросы диалога коллизии.
    pub dialogs: Mutex<Vec<CollisionDialog>>,
    /// Запросы диалога переименования (имена файлов приёмника).
    pub rename_requests: Mutex<Vec<String>>,
}

impl FakeCollisionHandler {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push_choice(&self, choice: CollisionChoice) {
        self.choices.lock().unwrap_or_else(PoisonError::into_inner).push_back(choice);
    }

    pub fn push_rename(&self, answer: Option<&str>) {
        self.renames
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push_back(answer.map(str::to_owned));
    }

    pub fn dialog_count(&self) -> usize {
        self.dialogs.lock().unwrap_or_else(PoisonError::into_inner).len()
    }
}

impl CollisionDialogHandler for FakeCollisionHandler {
    fn show_collision_dialog(&self, dialog: &CollisionDialog) -> CollisionChoice {
        self.dialogs.lock().unwrap_or_else(PoisonError::into_inner).push(dialog.clone());
        self.choices
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .pop_front()
            .unwrap_or_else(CollisionChoice::disposed)
    }

    fn ask_rename(&self, dest_file: &FileHandle) -> Option<String> {
        self.rename_requests
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(dest_file.name().to_owned());
        self.renames.lock().unwrap_or_else(PoisonError::into_inner).pop_front().unwrap_or(None)
    }
}

/// Журнал вызовов обработчика ошибок: `(title, message, actions)`.
pub type ErrorHandlerAnswers = Arc<Mutex<Vec<(String, String, Vec<FileJobAction>)>>>;

/// Обработчик диалога ошибки с очередью ответов и журналом вызовов.
pub fn answers_handler(
    answers: Vec<Option<FileJobAction>>,
) -> (Arc<dyn ErrorDialogHandler>, ErrorHandlerAnswers) {
    let calls = Arc::new(Mutex::new(Vec::new()));
    let recorded_calls = Arc::clone(&calls);
    let answers = Arc::new(Mutex::new(answers.into_iter()));
    let handler: Arc<dyn ErrorDialogHandler> =
        Arc::new(move |title: &str, message: &str, actions: &[FileJobAction]| {
            recorded_calls.lock().unwrap_or_else(PoisonError::into_inner).push((
                title.to_owned(),
                message.to_owned(),
                actions.to_vec(),
            ));
            answers.lock().unwrap_or_else(PoisonError::into_inner).next().unwrap_or(None)
        });
    (handler, calls)
}
