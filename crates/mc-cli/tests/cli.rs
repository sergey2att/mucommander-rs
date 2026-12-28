//! Интеграционные проверки бинаря `mc`: запуск процесса, коды выхода, вывод.
#![forbid(unsafe_code)]
#![allow(non_snake_case)]
// R4: тестовый крейт — expect() допустим.
#![allow(clippy::expect_used)]

use mc_testkit::TempDir;
use std::process::{Command, Output};

fn run_mc(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_mc")).args(args).output().expect("spawn mc")
}

#[test]
fn mc__version__prints_version_and_exits_zero() {
    let output = run_mc(&["--version"]);
    assert!(output.status.success());
    assert_eq!(
        String::from_utf8(output.stdout).expect("utf8 stdout"),
        format!("mc {}\n", env!("CARGO_PKG_VERSION"))
    );
    assert_eq!(output.stderr.as_slice(), b"");
}

#[test]
fn mc__help__prints_usage_and_exits_zero() {
    let output = run_mc(&["--help"]);
    assert!(output.status.success());
    let stdout = String::from_utf8(output.stdout).expect("utf8 stdout");
    assert!(stdout.contains("Usage:"));
    assert!(stdout.contains("mc --stats [PATH]"));
}

#[test]
fn mc__unknown_argument__exits_two() {
    let output = run_mc(&["--bogus"]);
    assert_eq!(output.status.code(), Some(2));
    assert_eq!(output.stdout.as_slice(), b"");
    let stderr = String::from_utf8(output.stderr).expect("utf8 stderr");
    assert!(stderr.contains("unknown argument: --bogus"));
}

#[test]
fn mc__stats__lists_directory_and_exits_zero() {
    let dir = TempDir::new("mc-cli-it").expect("temp dir");
    std::fs::write(dir.path().join("one.txt"), b"1").expect("write file");
    std::fs::write(dir.path().join("two.txt"), b"2").expect("write file");
    let path = dir.path().to_str().expect("utf8 path");
    let output = run_mc(&["--stats", path]);
    assert!(output.status.success());
    let stdout = String::from_utf8(output.stdout).expect("utf8 stdout");
    let lines: Vec<&str> = stdout.lines().collect();
    assert_eq!(lines.len(), 4);
    assert_eq!(lines[0], "operation=list_dir");
    assert!(lines[1].starts_with("elapsed_ms="));
    assert!(lines[2].starts_with("peak_rss_kib="));
    let peak = lines[2].strip_prefix("peak_rss_kib=").expect("peak key");
    assert!(peak.parse::<u64>().expect("peak number") > 0);
    assert_eq!(lines[3], "entries=2");
}

#[test]
fn mc__stats_missing_path__exits_one() {
    let output = run_mc(&["--stats", "/nonexistent/mc-cli/it/path"]);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(output.stdout.as_slice(), b"");
    let stderr = String::from_utf8(output.stderr).expect("utf8 stderr");
    assert!(stderr.contains("cannot list /nonexistent/mc-cli/it/path"));
}
