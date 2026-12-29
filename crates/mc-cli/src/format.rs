//! Команда `format`: форматирование размеров, длительности и даты через
//! `mc-text`, `mc-prefs` и `mc-core::module` (этап 8.9).

use std::ffi::OsStr;
use std::io::Write;
use std::path::{Path, PathBuf};

use mc_core::module::load_translation;
use mc_prefs::{MuPreference, Preferences};
use mc_text::{
    CustomDateFormat, DIGITS_FULL, DIGITS_MEDIUM, DIGITS_SHORT, INCLUDE_SPACE, ROUND_TO_KB,
    UNIT_LONG, UNIT_NONE, UNIT_SHORT, UNIT_SPEED, format_duration, format_size,
};
use mc_translator::{Locale, Translator};

use crate::args::{Arg, Args, unexpected, unknown_flag};
use crate::report;

/// Формат цифр размера (`--digits`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Digits {
    /// Короткие цифры (`DIGITS_SHORT`).
    Short,
    /// Средние цифры с одним знаком после запятой (`DIGITS_MEDIUM`).
    Medium,
    /// Полные цифры с разделителями групп (`DIGITS_FULL`).
    Full,
}

impl Digits {
    /// Разбирает значение `--digits`.
    fn parse(value: &str) -> Result<Self, String> {
        match value {
            "short" => Ok(Self::Short),
            "medium" => Ok(Self::Medium),
            "full" => Ok(Self::Full),
            other => Err(format!("--digits: expected short, medium or full, got {other}")),
        }
    }

    /// Биты маски `SizeFormat`.
    const fn mask(self) -> u32 {
        match self {
            Self::Short => DIGITS_SHORT,
            Self::Medium => DIGITS_MEDIUM,
            Self::Full => DIGITS_FULL,
        }
    }
}

/// Единица измерения размера (`--unit`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unit {
    /// Без единицы (`UNIT_NONE`).
    None,
    /// Короткая единица (`UNIT_SHORT`).
    Short,
    /// Длинная единица (`UNIT_LONG`).
    Long,
}

impl Unit {
    /// Разбирает значение `--unit`.
    fn parse(value: &str) -> Result<Self, String> {
        match value {
            "none" => Ok(Self::None),
            "short" => Ok(Self::Short),
            "long" => Ok(Self::Long),
            other => Err(format!("--unit: expected none, short or long, got {other}")),
        }
    }

    /// Биты маски `SizeFormat`.
    const fn mask(self) -> u32 {
        match self {
            Self::None => UNIT_NONE,
            Self::Short => UNIT_SHORT,
            Self::Long => UNIT_LONG,
        }
    }
}

/// Разобранная команда `format`.
#[derive(Debug, PartialEq, Eq)]
pub enum Query {
    /// `format size SIZE` — форматирование размера.
    Size {
        /// Размер в байтах.
        size: i64,
        /// Формат цифр.
        digits: Digits,
        /// Единица измерения.
        unit: Unit,
        /// Добавить пробел между числом и единицей.
        space: bool,
        /// Добавить `/s` к единице.
        speed: bool,
        /// Округлить значения меньше 1 КБ до 1 КБ.
        round_kb: bool,
        /// Язык перевода (`--lang`).
        lang: Option<String>,
        /// Файл настроек (`--prefs`).
        prefs: Option<PathBuf>,
    },
    /// `format duration MILLIS` — форматирование длительности.
    Duration {
        /// Длительность в миллисекундах.
        millis: i64,
        /// Язык перевода (`--lang`).
        lang: Option<String>,
        /// Файл настроек (`--prefs`).
        prefs: Option<PathBuf>,
    },
    /// `format date MS` — форматирование даты и времени.
    Date {
        /// Момент времени в миллисекундах Unix.
        date_ms: i64,
        /// Явный шаблон вместо настроек (`--pattern`).
        pattern: Option<String>,
        /// Форматировать в UTC (`--utc`).
        utc: bool,
        /// Файл настроек (`--prefs`).
        prefs: Option<PathBuf>,
    },
}

/// Разбирает аргументы после `format`.
pub fn parse(args: &mut Args<'_>) -> Result<Query, String> {
    let mode = match args.next_arg() {
        Some(Arg::Value(value)) => {
            value.to_str().ok_or_else(|| "format: mode is not valid UTF-8".to_owned())?.to_owned()
        }
        Some(Arg::Flag(flag)) => return Err(unknown_flag(flag)),
        None => return Err("usage: mc format size|duration|date ...".to_owned()),
    };
    match mode.as_str() {
        "size" => parse_size(args),
        "duration" => parse_duration(args),
        "date" => parse_date(args),
        other => Err(format!("format: expected size, duration or date, got {other}")),
    }
}

fn parse_i64(value: &OsStr, what: &str) -> Result<i64, String> {
    let text = value.to_string_lossy();
    text.parse().map_err(|_| format!("format {what}: expected an integer, got {text}"))
}

fn parse_size(args: &mut Args<'_>) -> Result<Query, String> {
    let mut size = None;
    let mut digits = Digits::Medium;
    let mut unit = Unit::None;
    let mut space = false;
    let mut speed = false;
    let mut round_kb = false;
    let mut lang = None;
    let mut prefs = None;
    while let Some(arg) = args.next_arg() {
        match arg {
            Arg::Flag("--digits") => digits = Digits::parse(args.value_of("--digits")?)?,
            Arg::Flag("--unit") => unit = Unit::parse(args.value_of("--unit")?)?,
            Arg::Flag("--space") => space = true,
            Arg::Flag("--speed") => speed = true,
            Arg::Flag("--round-kb") => round_kb = true,
            Arg::Flag("--lang") => lang = Some(args.value_of("--lang")?.to_owned()),
            Arg::Flag("--prefs") => prefs = Some(PathBuf::from(args.value_of("--prefs")?)),
            Arg::Flag(other) => return Err(unknown_flag(other)),
            Arg::Value(value) if size.is_none() => size = Some(parse_i64(value, "size")?),
            Arg::Value(value) => return Err(unexpected(value)),
        }
    }
    let size = size.ok_or("format size requires a SIZE argument")?;
    Ok(Query::Size { size, digits, unit, space, speed, round_kb, lang, prefs })
}

fn parse_duration(args: &mut Args<'_>) -> Result<Query, String> {
    let mut millis = None;
    let mut lang = None;
    let mut prefs = None;
    while let Some(arg) = args.next_arg() {
        match arg {
            Arg::Flag("--lang") => lang = Some(args.value_of("--lang")?.to_owned()),
            Arg::Flag("--prefs") => prefs = Some(PathBuf::from(args.value_of("--prefs")?)),
            Arg::Flag(other) => return Err(unknown_flag(other)),
            Arg::Value(value) if millis.is_none() => {
                millis = Some(parse_i64(value, "duration")?);
            }
            Arg::Value(value) => return Err(unexpected(value)),
        }
    }
    let millis = millis.ok_or("format duration requires a MILLIS argument")?;
    Ok(Query::Duration { millis, lang, prefs })
}

fn parse_date(args: &mut Args<'_>) -> Result<Query, String> {
    let mut date_ms = None;
    let mut pattern = None;
    let mut utc = false;
    let mut prefs = None;
    while let Some(arg) = args.next_arg() {
        match arg {
            Arg::Flag("--pattern") => pattern = Some(args.value_of("--pattern")?.to_owned()),
            Arg::Flag("--utc") => utc = true,
            Arg::Flag("--prefs") => prefs = Some(PathBuf::from(args.value_of("--prefs")?)),
            Arg::Flag(other) => return Err(unknown_flag(other)),
            Arg::Value(value) if date_ms.is_none() => {
                date_ms = Some(parse_i64(value, "date")?);
            }
            Arg::Value(value) => return Err(unexpected(value)),
        }
    }
    let date_ms = date_ms.ok_or("format date requires a TIMESTAMP_MS argument")?;
    Ok(Query::Date { date_ms, pattern, utc, prefs })
}

fn load_preferences(path: Option<&Path>) -> Result<Preferences, String> {
    let preferences = Preferences::new(path.unwrap_or_else(|| Path::new("")))
        .map_err(|error| format!("format prefs: {error}"))?;
    if preferences.exists() {
        preferences.read().map_err(|error| format!("format prefs: {error}"))?;
    }
    Ok(preferences)
}

fn translator(preferences: &Preferences, lang: Option<&str>) -> Result<Translator, String> {
    if let Some(lang) = lang {
        let tag = Locale::for_language_tag(lang).tag().to_owned();
        let _ = preferences.set_string(MuPreference::Language, &tag);
    }
    match load_translation(preferences, &Locale::english()) {
        Ok(provider) => Ok(provider.translator().clone()),
        Err(error) => Err(format!("format language: {error}")),
    }
}

/// Выполняет команду `format` и печатает результат одной строкой.
pub fn run(query: &Query, out: &mut dyn Write) -> Result<(), String> {
    match query {
        Query::Size { size, digits, unit, space, speed, round_kb, lang, prefs } => {
            let preferences = load_preferences(prefs.as_deref())?;
            let translator = translator(&preferences, lang.as_deref())?;
            let mut mask = digits.mask() | unit.mask();
            if *space {
                mask |= INCLUDE_SPACE;
            }
            if *speed {
                mask |= UNIT_SPEED;
            }
            if *round_kb {
                mask |= ROUND_TO_KB;
            }
            report::line(out, format_args!("{}", format_size(*size, mask, &translator)))
        }
        Query::Duration { millis, lang, prefs } => {
            let preferences = load_preferences(prefs.as_deref())?;
            let translator = translator(&preferences, lang.as_deref())?;
            report::line(out, format_args!("{}", format_duration(*millis, &translator)))
        }
        Query::Date { date_ms, pattern, utc, prefs } => {
            let preferences = load_preferences(prefs.as_deref())?;
            let format = pattern.as_ref().map_or_else(
                || CustomDateFormat::from_preferences(&preferences),
                |pattern| CustomDateFormat::from_pattern(pattern.clone()),
            );
            let text =
                if *utc { format.format_with_offset(*date_ms, 0) } else { format.format(*date_ms) };
            report::line(out, format_args!("{text}"))
        }
    }
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;

    use mc_testkit::TempDir;

    use super::*;
    use crate::report::tests::FailingWriter;

    fn parse_text(items: &[&str]) -> Result<Query, String> {
        let raw: Vec<OsString> = items.iter().map(OsString::from).collect();
        parse(&mut Args::new(&raw))
    }

    fn output(query: &Query) -> Result<String, String> {
        let mut out = Vec::new();
        run(query, &mut out)?;
        Ok(String::from_utf8(out).expect("utf-8"))
    }

    #[test]
    fn parse__size_flags__fills_query() {
        assert_eq!(
            parse_text(&[
                "size",
                "1536",
                "--digits",
                "full",
                "--unit",
                "long",
                "--space",
                "--speed",
                "--round-kb",
                "--lang",
                "ru",
                "--prefs",
                "p.xml",
            ]),
            Ok(Query::Size {
                size: 1536,
                digits: Digits::Full,
                unit: Unit::Long,
                space: true,
                speed: true,
                round_kb: true,
                lang: Some("ru".to_owned()),
                prefs: Some(PathBuf::from("p.xml")),
            })
        );
        assert_eq!(
            parse_text(&["size", "--", "-5"]),
            Ok(Query::Size {
                size: -5,
                digits: Digits::Medium,
                unit: Unit::None,
                space: false,
                speed: false,
                round_kb: false,
                lang: None,
                prefs: None,
            })
        );
    }

    #[test]
    fn parse__duration_and_date__fill_query() {
        assert_eq!(
            parse_text(&["duration", "61000", "--lang", "en"]),
            Ok(Query::Duration { millis: 61_000, lang: Some("en".to_owned()), prefs: None })
        );
        assert_eq!(
            parse_text(&["date", "--utc", "--pattern", "yyyy/MM/dd", "0"]),
            Ok(Query::Date {
                date_ms: 0,
                pattern: Some("yyyy/MM/dd".to_owned()),
                utc: true,
                prefs: None,
            })
        );
    }

    #[test]
    fn parse__invalid_input__errors() {
        for (items, message) in [
            (&[][..], "usage: mc format size|duration|date ..."),
            (&["nope"][..], "format: expected size, duration or date, got nope"),
            (&["size"][..], "format size requires a SIZE argument"),
            (&["size", "x"][..], "format size: expected an integer, got x"),
            (&["size", "1", "2"][..], "unexpected argument: 2"),
            (
                &["size", "1", "--digits", "wide"][..],
                "--digits: expected short, medium or full, got wide",
            ),
            (
                &["size", "1", "--unit", "huge"][..],
                "--unit: expected none, short or long, got huge",
            ),
            (&["size", "1", "--bogus"][..], "unknown argument: --bogus"),
            (&["duration"][..], "format duration requires a MILLIS argument"),
            (&["duration", "x"][..], "format duration: expected an integer, got x"),
            (&["duration", "1", "--lang"][..], "--lang requires a value"),
            (&["date"][..], "format date requires a TIMESTAMP_MS argument"),
            (&["date", "x"][..], "format date: expected an integer, got x"),
            (&["date", "1", "--utc", "2"][..], "unexpected argument: 2"),
        ] {
            assert_eq!(parse_text(items), Err(message.to_owned()), "{items:?}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn parse__non_utf8_mode_and_flag__errors() {
        use std::os::unix::ffi::OsStringExt;

        let raw = vec![OsString::from_vec(vec![0xff])];
        assert_eq!(parse(&mut Args::new(&raw)), Err("format: mode is not valid UTF-8".to_owned()));
        let raw = vec![OsString::from("-z")];
        assert_eq!(parse(&mut Args::new(&raw)), Err("unknown argument: -z".to_owned()));
    }

    #[test]
    fn digits_and_unit__parse_and_masks__cover_all_variants() {
        assert_eq!(Digits::parse("short"), Ok(Digits::Short));
        assert_eq!(Digits::parse("medium"), Ok(Digits::Medium));
        assert_eq!(Digits::parse("full"), Ok(Digits::Full));
        assert_eq!(Digits::Short.mask(), DIGITS_SHORT);
        assert_eq!(Digits::Medium.mask(), DIGITS_MEDIUM);
        assert_eq!(Digits::Full.mask(), DIGITS_FULL);
        assert_eq!(Unit::parse("none"), Ok(Unit::None));
        assert_eq!(Unit::parse("short"), Ok(Unit::Short));
        assert_eq!(Unit::parse("long"), Ok(Unit::Long));
        assert_eq!(Unit::None.mask(), UNIT_NONE);
        assert_eq!(Unit::Short.mask(), UNIT_SHORT);
        assert_eq!(Unit::Long.mask(), UNIT_LONG);
    }

    #[test]
    fn run__size_duration_and_date__format_with_masks_and_language() {
        let size = Query::Size {
            size: 1536,
            digits: Digits::Medium,
            unit: Unit::Short,
            space: true,
            speed: false,
            round_kb: false,
            lang: Some("en".to_owned()),
            prefs: None,
        };
        assert_eq!(output(&size), Ok("1.5 KB\n".to_owned()));
        let speed = Query::Size {
            size: 512,
            digits: Digits::Short,
            unit: Unit::Short,
            space: false,
            speed: true,
            round_kb: true,
            lang: Some("ru".to_owned()),
            prefs: None,
        };
        assert_eq!(output(&speed), Ok("1Кб/сек\n".to_owned()));
        let duration = Query::Duration { millis: 61_000, lang: Some("en".to_owned()), prefs: None };
        assert_eq!(output(&duration), Ok("1m 1s\n".to_owned()));
        let date = Query::Date {
            date_ms: 0,
            pattern: Some("yyyy/MM/dd HH:mm".to_owned()),
            utc: true,
            prefs: None,
        };
        assert_eq!(output(&date), Ok("1970/01/01 00:00\n".to_owned()));
        let local = Query::Date { date_ms: 0, pattern: None, utc: false, prefs: None };
        let text = output(&local).expect("local date");
        assert_eq!(text.lines().count(), 1);
    }

    #[test]
    fn run__preferences_file__reads_language_and_date_format() {
        let dir = TempDir::new("cli-format-prefs").expect("temp dir");
        let path = dir.path().join("preferences.xml");
        let preferences = Preferences::new(&path).expect("prefs");
        preferences.set_string(MuPreference::Language, "de");
        preferences.set_string(MuPreference::DateFormat, "yyyy/MM/dd");
        preferences.set_string(MuPreference::DateSeparator, "-");
        preferences.set_string(MuPreference::TimeFormat, "HH:mm");
        preferences.write().expect("write");
        let path = Some(path);
        let duration = Query::Duration { millis: 61_000, lang: None, prefs: path.clone() };
        assert_eq!(output(&duration), Ok("1M 1Sek\n".to_owned()));
        let date = Query::Date { date_ms: 0, pattern: None, utc: true, prefs: path };
        assert_eq!(output(&date), Ok("1970-01-01 00:00\n".to_owned()));
        // --lang перекрывает язык из файла настроек.
        let english = Query::Duration { millis: 61_000, lang: Some("en".to_owned()), prefs: None };
        assert_eq!(output(&english), Ok("1m 1s\n".to_owned()));
    }

    #[test]
    fn run__preferences_errors__reported() {
        let dir = TempDir::new("cli-format-prefs-err").expect("temp dir");
        let bad = Query::Duration { millis: 1, lang: None, prefs: Some(dir.path().to_path_buf()) };
        let error = output(&bad).expect_err("directory prefs");
        assert!(error.starts_with("format prefs: "), "{error}");

        let malformed = dir.path().join("bad.xml");
        std::fs::write(&malformed, b"<preferences><x></preferences>").expect("write");
        let bad = Query::Date { date_ms: 0, pattern: None, utc: true, prefs: Some(malformed) };
        let error = output(&bad).expect_err("malformed prefs");
        assert!(error.starts_with("format prefs: "), "{error}");
    }

    #[test]
    fn run__write_error__propagates() {
        let query = Query::Duration { millis: 0, lang: None, prefs: None };
        assert!(run(&query, &mut FailingWriter).is_err());
    }
}
