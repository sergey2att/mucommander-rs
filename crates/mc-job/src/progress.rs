//! Информация о прогрессе задания (`JobProgress`).

use crate::duration::{format_duration, infinite_symbol};
use crate::{FileJob, FileJobState};

/// Метрики файлового задания с побайтовым прогрессом (`TransferFileJob`).
///
/// В Java `JobProgress` проверяет `job instanceof TransferFileJob`; в Rust
/// конкретная реализация будет в `mc-job` этапа 8.5, а ядро зависит только от
/// этого трейта.
pub trait TransferProgress {
    /// Всего обработано байт (`getTotalByteCount`).
    fn total_byte_count(&self) -> u64;

    /// Всего пропущено байт при дозаписи (`getTotalSkippedByteCount`).
    fn total_skipped_byte_count(&self) -> u64;

    /// Доля готовности текущего файла от 0 до 1 (`getFilePercentDone`).
    fn file_percent_done(&self) -> f32;

    /// Размер текущего файла, `-1` если неизвестен (`getCurrentFileSize`).
    fn current_file_size(&self) -> i64;

    /// Обработано байт текущего файла (`getCurrentFileByteCount`).
    fn current_file_byte_count(&self) -> u64;
}

/// Снимок прогресса задания (`JobProgress`).
///
/// В Java экземпляр хранит ссылку на задание и пересчитывается методом
/// `calcJobProgress`; в Rust [`FileJob`] хранит снимок под мьютексом, а
/// пересчёт делает [`FileJob::refresh_progress`] или standalone
/// [`JobProgress::calc_job_progress`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JobProgress {
    is_transfer_file_job: bool,
    effective_job_time: i64,
    last_time: i64,
    total_percent_int: i32,
    total_progress_text: Option<String>,
    file_percent_int: i32,
    file_progress_text: Option<String>,
    current_bps: i64,
    bytes_total: i64,
    total_bps: i64,
    last_bytes_total: i64,
    job_status_string: Option<String>,
    job_pause_start_date: i64,
}

impl JobProgress {
    /// Создаёт пустой снимок (`new JobProgress(FileJob)`).
    ///
    /// `is_transfer` соответствует `job instanceof TransferFileJob`, `now_ms`
    /// запоминается как время последнего полного обновления (`lastTime`).
    #[must_use]
    pub const fn new(is_transfer: bool, now_ms: i64) -> Self {
        Self {
            is_transfer_file_job: is_transfer,
            effective_job_time: 0,
            last_time: now_ms,
            total_percent_int: 0,
            total_progress_text: None,
            file_percent_int: 0,
            file_progress_text: None,
            current_bps: 0,
            bytes_total: 0,
            total_bps: 0,
            last_bytes_total: 0,
            job_status_string: None,
            job_pause_start_date: 0,
        }
    }

    /// Пересчитывает прогресс по заданию (`calcJobProgress`).
    ///
    /// Возвращает `true`, если обновлён полный набор полей; `false` — если
    /// обновлена только строка статуса (или задание на паузе). Для
    /// `FINISHED`/`INTERRUPTED` флаг `full_update` игнорируется и полный
    /// пересчёт выполняется всегда, как в Java-оригинале.
    #[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss, clippy::cast_sign_loss)]
    pub fn calc_job_progress(&mut self, job: &FileJob, full_update: bool) -> bool {
        let mut full_update = full_update;
        let job_state = job.state();
        self.job_pause_start_date = job.pause_start_date();
        if job_state.is_terminal() {
            self.job_status_string = Some(job.translator().get("progress_dialog.job_finished"));
            full_update = true;
        } else {
            self.job_status_string = Some(job.status_string());
        }
        if !full_update {
            return false;
        }
        if job_state == FileJobState::Paused {
            return false;
        }

        let mut now = job.end_date();
        if now == 0 {
            now = job.now_millis();
        }

        let mut current_file_remaining_time = 0_i64;
        self.effective_job_time = job.effective_job_time();
        if self.effective_job_time == 0 {
            self.effective_job_time = 1;
        }

        if self.is_transfer_file_job
            && let Some(transfer) = job.transfer_progress()
        {
            let total = i64::try_from(transfer.total_byte_count()).unwrap_or(i64::MAX);
            let skipped = i64::try_from(transfer.total_skipped_byte_count()).unwrap_or(i64::MAX);
            let bytes_total = total.saturating_sub(skipped);
            self.bytes_total = bytes_total;
            self.total_bps = (bytes_total as f64 * 1000.0 / self.effective_job_time as f64) as i64;
            if now - self.last_time > 0 {
                self.current_bps = ((bytes_total - self.last_bytes_total) as f64 * 1000.0
                    / (now - self.last_time) as f64) as i64;
            } else {
                self.current_bps = 0;
            }

            let file_percent_float = transfer.file_percent_done();
            self.file_percent_int = (100.0_f32 * file_percent_float) as i32;
            let mut file_text = format!("{}%", self.file_percent_int);
            if file_percent_float < 1.0 {
                file_text.push_str(" - ");
                let current_file_size = transfer.current_file_size();
                if current_file_size == -1 {
                    file_text.push('?');
                } else if self.total_bps == 0 {
                    current_file_remaining_time = -1;
                    file_text.push_str(&infinite_symbol(job.translator()));
                } else {
                    let byte_count =
                        i64::try_from(transfer.current_file_byte_count()).unwrap_or(i64::MAX);
                    let remaining_bytes = current_file_size.saturating_sub(byte_count);
                    current_file_remaining_time = (1000_i64.saturating_mul(remaining_bytes) as f32
                        / self.total_bps as f32)
                        as i64;
                    file_text
                        .push_str(&format_duration(current_file_remaining_time, job.translator()));
                }
            }
            self.file_progress_text = Some(file_text);
            self.last_bytes_total = bytes_total;
            self.last_time = now;
        }

        let total_percent_float = job.total_percent_done();
        self.total_percent_int = (100.0_f32 * total_percent_float) as i32;
        let mut total_text = format!("{}%", self.total_percent_int);
        if total_percent_float < 1.0 {
            total_text.push_str(" - ");
            if total_percent_float == 0.0 {
                total_text.push('?');
            } else {
                let total_remaining_time = ((1.0_f32 - total_percent_float)
                    * (self.effective_job_time as f32 / total_percent_float))
                    as i64;
                let total_remaining_time = total_remaining_time.max(current_file_remaining_time);
                total_text.push_str(&format_duration(total_remaining_time, job.translator()));
            }
        }
        self.total_progress_text = Some(total_text);
        true
    }

    /// Строка статуса задания (`getJobStatusString`).
    #[must_use]
    pub fn job_status_string(&self) -> Option<&str> {
        self.job_status_string.as_deref()
    }

    /// Является ли задание файловым с побайтовым прогрессом (`isTransferFileJob`).
    #[must_use]
    pub const fn is_transfer_file_job(&self) -> bool {
        self.is_transfer_file_job
    }

    /// Процент текущего файла (`getFilePercentInt`).
    #[must_use]
    pub const fn file_percent_int(&self) -> i32 {
        self.file_percent_int
    }

    /// Текст прогресса текущего файла (`getFileProgressText`).
    #[must_use]
    pub fn file_progress_text(&self) -> Option<&str> {
        self.file_progress_text.as_deref()
    }

    /// Всего байт к обработке (`getBytesTotal`).
    #[must_use]
    pub const fn bytes_total(&self) -> i64 {
        self.bytes_total
    }

    /// Средняя скорость в байтах/с (`getTotalBps`).
    #[must_use]
    pub const fn total_bps(&self) -> i64 {
        self.total_bps
    }

    /// Время последнего полного обновления (`getLastTime`).
    #[must_use]
    pub const fn last_time(&self) -> i64 {
        self.last_time
    }

    /// Текущая скорость в байтах/с (`getCurrentBps`).
    #[must_use]
    pub const fn current_bps(&self) -> i64 {
        self.current_bps
    }

    /// Общий процент задания (`getTotalPercentInt`).
    #[must_use]
    pub const fn total_percent_int(&self) -> i32 {
        self.total_percent_int
    }

    /// Текст общего прогресса (`getTotalProgressText`).
    #[must_use]
    pub fn total_progress_text(&self) -> Option<&str> {
        self.total_progress_text.as_deref()
    }

    /// Эффективное время задания (`getEffectiveJobTime`).
    #[must_use]
    pub const fn effective_job_time(&self) -> i64 {
        self.effective_job_time
    }

    /// Время последней постановки на паузу (`getJobPauseStartDate`).
    #[must_use]
    pub const fn job_pause_start_date(&self) -> i64 {
        self.job_pause_start_date
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use mc_translator::{Locale, Translator};

    use super::*;
    use crate::{FileJob, JobBehaviour, JobOptions};
    use mc_vfs::{FileHandle, FileSet};

    struct ProgressProbe {
        state: FileJobState,
        status: String,
        end_date: i64,
        effective_time: i64,
        total_percent: f32,
        transfer: Option<TransferMetrics>,
    }

    struct TransferMetrics {
        total: u64,
        skipped: u64,
        file_percent: f32,
        file_size: i64,
        file_bytes: u64,
    }

    impl JobBehaviour for ProgressProbe {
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

        fn status_string(&self, _job: &FileJob) -> String {
            self.status.clone()
        }

        fn total_percent_done(&self, _job: &FileJob) -> f32 {
            self.total_percent
        }

        fn transfer_progress(&self) -> Option<&dyn TransferProgress> {
            self.transfer.as_ref().map(|metrics| metrics as &dyn TransferProgress)
        }
    }

    impl TransferProgress for TransferMetrics {
        fn total_byte_count(&self) -> u64 {
            self.total
        }

        fn total_skipped_byte_count(&self) -> u64 {
            self.skipped
        }

        fn file_percent_done(&self) -> f32 {
            self.file_percent
        }

        fn current_file_size(&self) -> i64 {
            self.file_size
        }

        fn current_file_byte_count(&self) -> u64 {
            self.file_bytes
        }
    }

    fn translator() -> Arc<Translator> {
        Arc::new(Translator::bundled(&Locale::english()).expect("translator"))
    }

    fn probe_job(probe: ProgressProbe) -> FileJob {
        let state = probe.state;
        let end_date = probe.end_date;
        let effective_time = probe.effective_time;
        let job = FileJob::new(Arc::new(probe), FileSet::new(None), JobOptions::new(translator()));
        job.set_state(state);
        job.set_test_timing(end_date - effective_time, end_date, 0, 0);
        job
    }

    #[test]
    fn progress_probe__delegated_helpers__return_configured_values() {
        let probe = Arc::new(ProgressProbe {
            state: FileJobState::Running,
            status: "probe".to_owned(),
            end_date: 2_000,
            effective_time: 1_000,
            total_percent: 0.5,
            transfer: None,
        });
        let job = FileJob::new(probe.clone(), FileSet::new(None), JobOptions::new(translator()));
        let folder = mc_vfs::FileHandle::new(Arc::new(mc_vfs::DummyFile::new(
            mc_vfs::FileUrl::parse(
                "file:///tmp",
                &mc_vfs::SchemeRegistry::with_builtin_handlers(""),
            )
            .expect("url"),
        )));
        assert!(!probe.has_folder_changed_impl(&job, &folder));
        assert!(probe.process_file(&job, &folder, None));
        assert!(probe.transfer_progress().is_none());
    }

    #[test]
    fn new__defaults__match_java_fields() {
        let progress = JobProgress::new(true, 123);
        assert!(progress.is_transfer_file_job());
        assert_eq!(progress.last_time(), 123);
        assert_eq!(progress.job_status_string(), None);
        assert_eq!(progress.file_percent_int(), 0);
        assert_eq!(progress.file_progress_text(), None);
        assert_eq!(progress.bytes_total(), 0);
        assert_eq!(progress.total_bps(), 0);
        assert_eq!(progress.current_bps(), 0);
        assert_eq!(progress.total_percent_int(), 0);
        assert_eq!(progress.total_progress_text(), None);
        assert_eq!(progress.effective_job_time(), 0);
        assert_eq!(progress.job_pause_start_date(), 0);
    }

    #[test]
    fn calc_job_progress__non_transfer__label_full_and_finished() {
        let job = probe_job(ProgressProbe {
            state: FileJobState::Running,
            status: "Doing work".to_owned(),
            end_date: 2_000,
            effective_time: 1_000,
            total_percent: 0.5,
            transfer: None,
        });
        job.set_test_timing(1_000, 2_000, 0, 77);
        let mut progress = JobProgress::new(false, 2_000);

        assert!(!progress.calc_job_progress(&job, false));
        assert_eq!(progress.job_status_string(), Some("Doing work"));
        assert_eq!(progress.job_pause_start_date(), 77);
        assert_eq!(progress.total_progress_text(), None);

        assert!(progress.calc_job_progress(&job, true));
        assert_eq!(progress.total_percent_int(), 50);
        assert_eq!(progress.total_progress_text(), Some("50% - 1s"));
        assert_eq!(progress.effective_job_time(), 1_000);
        assert_eq!(progress.file_progress_text(), None);

        job.set_state(FileJobState::Finished);
        let mut finished = JobProgress::new(false, 2_000);
        assert!(finished.calc_job_progress(&job, false));
        assert_eq!(finished.job_status_string(), Some("Job finished"));
        assert_eq!(finished.total_progress_text(), Some("50% - 1s"));

        job.set_state(FileJobState::Interrupted);
        let mut interrupted = JobProgress::new(false, 2_000);
        assert!(interrupted.calc_job_progress(&job, false));
        assert_eq!(interrupted.job_status_string(), Some("Job finished"));
    }

    #[test]
    fn calc_job_progress__paused_and_zero_percent__handles_special_cases() {
        let paused = probe_job(ProgressProbe {
            state: FileJobState::Paused,
            status: "Paused status".to_owned(),
            end_date: 2_000,
            effective_time: 1_000,
            total_percent: 0.5,
            transfer: None,
        });
        let mut progress = JobProgress::new(false, 2_000);
        assert!(!progress.calc_job_progress(&paused, true));
        assert_eq!(progress.job_status_string(), Some("Paused status"));
        assert_eq!(progress.total_progress_text(), None);

        let zero = probe_job(ProgressProbe {
            state: FileJobState::Running,
            status: "Zero".to_owned(),
            end_date: 2_000,
            effective_time: 0,
            total_percent: 0.0,
            transfer: None,
        });
        zero.set_test_timing(2_000, 2_000, 0, 0);
        let mut progress = JobProgress::new(false, 2_000);
        assert!(progress.calc_job_progress(&zero, true));
        assert_eq!(progress.effective_job_time(), 1);
        assert_eq!(progress.total_percent_int(), 0);
        assert_eq!(progress.total_progress_text(), Some("0% - ?"));
    }

    #[test]
    fn calc_job_progress__transfer__computes_speeds_files_and_etas() {
        let metrics = TransferMetrics {
            total: 500,
            skipped: 100,
            file_percent: 0.5,
            file_size: 1_000,
            file_bytes: 500,
        };
        let job = probe_job(ProgressProbe {
            state: FileJobState::Running,
            status: "Transferring".to_owned(),
            end_date: 2_000,
            effective_time: 1_000,
            total_percent: 0.25,
            transfer: Some(metrics),
        });
        job.set_test_timing(1_000, 2_000, 0, 0);
        let mut progress = JobProgress::new(true, 1_500);
        assert!(progress.calc_job_progress(&job, true));
        assert!(progress.is_transfer_file_job());
        assert_eq!(progress.job_status_string(), Some("Transferring"));
        assert_eq!(progress.bytes_total(), 400);
        assert_eq!(progress.total_bps(), 400);
        assert_eq!(progress.current_bps(), 800);
        assert_eq!(progress.last_time(), 2_000);
        assert_eq!(progress.file_percent_int(), 50);
        assert_eq!(progress.file_progress_text(), Some("50% - 1s"));
        assert_eq!(progress.total_percent_int(), 25);
        assert_eq!(progress.total_progress_text(), Some("25% - 3s"));

        let done = probe_job(ProgressProbe {
            state: FileJobState::Running,
            status: "Done file".to_owned(),
            end_date: 2_000,
            effective_time: 1_000,
            total_percent: 1.0,
            transfer: Some(TransferMetrics {
                total: 1_000,
                skipped: 0,
                file_percent: 1.0,
                file_size: 1_000,
                file_bytes: 1_000,
            }),
        });
        let mut progress = JobProgress::new(true, 2_000);
        assert!(progress.calc_job_progress(&done, true));
        assert_eq!(progress.file_percent_int(), 100);
        assert_eq!(progress.file_progress_text(), Some("100%"));
        assert_eq!(progress.current_bps(), 0);
        assert_eq!(progress.total_progress_text(), Some("100%"));

        let unknown_size = probe_job(ProgressProbe {
            state: FileJobState::Running,
            status: "Unknown size".to_owned(),
            end_date: 2_000,
            effective_time: 1_000,
            total_percent: 0.5,
            transfer: Some(TransferMetrics {
                total: 0,
                skipped: 0,
                file_percent: 0.5,
                file_size: -1,
                file_bytes: 0,
            }),
        });
        let mut progress = JobProgress::new(true, 2_000);
        assert!(progress.calc_job_progress(&unknown_size, true));
        assert_eq!(progress.file_progress_text(), Some("50% - ?"));
        assert_eq!(progress.total_progress_text(), Some("50% - 1s"));

        let zero_bps = probe_job(ProgressProbe {
            state: FileJobState::Running,
            status: "Zero bps".to_owned(),
            end_date: 2_000,
            effective_time: 1_000,
            total_percent: 0.5,
            transfer: Some(TransferMetrics {
                total: 0,
                skipped: 0,
                file_percent: 0.5,
                file_size: 1_000,
                file_bytes: 0,
            }),
        });
        let mut progress = JobProgress::new(true, 2_000);
        assert!(progress.calc_job_progress(&zero_bps, true));
        assert_eq!(progress.file_progress_text(), Some("50% - ∞"));
        assert_eq!(progress.total_progress_text(), Some("50% - 1s"));
    }

    #[test]
    fn calc_job_progress__now_zero__uses_job_clock() {
        let job = probe_job(ProgressProbe {
            state: FileJobState::Running,
            status: "Clock".to_owned(),
            end_date: 0,
            effective_time: 1_000,
            total_percent: 1.0,
            transfer: None,
        });
        // end_date() == 0: now берётся из часов задания; effective время 0 -> 1.
        let mut progress = JobProgress::new(false, 0);
        assert!(progress.calc_job_progress(&job, true));
        assert_eq!(progress.total_progress_text(), Some("100%"));
    }
}
