//! Golden-фикстуры `mc-prefs`, снятые с Java-оригинала
//! (`mucommander-preferences`): метки и умолчания настроек, разбор
//! перечислений, миграция `preferences.xml`, запись с фильтрацией,
//! бэкапы и каталог настроек.
//!
//! Эталон переснимается `scripts/gen-fixtures.sh` (режимы `prefs` и
//! `prefs-folder`).
#![forbid(unsafe_code)]
#![allow(non_snake_case)]
// R4: тестовый крейт — expect() допустим.
#![allow(clippy::expect_used)]

use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use mc_prefs::backup::{BackupWriter, backup_path, open_reader};
use mc_prefs::defaults;
use mc_prefs::{
    AppearanceMode, CREDENTIALS_FOLDER_NAME, MuPreference, PREFERENCES_FILE_NAME, Preferences,
    SNAPSHOT_FILE_NAME, SystemIconsPolicy, credentials_folder, preferences_file,
    prepare_preferences_folder, snapshot_file,
};
use mc_runtime::Os;
use mc_testkit::{TempDir, fixture_path};

fn unescape(field: &str) -> String {
    let mut out = String::with_capacity(field.len());
    let mut chars = field.chars();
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

/// Читает TSV-фикстуру: пропускает комментарии и заголовок.
fn fixture_rows(relative: &str) -> Vec<Vec<String>> {
    let text = fs::read_to_string(fixture_path(relative)).expect("read fixture");
    let mut lines = text.lines().filter(|line| !line.is_empty() && !line.starts_with('#'));
    let _header = lines.next().expect("fixture header");
    lines.map(|line| line.split('\t').map(str::to_owned).collect()).collect()
}

#[test]
fn preferences_fixture__enum_labels_and_order__match_java() {
    let rows = fixture_rows("prefs/preferences.tsv");
    assert_eq!(rows.len(), MuPreference::ALL.len());
    for (expected_index, row) in rows.iter().enumerate() {
        assert_eq!(row[0], expected_index.to_string());
        let preference = MuPreference::ALL[expected_index];
        assert_eq!(preference.label(), row[1], "index {expected_index}");
        assert_eq!(MuPreference::from_label(&row[1]), Some(preference));
        assert_eq!(preference.to_string(), row[1]);
    }
}

#[test]
fn enums_fixture__appearance_icons_and_lookup__match_java() {
    for row in fixture_rows("prefs/enums.tsv") {
        let (case_id, kind, input, expected) = (&row[0], &row[1], &row[2], &row[3]);
        let actual = match kind.as_str() {
            "appearance" => {
                let value = if input == "<null>" { "" } else { &unescape(input) };
                AppearanceMode::from_config_value(value).to_string()
            }
            "system_icons" => {
                let policy = match input.as_str() {
                    "NEVER" => SystemIconsPolicy::Never,
                    "APPLICATIONS_ONLY" => SystemIconsPolicy::ApplicationsOnly,
                    "FOLDERS_ONLY" => SystemIconsPolicy::FoldersOnly,
                    "ALWAYS" => SystemIconsPolicy::Always,
                    other => panic!("unexpected system icons input: {other}"),
                };
                policy.to_string()
            }
            "preference_lookup" => {
                let found = if input == "<null>" {
                    None
                } else {
                    MuPreference::from_label(&unescape(input))
                };
                found.map_or_else(|| "<none>".to_owned(), |preference| preference.to_string())
            }
            other => panic!("unknown kind: {other}"),
        };
        assert_eq!(&actual, expected, "case {case_id}");
    }
}

fn expected_default(name: &str) -> String {
    match name {
        "CUSTOM_LOOK_AND_FEELS_SEPARATOR" => defaults::CUSTOM_LOOK_AND_FEELS_SEPARATOR.to_owned(),
        "DEFAULT_APPEARANCE_MODE" => defaults::APPEARANCE_MODE.to_owned(),
        "DEFAULT_AUTO_SIZE_COLUMNS" => defaults::AUTO_SIZE_COLUMNS.to_string(),
        "DEFAULT_CD_FOLLOWS_SYMLINKS" => defaults::CD_FOLLOWS_SYMLINKS.to_string(),
        "DEFAULT_CHECK_FOR_UPDATE" => defaults::CHECK_FOR_UPDATE.to_string(),
        "DEFAULT_COMMAND_BAR_ICON_SCALE" => format!("{:?}", defaults::COMMAND_BAR_ICON_SCALE),
        "DEFAULT_COMMAND_BAR_VISIBLE" => defaults::COMMAND_BAR_VISIBLE.to_string(),
        "DEFAULT_CONFIRM_ON_QUIT" => defaults::CONFIRM_ON_QUIT.to_string(),
        "DEFAULT_DATE_FORMAT" => defaults::DATE_FORMAT.to_owned(),
        "DEFAULT_DATE_SEPARATOR" => defaults::DATE_SEPARATOR.to_owned(),
        "DEFAULT_DISPLAY_COMPACT_FILE_SIZE" => defaults::DISPLAY_COMPACT_FILE_SIZE.to_string(),
        "DEFAULT_ENABLE_BONJOUR_DISCOVERY" => defaults::ENABLE_BONJOUR_DISCOVERY.to_string(),
        "DEFAULT_FILES_LEXICOGRAPHIC_ORDER" => defaults::FILES_LEXICOGRAPHIC_ORDER.to_string(),
        "DEFAULT_LIST_HIDDEN_FILES" => defaults::LIST_HIDDEN_FILES.to_string(),
        "DEFAULT_LOG_BUFFER_SIZE" => defaults::LOG_BUFFER_SIZE.to_string(),
        "DEFAULT_LOG_LEVEL" => defaults::LOG_LEVEL.to_owned(),
        "DEFAULT_PROGRESS_DIALOG_CLOSE_WHEN_FINISHED" => {
            defaults::PROGRESS_DIALOG_CLOSE_WHEN_FINISHED.to_string()
        }
        "DEFAULT_PROGRESS_DIALOG_EXPANDED" => defaults::PROGRESS_DIALOG_EXPANDED.to_string(),
        "DEFAULT_QUICK_SEARCH_TIMEOUT" => defaults::QUICK_SEARCH_TIMEOUT.to_string(),
        "DEFAULT_REFRESH_CHECK_PERIOD" => defaults::REFRESH_CHECK_PERIOD.to_string(),
        "DEFAULT_SET_DROP_ACTION_TO_COPY" => defaults::SET_DROP_ACTION_TO_COPY.to_string(),
        "DEFAULT_SHOW_DS_STORE_FILES" => defaults::SHOW_DS_STORE_FILES.to_string(),
        "DEFAULT_SHOW_FOLDERS_FIRST" => defaults::SHOW_FOLDERS_FIRST.to_string(),
        "DEFAULT_SHOW_HIDDEN_FILES" => defaults::SHOW_HIDDEN_FILES.to_string(),
        "DEFAULT_SHOW_KEYBOARD_HINTS" => defaults::SHOW_KEYBOARD_HINTS.to_string(),
        "DEFAULT_SHOW_PARENT_FOLDER" => defaults::SHOW_PARENT_FOLDER.to_string(),
        "DEFAULT_SHOW_SPLASH_SCREEN" => defaults::SHOW_SPLASH_SCREEN.to_string(),
        "DEFAULT_SHOW_SYSTEM_FOLDERS" => defaults::SHOW_SYSTEM_FOLDERS.to_string(),
        "DEFAULT_SHOW_TAB_HEADER" => defaults::SHOW_TAB_HEADER.to_string(),
        "DEFAULT_SMB_LM_COMPATIBILITY" => defaults::SMB_LM_COMPATIBILITY.to_string(),
        "DEFAULT_SMB_USE_EXTENDED_SECURITY" => defaults::SMB_USE_EXTENDED_SECURITY.to_string(),
        "DEFAULT_SMTP_PORT" => defaults::SMTP_PORT.to_string(),
        "DEFAULT_STARTUP_FOLDERS" => defaults::STARTUP_FOLDERS.to_owned(),
        "DEFAULT_STATUS_BAR_VISIBLE" => defaults::STATUS_BAR_VISIBLE.to_string(),
        "DEFAULT_TABLE_ICON_SCALE" => format!("{:?}", defaults::TABLE_ICON_SCALE),
        "DEFAULT_THEME_NAME" => defaults::THEME_NAME.to_owned(),
        "DEFAULT_THEME_TYPE" => defaults::THEME_TYPE.to_owned(),
        "DEFAULT_TIME_FORMAT" => defaults::TIME_FORMAT.to_owned(),
        "DEFAULT_TOOLBAR_ICON_SCALE" => format!("{:?}", defaults::TOOLBAR_ICON_SCALE),
        "DEFAULT_TOOLBAR_VISIBLE" => defaults::TOOLBAR_VISIBLE.to_string(),
        "DEFAULT_USE_CUSTOM_SHELL" => defaults::USE_CUSTOM_SHELL.to_string(),
        "DEFAULT_USE_OPTION_AS_META_KEY" => defaults::USE_OPTION_AS_META_KEY.to_string(),
        "DEFAULT_USE_SCREEN_MENU_BAR" => defaults::USE_SCREEN_MENU_BAR.to_string(),
        "DEFAULT_USE_SYSTEM_FILE_ICONS" => defaults::USE_SYSTEM_FILE_ICONS.to_owned(),
        "DEFAULT_VIEW_ON_ERROR" => defaults::VIEW_ON_ERROR.to_string(),
        "DEFAULT_WAIT_AFTER_REFRESH" => defaults::WAIT_AFTER_REFRESH.to_string(),
        "STARTUP_FOLDERS_CUSTOM" => defaults::STARTUP_FOLDERS_CUSTOM.to_owned(),
        "STARTUP_FOLDERS_LAST" => defaults::STARTUP_FOLDERS_LAST.to_owned(),
        "THEME_CUSTOM" => defaults::THEME_CUSTOM.to_owned(),
        "THEME_PREDEFINED" => defaults::THEME_PREDEFINED.to_owned(),
        "THEME_USER" => defaults::THEME_USER.to_owned(),
        other => panic!("unhandled Java constant in fixture: {other}"),
    }
}

#[test]
fn defaults_fixture__constants__match_rust() {
    let rows = fixture_rows("prefs/defaults.tsv");
    assert!(rows.len() > 40);
    for row in rows {
        let (name, expected) = (&row[0], &row[1]);
        assert_eq!(&expected_default(name), &unescape(expected), "constant {name}");
    }
}

fn copy_legacy_preferences(target: &Path) {
    let legacy = fs::read(fixture_path("prefs/legacy_preferences.xml")).expect("legacy fixture");
    fs::write(target, legacy).expect("seed legacy preferences");
}

#[test]
fn migration_fixture__read_state__matches_java() {
    let dir = TempDir::new("prefs-migration-read").expect("temp");
    let target = dir.path().join("preferences.xml");
    copy_legacy_preferences(&target);
    let prefs = Preferences::with_os(&target, Os::MacOs).expect("prefs");
    prefs.read().expect("read legacy");

    let rows = fixture_rows("prefs/migration_read.tsv");
    assert_eq!(rows.len(), 66);
    for row in rows {
        let (key, expected) = (&row[0], &row[1]);
        let actual = prefs.get_variable(key);
        if expected == "<none>" {
            assert_eq!(actual, None, "key {key}");
        } else {
            assert_eq!(actual.as_deref(), Some(unescape(expected).as_str()), "key {key}");
        }
    }
}

#[test]
fn write_fixture__mac_and_nonmac__byte_identical_and_filtered() {
    for (os, variant) in [(Os::MacOs, "mac"), (Os::Linux, "nonmac")] {
        let dir = TempDir::new(&format!("prefs-write-{variant}")).expect("temp");
        let target = dir.path().join(PREFERENCES_FILE_NAME);
        copy_legacy_preferences(&target);
        let prefs = Preferences::with_os(&target, os).expect("prefs");
        prefs.read().expect("read legacy");
        prefs.write().expect("write");
        assert!(!backup_path(&target).exists());

        let expected_xml =
            fs::read(fixture_path(&format!("prefs/write_{variant}.xml"))).expect("xml");
        let actual_xml = fs::read(&target).expect("written xml");
        assert_eq!(
            String::from_utf8(actual_xml.clone()).expect("utf8"),
            String::from_utf8(expected_xml.clone()).expect("utf8"),
            "variant {variant}"
        );
        assert_eq!(actual_xml, expected_xml, "variant {variant}");

        for row in fixture_rows(&format!("prefs/write_{variant}.tsv")) {
            let (key, expected) = (&row[0], &unescape(&row[1]));
            assert_eq!(prefs.get_variable(key).as_deref(), Some(expected.as_str()), "key {key}");
        }
        for removed in ["legacy_removed", "file_table.unknown_key", "custom_dynamic_command"] {
            assert_eq!(prefs.get_variable(removed), None, "variant {variant}: {removed}");
        }
        if variant == "nonmac" {
            assert_eq!(prefs.get_variable("macosx.screen_menu_bar"), None);
        } else {
            assert_eq!(prefs.get_variable("macosx.screen_menu_bar").as_deref(), Some("false"));
        }
    }
}

fn file_text(path: &Path) -> String {
    if path.exists() {
        fs::read_to_string(path).expect("read file")
    } else {
        "<missing>".to_owned()
    }
}

fn assert_file_field(path: &Path, expected_field: &str) {
    let expected = if expected_field == "<missing>" {
        "<missing>".to_owned()
    } else {
        unescape(expected_field)
    };
    assert_eq!(file_text(path), expected, "file {}", path.display());
}

#[test]
fn backup_fixture__write_and_read_semantics__match_java() {
    for row in fixture_rows("prefs/backup.tsv") {
        let (
            case_id,
            op,
            initial_target,
            initial_backup,
            content,
            backup_on_close,
            read_expected,
            target_expected,
            backup_expected,
        ) = (&row[0], &row[1], &row[2], &row[3], &row[4], &row[5], &row[6], &row[7], &row[8]);
        let dir = TempDir::new("prefs-backup").expect("temp");
        let target: PathBuf = dir.path().join("preferences.xml");
        let backup = backup_path(&target);
        if initial_target != "<missing>" {
            fs::write(&target, unescape(initial_target)).expect("seed target");
        }
        if initial_backup != "<missing>" {
            fs::write(&backup, unescape(initial_backup)).expect("seed backup");
        }
        match op.as_str() {
            "write" => {
                assert_eq!(read_expected, "-", "case {case_id}");
                let mut writer = BackupWriter::create(&target).expect("create writer");
                writer.write_all(unescape(content).as_bytes()).expect("write content");
                if backup_on_close == "true" {
                    writer.finish().expect("finish");
                } else {
                    assert_eq!(backup_on_close, "false");
                    writer.finish_with_backup(false).expect("finish without backup");
                }
            }
            "read" => {
                assert_eq!(content, "-", "case {case_id}");
                assert_eq!(backup_on_close, "-", "case {case_id}");
                let result = open_reader(&target).and_then(|mut file| {
                    let mut text = String::new();
                    file.read_to_string(&mut text).map(|_| text)
                });
                if read_expected == "<error>" {
                    assert!(result.is_err(), "case {case_id}");
                } else {
                    assert_eq!(result.expect("read"), unescape(read_expected), "case {case_id}");
                }
            }
            other => panic!("unknown op: {other}"),
        }
        assert_file_field(&target, target_expected);
        assert_file_field(&backup, backup_expected);
    }
}

#[test]
fn folders_fixture__default_folder_and_xdg_migration__match_java() {
    let rows = fixture_rows("prefs/folders.tsv");
    assert_eq!(rows.len(), 4);
    for row in rows {
        let (case_id, os_name, xdg_field, appdata_field, expected_result, expected_migrated) =
            (&row[0], &row[1], &row[2], &row[3], &row[4], &row[5]);
        let os = match os_name.as_str() {
            "Mac OS X" => Os::MacOs,
            "Linux" => Os::Linux,
            other => panic!("unexpected os in fixture: {other}"),
        };
        let root = TempDir::new("prefs-folders").expect("temp");
        let home = root.path().join("home");
        fs::create_dir_all(&home).expect("home");
        let xdg = (xdg_field == "<XDG>").then(|| root.path().join("xdg"));
        let appdata = (appdata_field == "<APPDATA>").then(|| root.path().join("appdata"));
        if case_id == "linux_xdg_migrate" {
            let legacy = home.join(".mucommander");
            fs::create_dir_all(&legacy).expect("legacy");
            fs::write(legacy.join("marker.txt"), "legacy").expect("marker");
        }

        let path = prepare_preferences_folder(os, &home, appdata.as_deref(), xdg.as_deref())
            .expect("prepare folder");
        assert!(path.is_dir(), "case {case_id}: result must be a directory");

        let mut normalized = path.to_string_lossy().into_owned();
        normalized = normalized.replace(&home.to_string_lossy().into_owned(), "<HOME>");
        if let Some(xdg) = &xdg {
            normalized = normalized.replace(&xdg.to_string_lossy().into_owned(), "<XDG>");
        }
        if let Some(appdata) = &appdata {
            normalized = normalized.replace(&appdata.to_string_lossy().into_owned(), "<APPDATA>");
        }
        assert_eq!(&normalized, expected_result, "case {case_id}");

        let migrated = path.join("marker.txt").exists()
            && !home.join(".mucommander").exists()
            && fs::read_to_string(path.join("marker.txt")).is_ok_and(|text| text == "legacy");
        assert_eq!(if migrated { "yes" } else { "no" }, expected_migrated, "case {case_id}");
    }
}

#[test]
fn path_helpers__names_and_credentials__match_java_oracle() {
    let dir = TempDir::new("prefs-paths").expect("temp");
    assert_eq!(preferences_file(dir.path()), dir.path().join("preferences.xml"));
    assert_eq!(snapshot_file(dir.path()), dir.path().join("snapshot.xml"));
    assert_eq!(credentials_folder(dir.path()), dir.path().join(".credentials"));
    assert_eq!(PREFERENCES_FILE_NAME, "preferences.xml");
    assert_eq!(SNAPSHOT_FILE_NAME, "snapshot.xml");
    assert_eq!(CREDENTIALS_FOLDER_NAME, ".credentials");
}
