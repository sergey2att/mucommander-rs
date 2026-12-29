//! `TransferFileJob`: побайтовые счётчики, лимит пропускной способности,
//! пауза/возобновление, пропуск текущего файла, проверка целостности и
//! копирование файла/символической ссылки.

use std::io::{self, Read};
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use mc_io::{
    Adler32, ByteCounter, CounterInputStream, FileTransferError, FileTransferException,
    ThroughputLimitInputStream, ThroughputLimiter,
};
use mc_vfs::ops::CopyMonitor;
use mc_vfs::{CopyOptions, FileError, FileHandle, FileOperation, calculate_checksum, copy_file};

use crate::action::FileJobAction;
use crate::job::FileJob;
use crate::progress::TransferProgress;
use crate::state::FileJobState;

const NO_LIMIT: i64 = -1;

/// Состояние `TransferFileJob` Java-оригинала.
///
/// Хранится в поведении конкретного задания; [`JobBehaviour::transfer_state`]
/// отдаёт на него ссылку, а [`FileJob`] делегирует сюда методы
/// `TransferFileJob`. Внутренняя изменяемость — через атомики и мьютексы,
/// потому что `process_file` вызывается из потока задания по `&self`.
///
/// [`JobBehaviour::transfer_state`]: crate::JobBehaviour::transfer_state
#[derive(Debug)]
pub struct TransferState {
    current_file_byte_counter: Arc<ByteCounter>,
    current_file_skipped_byte_counter: Arc<ByteCounter>,
    total_byte_counter: ByteCounter,
    total_skipped_byte_counter: ByteCounter,
    throughput_limit: AtomicI64,
    current_file_skipped: AtomicBool,
    integrity_check_enabled: AtomicBool,
    is_checking_integrity: AtomicBool,
    limiter: Mutex<Option<ThroughputLimiter>>,
    current_file_size: AtomicI64,
}

impl Default for TransferState {
    fn default() -> Self {
        Self::new()
    }
}

fn limit_option(limit: i64) -> Option<u64> {
    if limit <= 0 { None } else { u64::try_from(limit).ok() }
}

impl TransferState {
    /// Создаёт состояние трансфера (`new TransferFileJob`): счётчики нулевые,
    /// лимит `-1` (без ограничения), проверка целостности выключена.
    #[must_use]
    pub fn new() -> Self {
        let current = Arc::new(ByteCounter::new());
        let current_skipped = Arc::new(ByteCounter::new());
        Self {
            total_byte_counter: ByteCounter::with_added(Arc::clone(&current)),
            total_skipped_byte_counter: ByteCounter::with_added(Arc::clone(&current_skipped)),
            current_file_byte_counter: current,
            current_file_skipped_byte_counter: current_skipped,
            throughput_limit: AtomicI64::new(NO_LIMIT),
            current_file_skipped: AtomicBool::new(false),
            integrity_check_enabled: AtomicBool::new(false),
            is_checking_integrity: AtomicBool::new(false),
            limiter: Mutex::new(None),
            current_file_size: AtomicI64::new(-1),
        }
    }

    fn lock_limiter(&self) -> MutexGuard<'_, Option<ThroughputLimiter>> {
        self.limiter.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn limiter_clone(&self) -> Option<ThroughputLimiter> {
        self.lock_limiter().clone()
    }

    /// Хук перед сменой текущего файла (`TransferFileJob.nextFile`):
    /// переносит счётчики текущего файла в суммарные, сбрасывает признак
    /// пропуска и запоминает размер файла.
    pub(crate) fn before_next_file(&self, file: &FileHandle) {
        self.total_byte_counter.add_counter(&self.current_file_byte_counter, true);
        self.total_skipped_byte_counter.add_counter(&self.current_file_skipped_byte_counter, true);
        self.current_file_skipped.store(false, Ordering::SeqCst);
        self.current_file_size.store(file.size(), Ordering::SeqCst);
    }

    #[allow(clippy::option_if_let_else)]
    fn prepare_limiter(&self) -> ThroughputLimiter {
        let limit = limit_option(self.throughput_limit.load(Ordering::SeqCst));
        let mut guard = self.lock_limiter();
        if let Some(limiter) = guard.as_ref() {
            limiter.set_limit(limit);
            limiter.clone()
        } else {
            let limiter = ThroughputLimiter::new(limit);
            *guard = Some(limiter.clone());
            limiter
        }
    }

    /// Пауза трансфера (`TransferFileJob.jobPaused`): текущий поток чтения
    /// блокируется лимитом `0`.
    pub(crate) fn job_paused(&self) {
        if let Some(limiter) = self.limiter_clone() {
            limiter.set_limit(Some(0));
        }
    }

    /// Возобновление трансфера (`TransferFileJob.jobResumed`): восстанавливает
    /// ранее заданный лимит.
    pub(crate) fn job_resumed(&self) {
        if let Some(limiter) = self.limiter_clone() {
            limiter.set_limit(limit_option(self.throughput_limit.load(Ordering::SeqCst)));
        }
    }

    /// Остановка задания (`TransferFileJob.jobStopped`): будит заблокированное
    /// чтение снятием лимита (в Java поток закрывается).
    pub(crate) fn job_stopped(&self) {
        if let Some(limiter) = self.limiter_clone() {
            limiter.set_limit(None);
        }
    }

    /// Прерывает текущий файл и переходит к следующему
    /// (`TransferFileJob.skipCurrentFile`).
    pub(crate) fn skip_current_file(&self, job: &FileJob) {
        if self.limiter_clone().is_some() {
            // В Java флаг ставится только при живом tlin.
            self.current_file_skipped.store(true, Ordering::SeqCst);
            if let Some(limiter) = self.limiter_clone() {
                limiter.set_limit(None);
            }
        }
        if job.state() == FileJobState::Paused {
            job.set_paused(false);
        }
        if let Some(limiter) = self.limiter_clone() {
            limiter.set_limit(None);
        }
    }

    /// Пропущен ли текущий файл (`wasCurrentFileSkipped`).
    #[must_use]
    pub fn was_current_file_skipped(&self) -> bool {
        self.current_file_skipped.load(Ordering::SeqCst)
    }

    /// Меняет лимит пропускной способности (`setThroughputLimit`).
    ///
    /// Значения `<= 0` отключают ограничение (`-1`). На паузе новый лимит
    /// применяется после возобновления, как в Java.
    pub(crate) fn set_throughput_limit(&self, bytes_per_second: i64, state: FileJobState) {
        let normalized = if bytes_per_second <= 0 { NO_LIMIT } else { bytes_per_second };
        self.throughput_limit.store(normalized, Ordering::SeqCst);
        if state != FileJobState::Paused
            && let Some(limiter) = self.limiter_clone()
        {
            limiter.set_limit(limit_option(normalized));
        }
    }

    /// Текущий лимит в байтах/с; `-1` — без ограничения.
    #[must_use]
    pub fn throughput_limit(&self) -> i64 {
        self.throughput_limit.load(Ordering::SeqCst)
    }

    /// Включена ли проверка целостности после копирования.
    #[must_use]
    pub fn integrity_check_enabled(&self) -> bool {
        self.integrity_check_enabled.load(Ordering::SeqCst)
    }

    /// Включает/выключает проверку целостности (`setIntegrityCheckEnabled`).
    pub fn set_integrity_check_enabled(&self, enabled: bool) {
        self.integrity_check_enabled.store(enabled, Ordering::SeqCst);
    }

    /// Выполняется ли сейчас проверка целостности (`isCheckingIntegrity`).
    #[must_use]
    pub fn is_checking_integrity(&self) -> bool {
        self.is_checking_integrity.load(Ordering::SeqCst)
    }

    /// Число обработанных байт текущего файла (`getCurrentFileByteCount`).
    #[must_use]
    pub fn current_file_byte_count(&self) -> u64 {
        self.current_file_byte_counter.get_byte_count()
    }

    /// Число пропущенных байт текущего файла
    /// (`getCurrentFileSkippedByteCount`).
    #[must_use]
    pub fn current_file_skipped_byte_count(&self) -> u64 {
        self.current_file_skipped_byte_counter.get_byte_count()
    }

    /// Сбрасывает счётчик обработанных байт текущего файла
    /// (`resetCurrentFileByteCounter`).
    pub fn reset_current_file_byte_counter(&self) {
        self.current_file_byte_counter.reset();
    }

    fn reset_current_file_skipped_byte_counter(&self) {
        self.current_file_skipped_byte_counter.reset();
    }

    /// Суммарно обработано байт (`getTotalByteCount`).
    #[must_use]
    pub fn total_byte_count(&self) -> u64 {
        self.total_byte_counter.get_byte_count()
    }

    /// Суммарно пропущено байт (`getTotalSkippedByteCount`).
    #[must_use]
    pub fn total_skipped_byte_count(&self) -> u64 {
        self.total_skipped_byte_counter.get_byte_count()
    }

    /// Размер текущего файла, `-1` если неизвестен (`getCurrentFileSize`).
    #[must_use]
    pub fn current_file_size(&self) -> i64 {
        self.current_file_size.load(Ordering::SeqCst)
    }

    /// Процент готовности текущего файла (`getFilePercentDone`).
    #[must_use]
    #[allow(clippy::cast_precision_loss)]
    pub fn file_percent_done(&self) -> f32 {
        let size = self.current_file_size();
        if size <= 0 { 0.0 } else { self.current_file_byte_count() as f32 / size as f32 }
    }

    /// Процент готовности задания (`getTotalPercentDone` в
    /// `TransferFileJob`): добавляет долю текущего файла, если он входит в
    /// набор верхнего уровня и не является каталогом.
    #[must_use]
    #[allow(clippy::cast_precision_loss)]
    pub fn total_percent_done(&self, job: &FileJob) -> f32 {
        let index = job.current_file_index();
        let mut nb_files_processed = index as f32;
        let nb_files = job.nb_files();
        if let Some(current) = job.current_file()
            && index != i32::try_from(nb_files).unwrap_or(i32::MAX)
            && job.contains_file(&current)
            && !current.is_directory()
        {
            let current_file_size = current.size();
            if current_file_size > 0 {
                nb_files_processed +=
                    self.current_file_byte_count() as f32 / current_file_size as f32;
            }
        }
        nb_files_processed / nb_files as f32
    }

    /// Строка статуса `TransferFileJob`: `Verifying ...` во время проверки
    /// целостности, иначе строка `FileJob` по умолчанию.
    #[must_use]
    pub fn status_string(&self, job: &FileJob) -> String {
        if self.is_checking_integrity() {
            job.translator()
                .get_with_params("progress_dialog.verifying_file", &[&job.current_filename()])
        } else {
            job.default_status_string()
        }
    }

    /// Копирует один файл (`TransferFileJob.copyFile`).
    ///
    /// Использует [`mc_vfs::copy_file`] (серверное копирование, быстрые пути,
    /// дозапись, сохранение метаданных) с монитором, который ведёт счётчики и
    /// ждёт снятия паузы. Проверка целостности выполняется здесь, чтобы
    /// выставить `isCheckingIntegrity`.
    ///
    /// # Errors
    ///
    /// [`FileError`] с причинами `SOURCE_AND_DESTINATION_IDENTICAL`,
    /// `OPENING_SOURCE`, `OPENING_DESTINATION`, `READING_SOURCE`,
    /// `WRITING_DESTINATION`, `CLOSING_DESTINATION`, `READING_DESTINATION`,
    /// `CHECKSUM_MISMATCH`; `Interrupted` при отмене/пропуске файла.
    pub fn copy_file(
        &self,
        job: &FileJob,
        source: &FileHandle,
        dest: &FileHandle,
        append: bool,
    ) -> Result<(), FileError> {
        self.is_checking_integrity.store(false, Ordering::SeqCst);
        if source.equals_canonical(dest) {
            return Err(FileError::Transfer(FileTransferException::new(
                FileTransferError::SourceAndDestinationIdentical,
            )));
        }
        let limiter = self.prepare_limiter();
        let limit = self.throughput_limit.load(Ordering::SeqCst);
        let expected_skip = if append {
            let size = dest.size();
            if size > 0 { u64::try_from(size).unwrap_or(0) } else { 0 }
        } else {
            0
        };
        let supplied_limiter = if append || limit > 0 { Some(limiter) } else { None };
        let options = CopyOptions { append, integrity_check: false, ..CopyOptions::default() };
        let mut monitor = JobCopyMonitor {
            job,
            state: self,
            limiter: supplied_limiter,
            last_processed: 0,
            skipped_applied: false,
            append,
            expected_skip,
        };
        let result = copy_file(source, dest, &options, &mut monitor);
        if result.is_ok()
            && (job.state() == FileJobState::Interrupted || self.was_current_file_skipped())
        {
            return Err(io::Error::new(io::ErrorKind::Interrupted, "copy interrupted").into());
        }
        result?;
        dest.post_copy_hook();
        if self.integrity_check_enabled() {
            self.is_checking_integrity.store(true, Ordering::SeqCst);
            let source_checksum =
                self.calculate_file_checksum(source, FileTransferError::ReadingSource)?;
            let dest_checksum =
                self.calculate_file_checksum(dest, FileTransferError::ReadingDestination)?;
            if source_checksum != dest_checksum {
                return Err(FileError::Transfer(FileTransferException::new(
                    FileTransferError::ChecksumMismatch,
                )));
            }
        }
        Ok(())
    }

    #[allow(clippy::single_match_else, clippy::option_if_let_else)]
    fn calculate_file_checksum(
        &self,
        file: &FileHandle,
        reason: FileTransferError,
    ) -> Result<String, FileError> {
        self.current_file_byte_counter.reset();
        let Ok(input) = file.input_stream() else {
            return Err(FileError::Transfer(FileTransferException::new(reason)));
        };
        let counted =
            CounterInputStream::with_counter(input, Arc::clone(&self.current_file_byte_counter));
        let limiter = self.limiter_clone();
        let mut reader: Box<dyn Read> = Box::new(counted);
        if let Some(limiter) = limiter {
            reader = Box::new(ThroughputLimitInputStream::with_limiter(reader, limiter));
        }
        let mut digest = Adler32::new();
        match calculate_checksum(&mut *reader, &mut digest) {
            Ok(checksum) => Ok(checksum),
            Err(_) => Err(FileError::Transfer(FileTransferException::new(reason))),
        }
    }

    /// Копирует файл с диалогом ошибки и повторами (`tryCopyFile`).
    ///
    /// `true` — файл скопирован; `false` — пропуск/отмена/прерывание.
    pub fn try_copy_file(
        &self,
        job: &FileJob,
        source: &FileHandle,
        dest: &FileHandle,
        append: bool,
        error_dialog_title: &str,
    ) -> bool {
        let mut append = append;
        loop {
            match self.copy_file(job, source, dest, append) {
                Ok(()) => return true,
                Err(error) => {
                    if job.state() == FileJobState::Interrupted || self.was_current_file_skipped() {
                        return false;
                    }
                    let reason = match &error {
                        FileError::Transfer(error) => Some(error.reason()),
                        _ => None,
                    };
                    let translator = job.translator();
                    let choice = match reason {
                        Some(FileTransferError::OpeningSource) => job.show_error_dialog(
                            error_dialog_title,
                            &translator.get_with_params("cannot_read_file", &[source.name()]),
                        ),
                        Some(FileTransferError::OpeningDestination) => job.show_error_dialog(
                            error_dialog_title,
                            &translator.get_with_params("cannot_write_file", &[dest.name()]),
                        ),
                        Some(FileTransferError::SourceAndDestinationIdentical) => job
                            .show_error_dialog(
                                error_dialog_title,
                                &translator.get("same_source_destination"),
                            ),
                        Some(FileTransferError::ChecksumMismatch) => job.show_error_dialog(
                            error_dialog_title,
                            &translator.get("integrity_check_error"),
                        ),
                        _ => job.show_error_dialog_with_actions(
                            error_dialog_title,
                            &translator
                                .get_with_params("error_while_transferring", &[source.name()]),
                            &[
                                FileJobAction::Skip,
                                FileJobAction::SkipAll,
                                FileJobAction::Append,
                                FileJobAction::Retry,
                                FileJobAction::Cancel,
                            ],
                        ),
                    };
                    match choice {
                        Some(FileJobAction::Retry | FileJobAction::Append) => {
                            self.reset_current_file_byte_counter();
                            self.reset_current_file_skipped_byte_counter();
                            append = choice == Some(FileJobAction::Append);
                        }
                        _ => return false,
                    }
                }
            }
        }
    }

    /// Копирует символическую ссылку (`tryCopySymlinkFile`): создаёт ссылку с
    /// той же целью, сохраняет дату/права и вызывает `postCopyHook`.
    ///
    /// `false` — ссылку создать не удалось (ошибка не показывается, как в
    /// Java-оригинале).
    pub fn try_copy_symlink_file(&self, source: &FileHandle, dest: &FileHandle) -> bool {
        let Ok(target) = source.read_link() else {
            return false;
        };
        if dest.create_symlink(&target).is_err() {
            return false;
        }
        Self::try_copy_file_date(source, dest);
        Self::try_copy_file_permissions(source, dest);
        dest.post_copy_hook();
        true
    }

    fn try_copy_file_date(source: &FileHandle, dest: &FileHandle) {
        if dest.is_file_operation_supported(FileOperation::ChangeDate) {
            let _ = dest.change_date(source.date());
        }
    }

    fn try_copy_file_permissions(source: &FileHandle, dest: &FileHandle) {
        if dest.is_file_operation_supported(FileOperation::ChangePermission) {
            let _ = dest.import_permissions_with(source, &mc_vfs::DEFAULT_FILE_PERMISSIONS);
        }
    }
}

impl TransferProgress for TransferState {
    fn total_byte_count(&self) -> u64 {
        self.total_byte_counter.get_byte_count()
    }

    fn total_skipped_byte_count(&self) -> u64 {
        self.total_skipped_byte_counter.get_byte_count()
    }

    #[allow(clippy::cast_precision_loss)]
    fn file_percent_done(&self) -> f32 {
        let size = self.current_file_size.load(Ordering::SeqCst);
        if size <= 0 {
            0.0
        } else {
            self.current_file_byte_counter.get_byte_count() as f32 / size as f32
        }
    }

    fn current_file_size(&self) -> i64 {
        self.current_file_size.load(Ordering::SeqCst)
    }

    fn current_file_byte_count(&self) -> u64 {
        self.current_file_byte_counter.get_byte_count()
    }
}

struct JobCopyMonitor<'a> {
    job: &'a FileJob,
    state: &'a TransferState,
    limiter: Option<ThroughputLimiter>,
    last_processed: u64,
    skipped_applied: bool,
    append: bool,
    expected_skip: u64,
}

impl CopyMonitor for JobCopyMonitor<'_> {
    fn on_progress(&mut self, processed: u64, _total: Option<u64>) {
        let delta = processed.saturating_sub(self.last_processed);
        self.last_processed = processed;
        self.state.current_file_byte_counter.add(delta);
        if self.append && !self.skipped_applied {
            self.skipped_applied = true;
            if self.expected_skip > 0 {
                self.state.current_file_skipped_byte_counter.add(self.expected_skip);
            }
        }
        self.job.wait_while_paused();
    }

    fn is_cancelled(&self) -> bool {
        self.job.state() == FileJobState::Interrupted || self.state.was_current_file_skipped()
    }

    fn throughput_limiter(&mut self) -> Option<ThroughputLimiter> {
        self.limiter.clone()
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;
    use std::sync::{Arc, PoisonError};

    use mc_io::FileTransferError;
    use mc_testkit::TempDir;
    use mc_vfs::{FileError, FileSet};

    use super::*;
    use crate::job::{JobBehaviour, JobOptions};
    use crate::progress::TransferProgress;
    use crate::test_support::{answers_handler, english, local_handle, wait_terminal};

    struct TransferBehaviour {
        transfer: Arc<TransferState>,
    }

    impl JobBehaviour for TransferBehaviour {
        fn has_folder_changed_impl(&self, _job: &FileJob, _folder: &FileHandle) -> bool {
            false
        }

        fn process_file(
            &self,
            _job: &FileJob,
            _file: &FileHandle,
            _recurse_params: Option<&FileHandle>,
        ) -> bool {
            true
        }

        fn job_paused(&self, _job: &FileJob) {
            self.transfer.job_paused();
        }

        fn job_resumed(&self, _job: &FileJob) {
            self.transfer.job_resumed();
        }

        fn job_stopped(&self, _job: &FileJob) {
            self.transfer.job_stopped();
        }

        fn status_string(&self, job: &FileJob) -> String {
            self.transfer.status_string(job)
        }

        fn total_percent_done(&self, job: &FileJob) -> f32 {
            self.transfer.total_percent_done(job)
        }

        fn transfer_state(&self) -> Option<&TransferState> {
            Some(self.transfer.as_ref())
        }
    }

    fn job_with_transfer(files: FileSet, options: JobOptions) -> (FileJob, Arc<TransferState>) {
        let transfer = Arc::new(TransferState::new());
        let behaviour = TransferBehaviour { transfer: Arc::clone(&transfer) };
        (FileJob::new(Arc::new(behaviour), files, options), transfer)
    }

    struct MinimalBehaviour;

    impl JobBehaviour for MinimalBehaviour {
        fn has_folder_changed_impl(&self, _job: &FileJob, _folder: &FileHandle) -> bool {
            false
        }

        fn process_file(
            &self,
            _job: &FileJob,
            _file: &FileHandle,
            _recurse_params: Option<&FileHandle>,
        ) -> bool {
            true
        }
    }

    fn file_set(paths: &[&FileHandle], base: Option<&FileHandle>) -> FileSet {
        let mut set = FileSet::new(base.cloned());
        for path in paths {
            set.push((*path).clone());
        }
        set
    }

    #[test]
    fn transfer_behaviour__started_jobs__cover_all_hooks() {
        let dir = TempDir::new("transfer-started").expect("tempdir");
        let path = dir.path().join("file.txt");
        fs::write(&path, b"abc").expect("write");
        let file = local_handle(&path);

        let (job, state) = job_with_transfer(file_set(&[&file], None), JobOptions::new(english()));
        job.start();
        wait_terminal(&job);
        assert_eq!(job.state(), FileJobState::Finished);
        assert_eq!(job.status_string(), "Processing 'file.txt'");
        assert_eq!(job.total_percent_done(), 1.0);
        assert!(!job.has_folder_changed(&file));
        assert_eq!(state.total_byte_count(), 0);

        let minimal = FileJob::new(
            Arc::new(MinimalBehaviour),
            file_set(&[&file], None),
            JobOptions::new(english()),
        );
        minimal.start();
        wait_terminal(&minimal);
        assert_eq!(minimal.state(), FileJobState::Finished);
        assert!(!minimal.has_folder_changed(&file));
    }

    #[test]
    fn new__defaults__zero_counters_and_no_limit() {
        let state = TransferState::default();
        assert_eq!(state.total_byte_count(), 0);
        assert_eq!(state.total_skipped_byte_count(), 0);
        assert_eq!(state.current_file_byte_count(), 0);
        assert_eq!(state.current_file_skipped_byte_count(), 0);
        assert_eq!(state.current_file_size(), -1);
        assert_eq!(state.file_percent_done(), 0.0);
        assert_eq!(state.throughput_limit(), -1);
        assert!(!state.integrity_check_enabled());
        assert!(!state.is_checking_integrity());
        assert!(!state.was_current_file_skipped());
    }

    #[test]
    fn transfer_file_job__minimal_behaviour__default_methods_return_zeroes() {
        let job = FileJob::new(
            Arc::new(MinimalBehaviour),
            FileSet::new(None),
            JobOptions::new(english()),
        );
        job.skip_current_file();
        assert!(!job.was_current_file_skipped());
        job.set_throughput_limit(100);
        assert_eq!(job.throughput_limit(), -1);
        job.set_integrity_check_enabled(true);
        assert!(!job.integrity_check_enabled());
        assert!(!job.is_checking_integrity());
        assert_eq!(job.file_percent_done(), 0.0);
        assert_eq!(job.current_file_byte_count(), 0);
        job.reset_current_file_byte_counter();
        assert_eq!(job.current_file_skipped_byte_count(), 0);
        assert_eq!(job.current_file_size(), -1);
        assert_eq!(job.total_byte_count(), 0);
        assert_eq!(job.total_skipped_byte_count(), 0);
        assert!(job.transfer_progress().is_none());
        job.wait_while_paused();
    }

    #[test]
    fn before_next_file__accumulates_counters_resets_skipped_and_sets_size() {
        let dir = TempDir::new("transfer-next").expect("tempdir");
        let path = dir.path().join("file.bin");
        fs::write(&path, b"12345").expect("write");
        let file = local_handle(&path);
        let (job, state) = job_with_transfer(file_set(&[&file], None), JobOptions::new(english()));
        state.current_file_byte_counter.add(3);
        state.current_file_skipped_byte_counter.add(1);
        state.current_file_skipped.store(true, Ordering::SeqCst);
        job.next_file(&file);
        assert_eq!(state.total_byte_count(), 3);
        assert_eq!(state.total_skipped_byte_count(), 1);
        assert_eq!(job.current_file_byte_count(), 0);
        assert_eq!(job.current_file_skipped_byte_count(), 0);
        assert!(!job.was_current_file_skipped());
        assert_eq!(job.current_file_size(), 5);
        assert_eq!(job.current_filename(), "'file.bin'");
        assert_eq!(job.transfer_progress().map(TransferProgress::current_file_size), Some(5));
    }

    #[test]
    fn copy_file__local_file__copies_content_date_and_counters() {
        let dir = TempDir::new("transfer-copy").expect("tempdir");
        let source_path = dir.path().join("source.txt");
        let dest_path = dir.path().join("dest.txt");
        fs::write(&source_path, b"hello world").expect("write");
        let source = local_handle(&source_path);
        source.change_date(1_700_000_000_000).expect("date");
        let dest = local_handle(&dest_path);
        let (job, state) =
            job_with_transfer(file_set(&[&source], None), JobOptions::new(english()));
        job.set_state(FileJobState::Running);
        job.next_file(&source);
        state.copy_file(&job, &source, &dest, false).expect("copy");
        assert_eq!(fs::read(&dest_path).expect("read"), b"hello world");
        assert_eq!(dest.date(), 1_700_000_000_000);
        assert_eq!(job.current_file_byte_count(), 11);
        assert_eq!(job.total_byte_count(), 11);
        assert_eq!(job.total_skipped_byte_count(), 0);
        assert_eq!(job.file_percent_done(), 1.0);
        assert_eq!(state.current_file_byte_count(), 11);
        assert!((TransferProgress::file_percent_done(state.as_ref()) - 1.0).abs() < f32::EPSILON);
        assert_eq!(TransferProgress::total_byte_count(state.as_ref()), 11);
        assert_eq!(TransferProgress::total_skipped_byte_count(state.as_ref()), 0);
        assert_eq!(TransferProgress::current_file_byte_count(state.as_ref()), 11);

        // Проверка целостности включается и оставляет флаг как в Java.
        job.set_integrity_check_enabled(true);
        assert!(job.integrity_check_enabled());
        let dest2_path = dir.path().join("dest2.txt");
        let dest2 = local_handle(&dest2_path);
        state.copy_file(&job, &source, &dest2, false).expect("copy with integrity");
        assert!(job.is_checking_integrity());
        assert_eq!(job.status_string(), "Verifying 'source.txt'");
        assert_eq!(fs::read(&dest2_path).expect("read"), b"hello world");
    }

    #[test]
    fn copy_file__append__skips_existing_prefix_and_counts_skipped() {
        let dir = TempDir::new("transfer-append").expect("tempdir");
        let source_path = dir.path().join("source.txt");
        let dest_path = dir.path().join("dest.txt");
        fs::write(&source_path, b"abcdef").expect("write");
        fs::write(&dest_path, b"abc").expect("write");
        let source = local_handle(&source_path);
        let dest = local_handle(&dest_path);
        let (job, state) =
            job_with_transfer(file_set(&[&source], None), JobOptions::new(english()));
        job.set_state(FileJobState::Running);
        job.next_file(&source);
        state.copy_file(&job, &source, &dest, true).expect("append");
        assert_eq!(fs::read(&dest_path).expect("read"), b"abcdef");
        assert_eq!(job.current_file_byte_count(), 6);
        assert_eq!(job.current_file_skipped_byte_count(), 3);
        assert_eq!(job.total_skipped_byte_count(), 3);

        // Дозапись в отсутствующий приёмник: skipped == 0.
        let missing_dest = local_handle(&dir.path().join("fresh.txt"));
        job.next_file(&source);
        state.copy_file(&job, &source, &missing_dest, true).expect("append new");
        assert_eq!(job.current_file_skipped_byte_count(), 0);
        assert_eq!(fs::read(dir.path().join("fresh.txt")).expect("read"), b"abcdef");
    }

    #[test]
    fn copy_file__same_and_missing_paths__return_transfer_reasons() {
        let dir = TempDir::new("transfer-errors").expect("tempdir");
        let source_path = dir.path().join("source.txt");
        fs::write(&source_path, b"data").expect("write");
        let source = local_handle(&source_path);
        let missing = local_handle(&dir.path().join("missing.txt"));
        let dest_in_missing_dir = local_handle(&dir.path().join("no_such_dir/dest.txt"));
        let (job, state) =
            job_with_transfer(file_set(&[&source], None), JobOptions::new(english()));
        job.set_state(FileJobState::Running);

        let error = state.copy_file(&job, &source, &source, false).expect_err("identical");
        assert!(matches!(
            error,
            FileError::Transfer(ref e)
                if e.reason() == FileTransferError::SourceAndDestinationIdentical
        ));
        let error = state
            .copy_file(&job, &missing, &local_handle(&dir.path().join("x")), false)
            .expect_err("opening source");
        assert!(matches!(
            error,
            FileError::Transfer(ref e) if e.reason() == FileTransferError::OpeningSource
        ));
        let error =
            state.copy_file(&job, &source, &dest_in_missing_dir, false).expect_err("opening dest");
        assert!(matches!(
            error,
            FileError::Transfer(ref e) if e.reason() == FileTransferError::OpeningDestination
        ));

        let error = state
            .calculate_file_checksum(&missing, FileTransferError::ReadingSource)
            .expect_err("checksum missing");
        assert!(matches!(
            error,
            FileError::Transfer(ref e) if e.reason() == FileTransferError::ReadingSource
        ));
    }

    #[test]
    fn copy_file__interrupted_job__returns_interrupted_error() {
        let dir = TempDir::new("transfer-interrupted").expect("tempdir");
        let source_path = dir.path().join("source.txt");
        fs::write(&source_path, b"data").expect("write");
        let source = local_handle(&source_path);
        let dest = local_handle(&dir.path().join("dest.txt"));
        let (job, state) =
            job_with_transfer(file_set(&[&source], None), JobOptions::new(english()));
        job.set_state(FileJobState::Interrupted);
        let error = state.copy_file(&job, &source, &dest, false).expect_err("cancelled");
        assert!(matches!(error, FileError::Io(ref e) if e.kind() == io::ErrorKind::Interrupted));
    }

    #[test]
    fn try_copy_file__errors__show_dialogs_retry_append_and_cancel() {
        let dir = TempDir::new("transfer-try").expect("tempdir");
        let source_path = dir.path().join("source.txt");
        let dest_path = dir.path().join("dest.txt");
        fs::write(&source_path, b"ab").expect("write");
        fs::write(&dest_path, b"0123456789").expect("write");
        let source = local_handle(&source_path);
        let dest = local_handle(&dest_path);

        // Generic error (append в больший приёмник): Append, затем Retry.
        let (handler, calls) =
            answers_handler(vec![Some(FileJobAction::Append), Some(FileJobAction::Retry)]);
        let (job, state) = job_with_transfer(
            file_set(&[&source], None),
            JobOptions::new(english()).with_error_handler(handler),
        );
        job.set_state(FileJobState::Running);
        job.next_file(&source);
        assert!(state.try_copy_file(&job, &source, &dest, true, "Test error"));
        let calls = calls.lock().unwrap_or_else(PoisonError::into_inner).clone();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0].0, "Test error");
        assert_eq!(calls[0].1, "Error while transferring file source.txt");
        assert_eq!(
            calls[0].2,
            [
                FileJobAction::Skip,
                FileJobAction::SkipAll,
                FileJobAction::Append,
                FileJobAction::Retry,
                FileJobAction::Cancel,
            ]
        );
        assert_eq!(fs::read(&dest_path).expect("read"), b"ab");

        // Identical source/dest: стандартный диалог с Skip.
        let (handler, calls) = answers_handler(vec![Some(FileJobAction::Skip)]);
        let (job, state) = job_with_transfer(
            file_set(&[&source], None),
            JobOptions::new(english()).with_error_handler(handler),
        );
        job.set_state(FileJobState::Running);
        assert!(!state.try_copy_file(&job, &source, &source, false, "Copy error"));
        let calls = calls.lock().unwrap_or_else(PoisonError::into_inner).clone();
        assert_eq!(calls[0].1, "Source and destination folders are the same");
        assert_eq!(
            calls[0].2,
            [
                FileJobAction::Skip,
                FileJobAction::SkipAll,
                FileJobAction::Retry,
                FileJobAction::Cancel,
            ]
        );

        // OpeningSource: Retry, затем Skip.
        let missing = local_handle(&dir.path().join("missing.txt"));
        let (handler, calls) =
            answers_handler(vec![Some(FileJobAction::Retry), Some(FileJobAction::Skip)]);
        let (job, state) = job_with_transfer(
            file_set(&[&missing], None),
            JobOptions::new(english()).with_error_handler(handler),
        );
        job.set_state(FileJobState::Running);
        assert!(!state.try_copy_file(
            &job,
            &missing,
            &local_handle(&dir.path().join("out.txt")),
            false,
            "Copy error"
        ));
        let calls = calls.lock().unwrap_or_else(PoisonError::into_inner).clone();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0].1, "Cannot read file missing.txt");
        assert_eq!(job.state(), FileJobState::Running);

        // OpeningDestination: Cancel прерывает задание.
        let (handler, calls) = answers_handler(vec![Some(FileJobAction::Cancel)]);
        let (job, state) = job_with_transfer(
            file_set(&[&source], None),
            JobOptions::new(english()).with_error_handler(handler),
        );
        job.set_state(FileJobState::Running);
        assert!(!state.try_copy_file(
            &job,
            &source,
            &local_handle(&dir.path().join("no_dir/dest.txt")),
            false,
            "Copy error"
        ));
        let calls = calls.lock().unwrap_or_else(PoisonError::into_inner).clone();
        assert_eq!(calls[0].1, "Cannot write file dest.txt");
        assert_eq!(job.state(), FileJobState::Interrupted);
    }

    #[test]
    fn try_copy_file__skip_current_file__returns_false_without_dialog() {
        let dir = TempDir::new("transfer-skip").expect("tempdir");
        let source = local_handle(&dir.path().join("missing.txt"));
        let dest = local_handle(&dir.path().join("dest.txt"));
        let (handler, calls) = answers_handler(vec![Some(FileJobAction::Retry)]);
        let (job, state) = job_with_transfer(
            file_set(&[&source], None),
            JobOptions::new(english()).with_error_handler(handler),
        );
        job.set_state(FileJobState::Running);
        state.current_file_skipped.store(true, Ordering::SeqCst);
        assert!(!state.try_copy_file(&job, &source, &dest, false, "Copy error"));
        assert_eq!(calls.lock().unwrap_or_else(PoisonError::into_inner).len(), 0);
    }

    #[cfg(unix)]
    #[test]
    fn try_copy_symlink_file__success_and_failures() {
        let dir = TempDir::new("transfer-symlink").expect("tempdir");
        let target_path = dir.path().join("target.txt");
        fs::write(&target_path, b"hello").expect("write");
        let link_path = dir.path().join("link.txt");
        std::os::unix::fs::symlink("target.txt", &link_path).expect("symlink");
        let link = local_handle(&link_path);
        let copy_path = dir.path().join("copy_link.txt");
        let copy_dest = local_handle(&copy_path);
        let (job, state) = job_with_transfer(file_set(&[&link], None), JobOptions::new(english()));
        assert!(state.try_copy_symlink_file(&link, &copy_dest));
        assert!(copy_dest.is_symlink());
        assert_eq!(
            copy_dest.read_link().expect("read link"),
            Path::new("target.txt").to_path_buf()
        );
        let _ = job;

        // Источник не ссылка.
        let regular = local_handle(&target_path);
        assert!(!state.try_copy_symlink_file(&regular, &local_handle(&dir.path().join("n"))));
        // Приёмник уже существует.
        assert!(!state.try_copy_symlink_file(&link, &link));
    }

    #[test]
    fn throughput_limit__set_pause_resume_skip_and_stop() {
        let dir = TempDir::new("transfer-limit").expect("tempdir");
        let file = local_handle(&dir.path().join("file.txt"));
        fs::write(dir.path().join("file.txt"), b"x").expect("write");
        let (job, state) = job_with_transfer(file_set(&[&file], None), JobOptions::new(english()));
        job.set_state(FileJobState::Running);
        // Без limiter пауза/возобновление/остановка — no-op.
        state.job_paused();
        state.job_resumed();
        state.job_stopped();

        let limiter = state.prepare_limiter();
        assert_eq!(limiter.limit(), None);
        job.set_throughput_limit(1_000);
        assert_eq!(job.throughput_limit(), 1_000);
        assert_eq!(limiter.limit(), Some(1_000));
        job.set_throughput_limit(0);
        assert_eq!(job.throughput_limit(), -1);
        assert_eq!(limiter.limit(), None);
        job.set_throughput_limit(-5);
        assert_eq!(job.throughput_limit(), -1);
        job.set_throughput_limit(2_000);

        job.set_paused(true);
        assert_eq!(limiter.limit(), Some(0));
        job.set_throughput_limit(3_000);
        assert_eq!(limiter.limit(), Some(0));
        job.set_paused(false);
        assert_eq!(limiter.limit(), Some(3_000));

        // skip_current_file на паузе: флаг, возобновление и снятие лимита.
        job.set_paused(true);
        job.skip_current_file();
        assert!(job.was_current_file_skipped());
        assert_eq!(job.state(), FileJobState::Running);
        assert_eq!(limiter.limit(), None);
        // Следующая подготовка восстанавливает лимит.
        let prepared = state.prepare_limiter();
        assert_eq!(prepared.limit(), Some(3_000));
        state.job_stopped();
        assert_eq!(prepared.limit(), None);

        // Без limiter skip не выставляет флаг.
        let fresh = TransferState::new();
        let fresh_job = FileJob::new(
            Arc::new(MinimalBehaviour),
            FileSet::new(None),
            JobOptions::new(english()),
        );
        fresh_job.set_state(FileJobState::Running);
        fresh.skip_current_file(&fresh_job);
        assert!(!fresh.was_current_file_skipped());
    }

    #[test]
    fn progress_and_status__percentages_and_verifying_text() {
        let dir = TempDir::new("transfer-progress").expect("tempdir");
        let path = dir.path().join("file.txt");
        fs::write(&path, b"0123456789").expect("write");
        let file = local_handle(&path);
        let subdir = dir.path().join("sub");
        fs::create_dir(&subdir).expect("mkdir");
        let directory = local_handle(&subdir);
        let (job, state) = job_with_transfer(file_set(&[&file], None), JobOptions::new(english()));
        assert_eq!(state.status_string(&job), "Processing ");
        state.is_checking_integrity.store(true, Ordering::SeqCst);
        assert_eq!(state.status_string(&job), "Verifying ");
        state.is_checking_integrity.store(false, Ordering::SeqCst);

        job.next_file(&file);
        assert_eq!(state.status_string(&job), "Processing 'file.txt'");
        state.current_file_byte_counter.add(5);
        assert_eq!(state.file_percent_done(), 0.5);
        assert_eq!(state.total_percent_done(&job), 0.5);
        job.set_nb_files(2);
        assert_eq!(state.total_percent_done(&job), 0.25);
        job.set_nb_files(1);
        // Файл не из набора верхнего уровня: частичный прогресс не добавляется.
        let other_path = dir.path().join("other.txt");
        fs::write(&other_path, b"abc").expect("write");
        let other = local_handle(&other_path);
        job.next_file(&other);
        state.current_file_byte_counter.add(1);
        assert_eq!(state.total_percent_done(&job), 0.0);
        // Каталог не даёт частичного прогресса.
        job.next_file(&directory);
        assert_eq!(state.total_percent_done(&job), 0.0);
        // Пустой набор: NaN.
        let (empty_job, empty_state) =
            job_with_transfer(FileSet::new(None), JobOptions::new(english()));
        assert!(empty_state.total_percent_done(&empty_job).is_nan());
        // Нулевой размер текущего файла.
        let missing = local_handle(&dir.path().join("missing.bin"));
        job.next_file(&missing);
        assert_eq!(job.current_file_size(), 0);
        assert_eq!(state.file_percent_done(), 0.0);
    }
}
