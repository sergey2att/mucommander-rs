//! Headless CLI порта muCommander: проверка VFS из командной строки,
//! приёмочные тесты и замеры.
//!
//! Коды выхода: `0` — выполнено, `1` — ошибка или выполнено не всё, `2` —
//! неверные аргументы. С `--stats` команды печатают замеры строками
//! `key=value`; этот вывод читает `scripts/perf-gate.sh`.
#![forbid(unsafe_code)]
// R3: имена тестов вида `метод__условие__ожидание` (не snake_case).
#![cfg_attr(test, allow(non_snake_case))]

mod args;
mod find;
mod format;
mod list;
mod paths;
mod report;
mod transfer;

use std::ffi::OsString;
use std::io::Write;

use args::{Arg, Args, unexpected, unknown_flag};

/// Версия бинаря.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Текст справки по командам.
pub const USAGE: &str = "\
mc — headless CLI mucommander-rs

Usage:
  mc ls [-l] [--stats] [PATH]   List PATH (default: .)
  mc stat PATH                  Show file attributes
  mc find PATH [--name S] [--ext .E] [--regex RE] [--type f|d|l] [-i] [--max-depth N]
  mc cp [-r] [--stats] SRC DST  Copy a file, or a directory with -r
  mc mv SRC DST                 Move or rename
  mc rm [-r] PATH...            Delete files, or directories with -r
  mc format size SIZE [--digits short|medium|full] [--unit none|short|long]
      [--space] [--speed] [--round-kb] [--lang TAG] [--prefs FILE]
  mc format duration MILLIS [--lang TAG] [--prefs FILE]
  mc format date MS [--pattern PATTERN] [--utc] [--prefs FILE]
  mc --help                     Show this help
  mc --version                  Show version

Use -- before paths that start with a dash.
";

/// Разобранная команда CLI.
#[derive(Debug, PartialEq, Eq)]
enum Command {
    Help,
    Version,
    Ls { path: OsString, long: bool, stats: bool },
    Stat { path: OsString },
    Find(find::Query),
    Copy { source: OsString, dest: OsString, recursive: bool, stats: bool },
    Move { source: OsString, dest: OsString },
    Remove { paths: Vec<OsString>, recursive: bool },
    Format(format::Query),
}

/// Флаги и позиционные аргументы команды без значений у флагов.
fn split(args: &mut Args<'_>, allowed: &[&str]) -> Result<(Vec<String>, Vec<OsString>), String> {
    let mut flags = Vec::new();
    let mut values = Vec::new();
    while let Some(arg) = args.next_arg() {
        match arg {
            Arg::Flag(flag) if allowed.contains(&flag) => flags.push(flag.to_owned()),
            Arg::Flag(flag) => return Err(unknown_flag(flag)),
            Arg::Value(value) => values.push(value.to_owned()),
        }
    }
    Ok((flags, values))
}

/// Ровно `N` позиционных аргументов.
fn exactly<const N: usize>(values: Vec<OsString>, usage: &str) -> Result<[OsString; N], String> {
    if let Some(extra) = values.get(N) {
        return Err(unexpected(extra));
    }
    values.try_into().map_err(|_| format!("usage: mc {usage}"))
}

fn parse_args(args: &[OsString]) -> Result<Command, String> {
    let Some((first, rest)) = args.split_first() else {
        return Ok(Command::Help);
    };
    let mut args = Args::new(rest);
    let has = |flags: &[String], name: &str| flags.iter().any(|flag| flag == name);
    match first.to_str() {
        Some("-h" | "--help") => {
            let [] = exactly(split(&mut args, &[])?.1, "--help")?;
            Ok(Command::Help)
        }
        Some("-V" | "--version") => {
            let [] = exactly(split(&mut args, &[])?.1, "--version")?;
            Ok(Command::Version)
        }
        Some("ls") => {
            let (flags, mut values) = split(&mut args, &["-l", "--stats"])?;
            if values.is_empty() {
                values.push(".".into());
            }
            let [path] = exactly(values, "ls [-l] [--stats] [PATH]")?;
            Ok(Command::Ls { path, long: has(&flags, "-l"), stats: has(&flags, "--stats") })
        }
        Some("stat") => {
            let [path] = exactly(split(&mut args, &[])?.1, "stat PATH")?;
            Ok(Command::Stat { path })
        }
        Some("find") => find::parse(&mut args).map(Command::Find),
        Some("cp") => {
            let (flags, values) = split(&mut args, &["-r", "--stats"])?;
            let [source, dest] = exactly(values, "cp [-r] [--stats] SRC DST")?;
            let (recursive, stats) = (has(&flags, "-r"), has(&flags, "--stats"));
            Ok(Command::Copy { source, dest, recursive, stats })
        }
        Some("mv") => {
            let [source, dest] = exactly(split(&mut args, &[])?.1, "mv SRC DST")?;
            Ok(Command::Move { source, dest })
        }
        Some("rm") => {
            let (flags, paths) = split(&mut args, &["-r"])?;
            if paths.is_empty() {
                return Err("usage: mc rm [-r] PATH...".to_owned());
            }
            Ok(Command::Remove { paths, recursive: has(&flags, "-r") })
        }
        Some("format") => format::parse(&mut args).map(Command::Format),
        _ => Err(unknown_flag(&first.to_string_lossy())),
    }
}

/// `Ok(false)` — выполнено не всё, сообщения уже в `err`.
fn execute(command: Command, out: &mut dyn Write, err: &mut dyn Write) -> Result<bool, String> {
    match command {
        Command::Help => {
            out.write_all(USAGE.as_bytes())
                .map_err(|error| format!("cannot write output: {error}"))?;
        }
        Command::Version => report::line(out, format_args!("mc {VERSION}"))?,
        Command::Ls { path, long, stats } => list::ls(&path, long, stats, out)?,
        Command::Stat { path } => list::stat(&path, out)?,
        Command::Find(query) => return find::run(&query, out, err),
        Command::Copy { source, dest, recursive, stats } => {
            return transfer::copy(&source, &dest, recursive, stats, out, err);
        }
        Command::Move { source, dest } => transfer::rename(&source, &dest)?,
        Command::Remove { paths, recursive } => {
            return Ok(transfer::remove(&paths, recursive, err));
        }
        Command::Format(query) => format::run(&query, out)?,
    }
    Ok(true)
}

/// Выполняет команду (аргументы — без имени программы), пишет вывод в
/// `out`/`err` и возвращает код выхода.
pub fn run(args: &[OsString], out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    let command = match parse_args(args) {
        Ok(command) => command,
        Err(message) => {
            report::warn(err, format_args!("error: {message}\n\n{USAGE}"));
            return 2;
        }
    };
    let result = execute(command, out, err).and_then(|complete| {
        out.flush().map_err(|error| format!("cannot write output: {error}"))?;
        Ok(complete)
    });
    match result {
        Ok(true) => 0,
        Ok(false) => 1,
        Err(message) => {
            report::warn(err, format_args!("error: {message}"));
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::report::tests::FailingWriter;
    use mc_testkit::TempDir;

    fn args(items: &[&str]) -> Vec<OsString> {
        items.iter().map(OsString::from).collect()
    }

    fn parse(items: &[&str]) -> Result<Command, String> {
        parse_args(&args(items))
    }

    /// Код выхода, stdout и stderr.
    fn invoke(items: &[&str]) -> (i32, String, String) {
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let code = run(&args(items), &mut out, &mut err);
        let text = |bytes| String::from_utf8(bytes).expect("utf-8");
        (code, text(out), text(err))
    }

    #[test]
    fn split__flags_and_values__separated_and_unknown_rejected() {
        let raw = args(&["a", "-r", "b"]);
        assert_eq!(
            split(&mut Args::new(&raw), &["-r"]),
            Ok((vec!["-r".to_owned()], args(&["a", "b"])))
        );
        assert_eq!(split(&mut Args::new(&raw), &[]), Err("unknown argument: -r".to_owned()));
    }

    #[test]
    fn exactly__wrong_count__errors() {
        assert_eq!(exactly::<1>(args(&["a"]), "x"), Ok([OsString::from("a")]));
        assert_eq!(exactly::<2>(args(&["a"]), "x A B"), Err("usage: mc x A B".to_owned()));
        assert_eq!(exactly::<1>(args(&["a", "b"]), "x"), Err("unexpected argument: b".to_owned()));
    }

    #[test]
    fn parse_args__commands__are_recognized() {
        assert_eq!(parse(&[]), Ok(Command::Help));
        assert_eq!(parse(&["-h"]), Ok(Command::Help));
        assert_eq!(parse(&["--version"]), Ok(Command::Version));
        assert_eq!(parse(&["ls"]), Ok(Command::Ls { path: ".".into(), long: false, stats: false }));
        assert_eq!(
            parse(&["ls", "-l", "d", "--stats"]),
            Ok(Command::Ls { path: "d".into(), long: true, stats: true })
        );
        assert_eq!(parse(&["stat", "f"]), Ok(Command::Stat { path: "f".into() }));
        assert!(matches!(parse(&["find", "d"]), Ok(Command::Find(_))));
        assert_eq!(
            parse(&["cp", "-r", "a", "b"]),
            Ok(Command::Copy {
                source: "a".into(),
                dest: "b".into(),
                recursive: true,
                stats: false
            })
        );
        assert_eq!(
            parse(&["mv", "--", "-a", "b"]),
            Ok(Command::Move { source: "-a".into(), dest: "b".into() })
        );
        assert_eq!(
            parse(&["rm", "a", "b"]),
            Ok(Command::Remove { paths: args(&["a", "b"]), recursive: false })
        );
        assert!(matches!(parse(&["format", "size", "1024"]), Ok(Command::Format(_))));
    }

    #[test]
    fn parse_args__invalid__errors() {
        for items in [
            &["--bogus"][..],
            &["--help", "x"],
            &["--version", "x"],
            &["ls", "a", "b"],
            &["stat"],
            &["cp", "a"],
            &["mv", "a", "b", "c"],
            &["rm"],
            &["rm", "-f", "a"],
        ] {
            assert!(parse(items).is_err(), "{items:?}");
        }
    }

    #[test]
    fn execute__every_command__reaches_implementation() {
        let dir = TempDir::new("cli-execute").expect("temp dir");
        let root = dir.path().to_str().expect("utf-8");
        let (file, copy, moved) = (format!("{root}/f"), format!("{root}/c"), format!("{root}/m"));
        std::fs::write(&file, b"x").expect("write");
        for items in [
            &["--help"][..],
            &["--version"],
            &["ls", root],
            &["stat", &file],
            &["find", root],
            &["cp", &file, &copy],
            &["mv", &copy, &moved],
            &["rm", &moved],
            &["format", "size", "1024", "--unit", "short"],
            &["format", "duration", "61000"],
            &["format", "date", "0", "--utc"],
        ] {
            let (code, _, err) = invoke(items);
            assert_eq!((code, err.as_str()), (0, ""), "{items:?}");
        }
    }

    #[test]
    fn run__usage_error__returns_two_with_help() {
        let (code, out, err) = invoke(&["--bogus"]);
        assert_eq!((code, out.as_str()), (2, ""));
        assert!(err.contains("unknown argument: --bogus"));
        assert!(err.contains("Usage:"));
    }

    #[test]
    fn run__failed_and_partial_commands__return_one() {
        let (code, _, err) = invoke(&["stat", "/nonexistent/mc"]);
        assert_eq!(code, 1);
        assert!(err.starts_with("error: "));
        assert_eq!(invoke(&["rm", "/nonexistent/mc"]).0, 1);
    }

    #[test]
    fn run__flush_error__returns_one() {
        let mut out = std::io::BufWriter::new(FailingWriter);
        let mut err = Vec::new();
        assert_eq!(run(&args(&["--version"]), &mut out, &mut err), 1);
        assert!(String::from_utf8(err).expect("utf-8").contains("cannot write output"));
    }

    #[test]
    fn run__write_error__returns_one() {
        let mut err = Vec::new();
        for command in ["--help", "--version"] {
            assert_eq!(run(&args(&[command]), &mut FailingWriter, &mut err), 1);
        }
    }
}
