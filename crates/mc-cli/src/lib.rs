//! Headless CLI порта muCommander (этап 0.4 — smoke-заглушка).
//!
//! Команды: `--help`, `--version`, `--stats [PATH]`. `--stats` выполняет
//! операцию (листинг каталога) и печатает время и пиковую память процесса
//! строками `key=value`; этот вывод читает `scripts/perf-gate.sh`.
#![forbid(unsafe_code)]
// R3: имена тестов вида `метод__условие__ожидание` (не snake_case).
#![cfg_attr(test, allow(non_snake_case))]

use std::ffi::OsString;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Версия бинаря.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Текст справки по командам.
pub const USAGE: &str = "\
mc — headless CLI mucommander-rs

Usage:
  mc --help                 Show this help
  mc --version              Show version
  mc --stats [PATH]         List PATH (default: .) and print elapsed time and peak RSS
";

/// Разобранная команда CLI.
#[derive(Debug, PartialEq, Eq)]
pub enum Command {
    /// Печать справки.
    Help,
    /// Печать версии.
    Version,
    /// Замер операции листинга каталога.
    Stats {
        /// Каталог для листинга.
        path: PathBuf,
    },
}

/// Разбирает аргументы командной строки (без имени программы).
///
/// # Errors
///
/// Возвращает текст ошибки при неизвестном флаге или лишних аргументах.
pub fn parse_args(args: &[OsString]) -> Result<Command, String> {
    let Some(first) = args.first() else {
        return Ok(Command::Help);
    };
    let rest = &args[1..];
    match first.to_str() {
        Some("-h" | "--help") => {
            if rest.is_empty() {
                Ok(Command::Help)
            } else {
                Err(format!("unexpected argument: {}", rest[0].to_string_lossy()))
            }
        }
        Some("-V" | "--version") => {
            if rest.is_empty() {
                Ok(Command::Version)
            } else {
                Err(format!("unexpected argument: {}", rest[0].to_string_lossy()))
            }
        }
        Some("--stats") => {
            if rest.len() > 1 {
                Err(format!("unexpected argument: {}", rest[1].to_string_lossy()))
            } else {
                let path = rest.first().map_or_else(|| PathBuf::from("."), PathBuf::from);
                Ok(Command::Stats { path })
            }
        }
        _ => Err(format!("unknown argument: {}", first.to_string_lossy())),
    }
}

/// Выполняет команду и пишет вывод в `out`/`err`; возвращает код выхода.
pub fn run(args: &[OsString], out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    match parse_args(args) {
        Ok(Command::Help) => exit_code(&emit(out, USAGE)),
        Ok(Command::Version) => exit_code(&emit(out, &format!("mc {VERSION}\n"))),
        Ok(Command::Stats { path }) => run_stats(&path, out, err),
        Err(message) => {
            let _ = writeln!(err, "error: {message}\n\n{USAGE}");
            2
        }
    }
}

fn run_stats(path: &Path, out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    let started = Instant::now();
    let entries = match list_dir(path) {
        Ok(entries) => entries,
        Err(error) => {
            let _ = writeln!(err, "error: cannot list {}: {error}", path.display());
            return 1;
        }
    };
    let elapsed = started.elapsed();
    let peak_rss_kib = mc_sys_proc::max_rss_bytes() / 1024;
    let text = format_stats(elapsed, peak_rss_kib, entries);
    exit_code(&emit(out, &text))
}

const fn exit_code(result: &io::Result<()>) -> i32 {
    match result {
        Ok(()) => 0,
        Err(_) => 1,
    }
}

fn list_dir(path: &Path) -> io::Result<usize> {
    let mut count = 0usize;
    for entry in std::fs::read_dir(path)? {
        entry?;
        count += 1;
    }
    Ok(count)
}

fn format_stats(elapsed: Duration, peak_rss_kib: u64, entries: usize) -> String {
    format!(
        "operation=list_dir\nelapsed_ms={:.3}\npeak_rss_kib={peak_rss_kib}\nentries={entries}\n",
        elapsed.as_secs_f64() * 1000.0
    )
}

fn emit(out: &mut dyn Write, text: &str) -> io::Result<()> {
    out.write_all(text.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    use mc_testkit::TempDir;

    fn args(items: &[&str]) -> Vec<OsString> {
        items.iter().map(OsString::from).collect()
    }

    struct FailingWriter;

    impl Write for FailingWriter {
        fn write(&mut self, _buf: &[u8]) -> io::Result<usize> {
            Err(io::Error::other("write failed"))
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn parse_args__empty__returns_help() {
        assert_eq!(parse_args(&[]), Ok(Command::Help));
    }

    #[test]
    fn parse_args__help_flags__returns_help() {
        assert_eq!(parse_args(&args(&["-h"])), Ok(Command::Help));
        assert_eq!(parse_args(&args(&["--help"])), Ok(Command::Help));
    }

    #[test]
    fn parse_args__help_with_extra__returns_err() {
        assert_eq!(parse_args(&args(&["--help", "x"])), Err("unexpected argument: x".to_owned()));
    }

    #[test]
    fn parse_args__version_flags__returns_version() {
        assert_eq!(parse_args(&args(&["-V"])), Ok(Command::Version));
        assert_eq!(parse_args(&args(&["--version"])), Ok(Command::Version));
    }

    #[test]
    fn parse_args__version_with_extra__returns_err() {
        assert_eq!(
            parse_args(&args(&["--version", "x"])),
            Err("unexpected argument: x".to_owned())
        );
    }

    #[test]
    fn parse_args__stats_without_path__defaults_to_cwd() {
        assert_eq!(
            parse_args(&args(&["--stats"])),
            Ok(Command::Stats { path: PathBuf::from(".") })
        );
    }

    #[test]
    fn parse_args__stats_with_path__keeps_path() {
        assert_eq!(
            parse_args(&args(&["--stats", "/tmp"])),
            Ok(Command::Stats { path: PathBuf::from("/tmp") })
        );
    }

    #[test]
    fn parse_args__stats_with_two_paths__returns_err() {
        assert_eq!(
            parse_args(&args(&["--stats", "a", "b"])),
            Err("unexpected argument: b".to_owned())
        );
    }

    #[test]
    fn parse_args__unknown_flag__returns_err() {
        assert_eq!(parse_args(&args(&["--bogus"])), Err("unknown argument: --bogus".to_owned()));
    }

    #[test]
    fn parse_args__non_utf8_argument__returns_err() {
        #[cfg(unix)]
        {
            use std::os::unix::ffi::OsStringExt;
            let bad = OsString::from_vec(vec![0xff, 0xfe]);
            let err = parse_args(&[bad]).unwrap_err();
            assert!(err.starts_with("unknown argument: "));
        }
        #[cfg(not(unix))]
        {
            let err = parse_args(&args(&["bad"])).unwrap_err();
            assert_eq!(err, "unknown argument: bad");
        }
    }

    #[test]
    fn run__help__prints_usage_and_returns_zero() {
        let mut out = Vec::new();
        let mut err = Vec::new();
        let code = run(&args(&["--help"]), &mut out, &mut err);
        assert_eq!(code, 0);
        assert_eq!(String::from_utf8(out).unwrap(), USAGE);
        assert_eq!(err.as_slice(), b"");
    }

    #[test]
    fn run__version__prints_version_and_returns_zero() {
        let mut out = Vec::new();
        let mut err = Vec::new();
        let code = run(&args(&["--version"]), &mut out, &mut err);
        assert_eq!(code, 0);
        assert_eq!(String::from_utf8(out).unwrap(), format!("mc {VERSION}\n"));
        assert_eq!(err.as_slice(), b"");
    }

    #[test]
    fn run__unknown_argument__prints_error_and_returns_two() {
        let mut out = Vec::new();
        let mut err = Vec::new();
        let code = run(&args(&["--bogus"]), &mut out, &mut err);
        assert_eq!(code, 2);
        assert_eq!(out.as_slice(), b"");
        let err = String::from_utf8(err).unwrap();
        assert!(err.contains("unknown argument: --bogus"));
        assert!(err.contains("Usage:"));
    }

    #[test]
    fn run__write_error__returns_one() {
        let mut out = FailingWriter;
        out.flush().unwrap();
        let mut err = Vec::new();
        assert_eq!(run(&args(&["--help"]), &mut out, &mut err), 1);
        assert_eq!(run(&args(&["--version"]), &mut out, &mut err), 1);

        let dir = TempDir::new("cli-write-err").unwrap();
        assert_eq!(run(&args(&["--stats", dir.path().to_str().unwrap()]), &mut out, &mut err), 1);
    }

    #[test]
    fn run__stats__lists_entries_and_reports_metrics() {
        let dir = TempDir::new("cli-stats").unwrap();
        std::fs::write(dir.path().join("a.txt"), b"a").unwrap();
        std::fs::write(dir.path().join("b.txt"), b"b").unwrap();
        let mut out = Vec::new();
        let mut err = Vec::new();
        let path = dir.path().to_str().unwrap();
        let code = run(&args(&["--stats", path]), &mut out, &mut err);
        assert_eq!(code, 0);
        assert_eq!(err.as_slice(), b"");
        let out = String::from_utf8(out).unwrap();
        let lines: Vec<&str> = out.lines().collect();
        assert_eq!(lines.len(), 4);
        assert_eq!(lines[0], "operation=list_dir");
        assert!(lines[1].starts_with("elapsed_ms="));
        assert!(lines[2].starts_with("peak_rss_kib="));
        let peak: u64 = lines[2].strip_prefix("peak_rss_kib=").unwrap().parse().unwrap();
        assert!(peak > 0);
        assert_eq!(lines[3], "entries=2");
    }

    #[test]
    fn run__stats_missing_path__prints_error_and_returns_one() {
        let mut out = Vec::new();
        let mut err = Vec::new();
        let code = run(&args(&["--stats", "/nonexistent/mc-cli/path"]), &mut out, &mut err);
        assert_eq!(code, 1);
        assert_eq!(out.as_slice(), b"");
        let err = String::from_utf8(err).unwrap();
        assert!(err.contains("cannot list /nonexistent/mc-cli/path"));
    }
}
