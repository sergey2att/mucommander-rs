//! Приёмка VFS через бинарь `mc`: коды выхода, вывод и сверка с
//! golden-фикстурами, снятыми с Java-оригинала.
#![forbid(unsafe_code)]
#![allow(non_snake_case)]
// R4: тестовый крейт — expect() допустим.
#![allow(clippy::expect_used)]

use mc_testkit::TempDir;
use std::process::{Command, Output};

fn run_mc(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_mc")).args(args).output().expect("spawn mc")
}

fn stdout(output: &Output) -> String {
    String::from_utf8(output.stdout.clone()).expect("utf8 stdout")
}

fn stderr(output: &Output) -> String {
    String::from_utf8(output.stderr.clone()).expect("utf8 stderr")
}

#[test]
fn mc__version__prints_version_and_exits_zero() {
    let output = run_mc(&["--version"]);
    assert!(output.status.success());
    assert_eq!(stdout(&output), format!("mc {}\n", env!("CARGO_PKG_VERSION")));
    assert_eq!(stderr(&output), "");
}

#[test]
fn mc__help__prints_usage_and_exits_zero() {
    let output = run_mc(&["--help"]);
    assert!(output.status.success());
    assert!(stdout(&output).contains("mc ls [-l] [--stats] [PATH]"));
}

#[test]
fn mc__unknown_argument__exits_two() {
    let output = run_mc(&["--bogus"]);
    assert_eq!(output.status.code(), Some(2));
    assert_eq!(stdout(&output), "");
    assert!(stderr(&output).contains("unknown argument: --bogus"));
}

#[test]
fn mc__ls_stats__reports_metrics() {
    let dir = TempDir::new("mc-cli-stats").expect("temp dir");
    std::fs::write(dir.path().join("one.txt"), b"1").expect("write file");
    let output = run_mc(&["ls", "--stats", dir.path().to_str().expect("utf8")]);
    assert!(output.status.success());
    let text = stdout(&output);
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 4);
    assert_eq!(lines[0], "operation=list_dir");
    assert!(lines[1].starts_with("elapsed_ms="));
    let peak = lines[2].strip_prefix("peak_rss_kib=").expect("peak key");
    assert!(peak.parse::<u64>().expect("peak number") > 0);
    assert_eq!(lines[3], "entries=1");
}

#[test]
fn mc__ls_missing_path__exits_one() {
    let output = run_mc(&["ls", "/nonexistent/mc-cli/it/path"]);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(stdout(&output), "");
    assert!(stderr(&output).contains("/nonexistent/mc-cli/it/path: no such file or directory"));
}

#[cfg(unix)]
mod golden {
    use super::*;
    use mc_testkit::{build_listing_tree, fixture_path};
    use std::collections::BTreeMap;
    use std::path::{Path, PathBuf};

    fn tree() -> (TempDir, PathBuf, Vec<String>) {
        let dir = TempDir::new("mc-cli-golden").expect("temp dir");
        let root = std::fs::canonicalize(dir.path()).expect("canonical").join("root");
        std::fs::create_dir(&root).expect("mkdir");
        let paths = build_listing_tree(&root).expect("tree");
        (dir, root, paths)
    }

    /// Строки фикстуры как «колонка → значение».
    fn table(relative: &str) -> Vec<BTreeMap<String, String>> {
        let text = std::fs::read_to_string(fixture_path(relative)).expect("fixture");
        let mut lines = text.lines().filter(|line| !line.starts_with('#'));
        let columns: Vec<&str> = lines.next().expect("header").split('\t').collect();
        lines
            .map(|line| {
                columns
                    .iter()
                    .zip(line.split('\t'))
                    .map(|(column, value)| ((*column).to_owned(), value.to_owned()))
                    .collect()
            })
            .collect()
    }

    fn text_of(path: &Path) -> &str {
        path.to_str().expect("utf8")
    }

    #[test]
    fn mc__ls_long__matches_java_listing() {
        let (_dir, root, _paths) = tree();
        let output = run_mc(&["ls", "-l", text_of(&root)]);
        assert!(output.status.success(), "{}", stderr(&output));
        let expected: Vec<String> = table("listing/listing.tsv")
            .iter()
            .map(|row| {
                format!("{}\t{}\t{}\t{}", row["perms"], row["size"], row["date_ms"], row["name"])
            })
            .collect();
        assert_eq!(stdout(&output).lines().collect::<Vec<_>>(), expected);
    }

    #[test]
    fn mc__stat__matches_java_local_file() {
        let (_dir, root, _paths) = tree();
        for row in table("local/local.tsv") {
            let path = if row["path"] == "." { root.clone() } else { root.join(&row["path"]) };
            let output = run_mc(&["stat", text_of(&path)]);
            assert!(output.status.success(), "{}", stderr(&output));
            let actual = stdout(&output).replace(text_of(&root), "<ROOT>");
            let actual: BTreeMap<&str, &str> =
                actual.lines().filter_map(|line| line.split_once('=')).collect();
            for key in [
                "name",
                "absolute_path",
                "canonical_path",
                "is_directory",
                "is_symlink",
                "is_hidden",
                "perms",
                "perm_int",
                "perm_mask",
            ] {
                assert_eq!(actual[key], row[key], "{}: {key}", row["path"]);
            }
        }
    }

    #[test]
    fn mc__find__matches_java_filters() {
        let (_dir, root, _paths) = tree();
        let cases: [(&str, &[&str]); 10] = [
            ("ext_txt_ci", &["--ext", ".txt", "-i"]),
            ("ext_txt_cs", &["--ext", ".txt"]),
            ("contains_ote_ci", &["--name", "OTE", "-i"]),
            ("contains_Read_cs", &["--name", "Read"]),
            ("regexp_txt_md_ci", &["--regex", r".*\.(txt|md)", "-i"]),
            ("regexp_lower_txt_cs", &["--regex", r"[a-z]+\.txt"]),
            ("attr_directory", &["--type", "d"]),
            ("attr_file", &["--type", "f"]),
            ("attr_symlink", &["--type", "l"]),
            ("and_txt_file", &["--ext", ".txt", "-i", "--type", "f"]),
        ];
        // Без строки заголовка: case_id, фильтр, принятые имена.
        let results =
            std::fs::read_to_string(fixture_path("filters/results.tsv")).expect("fixture");
        let expected: BTreeMap<&str, &str> = results
            .lines()
            .filter(|line| !line.starts_with('#'))
            .filter_map(|line| {
                let mut columns = line.split('\t');
                Some((columns.next()?, columns.nth(1)?))
            })
            .collect();
        for (case, flags) in cases {
            let mut args = vec!["find", text_of(&root), "--max-depth", "1"];
            args.extend_from_slice(flags);
            let output = run_mc(&args);
            assert!(output.status.success(), "{case}: {}", stderr(&output));
            let text = stdout(&output);
            let names: Vec<&str> =
                text.lines().map(|line| line.rsplit('/').next().expect("name")).collect();
            let joined = if names.is_empty() { "-".to_owned() } else { names.join("|") };
            assert_eq!(joined, expected[case], "{case}");
        }
    }

    #[test]
    fn mc__cp_mv_rm__round_trip_preserves_content() {
        let dir = TempDir::new("mc-cli-ops").expect("temp dir");
        let at = |name: &str| format!("{}/{name}", text_of(dir.path()));
        std::fs::create_dir_all(dir.path().join("src/sub")).expect("mkdir");
        let content = mc_testkit::deterministic_bytes(7, 3 * 1024 * 1024);
        std::fs::write(dir.path().join("src/sub/big.bin"), &content).expect("write");

        let copy = run_mc(&["cp", "-r", &at("src"), &at("copy")]);
        assert!(copy.status.success(), "{}", stderr(&copy));
        assert_eq!(std::fs::read(dir.path().join("copy/sub/big.bin")).expect("read"), content);

        let file = run_mc(&["cp", "--stats", &at("copy/sub/big.bin"), &at("flat.bin")]);
        assert!(file.status.success(), "{}", stderr(&file));
        assert!(stdout(&file).contains(&format!("bytes={}\n", content.len())));

        let moved = run_mc(&["mv", &at("copy"), &at("moved")]);
        assert!(moved.status.success(), "{}", stderr(&moved));
        assert_eq!(std::fs::read(dir.path().join("moved/sub/big.bin")).expect("read"), content);

        let removed = run_mc(&["rm", "-r", &at("moved"), &at("flat.bin"), &at("src")]);
        assert!(removed.status.success(), "{}", stderr(&removed));
        assert_eq!(std::fs::read_dir(dir.path()).expect("read").count(), 0);
    }

    #[test]
    fn mc__format__matches_java_text_fixtures() {
        for row in table("text/duration.tsv") {
            let value = row["duration_ms"].as_str();
            let mut args = vec!["format", "duration"];
            if value.starts_with('-') {
                args.push("--");
            }
            args.push(value);
            let output = run_mc(&args);
            assert!(output.status.success(), "{}: {}", row["case_id"], stderr(&output));
            assert_eq!(stdout(&output), format!("{}\n", row["output"]), "{}", row["case_id"]);
        }
        for row in table("text/size_format.tsv") {
            let mask: u32 = row["format"].parse().expect("mask");
            let digits = match mask & (1 | 2 | 4) {
                1 => "short",
                4 => "full",
                _ => "medium",
            };
            let unit = match mask & (8 | 16) {
                8 => "short",
                16 => "long",
                _ => "none",
            };
            let mut args = vec!["format", "size"];
            args.extend_from_slice(&["--digits", digits, "--unit", unit]);
            if mask & 32 != 0 {
                args.push("--speed");
            }
            if mask & 64 != 0 {
                args.push("--space");
            }
            if mask & 128 != 0 {
                args.push("--round-kb");
            }
            let size = row["size"].as_str();
            if size.starts_with('-') {
                args.push("--");
            }
            args.push(size);
            let output = run_mc(&args);
            assert!(output.status.success(), "{}: {}", row["case_id"], stderr(&output));
            assert_eq!(stdout(&output), format!("{}\n", row["output"]), "{}", row["case_id"]);
        }
        let dir = TempDir::new("mc-cli-format-date").expect("temp dir");
        let prefs_path = dir.path().join("preferences.xml");
        for row in table("text/date_format.tsv") {
            let prefs = mc_prefs::Preferences::new(&prefs_path).expect("prefs");
            prefs.set_string(mc_prefs::MuPreference::DateFormat, &row["date_format"]);
            prefs.set_string(mc_prefs::MuPreference::DateSeparator, &row["date_separator"]);
            prefs.set_string(mc_prefs::MuPreference::TimeFormat, &row["time_format"]);
            prefs.write().expect("write prefs");
            let mut args = vec!["format", "date", "--utc", "--prefs", text_of(&prefs_path)];
            let date_ms = row["date_ms"].as_str();
            if date_ms.starts_with('-') {
                args.push("--");
            }
            args.push(date_ms);
            let output = run_mc(&args);
            assert!(output.status.success(), "{}: {}", row["case_id"], stderr(&output));
            assert_eq!(stdout(&output), format!("{}\n", row["output"]), "{}", row["case_id"]);
        }
    }

    #[test]
    fn mc__format__language_and_errors__work() {
        let output = run_mc(&["format", "duration", "61000", "--lang", "ru"]);
        assert!(output.status.success());
        assert_eq!(stdout(&output), "1м 1с\n");
        let output = run_mc(&["format", "size", "--", "-1"]);
        assert!(output.status.success());
        assert_eq!(stdout(&output), "?\n");
        let output = run_mc(&["format", "size", "x"]);
        assert_eq!(output.status.code(), Some(2));
        assert!(stderr(&output).contains("expected an integer"));
    }

    #[test]
    fn mc__copy_onto_hard_link__fails_and_keeps_data() {
        let dir = TempDir::new("mc-cli-hard").expect("temp dir");
        let source = dir.path().join("a");
        std::fs::write(&source, b"precious").expect("write");
        std::fs::hard_link(&source, dir.path().join("b")).expect("link");
        let output = run_mc(&["cp", text_of(&source), text_of(&dir.path().join("b"))]);
        assert_eq!(output.status.code(), Some(1));
        assert!(stderr(&output).contains("SOURCE_AND_DESTINATION_IDENTICAL"));
        assert_eq!(std::fs::read(&source).expect("read"), b"precious");
    }
}
