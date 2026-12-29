//! Golden-фикстуры `mc-core` (этап 8.6): `docs/fixtures/core/*`.

use std::fs;
use std::sync::Arc;

use mc_testkit::{TempDir, fixture_path};
use mc_vfs::{FileError, FileHandle, FileOperation, FileUrl, SchemeRegistry};
use mc_vfs_local::LocalProtocolProvider;

use crate::dialog::BrowseLocationAction;
use crate::global_history::GlobalLocationHistory;
use crate::local_history::LocalLocationHistory;
use crate::location::LocationEvent;
use crate::nullable_file::NullableFile;
use crate::test_support::{FakeClock, TestEnv, english};

fn fixture_rows(relative: &str) -> Vec<Vec<String>> {
    let text = fs::read_to_string(fixture_path(relative)).expect("read fixture");
    text.lines()
        .filter(|line| !line.starts_with('#'))
        .skip(1)
        .map(|line| line.split('\t').map(str::to_owned).collect())
        .collect()
}

fn registry() -> Arc<SchemeRegistry> {
    let mut registry = SchemeRegistry::with_builtin_handlers("");
    LocalProtocolProvider::register(&mut registry);
    Arc::new(registry)
}

fn flag(value: bool) -> String {
    if value { "1".to_owned() } else { "0".to_owned() }
}

fn parse_operation(name: &str) -> FileOperation {
    match name {
        "READ_FILE" => FileOperation::ReadFile,
        "RANDOM_READ_FILE" => FileOperation::RandomReadFile,
        "WRITE_FILE" => FileOperation::WriteFile,
        "APPEND_FILE" => FileOperation::AppendFile,
        "RANDOM_WRITE_FILE" => FileOperation::RandomWriteFile,
        "CREATE_DIRECTORY" => FileOperation::CreateDirectory,
        "LIST_CHILDREN" => FileOperation::ListChildren,
        "DELETE" => FileOperation::Delete,
        "COPY_REMOTELY" => FileOperation::CopyRemotely,
        "RENAME" => FileOperation::Rename,
        "CHANGE_DATE" => FileOperation::ChangeDate,
        "CHANGE_PERMISSION" => FileOperation::ChangePermission,
        "GET_FREE_SPACE" => FileOperation::GetFreeSpace,
        "GET_TOTAL_SPACE" => FileOperation::GetTotalSpace,
        other => panic!("unknown file operation {other}"),
    }
}

fn operation_result<T>(result: Result<T, FileError>, on_ok: impl Fn(T) -> String) -> String {
    match result {
        Ok(value) => on_ok(value),
        Err(FileError::UnsupportedOperation(operation)) => {
            format!("unsupported:{}", operation.as_str())
        }
        Err(other) => format!("error:{other:?}"),
    }
}

fn nullable_probe(file: &FileHandle, probe: &str) -> String {
    let ok_string = |value: String| value;
    let operation_probe = probe.strip_prefix("supports_").map(parse_operation);
    if let Some(operation) = operation_probe {
        return flag(file.is_file_operation_supported(operation));
    }
    match probe {
        "url" => file.url().to_string(),
        "name" => file.name().to_owned(),
        "extension" => file.extension().unwrap_or("-").to_owned(),
        "base_name" => file.base_name().to_owned(),
        "absolute_path" => file.absolute_path(),
        "absolute_path_no_sep" => file.absolute_path_with(false),
        "canonical_path" => file.canonical_path(),
        "canonical_path_no_sep" => file.canonical_path_with(false),
        "exists" => flag(file.exists()),
        "is_directory" => flag(file.is_directory()),
        "is_symlink" => flag(file.is_symlink()),
        "is_archive" => flag(file.is_archive()),
        "is_system" => flag(file.is_system()),
        "is_hidden" => flag(file.is_hidden()),
        "is_browsable" => flag(file.is_browsable()),
        "can_read" => flag(file.can_read()),
        "can_get_owner" => flag(file.can_get_owner()),
        "can_get_group" => flag(file.can_get_group()),
        "owner" => file.owner().unwrap_or("-").to_owned(),
        "group" => file.group().unwrap_or("-").to_owned(),
        "size" => file.size().to_string(),
        "date" => file.date().to_string(),
        "parent" => file.parent().map_or_else(|| "-".to_owned(), |p| p.absolute_path()),
        "root" => file.root().map_or_else(|_| "error".to_owned(), |r| r.absolute_path()),
        "permissions" => {
            let value = file.permissions().int_value();
            if value == 0 { "-".to_owned() } else { value.to_string() }
        }
        "changeable_permissions" => {
            let value = file.changeable_permissions().int_value();
            if value == 0 { "-".to_owned() } else { value.to_string() }
        }
        // Не портированы в Rust-модели `File` (см. бэклог #77).
        "custom_extension" | "underlying_object" => "-".to_owned(),
        "set_parent_then_parent" => {
            file.set_parent(Some(file.clone()));
            file.parent().map_or_else(|| "-".to_owned(), |p| p.absolute_path())
        }
        "input_stream" => operation_result(file.input_stream().map(|_| ()), |()| "ok".to_owned()),
        "output_stream" => operation_result(file.output_stream().map(|_| ()), |()| "ok".to_owned()),
        "append_output_stream" => {
            operation_result(file.append_output_stream().map(|_| ()), |()| "ok".to_owned())
        }
        "random_access_input_stream" => {
            operation_result(file.random_access_input_stream().map(|_| ()), |()| "ok".to_owned())
        }
        "random_access_output_stream" => {
            operation_result(file.random_access_output_stream().map(|_| ()), |()| "ok".to_owned())
        }
        "delete" => operation_result(file.delete(), |()| "ok".to_owned()),
        "mkdir" => operation_result(file.mkdir(), |()| "ok".to_owned()),
        "change_date" => {
            operation_result(file.change_date(1_234_567_890_000), |()| "ok".to_owned())
        }
        "change_permission" => operation_result(
            file.change_permission(
                mc_vfs::PermissionAccess::User,
                mc_vfs::PermissionType::Read,
                true,
            ),
            |()| "ok".to_owned(),
        ),
        "copy_remotely_to" => {
            let other = NullableFile::handle(file.url().clone());
            operation_result(file.copy_remotely_to(&other), |()| "ok".to_owned())
        }
        "free_space" => operation_result(file.free_space(), |value| value.to_string()),
        "total_space" => operation_result(file.total_space(), |value| value.to_string()),
        "ls" => operation_result(file.children(), |_| ok_string("ok".to_owned())),
        "rename_to" => {
            let other = NullableFile::handle(file.url().clone());
            operation_result(file.rename_to(&other), |()| "ok".to_owned())
        }
        other => panic!("unknown nullable probe {other}"),
    }
}

#[test]
fn nullable_file_fixture__java_nullable_file__matches() {
    let rows = fixture_rows("core/nullable_file.tsv");
    assert_eq!(rows.len(), 57);
    let registry = registry();
    let url = FileUrl::parse("file:///nonexistent/path/missing.txt", &registry).expect("url");
    let file = NullableFile::handle(url);
    for row in rows {
        assert_eq!(nullable_probe(&file, &row[0]), row[1], "probe {}", row[0]);
    }
}

#[test]
fn workable_folder_fixture__java_get_workable_folder__matches() {
    let dir = TempDir::new("core-workable").expect("temp dir");
    let root = dir.path();
    fs::create_dir_all(root.join("existing/sub")).expect("dirs");
    let env = TestEnv::new(Arc::new(FakeClock::new(0)));
    let prefix = root.to_string_lossy().into_owned();
    let rows = fixture_rows("core/workable_folder.tsv");
    assert_eq!(rows.len(), 5);
    for row in rows {
        let folder = env.handle(&root.join(&row[1]));
        let result = env.changer.get_workable_folder(&folder).expect("workable folder");
        assert_eq!(result.absolute_path().replace(&prefix, "<TMP>"), row[2], "case {}", row[0]);
        assert_eq!(flag(result.exists()), row[3], "case {}", row[0]);
        assert_eq!(flag(result.is_directory()), row[4], "case {}", row[0]);
    }
}

#[test]
fn global_history_fixture__java_location_history__matches() {
    let registry = registry();
    let rows = fixture_rows("core/global_history.tsv");
    assert_eq!(rows.len(), 15);
    let mut history = GlobalLocationHistory::new();
    let mut last_filled = 0_usize;
    for row in rows {
        let step = &row[0];
        let action = row[1].as_str();
        match action {
            "changed" => {
                let url = FileUrl::parse(&row[2], &registry).expect("url");
                history.location_changed(&LocationEvent::new(url));
            }
            "filled_through" => {
                let index = row[2]
                    .trim_start_matches("file:///loc-")
                    .trim_end_matches('/')
                    .parse::<usize>()
                    .expect("filled_through index");
                for next in (last_filled + 1)..=index {
                    let url =
                        FileUrl::parse(&format!("file:///loc-{next}/"), &registry).expect("url");
                    history.location_changed(&LocationEvent::new(url));
                }
                last_filled = index;
            }
            "clear" => {
                history = GlobalLocationHistory::new();
                last_filled = 0;
            }
            "history_copy_cleared" => {
                let mut copy = history.history();
                copy.clear();
                assert_eq!(copy.len(), 0);
            }
            "query" => {}
            other => panic!("unknown global history action {other}"),
        }
        let history_text = if history.history().is_empty() {
            "-".to_owned()
        } else {
            history.history().iter().map(ToString::to_string).collect::<Vec<_>>().join(";")
        };
        let contains_url = FileUrl::parse(&row[5], &registry).expect("contains url");
        assert_eq!(history_text, row[3], "step {step}");
        assert_eq!(flag(history.contains(&contains_url)), row[4], "step {step}");
    }
}

#[test]
fn local_history_fixture__java_local_location_history__matches() {
    let dir = TempDir::new("core-local-history").expect("temp dir");
    let work = dir.path().join("work");
    fs::create_dir_all(&work).expect("work dir");
    fs::write(work.join("file.txt"), "x").expect("file");
    let registry = registry();
    let prefix = dir.path().to_string_lossy().into_owned();
    let mut history = LocalLocationHistory::new(Arc::clone(&registry));
    let rows = fixture_rows("core/local_history.tsv");
    assert_eq!(rows.len(), 26);
    for row in rows {
        let input = row[2].replace("<TMP>", &prefix);
        let url = FileUrl::parse(&input, &registry).expect("url");
        match row[1].as_str() {
            "add" | "fill" | "query" => {}
            other => panic!("unknown local history action {other}"),
        }
        if row[1] == "add" {
            history.try_to_add_to_history(&url);
        }
        if row[1] == "fill" {
            let last = input
                .trim_start_matches("file:///cap/")
                .trim_end_matches('/')
                .parse::<usize>()
                .expect("fill index");
            for next in 0..=last {
                let url = FileUrl::parse(&format!("file:///cap/{next}/"), &registry).expect("url");
                history.try_to_add_to_history(&url);
            }
        }
        let join = |urls: Vec<FileUrl>| {
            if urls.is_empty() {
                "-".to_owned()
            } else {
                urls.iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
                    .join(";")
                    .replace(&prefix, "<TMP>")
            }
        };
        assert_eq!(flag(history.has_back_folder()), row[3], "step {}", row[0]);
        assert_eq!(flag(history.has_forward_folder()), row[4], "step {}", row[0]);
        assert_eq!(join(history.back_folders()), row[5], "step {}", row[0]);
        assert_eq!(join(history.forward_folders()), row[6], "step {}", row[0]);
        assert_eq!(flag(history.history_contains(&url)), row[7], "step {}", row[0]);
        let recallable = history
            .last_recallable_folder()
            .map_or_else(|| "-".to_owned(), |path| path.replace(&prefix, "<TMP>"));
        assert_eq!(recallable, row[8], "step {}", row[0]);
    }
}

#[test]
fn browse_actions_fixture__java_action_keys_and_names__match() {
    let rows = fixture_rows("core/browse_actions.tsv");
    assert_eq!(rows.len(), 3);
    let translator = english();
    for row in rows {
        let action = match row[0].as_str() {
            "CANCEL" => BrowseLocationAction::Cancel,
            "BROWSE" => BrowseLocationAction::Browse,
            "DOWNLOAD" => BrowseLocationAction::Download,
            other => panic!("unknown action {other}"),
        };
        assert_eq!(action.action_key(), row[1], "{}", row[0]);
        assert_eq!(action.action_name(&translator), row[2], "{}", row[0]);
    }
}
