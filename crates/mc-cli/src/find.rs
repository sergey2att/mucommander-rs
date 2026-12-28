//! Команда `find`: рекурсивный обход с фильтрами `mc-filter`.

use std::ffi::OsString;
use std::io::Write;

use mc_filter::{AndFilter, AttributeFilter, Criterion, FileAttribute, FileFilter, StringFilter};
use mc_vfs::FileHandle;
use mc_vfs::file::java_string_compare;

use crate::args::{Arg, Args, unexpected, unknown_flag};
use crate::paths;
use crate::report;

/// Условия поиска; заданные условия объединяются по «И».
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Query {
    /// Где искать.
    pub path: OsString,
    /// Имя содержит подстроку.
    pub name: Option<String>,
    /// Имя оканчивается расширением.
    pub extension: Option<String>,
    /// Имя целиком соответствует регулярному выражению.
    pub regex: Option<String>,
    /// Тип записи: `d` — каталог, `f` — не каталог, `l` — ссылка.
    pub kind: Option<FileAttribute>,
    /// Сравнивать имена без учёта регистра.
    pub ignore_case: bool,
    /// Глубина обхода; `1` — только дети `path`.
    pub max_depth: Option<usize>,
}

/// Разбирает аргументы `find`.
pub fn parse(args: &mut Args<'_>) -> Result<Query, String> {
    let mut query = Query::default();
    let mut path = None;
    while let Some(arg) = args.next_arg() {
        match arg {
            Arg::Flag(flag @ "--name") => query.name = Some(args.value_of(flag)?.to_owned()),
            Arg::Flag(flag @ "--ext") => {
                let value = args.value_of(flag)?.trim_start_matches('.');
                query.extension = Some(format!(".{value}"));
            }
            Arg::Flag(flag @ "--regex") => query.regex = Some(args.value_of(flag)?.to_owned()),
            Arg::Flag(flag @ "--type") => {
                query.kind = Some(match args.value_of(flag)? {
                    "f" => FileAttribute::File,
                    "d" => FileAttribute::Directory,
                    "l" => FileAttribute::Symlink,
                    other => return Err(format!("--type: expected f, d or l, got {other}")),
                });
            }
            Arg::Flag(flag @ "--max-depth") => {
                let value = args.value_of(flag)?;
                let depth = value.parse().ok().filter(|depth| *depth > 0);
                query.max_depth =
                    Some(depth.ok_or_else(|| format!("{flag}: expected a number from 1"))?);
            }
            Arg::Flag("-i") => query.ignore_case = true,
            Arg::Flag(other) => return Err(unknown_flag(other)),
            Arg::Value(value) if path.is_none() => path = Some(value.to_owned()),
            Arg::Value(value) => return Err(unexpected(value)),
        }
    }
    query.path = path.ok_or("find requires a path")?;
    Ok(query)
}

impl Query {
    /// Собирает фильтр из заданных условий; без условий подходит всё.
    fn filter(&self) -> Result<AndFilter, String> {
        let case_sensitive = !self.ignore_case;
        let mut filters: Vec<Box<dyn FileFilter>> = Vec::new();
        if let Some(name) = &self.name {
            filters.push(Box::new(StringFilter::contains(
                Criterion::Name,
                name,
                case_sensitive,
                false,
            )));
        }
        if let Some(extension) = &self.extension {
            filters.push(Box::new(StringFilter::extension(
                Criterion::Name,
                &[extension],
                case_sensitive,
                false,
            )));
        }
        if let Some(pattern) = &self.regex {
            let filter = StringFilter::regex(Criterion::Name, pattern, case_sensitive, false)
                .map_err(|error| format!("--regex {}: {}", error.pattern(), error.message()))?;
            filters.push(Box::new(filter));
        }
        if let Some(kind) = self.kind {
            filters.push(Box::new(AttributeFilter::new(kind, false)));
        }
        Ok(AndFilter::new(filters))
    }
}

/// Печатает пути найденных файлов: обход в глубину, соседи — в порядке
/// `String.compareTo`, ссылки на каталоги не раскрываются. `Ok(false)` — часть
/// каталогов прочитать не удалось.
pub fn run(query: &Query, out: &mut dyn Write, err: &mut dyn Write) -> Result<bool, String> {
    let filter = query.filter()?;
    let root = paths::existing(&query.path)?;
    if !root.is_directory() {
        return Err(format!("{}: not a directory", query.path.to_string_lossy()));
    }
    let max_depth = query.max_depth.unwrap_or(usize::MAX);
    Walk { filter, max_depth, out, err }.directory(&root, 1)
}

struct Walk<'a> {
    filter: AndFilter,
    max_depth: usize,
    out: &'a mut dyn Write,
    err: &'a mut dyn Write,
}

impl Walk<'_> {
    fn directory(&mut self, directory: &FileHandle, depth: usize) -> Result<bool, String> {
        let mut entries = match directory.children_with_stat() {
            Ok(entries) => entries,
            Err(error) => {
                let path = directory.absolute_path();
                report::warn(self.err, format_args!("error: cannot list {path}: {error}"));
                return Ok(false);
            }
        };
        entries.sort_by(|(left, _), (right, _)| java_string_compare(left.name(), right.name()));
        let mut complete = true;
        for (child, stat) in entries {
            if self.filter.matches(&child) {
                report::line(self.out, child.absolute_path_with(false))?;
            }
            if stat.is_directory && !stat.is_symlink && depth < self.max_depth {
                complete &= self.directory(&child, depth + 1)?;
            }
        }
        Ok(complete)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::report::tests::FailingWriter;
    use mc_testkit::TempDir;

    fn parse_text(items: &[&str]) -> Result<Query, String> {
        let raw: Vec<OsString> = items.iter().map(OsString::from).collect();
        parse(&mut Args::new(&raw))
    }

    fn tree() -> TempDir {
        let dir = TempDir::new("cli-find").expect("temp dir");
        std::fs::create_dir_all(dir.path().join("sub/deep")).expect("mkdir");
        for file in ["Note.TXT", "sub/note.txt", "sub/deep/other.md"] {
            std::fs::write(dir.path().join(file), b"x").expect("write");
        }
        #[cfg(unix)]
        std::os::unix::fs::symlink("sub", dir.path().join("link")).expect("symlink");
        dir
    }

    /// Найденное относительно корня.
    fn found(dir: &TempDir, flags: &[&str]) -> Vec<String> {
        let mut raw: Vec<&str> = flags.to_vec();
        let root = dir.path().to_str().expect("utf-8").trim_end_matches('/');
        raw.push(root);
        let query = parse_text(&raw).expect("query");
        let (mut out, mut err) = (Vec::new(), Vec::new());
        assert!(run(&query, &mut out, &mut err).expect("find"));
        assert_eq!(err, b"");
        String::from_utf8(out)
            .expect("utf-8")
            .lines()
            .map(|line| line.rsplit_once(root).expect("under root").1[1..].to_owned())
            .collect()
    }

    #[test]
    fn parse__all_flags__fills_query() {
        let query = parse_text(&[
            "--name",
            "a",
            "--ext",
            "txt",
            "--regex",
            ".*",
            "--type",
            "l",
            "-i",
            "--max-depth",
            "2",
            "dir",
        ])
        .expect("parse");
        assert_eq!(
            query,
            Query {
                path: "dir".into(),
                name: Some("a".to_owned()),
                extension: Some(".txt".to_owned()),
                regex: Some(".*".to_owned()),
                kind: Some(FileAttribute::Symlink),
                ignore_case: true,
                max_depth: Some(2),
            }
        );
    }

    #[test]
    fn parse__invalid_input__errors() {
        for (items, message) in [
            (&[][..], "find requires a path"),
            (&["a", "b"][..], "unexpected argument: b"),
            (&["-z", "a"][..], "unknown argument: -z"),
            (&["a", "--type", "x"][..], "--type: expected f, d or l, got x"),
            (&["a", "--max-depth", "0"][..], "--max-depth: expected a number from 1"),
            (&["a", "--name"][..], "--name requires a value"),
        ] {
            assert_eq!(parse_text(items), Err(message.to_owned()));
        }
    }

    #[test]
    fn filter__invalid_regex__errors() {
        let query = Query { regex: Some("(".to_owned()), ..Query::default() };
        assert!(query.filter().expect_err("regex").starts_with("--regex (: "));
        assert!(Query::default().filter().expect("empty").is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn run__no_conditions__lists_tree_without_following_links() {
        let dir = tree();
        assert_eq!(
            found(&dir, &[]),
            ["Note.TXT", "link", "sub", "sub/deep", "sub/deep/other.md", "sub/note.txt"]
        );
    }

    #[cfg(unix)]
    #[test]
    fn run__conditions__are_combined() {
        let dir = tree();
        assert_eq!(found(&dir, &["--ext", ".txt"]), ["sub/note.txt"]);
        assert_eq!(found(&dir, &["--ext", "txt", "-i"]), ["Note.TXT", "sub/note.txt"]);
        assert_eq!(found(&dir, &["--name", "ote", "--max-depth", "1"]), ["Note.TXT"]);
        assert_eq!(found(&dir, &["--regex", "o.*", "--type", "f"]), ["sub/deep/other.md"]);
        assert_eq!(found(&dir, &["--type", "d"]), ["link", "sub", "sub/deep"]);
        assert_eq!(found(&dir, &["--type", "l"]), ["link"]);
    }

    #[cfg(unix)]
    #[test]
    fn directory__unreadable_subdirectory__warns_and_continues() {
        use std::os::unix::fs::PermissionsExt;

        let dir = tree();
        let locked = dir.path().join("locked");
        std::fs::create_dir(&locked).expect("mkdir");
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o000)).expect("chmod");
        let query = Query { path: dir.path().into(), ..Query::default() };
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let complete = run(&query, &mut out, &mut err);
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o700)).expect("chmod");
        assert_eq!(complete, Ok(false));
        assert!(String::from_utf8(err).expect("utf-8").contains("cannot list"));
        assert!(String::from_utf8(out).expect("utf-8").contains("sub/note.txt"));
    }

    #[test]
    fn run__file_root_and_write_failure__errors() {
        let dir = tree();
        let file = Query { path: dir.path().join("Note.TXT").into(), ..Query::default() };
        let error = run(&file, &mut Vec::new(), &mut Vec::new()).expect_err("file");
        assert!(error.ends_with("not a directory"));
        let query = Query { path: dir.path().into(), ..Query::default() };
        assert!(run(&query, &mut FailingWriter, &mut Vec::new()).is_err());
    }
}
