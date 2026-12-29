//! Golden-фикстуры `docs/fixtures/os-linux/*` (сняты с Java-оригинала:
//! `Fixtures ... oslinux`).

use std::collections::BTreeMap;
use std::fs;
use std::sync::Arc;

use mc_command::CommandRegistry;
use mc_os_api::DesktopAdapter;
use mc_testkit::{TempDir, fixture_path};
use mc_vfs::FileHandle;
use mc_vfs_local::LocalFile;

use crate::adapter::{LinuxDesktopAdapter, LinuxDesktopKind, PRIORITY_ORDER, adapter_is_available};
use crate::test_support::MockProbe;
use crate::trash::{FreedesktopTrash, trash_info_content};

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

fn probe_from_case(env: &str, scripts: &str) -> MockProbe {
    let mut probe = MockProbe::default();
    if env != "-" && !env.is_empty() {
        for pair in env.split(';') {
            if let Some((key, value)) = pair.split_once('=') {
                probe = probe.env(key, value);
            }
        }
    }
    if scripts != "-" && !scripts.is_empty() {
        for script in scripts.split(';') {
            if let Some((name, output)) = script.split_once('=') {
                probe = probe.command(name);
                let args: Vec<&str> = match name {
                    "gsettings" => vec![
                        "get",
                        crate::config::GSETTINGS_MOUSE_PATH,
                        crate::config::GSETTINGS_DOUBLE_CLICK_KEY,
                    ],
                    "gconftool" => vec!["-g", crate::config::GCONFTOOL_DOUBLE_CLICK_KEY],
                    "kreadconfig" => vec!["--key", crate::config::KDE_DOUBLE_CLICK_KEY],
                    _ => Vec::new(),
                };
                if !args.is_empty() {
                    probe = probe.command_output(name, &args, Some(output));
                }
            } else {
                probe = probe.command(script);
            }
        }
    }
    probe
}

fn local(path: &std::path::Path) -> FileHandle {
    FileHandle::new(Arc::new(
        LocalFile::from_path(path.to_str().expect("utf-8")).expect("local file"),
    ))
}

fn normalize_info(content: &str, home: &std::path::Path, work: &std::path::Path) -> String {
    let work_text = work.to_string_lossy();
    let home_text = home.to_string_lossy();
    let replaced =
        content.replace(work_text.as_ref(), "<WORK>").replace(home_text.as_ref(), "<HOME>");
    replaced
        .split('\n')
        .map(|line| {
            line.strip_prefix("DeletionDate=").map_or_else(
                || line.to_owned(),
                |date| {
                    let bytes = date.as_bytes();
                    let looks_like_date = bytes.len() == 19
                        && bytes[4] == b'-'
                        && bytes[7] == b'-'
                        && bytes[10] == b'T'
                        && bytes[13] == b':'
                        && bytes[16] == b':'
                        && bytes.iter().enumerate().all(|(index, byte)| {
                            matches!(index, 4 | 7 | 10 | 13 | 16) || byte.is_ascii_digit()
                        });
                    if looks_like_date { "DeletionDate=<DATE>".to_owned() } else { line.to_owned() }
                },
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn fixture__detection_summary_and_commands__match_java_original() {
    let cases = read_tsv("os-linux/cases.tsv");
    let detection = read_tsv("os-linux/detection.tsv");
    let mut available: BTreeMap<(String, String), bool> = BTreeMap::new();
    for row in &detection {
        available.insert((row[0].clone(), unescape_field(&row[1])), row[2] == "1");
    }
    let mut summary: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for row in read_tsv("os-linux/summary.tsv") {
        summary.insert(row[0].clone(), row[1..].iter().map(|v| unescape_field(v)).collect());
    }
    let mut commands: BTreeMap<String, Vec<(String, String, String, String)>> = BTreeMap::new();
    for row in read_tsv("os-linux/commands.tsv") {
        commands.entry(row[0].clone()).or_default().push((
            unescape_field(&row[1]),
            unescape_field(&row[2]),
            unescape_field(&row[3]),
            row[4].clone(),
        ));
    }
    let dir = TempDir::new("os-linux-fixture").expect("temp dir");
    let script = local(&dir.path().join("script"));
    let doc = local(&dir.path().join("doc.txt"));
    let mut checked_cases = 0;
    for row in &cases {
        let case_id = &row[0];
        let probe = probe_from_case(&row[1], &row[2]);
        for kind in PRIORITY_ORDER {
            let expected = available
                .get(&(case_id.clone(), kind.name().to_owned()))
                .copied()
                .unwrap_or_else(|| panic!("missing detection row {case_id} {}", kind.name()));
            assert_eq!(
                adapter_is_available(kind, &probe),
                expected,
                "case={case_id} kind={kind:?}"
            );
        }
        let expected = summary.get(case_id).unwrap_or_else(|| panic!("missing summary {case_id}"));
        let winner = &expected[0];
        let detected = LinuxDesktopAdapter::detect(&probe);
        match detected {
            None => {
                assert_eq!(winner, "-", "{case_id}");
                assert_eq!(expected[1], "-");
                assert_eq!(expected[2], "-");
                assert_eq!(expected[3], "-");
                assert!(!commands.contains_key(case_id), "{case_id}");
            }
            Some(mut adapter) => {
                assert_eq!(adapter.kind().name(), winner.as_str(), "{case_id}");
                assert_eq!(adapter.multi_click_interval().to_string(), expected[1], "{case_id}");
                let mut registry = CommandRegistry::new(dir.path().join(case_id));
                adapter.init(&mut registry, false).expect("init");
                let actual: Vec<(String, String, String, String)> = registry
                    .commands()
                    .into_iter()
                    .map(|command| {
                        (
                            command.alias().to_owned(),
                            command.command().to_owned(),
                            command.display_name().to_owned(),
                            command.command_type().yaml_name().to_owned(),
                        )
                    })
                    .collect();
                let expected_commands = commands.get(case_id).cloned().unwrap_or_default();
                assert_eq!(actual, expected_commands, "{case_id}");
                let script_alias = registry
                    .get_command_for_file(&script, false)
                    .map_or_else(|| "-".to_owned(), |command| command.alias().to_owned());
                let doc_alias = registry
                    .get_command_for_file(&doc, false)
                    .map_or_else(|| "-".to_owned(), |command| command.alias().to_owned());
                assert_eq!(script_alias, expected[2], "{case_id}");
                assert_eq!(doc_alias, expected[3], "{case_id}");
            }
        }
        checked_cases += 1;
    }
    assert_eq!(checked_cases, cases.len());
    assert_eq!(checked_cases, 19);
    // Проверка порядка приоритета: ConfiguredGnome -> KDE5 -> ... -> GuessedXfce.
    assert_eq!(
        PRIORITY_ORDER.iter().map(|kind| kind.name()).collect::<Vec<_>>(),
        vec![
            "Gnome Desktop",
            "KDE 5 Desktop",
            "KDE 4 Desktop",
            "KDE 3 Desktop",
            "Xfce Desktop",
            "Gnome Desktop (guessed)",
            "KDE 5 Desktop (guessed)",
            "KDE 4 Desktop (guessed)",
            "KDE 3 Desktop (guessed)",
            "Xfce Desktop (guessed)",
        ]
    );
    let _ = LinuxDesktopKind::Gnome;
}

#[test]
fn fixture__trash__matches_java_original() {
    let rows = read_tsv("os-linux/trash.tsv");
    let mut values: BTreeMap<(String, String), String> = BTreeMap::new();
    for row in &rows {
        values.insert(
            (row[0].clone(), row[1].clone()),
            unescape_field(row.get(2).map_or("", String::as_str)),
        );
    }
    let dir = TempDir::new("os-linux-trash-fixture").expect("temp dir");
    let home = dir.path().to_path_buf();
    let work = home.join("work");
    fs::create_dir_all(work.join("one")).expect("mkdir one");
    fs::create_dir_all(work.join("two")).expect("mkdir two");
    fs::create_dir_all(work.join("folder")).expect("mkdir folder");
    fs::write(work.join("one/report.txt"), b"first").expect("write");
    fs::write(work.join("two/report.txt"), b"second").expect("write");
    fs::write(work.join("README"), b"readme").expect("write");
    fs::write(work.join("folder/inside.txt"), b"inside").expect("write");
    let trash = FreedesktopTrash::try_from_home(&home, None).expect("trash");
    for rel in ["one/report.txt", "two/report.txt", "README", "folder"] {
        let handle = local(&work.join(rel));
        assert!(trash.move_to_trash_at(&handle, 0), "move {rel}");
    }
    assert_eq!(
        values.get(&("can_move".to_owned(), "local".to_owned())).map(String::as_str),
        Some("1")
    );
    assert_eq!(trash.item_count().to_string(), values[&("item_count".to_owned(), "-".to_owned())]);
    assert_eq!(undef(trash.can_empty()), values[&("can_empty".to_owned(), "-".to_owned())]);
    assert_eq!(undef(trash.can_open()), values[&("can_open".to_owned(), "-".to_owned())]);
    let files_dir = trash.files_folder().expect("files").to_path_buf();
    let mut names: Vec<String> = fs::read_dir(&files_dir)
        .expect("read files")
        .map(|entry| entry.expect("entry").file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    assert_eq!(names.join("|"), values[&("files".to_owned(), "all".to_owned())]);
    let info_dir = trash.info_folder().expect("info").to_path_buf();
    let mut info_names: Vec<String> = fs::read_dir(&info_dir)
        .expect("read info")
        .map(|entry| entry.expect("entry").file_name().to_string_lossy().into_owned())
        .collect();
    info_names.sort();
    assert_eq!(info_names.len(), 4);
    for name in info_names {
        let content = fs::read_to_string(info_dir.join(&name)).expect("read info file");
        let normalized = normalize_info(&content, &home, &work);
        let expected = values
            .get(&("info".to_owned(), name.clone()))
            .unwrap_or_else(|| panic!("missing fixture info for {name}"));
        assert_eq!(&normalized, expected, "{name}");
    }
    let original = local(&work.join("one/report.txt"));
    let moved = local(&files_dir.join("report.txt"));
    let folder = local(trash.folder().expect("folder"));
    assert_eq!(
        trash.is_trash_file(&original),
        values[&("is_trash".to_owned(), "original".to_owned())] == "1"
    );
    assert_eq!(
        trash.is_trash_file(&moved),
        values[&("is_trash".to_owned(), "moved".to_owned())] == "1"
    );
    assert_eq!(
        trash.is_trash_file(&folder),
        values[&("is_trash".to_owned(), "trash_folder".to_owned())] == "1"
    );
    assert_eq!(values[&("date_ok".to_owned(), "-".to_owned())], "1");
    // Проверка чистой функции на том же файле (UTC).
    let content = trash_info_content(&local(&work.join("sample")), 0, 0);
    assert!(content.ends_with("DeletionDate=1970-01-01T00:00:00"));
}

fn undef(value: bool) -> String {
    if value { "1".to_owned() } else { "0".to_owned() }
}
