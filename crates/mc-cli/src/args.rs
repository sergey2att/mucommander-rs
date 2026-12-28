//! Разбор аргументов команды: флаги, значения и разделитель `--`.

use std::ffi::{OsStr, OsString};

/// Очередной аргумент команды.
#[derive(Debug, PartialEq, Eq)]
pub enum Arg<'a> {
    /// Начинается с `-` и стоит до `--`.
    Flag(&'a str),
    /// Позиционный аргумент.
    Value(&'a OsStr),
}

/// Последовательное чтение аргументов.
#[derive(Debug)]
pub struct Args<'a> {
    rest: std::slice::Iter<'a, OsString>,
    flags_done: bool,
}

impl<'a> Args<'a> {
    /// Читает `args` с начала.
    pub fn new(args: &'a [OsString]) -> Self {
        Self { rest: args.iter(), flags_done: false }
    }

    /// Следующий аргумент; `--` поглощается и отключает распознавание флагов.
    pub fn next_arg(&mut self) -> Option<Arg<'a>> {
        let mut raw = self.rest.next()?;
        if !self.flags_done && raw == "--" {
            self.flags_done = true;
            raw = self.rest.next()?;
        }
        match raw.to_str() {
            Some(text) if !self.flags_done && text.len() > 1 && text.starts_with('-') => {
                Some(Arg::Flag(text))
            }
            _ => Some(Arg::Value(raw)),
        }
    }

    /// Значение флага `flag` — следующий аргумент как есть, даже с `-`.
    pub fn value_of(&mut self, flag: &str) -> Result<&'a str, String> {
        let raw = self.rest.next().ok_or_else(|| format!("{flag} requires a value"))?;
        raw.to_str().ok_or_else(|| format!("{flag}: value is not valid UTF-8"))
    }
}

/// Ошибка на незнакомый флаг.
pub fn unknown_flag(flag: &str) -> String {
    format!("unknown argument: {flag}")
}

/// Ошибка на лишний позиционный аргумент.
pub fn unexpected(value: &OsStr) -> String {
    format!("unexpected argument: {}", value.to_string_lossy())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn owned(items: &[&str]) -> Vec<OsString> {
        items.iter().map(OsString::from).collect()
    }

    #[test]
    fn next_arg__double_dash__turns_flags_into_values() {
        let raw = owned(&["-l", "-", "x", "--", "-r", "--"]);
        let mut args = Args::new(&raw);
        assert_eq!(args.next_arg(), Some(Arg::Flag("-l")));
        assert_eq!(args.next_arg(), Some(Arg::Value(OsStr::new("-"))));
        assert_eq!(args.next_arg(), Some(Arg::Value(OsStr::new("x"))));
        assert_eq!(args.next_arg(), Some(Arg::Value(OsStr::new("-r"))));
        assert_eq!(args.next_arg(), Some(Arg::Value(OsStr::new("--"))));
        assert_eq!(args.next_arg(), None);
    }

    #[test]
    fn new__empty__yields_nothing() {
        assert_eq!(Args::new(&[]).next_arg(), None);
    }

    #[test]
    fn value_of__dash_value_and_missing__takes_raw_or_errors() {
        let raw = owned(&["-x"]);
        let mut args = Args::new(&raw);
        assert_eq!(args.value_of("--name"), Ok("-x"));
        assert_eq!(args.value_of("--name"), Err("--name requires a value".to_owned()));
    }

    #[cfg(unix)]
    #[test]
    fn value_of__non_utf8__errors() {
        use std::os::unix::ffi::OsStringExt;

        let raw = vec![OsString::from_vec(vec![0xff])];
        assert_eq!(
            Args::new(&raw).value_of("--ext"),
            Err("--ext: value is not valid UTF-8".to_owned())
        );
    }

    #[test]
    fn unknown_flag__text__names_flag() {
        assert_eq!(unknown_flag("-z"), "unknown argument: -z");
    }

    #[test]
    fn unexpected__value__names_argument() {
        assert_eq!(unexpected(OsStr::new("b")), "unexpected argument: b");
    }
}
