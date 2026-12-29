//! Golden-фикстуры `docs/fixtures/os-macos/*` (сняты с Java-оригинала:
//! `Fixtures ... osmacos`).

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::sync::Arc;

use mc_command::CommandRegistry;
use mc_os_api::DesktopAdapter;
use mc_testkit::{TempDir, fixture_path};
use mc_vfs::FileHandle;
use mc_vfs_local::LocalFile;

use crate::adapter::OSXDesktopAdapter;
use crate::applescript::execute;
use crate::file_utils::{COMMENT_PROPERTY_NAME, parse_binary_plist_string, spotlight_comment};
use crate::probe::{CommandOutput, ScriptResult};
use crate::test_support::MockProbe;
use crate::trash::{
    COUNT_TRASH_ITEMS_APPLESCRIPT, EMPTY_TRASH_APPLESCRIPT, OSXTrash, REVEAL_TRASH_APPLESCRIPT,
    move_to_trash_applescript,
};

fn read_tsv(relative: &str) -> Vec<Vec<String>> {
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

fn hex_decode(hex: &str) -> Vec<u8> {
    assert!(hex.len() % 2 == 0, "hex length must be even");
    (0..hex.len())
        .step_by(2)
        .map(|index| u8::from_str_radix(&hex[index..index + 2], 16).expect("hex byte"))
        .collect()
}

fn local(path: &str) -> FileHandle {
    FileHandle::new(Arc::new(LocalFile::from_path(path).expect("local file")))
}

const HOME: &str = "/Users/fixture";

fn out(stdout: &str, stderr: &str, exit_code: i32) -> CommandOutput {
    CommandOutput {
        stdout: stdout.to_owned(),
        stderr: stderr.to_owned(),
        exit_code: Some(exit_code),
    }
}

#[test]
fn fixture__adapter_and_commands__match_java_original() {
    let cases = read_tsv("os-macos/cases.tsv");
    let adapter_rows = read_tsv("os-macos/adapter.tsv");
    let mut expected_adapter: BTreeMap<(String, String), String> = BTreeMap::new();
    for row in &adapter_rows {
        expected_adapter.insert((row[0].clone(), row[1].clone()), unescape_field(&row[3]));
    }
    let mut expected_commands: BTreeMap<String, BTreeMap<String, (String, String, String)>> =
        BTreeMap::new();
    for row in read_tsv("os-macos/commands.tsv") {
        expected_commands.entry(row[0].clone()).or_default().insert(
            row[1].clone(),
            (unescape_field(&row[2]), unescape_field(&row[3]), row[4].clone()),
        );
    }

    let dir = TempDir::new("os-macos-fixture-adapter").expect("temp dir");
    for case in &cases {
        let case_id = &case[0];
        let mut probe = MockProbe::default().env("HOME", HOME);
        if case[1] != "-" {
            let exit: i32 = case[2].parse().expect("dscl exit");
            let stderr = if exit == 0 { "" } else { "DS Error" };
            probe = probe.command_output(
                "dscl",
                &[".", "-read", HOME, "UserShell"],
                Some(out(&unescape_field(&case[1]), stderr, exit)),
            );
        }
        let mut adapter = OSXDesktopAdapter::new(Arc::new(probe));
        let actual = [
            ("name", adapter.name().to_owned()),
            ("available", if adapter.is_available() { "1".to_owned() } else { "0".to_owned() }),
            ("shell", adapter.default_shell().to_owned()),
            ("multiclick", adapter.multi_click_interval().to_string()),
        ];
        for (key, value) in actual {
            let expected = expected_adapter
                .remove(&(case_id.clone(), key.to_owned()))
                .unwrap_or_else(|| panic!("no fixture row {case_id}/{key}"));
            assert_eq!(value, expected, "{case_id}/{key}");
        }

        let mut registry = CommandRegistry::new(dir.path());
        adapter.init(&mut registry, false).expect("init");
        let mut actual_commands = BTreeMap::new();
        for command in registry.commands() {
            actual_commands.insert(
                command.alias().to_owned(),
                (
                    command.command().to_owned(),
                    command.display_name().to_owned(),
                    command.command_type().yaml_name().to_owned(),
                ),
            );
        }
        let expected = expected_commands.remove(case_id).expect("fixture commands");
        assert_eq!(actual_commands, expected, "{case_id}");
    }
    assert!(expected_adapter.is_empty(), "unused adapter fixture rows");
    assert!(expected_commands.is_empty(), "unused command fixture rows");
}

const USER_SHELL: &str = "/fixture/bin/user-shell";
const DUTI: &str = "/fixture/bin/duti";

fn open_with_probe(case_id: &str) -> Arc<MockProbe> {
    let shell_probe = MockProbe::default().env("HOME", "/Users/fixture").command_output(
        "dscl",
        &[".", "-read", "/Users/fixture", "UserShell"],
        Some(out(&format!("UserShell: {USER_SHELL}\n"), "", 0)),
    );
    let probe = match case_id {
        "duti_missing" => shell_probe.command_output(
            USER_SHELL,
            &["-c", "command -v duti"],
            Some(out("", "", 0)),
        ),
        "duti_bad_help" => shell_probe
            .command_output(
                USER_SHELL,
                &["-c", "command -v duti"],
                Some(out(&format!("{DUTI}\n"), "", 0)),
            )
            .command_output(DUTI, &["-h"], Some(out("", "usage without key\n", 1)))
            .command_output(
                DUTI,
                &["-e", "txt"],
                Some(out("UTTypeIdentifier = public.plain-text\n", "", 0)),
            )
            .command_output(DUTI, &["-e", "xyz"], Some(out("UTTypeIdentifier = \n", "", 0)))
            .command_output(DUTI, &["-l", "public.plain-text"], Some(out("", "", 1))),
        "duti_normal" => shell_probe
            .command_output(
                USER_SHELL,
                &["-c", "command -v duti"],
                Some(out(&format!("{DUTI}\n"), "", 0)),
            )
            .command_output(DUTI, &["-h"], Some(out("", "usage: duti bundle_id\n", 1)))
            .command_output(
                DUTI,
                &["-e", "txt"],
                Some(out("UTTypeIdentifier = public.plain-text\n", "", 0)),
            )
            .command_output(DUTI, &["-e", "xyz"], Some(out("UTTypeIdentifier = \n", "", 0)))
            .command_output(
                DUTI,
                &["-l", "public.plain-text"],
                Some(out(
                    "com.apple.TextEdit\ncom.microsoft.VSCode\ncom.example.with space\ncom.example.Zed\ncom.unknown.notes\n",
                    "",
                    0,
                )),
            )
            .command_output(
                "mdfind",
                &["kMDItemCFBundleIdentifier", "=", "com.apple.TextEdit"],
                Some(out("/System/Applications/TextEdit.app\n", "", 0)),
            )
            .command_output(
                "mdfind",
                &["kMDItemCFBundleIdentifier", "=", "com.microsoft.VSCode"],
                Some(out("/Applications/Visual Studio Code.app\n", "", 0)),
            )
            .command_output(
                "mdfind",
                &["kMDItemCFBundleIdentifier", "=", "com.example.Zed"],
                Some(out("/Applications/Zed.app\n", "", 0)),
            )
            .command_output(
                "mdfind",
                &["kMDItemCFBundleIdentifier", "=", "com.unknown.notes"],
                Some(out("", "", 0)),
            ),
        other => panic!("unexpected open-with case {other}"),
    };
    Arc::new(probe)
}

#[test]
fn fixture__open_with__match_java_original() {
    let mut expected: BTreeMap<(String, String, String), String> = BTreeMap::new();
    for row in read_tsv("os-macos/open_with.tsv") {
        expected.insert((row[0].clone(), row[1].clone(), row[2].clone()), row[3].clone());
    }
    let mut failure: Option<String> = None;
    for case_id in ["duti_missing", "duti_bad_help", "duti_normal"] {
        let probe = open_with_probe(case_id);
        let mut adapter = OSXDesktopAdapter::new(probe);
        let actual = [
            ("can_enable".to_owned(), "-".to_owned(), adapter.can_enable_open_with_apps()),
            ("available".to_owned(), "-".to_owned(), adapter.is_open_with_apps_available()),
        ];
        for (key, name, value) in actual {
            let want = expected
                .remove(&(case_id.to_owned(), key.clone(), name.clone()))
                .unwrap_or_else(|| panic!("no fixture row {case_id}/{key}/{name}"));
            assert_eq!(if value { "1" } else { "0" }, want, "{case_id}/{key}");
        }
        let uti_cases: [(&str, Option<&str>); 5] = [
            ("txt", Some("txt")),
            ("TXT", Some("TXT")),
            ("xyz", Some("xyz")),
            ("(null)", None),
            ("(empty)", Some("")),
        ];
        for (name, ext) in uti_cases {
            let value = adapter.get_uti_for_extension(ext);
            let want = expected
                .remove(&(case_id.to_owned(), "uti".to_owned(), name.to_owned()))
                .unwrap_or_else(|| panic!("no fixture row {case_id}/uti/{name}"));
            assert_eq!(value, want, "{case_id}/uti/{name}");
        }
        let commands = adapter.get_apps_for_open_with(&local("/tmp/doc.txt"));
        let count_key = (case_id.to_owned(), "apps_count".to_owned(), "-".to_owned());
        let want_count = expected.remove(&count_key).expect("apps_count row");
        if commands.len().to_string() != want_count {
            failure = Some(format!("{case_id}: apps_count {}", commands.len()));
        }
        for (index, command) in commands.iter().enumerate() {
            let row = format!(
                "{}|{}|{}|{}",
                command.display_name(),
                command.alias(),
                command.command(),
                command.command_type().yaml_name()
            );
            let key = (case_id.to_owned(), "app".to_owned(), (index + 1).to_string());
            let want = expected.remove(&key).unwrap_or_else(|| panic!("no fixture row {key:?}"));
            if row != want {
                failure = Some(format!("{case_id} app {}: {row} != {want}", index + 1));
            }
        }
    }
    assert!(failure.is_none(), "{}", failure.unwrap_or_default());
    assert!(expected.is_empty(), "unused open_with fixture rows: {expected:?}");
}

#[test]
fn fixture__trash_and_applescript__match_java_original() {
    let mut expected: BTreeMap<(String, String, String), String> = BTreeMap::new();
    for row in read_tsv("os-macos/trash.tsv") {
        expected.insert((row[0].clone(), row[1].clone(), row[2].clone()), row[3].clone());
    }

    // trash_normal: обычный сценарий с успешными AppleScript-скриптами.
    let move_script = move_to_trash_applescript(&[
        "/tmp/work/a file.txt".to_owned(),
        "/tmp/work/b.txt".to_owned(),
    ]);
    let probe = Arc::new(
        MockProbe::default()
            .apple_script(COUNT_TRASH_ITEMS_APPLESCRIPT, Some(ScriptResult::ok(" 3")))
            .apple_script(EMPTY_TRASH_APPLESCRIPT, Some(ScriptResult::ok("")))
            .apple_script(REVEAL_TRASH_APPLESCRIPT, Some(ScriptResult::ok("")))
            .apple_script(&move_script, Some(ScriptResult::ok(""))),
    );
    let trash = OSXTrash::new(probe);
    let work_file = local("/tmp/work/a.txt");
    assert_eq!(
        if trash.can_move_to_trash(&work_file) { "1" } else { "0" },
        expected[&("trash_normal".to_owned(), "can_move".to_owned(), "local".to_owned())]
    );
    for path in [
        "/Users/fixture/.Trash",
        "/Users/fixture/.Trash/file.txt",
        "/Users/fixture/Documents/file.txt",
    ] {
        let actual = if trash.is_trash_file(&local(path)) { "1" } else { "0" };
        let key = ("trash_normal".to_owned(), "is_trash".to_owned(), path.to_owned());
        assert_eq!(actual, expected[&key], "{path}");
    }
    assert_eq!(
        if trash.can_empty() { "1" } else { "0" },
        expected[&("trash_normal".to_owned(), "can_empty".to_owned(), "-".to_owned())]
    );
    assert_eq!(
        if trash.can_open() { "1" } else { "0" },
        expected[&("trash_normal".to_owned(), "can_open".to_owned(), "-".to_owned())]
    );
    assert_eq!(
        trash.item_count().to_string(),
        expected[&("trash_normal".to_owned(), "count".to_owned(), "-".to_owned())]
    );
    assert_eq!(
        if trash.empty() { "1" } else { "0" },
        expected[&("trash_normal".to_owned(), "empty".to_owned(), "-".to_owned())]
    );
    trash.open();
    let moved = trash
        .move_to_trash_via_applescript(&[local("/tmp/work/a file.txt"), local("/tmp/work/b.txt")]);
    assert_eq!(
        if moved { "1" } else { "0" },
        expected[&("trash_normal".to_owned(), "move".to_owned(), "-".to_owned())]
    );
    for (op, script) in [
        ("count", COUNT_TRASH_ITEMS_APPLESCRIPT.to_owned()),
        ("empty", EMPTY_TRASH_APPLESCRIPT.to_owned()),
        ("open", REVEAL_TRASH_APPLESCRIPT.to_owned()),
        ("move", move_script),
    ] {
        let key = ("trash_normal".to_owned(), "script".to_owned(), op.to_owned());
        let want = unescape_field(&expected[&key]);
        assert_eq!(script, want, "{op}");
        let args_key = ("trash_normal".to_owned(), "args".to_owned(), op.to_owned());
        assert_eq!(unescape_field(&expected[&args_key]), "-s o", "{op}");
        expected.remove(&key);
        expected.remove(&args_key);
    }

    // trash_count_nan / trash_count_fail.
    let nan = OSXTrash::new(Arc::new(
        MockProbe::default()
            .apple_script(COUNT_TRASH_ITEMS_APPLESCRIPT, Some(ScriptResult::ok("three"))),
    ));
    assert_eq!(
        nan.item_count().to_string(),
        expected[&("trash_count_nan".to_owned(), "count".to_owned(), "-".to_owned())]
    );
    let failed = OSXTrash::new(Arc::new(
        MockProbe::default()
            .apple_script(COUNT_TRASH_ITEMS_APPLESCRIPT, Some(ScriptResult::failure("error"))),
    ));
    assert_eq!(
        failed.item_count().to_string(),
        expected[&("trash_count_fail".to_owned(), "count".to_owned(), "-".to_owned())]
    );

    // trash_actions_fail: ошибки скриптов очистки/открытия/перемещения.
    let fail_move_script = move_to_trash_applescript(&["/tmp/work/a.txt".to_owned()]);
    let actions_fail = Arc::new(
        MockProbe::default()
            .apple_script(COUNT_TRASH_ITEMS_APPLESCRIPT, Some(ScriptResult::failure("error")))
            .apple_script(EMPTY_TRASH_APPLESCRIPT, Some(ScriptResult::failure("error")))
            .apple_script(REVEAL_TRASH_APPLESCRIPT, Some(ScriptResult::failure("error")))
            .apple_script(&fail_move_script, Some(ScriptResult::failure("error"))),
    );
    let trash = OSXTrash::new(actions_fail);
    assert_eq!(
        trash.item_count().to_string(),
        expected[&("trash_actions_fail".to_owned(), "count".to_owned(), "-".to_owned())]
    );
    assert_eq!(
        if trash.empty() { "1" } else { "0" },
        expected[&("trash_actions_fail".to_owned(), "empty".to_owned(), "-".to_owned())]
    );
    trash.open();
    assert_eq!(
        if trash.move_to_trash_via_applescript(&[local("/tmp/work/a.txt")]) { "1" } else { "0" },
        expected[&("trash_actions_fail".to_owned(), "move".to_owned(), "-".to_owned())]
    );
    for row in read_tsv("os-macos/trash.tsv") {
        expected.remove(&(row[0].clone(), row[1].clone(), row[2].clone()));
    }
    // Строки can_move/can_empty/can_open уже проверены выше и остались в expected.
    for (case_id, key, name) in expected.keys() {
        assert!(
            matches!(
                (case_id.as_str(), key.as_str(), name.as_str()),
                ("trash_normal", "can_move" | "can_empty" | "can_open", _)
            ),
            "unexpected leftover fixture row {case_id}/{key}/{name}"
        );
    }

    // applescript.tsv: успешное и неуспешное выполнение AppleScript.
    for row in read_tsv("os-macos/applescript.tsv") {
        let case_id = &row[0];
        let script = unescape_field(&row[1]);
        let want_success = row[2] == "1";
        let want_output = unescape_field(&row[3]);
        let probe = if want_success {
            MockProbe::default().apple_script(&script, Some(ScriptResult::ok(want_output.clone())))
        } else {
            MockProbe::default()
                .apple_script(&script, Some(ScriptResult::failure(want_output.clone())))
        };
        let mut output = String::new();
        let success = execute(&probe, &script, Some(&mut output));
        assert_eq!(success, want_success, "{case_id}");
        assert_eq!(output, want_output, "{case_id}");
    }
}

#[test]
fn fixture__comments__match_java_original() {
    let path = Path::new("/tmp/comment-fixture.txt");
    let rows = read_tsv("os-macos/comments.tsv");
    assert!(!rows.is_empty(), "comments fixture must have rows");
    for row in rows {
        let case_id = &row[0];
        let expected = if row[2] == "-" { None } else { Some(unescape_field(&row[2])) };
        let probe = if row[1] == "-" {
            MockProbe::default()
        } else {
            let bytes = hex_decode(&row[1]);
            assert_eq!(
                parse_binary_plist_string(&bytes),
                expected,
                "{case_id}: parse_binary_plist_string"
            );
            MockProbe::default().xattr(path, COMMENT_PROPERTY_NAME, &bytes)
        };
        assert_eq!(spotlight_comment(&probe, path), expected, "{case_id}: spotlight_comment");
    }
}
