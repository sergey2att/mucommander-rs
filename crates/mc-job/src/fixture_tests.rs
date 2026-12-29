//! Golden-фикстуры `mc-job` (этап 8.4): `docs/fixtures/job/*`.

use std::fs;
use std::sync::Arc;

use mc_testkit::{TempDir, fixture_path};
use mc_translator::{Locale, Translator};
use mc_vfs::{FileHandle, FileSet, FileUrl, SchemeRegistry};
use mc_vfs_local::LocalFile;

use crate::{
    CopyJob, CopyMode, DeleteJob, FileCollisionAction, FileJob, FileJobAction, FileJobState,
    JobBehaviour, JobOptions, JobProgress, MkdirJob, MoveJob, TransferProgress,
    check_for_collision, format_duration,
};

fn fixture_rows(relative: &str) -> Vec<Vec<String>> {
    let text = fs::read_to_string(fixture_path(relative)).expect("read fixture");
    text.lines()
        .filter(|line| !line.starts_with('#'))
        .skip(1)
        .map(|line| line.split('\t').map(str::to_owned).collect())
        .collect()
}

fn unescape_field(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut chars = value.chars();
    while let Some(ch) = chars.next() {
        if ch != '\\' {
            out.push(ch);
            continue;
        }
        match chars.next() {
            Some('\\') | None => out.push('\\'),
            Some('t') => out.push('\t'),
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            Some(other) => {
                out.push('\\');
                out.push(other);
            }
        }
    }
    out
}

fn optional_field(value: &str) -> Option<String> {
    match value {
        "-" => None,
        "<empty>" => Some(String::new()),
        other => Some(unescape_field(other)),
    }
}

fn english() -> Arc<Translator> {
    Arc::new(Translator::bundled(&Locale::english()).expect("translator"))
}

fn parse_state(value: &str) -> FileJobState {
    match value {
        "not_started" => FileJobState::NotStarted,
        "running" => FileJobState::Running,
        "paused" => FileJobState::Paused,
        "interrupted" => FileJobState::Interrupted,
        "finished" => FileJobState::Finished,
        other => panic!("unknown state {other}"),
    }
}

#[test]
fn actions_fixture__java_action_keys_and_names__match() {
    let rows = fixture_rows("job/actions.tsv");
    assert_eq!(rows.len(), 6);
    let translator = english();
    for row in rows {
        let action = match row[0].as_str() {
            "SKIP" => FileJobAction::Skip,
            "SKIP_ALL" => FileJobAction::SkipAll,
            "RETRY" => FileJobAction::Retry,
            "CANCEL" => FileJobAction::Cancel,
            "APPEND" => FileJobAction::Append,
            "OK" => FileJobAction::Ok,
            other => panic!("unknown action {other}"),
        };
        assert_eq!(action.action_key(), row[1], "{}", row[0]);
        assert_eq!(action.action_name(&translator), unescape_field(&row[2]), "{}", row[0]);
    }
}

#[test]
fn duration_fixture__java_duration_format__matches() {
    let rows = fixture_rows("job/duration.tsv");
    assert_eq!(rows.len(), 14);
    let translator = english();
    for row in rows {
        let ms: i64 = row[1].parse().expect("duration");
        assert_eq!(format_duration(ms, &translator), unescape_field(&row[2]), "case {}", row[0]);
    }
}

#[test]
fn collisions_fixture__java_file_collision_checker__matches() {
    let dir = TempDir::new("job-collisions").expect("tempdir");
    let root = dir.path();
    fs::create_dir_all(root.join("dir/sub")).expect("dirs");
    fs::create_dir_all(root.join("other_dir")).expect("other dir");
    fs::write(root.join("dir/child.txt"), "x").expect("child");
    fs::write(root.join("dir/sub/nested.txt"), "y").expect("nested");
    fs::write(root.join("other.txt"), "z").expect("other");
    let handle = |relative: &str| {
        let path = root.join(relative).to_string_lossy().into_owned();
        FileHandle::new(Arc::new(LocalFile::from_path(&path).expect("local file")))
    };
    let rows = fixture_rows("job/collisions.tsv");
    assert_eq!(rows.len(), 12);
    for row in rows {
        let source = if row[1] == "-" { None } else { Some(handle(&row[1])) };
        let dest = handle(&row[2]);
        let collision = check_for_collision(source.as_ref(), &dest);
        assert_eq!(collision.code().to_string(), row[3], "case {}", row[0]);
        assert_eq!(collision.as_str(), row[4], "case {}", row[0]);
    }
}

struct FixtureTransfer {
    total: u64,
    skipped: u64,
    file_percent: f32,
    file_size: i64,
    file_bytes: u64,
}

impl TransferProgress for FixtureTransfer {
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

struct FixtureBehaviour {
    status: String,
    total_percent: f32,
    transfer: Option<FixtureTransfer>,
}

impl JobBehaviour for FixtureBehaviour {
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

#[test]
fn progress_fixture__java_calc_job_progress__matches() {
    let rows = fixture_rows("job/progress.tsv");
    assert_eq!(rows.len(), 14);
    let translator = english();
    for row in rows {
        let case_id = &row[0];
        let is_transfer = row[1] == "true";
        let full_update = row[2] == "true";
        let state = parse_state(&row[3]);
        let status = unescape_field(&row[4]);
        let end_date: i64 = row[5].parse().expect("end_date");
        let effective_time: i64 = row[6].parse().expect("effective_time");
        let pause_start: i64 = row[7].parse().expect("pause_start");
        let total_percent: f32 = row[8].parse().expect("total_percent");
        let total: u64 = row[9].parse().expect("total_bytes");
        let skipped: u64 = row[10].parse().expect("skipped_bytes");
        let file_percent: f32 = row[11].parse().expect("file_percent");
        let file_size: i64 = row[12].parse().expect("file_size");
        let file_bytes: u64 = row[13].parse().expect("file_bytes");
        let last_time: i64 = row[14].parse().expect("last_time");

        let transfer = is_transfer.then_some(FixtureTransfer {
            total,
            skipped,
            file_percent,
            file_size,
            file_bytes,
        });
        let job = FileJob::new(
            Arc::new(FixtureBehaviour { status, total_percent, transfer }),
            FileSet::new(None),
            JobOptions::new(Arc::clone(&translator)),
        );
        job.set_state(state);
        job.set_test_timing(end_date - effective_time, end_date, 0, pause_start);
        let mut progress = JobProgress::new(is_transfer, last_time);
        let ret = progress.calc_job_progress(&job, full_update);

        assert_eq!(ret.to_string(), row[15], "case {case_id} ret");
        assert_eq!(
            progress.job_status_string().map(str::to_owned),
            optional_field(&row[16]),
            "case {case_id} job_status"
        );
        assert_eq!(progress.file_percent_int().to_string(), row[17], "case {case_id} file_pct");
        assert_eq!(
            progress.file_progress_text().map(str::to_owned),
            optional_field(&row[18]),
            "case {case_id} file_text"
        );
        assert_eq!(progress.bytes_total().to_string(), row[19], "case {case_id} bytes_total");
        assert_eq!(progress.total_bps().to_string(), row[20], "case {case_id} total_bps");
        assert_eq!(progress.last_time().to_string(), row[21], "case {case_id} last_time");
        assert_eq!(progress.current_bps().to_string(), row[22], "case {case_id} current_bps");
        assert_eq!(progress.total_percent_int().to_string(), row[23], "case {case_id} total_pct");
        assert_eq!(
            progress.total_progress_text().map(str::to_owned),
            optional_field(&row[24]),
            "case {case_id} total_text"
        );
        assert_eq!(progress.effective_job_time().to_string(), row[25], "case {case_id} effective");
        assert_eq!(
            progress.job_pause_start_date().to_string(),
            row[26],
            "case {case_id} pause_start"
        );
    }
}

struct StatusBehaviour;

impl JobBehaviour for StatusBehaviour {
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

#[test]
fn status_fixture__java_default_status_string__matches() {
    let dir = TempDir::new("job-status").expect("tempdir");
    let path = dir.path().join("file.txt");
    fs::write(&path, "x").expect("write");
    let job =
        FileJob::new(Arc::new(StatusBehaviour), FileSet::new(None), JobOptions::new(english()));
    let rows = fixture_rows("job/status.tsv");
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0][0], "initial");
    assert_eq!(job.status_string(), unescape_field(&rows[0][1]));
    assert_eq!(job.current_filename(), "");

    let file = FileHandle::new(Arc::new(
        LocalFile::from_path(&path.to_string_lossy()).expect("local file"),
    ));
    job.next_file(&file);
    assert_eq!(rows[1][0], "after_next_file");
    assert_eq!(job.status_string(), unescape_field(&rows[1][1]));
    assert_eq!(job.current_filename(), unescape_field(&rows[1][2]));
}

#[test]
fn collision_property_helpers__url_fixture_sanity() {
    // Дополнительно проверяем, что DummyFile-хендлы с одинаковыми URL
    // сравниваются как один файл (используется proptest в tests/properties.rs).
    let registry = SchemeRegistry::with_builtin_handlers("");
    let url = FileUrl::parse("file:///tmp/a", &registry).expect("url");
    let handle = FileHandle::new(Arc::new(mc_vfs::DummyFile::new(url)));
    assert_eq!(check_for_collision(Some(&handle), &handle).as_str(), "SAME_SOURCE_AND_DESTINATION");
}

#[test]
fn collision_actions_fixture__java_collision_action_names__match() {
    let rows = fixture_rows("job/collision_actions.tsv");
    assert_eq!(rows.len(), 8);
    let translator = english();
    for row in rows {
        let action = match row[0].as_str() {
            "ASK" => FileCollisionAction::Ask,
            "CANCEL" => FileCollisionAction::Cancel,
            "SKIP" => FileCollisionAction::Skip,
            "OVERWRITE" => FileCollisionAction::Overwrite,
            "OVERWRITE_IF_OLDER" => FileCollisionAction::OverwriteIfOlder,
            "OVERWRITE_IF_SIZE_DIFFERS" => FileCollisionAction::OverwriteIfSizeDiffers,
            "RESUME" => FileCollisionAction::Resume,
            "RENAME" => FileCollisionAction::Rename,
            other => panic!("unknown collision action {other}"),
        };
        assert_eq!(action.action_key(), row[1], "{}", row[0]);
        assert_eq!(action.action_name(&translator), unescape_field(&row[2]), "{}", row[0]);
    }
}

#[test]
fn impl_status_fixture__java_job_status_strings__match() {
    let dir = TempDir::new("job-impl-status").expect("tempdir");
    let base = FileHandle::new(Arc::new(
        LocalFile::from_path(&dir.path().to_string_lossy()).expect("local file"),
    ));
    let file_path = dir.path().join("file.txt");
    fs::write(&file_path, b"x").expect("write");
    let file = FileHandle::new(Arc::new(
        LocalFile::from_path(&file_path.to_string_lossy()).expect("local file"),
    ));
    let rows = fixture_rows("job/impl_status.tsv");
    assert_eq!(rows.len(), 11);
    let translator = english();
    let files =
        |base: &FileHandle, file: &FileHandle| FileSet::from_file(Some(base.clone()), file.clone());
    let check = |job: &FileJob, case: &str| {
        let row = rows.iter().find(|row| row[0] == case).expect("fixture row");
        assert_eq!(job.status_string(), unescape_field(&row[1]), "case {case}");
        assert_eq!(
            job.current_filename(),
            optional_field(&row[2]).unwrap_or_default(),
            "case {case}"
        );
    };

    let copy = CopyJob::new(
        files(&base, &file),
        base.clone(),
        None,
        CopyMode::Copy,
        FileCollisionAction::Ask,
        JobOptions::new(Arc::clone(&translator)),
    );
    check(&copy, "copy_initial");
    copy.next_file(&file);
    check(&copy, "copy_after_file");

    let download = CopyJob::new(
        files(&base, &file),
        base.clone(),
        None,
        CopyMode::Download,
        FileCollisionAction::Ask,
        JobOptions::new(Arc::clone(&translator)),
    );
    check(&download, "download_initial");
    download.next_file(&file);
    check(&download, "download_after_file");

    let move_job = MoveJob::new(
        files(&base, &file),
        base.clone(),
        None,
        false,
        FileCollisionAction::Ask,
        JobOptions::new(Arc::clone(&translator)),
    );
    check(&move_job, "move_initial");
    move_job.next_file(&file);
    check(&move_job, "move_after_file");

    let delete = DeleteJob::new(files(&base, &file), JobOptions::new(Arc::clone(&translator)));
    check(&delete, "delete_initial");
    delete.next_file(&file);
    check(&delete, "delete_after_file");

    let mkdir = MkdirJob::mkdir(files(&base, &file), JobOptions::new(Arc::clone(&translator)));
    check(&mkdir, "mkdir_initial");
    mkdir.next_file(&file);
    check(&mkdir, "mkdir_after_file");

    // Verifying status: копирование с проверкой целостности оставляет флаг.
    let dest_dir = dir.path().join("dest");
    fs::create_dir(&dest_dir).expect("mkdir dest");
    let dest = FileHandle::new(Arc::new(
        LocalFile::from_path(&dest_dir.to_string_lossy()).expect("local file"),
    ));
    let verify = CopyJob::new(
        files(&base, &file),
        dest,
        None,
        CopyMode::Copy,
        FileCollisionAction::Ask,
        JobOptions::new(translator),
    );
    verify.set_integrity_check_enabled(true);
    verify.start();
    crate::test_support::wait_terminal(&verify);
    assert_eq!(verify.state(), FileJobState::Finished);
    let row = rows.iter().find(|row| row[0] == "copy_verifying").expect("fixture row");
    assert_eq!(verify.status_string(), unescape_field(&row[1]));
    assert_eq!(verify.current_filename(), optional_field(&row[2]).unwrap_or_default());
}
