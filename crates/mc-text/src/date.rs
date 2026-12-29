//! Форматирование даты и времени (`core/text/CustomDateFormat`).
//!
//! Java-оригинал держит статический `SimpleDateFormat`, собираемый из
//! настроек `date_format`, `date_separator` и `time_format`, и обновляет его
//! по событиям конфигурации. В порте формат хранится в [`CustomDateFormat`],
//! а обновление выполняет вызывающий код (или
//! [`CustomDateFormat::configuration_changed`]).

use std::fmt::Write;

use mc_prefs::{MuPreference, Preferences, defaults};

/// Заменяет разделитель `/` в шаблоне даты на `separator`.
///
/// `None` и `Some("/")` возвращают шаблон без изменений (как `null` и `"/"`
/// в Java); пустая строка удаляет все `/`.
#[must_use]
pub fn replace_date_separator(date_format: &str, separator: Option<&str>) -> String {
    let Some(separator) = separator else {
        return date_format.to_owned();
    };
    if separator == "/" {
        return date_format.to_owned();
    }
    date_format.replace('/', separator)
}

/// Возвращает шаблон даты и времени из настроек (`getDateFormatString`).
///
/// Отсутствующие настройки записываются умолчаниями, как
/// `getVariable(pref, default)` в Java.
#[must_use]
pub fn date_format_string(preferences: &Preferences) -> String {
    let date_format = preferences.get_string_or(MuPreference::DateFormat, defaults::DATE_FORMAT);
    let separator =
        preferences.get_string_or(MuPreference::DateSeparator, defaults::DATE_SEPARATOR);
    let time_format = preferences.get_string_or(MuPreference::TimeFormat, defaults::TIME_FORMAT);
    format!("{} {time_format}", replace_date_separator(&date_format, Some(&separator)))
}

/// Формат даты и времени, собранный из настроек (`CustomDateFormat`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CustomDateFormat {
    pattern: String,
}

impl CustomDateFormat {
    /// Создаёт формат по текущим настройкам (порт `CustomDateFormat.init`).
    #[must_use]
    pub fn from_preferences(preferences: &Preferences) -> Self {
        Self { pattern: date_format_string(preferences) }
    }

    /// Создаёт формат из готового шаблона `SimpleDateFormat`.
    #[must_use]
    pub fn from_pattern(pattern: impl Into<String>) -> Self {
        Self { pattern: pattern.into() }
    }

    /// Текущий шаблон формата.
    #[must_use]
    pub fn pattern(&self) -> &str {
        &self.pattern
    }

    /// Перечитывает шаблон из настроек (`CustomDateFormat.updateDateFormat`).
    pub fn update_from_preferences(&mut self, preferences: &Preferences) {
        self.pattern = date_format_string(preferences);
    }

    /// Обрабатывает изменение переменной настроек (`configurationChanged`).
    ///
    /// Возвращает `true`, если переменная относится к формату даты/времени и
    /// шаблон был обновлён.
    pub fn configuration_changed(&mut self, variable: &str, preferences: &Preferences) -> bool {
        if variable == MuPreference::TimeFormat.label()
            || variable == MuPreference::DateFormat.label()
            || variable == MuPreference::DateSeparator.label()
        {
            self.update_from_preferences(preferences);
            true
        } else {
            false
        }
    }

    /// Форматирует момент `date_ms` в локальной зоне процесса.
    #[must_use]
    pub fn format(&self, date_ms: i64) -> String {
        let offset = mc_sys_proc::local_utc_offset_seconds(date_ms.div_euclid(1000));
        self.format_with_offset(date_ms, offset)
    }

    /// Форматирует момент `date_ms` со смещением зоны `offset_seconds` от UTC.
    #[must_use]
    pub fn format_with_offset(&self, date_ms: i64, offset_seconds: i32) -> String {
        format_date_pattern(&self.pattern, date_ms, offset_seconds)
    }
}

/// Части даты и времени в фиксированной зоне.
struct DateTime {
    year: i128,
    month: i128,
    day: i128,
    hour: i128,
    minute: i128,
    second: i128,
    millis: i128,
}

/// Разбирает момент `date_ms` со смещением `offset_seconds` в поля календаря.
fn date_time_from_millis(date_ms: i64, offset_seconds: i32) -> DateTime {
    let local_ms = i128::from(date_ms) + i128::from(offset_seconds) * 1000;
    let total_seconds = local_ms.div_euclid(1000);
    let millis = local_ms.rem_euclid(1000);
    let days = total_seconds.div_euclid(86_400);
    let second_of_day = total_seconds.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    DateTime {
        year,
        month,
        day,
        hour: second_of_day / 3600,
        minute: second_of_day % 3600 / 60,
        second: second_of_day % 60,
        millis,
    }
}

/// Переводит число дней от 1970-01-01 в год, месяц и день (пролептический
/// григорианский календарь).
const fn civil_from_days(days: i128) -> (i128, i128, i128) {
    let shifted = days + 719_468;
    let era = shifted.div_euclid(146_097);
    let day_of_era = shifted - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let mut year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_prime = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_prime + 2) / 5 + 1;
    let month = month_prime + if month_prime < 10 { 3 } else { -9 };
    if month <= 2 {
        year += 1;
    }
    (year, month, day)
}

/// Форматирует момент `date_ms` по шаблону `SimpleDateFormat` в зоне
/// `offset_seconds` от UTC.
///
/// Поддержаны буквы `y`, `M`, `d`, `H`, `h`, `m`, `s`, `S`, `a`, кавычки
/// `'...'` и `''`. Остальные буквы выводятся как литералы.
#[must_use]
pub fn format_date_pattern(pattern: &str, date_ms: i64, offset_seconds: i32) -> String {
    let dt = date_time_from_millis(date_ms, offset_seconds);
    let mut out = String::with_capacity(pattern.len() + 8);
    let mut chars = pattern.chars().peekable();
    let mut quoted = false;
    while let Some(ch) = chars.next() {
        if ch == '\'' {
            if chars.peek() == Some(&'\'') {
                chars.next();
                out.push('\'');
            } else {
                quoted = !quoted;
            }
            continue;
        }
        if quoted {
            out.push(ch);
            continue;
        }
        if !ch.is_ascii_alphabetic() {
            out.push(ch);
            continue;
        }
        let mut count = 1_usize;
        while chars.peek() == Some(&ch) {
            chars.next();
            count += 1;
        }
        if !format_token(ch, count, &dt, &mut out) {
            for _ in 0..count {
                out.push(ch);
            }
        }
    }
    out
}

/// Форматирует одну букву шаблона; `false` — буква не поддержана.
fn format_token(ch: char, count: usize, dt: &DateTime, out: &mut String) -> bool {
    match ch {
        'y' => {
            if count == 2 {
                push_padded(out, dt.year.rem_euclid(100), 2);
            } else {
                push_padded(out, dt.year, count);
            }
        }
        'M' => push_padded(out, dt.month, count),
        'd' => push_padded(out, dt.day, count),
        'H' => push_padded(out, dt.hour, count),
        'h' => {
            let hour = dt.hour % 12;
            push_padded(out, if hour == 0 { 12 } else { hour }, count);
        }
        'm' => push_padded(out, dt.minute, count),
        's' => push_padded(out, dt.second, count),
        'S' => push_padded(out, dt.millis, count),
        'a' => out.push_str(if dt.hour < 12 { "AM" } else { "PM" }),
        _ => return false,
    }
    true
}

/// Дописывает число с ведущими нулями до `width` разрядов.
fn push_padded(out: &mut String, value: i128, width: usize) {
    if width <= 1 {
        out.push_str(&value.to_string());
    } else {
        let _ = write!(out, "{value:0width$}");
    }
}

#[cfg(test)]
mod tests {
    use mc_testkit::TempDir;

    use super::*;

    fn prefs(prefix: &str) -> (TempDir, Preferences) {
        let dir = TempDir::new(prefix).expect("temp dir");
        let preferences = Preferences::new(dir.path().join("preferences.xml")).expect("prefs");
        (dir, preferences)
    }

    #[test]
    fn replace_date_separator__none_slash_custom_and_empty__replaces_slashes() {
        assert_eq!(replace_date_separator("MM/dd/yy", None), "MM/dd/yy");
        assert_eq!(replace_date_separator("MM/dd/yy", Some("/")), "MM/dd/yy");
        assert_eq!(replace_date_separator("MM/dd/yyyy", Some(".")), "MM.dd.yyyy");
        assert_eq!(replace_date_separator("a/b/c", Some("-")), "a-b-c");
        assert_eq!(replace_date_separator("abc", Some(".")), "abc");
        assert_eq!(replace_date_separator("a/b", Some("")), "ab");
        assert_eq!(replace_date_separator("a//b/", Some(":")), "a::b:");
    }

    #[test]
    fn date_format_string__missing_defaults__writes_defaults_and_combines() {
        let (_dir, preferences) = prefs("text-date-defaults");
        assert_eq!(date_format_string(&preferences), "MM/dd/yy hh:mm a");
        assert_eq!(
            preferences.get_string(MuPreference::DateFormat).as_deref(),
            Some(defaults::DATE_FORMAT)
        );
        assert_eq!(
            preferences.get_string(MuPreference::DateSeparator).as_deref(),
            Some(defaults::DATE_SEPARATOR)
        );
        assert_eq!(
            preferences.get_string(MuPreference::TimeFormat).as_deref(),
            Some(defaults::TIME_FORMAT)
        );
    }

    #[test]
    fn date_format_string__custom_values__applies_separator_only_to_date() {
        let (_dir, preferences) = prefs("text-date-custom");
        preferences.set_string(MuPreference::DateFormat, "dd/MM/yyyy");
        preferences.set_string(MuPreference::DateSeparator, ".");
        preferences.set_string(MuPreference::TimeFormat, "HH:mm:ss");
        assert_eq!(date_format_string(&preferences), "dd.MM.yyyy HH:mm:ss");
    }

    #[test]
    fn custom_date_format__update_and_configuration_changed__refresh_pattern() {
        let (_dir, preferences) = prefs("text-date-update");
        let mut format = CustomDateFormat::from_preferences(&preferences);
        assert_eq!(format.pattern(), "MM/dd/yy hh:mm a");
        assert!(!format.configuration_changed("other.variable", &preferences));
        assert_eq!(format.pattern(), "MM/dd/yy hh:mm a");
        preferences.set_string(MuPreference::TimeFormat, "HH:mm");
        assert!(format.configuration_changed(MuPreference::TimeFormat.label(), &preferences));
        assert_eq!(format.pattern(), "MM/dd/yy HH:mm");
        preferences.set_string(MuPreference::DateFormat, "yyyy/MM/dd");
        assert!(format.configuration_changed(MuPreference::DateFormat.label(), &preferences));
        assert_eq!(format.pattern(), "yyyy/MM/dd HH:mm");
        preferences.set_string(MuPreference::DateSeparator, "-");
        assert!(format.configuration_changed(MuPreference::DateSeparator.label(), &preferences));
        assert_eq!(format.pattern(), "yyyy-MM-dd HH:mm");
        format.update_from_preferences(&preferences);
        assert_eq!(format.pattern(), "yyyy-MM-dd HH:mm");
    }

    #[test]
    fn format_date_pattern__java_probe_cases__match_simple_date_format() {
        let cases = [
            (0, "MM/dd/yy hh:mm a", "01/01/70 12:00 AM"),
            (951_782_400_000, "MM/dd/yy hh:mm a", "02/29/00 12:00 AM"),
            (1_700_000_000_000, "MM/dd/yy hh:mm a", "11/14/23 10:13 PM"),
            (1_709_164_800_123, "MM/dd/yy hh:mm a", "02/29/24 12:00 AM"),
            (-1, "MM/dd/yy hh:mm a", "12/31/69 11:59 PM"),
            (0, "yyyy/MM/dd HH:mm:ss", "1970/01/01 00:00:00"),
            (1_700_000_000_000, "yyyy/MM/dd HH:mm:ss", "2023/11/14 22:13:20"),
            (1_709_164_800_123, "dd.MM.yyyy HH:mm:ss", "29.02.2024 00:00:00"),
            (-1, "yyyy/MM/dd HH:mm:ss", "1969/12/31 23:59:59"),
            (0, "'Date:' yyyy-MM-dd 'at' HH:mm:ss", "Date: 1970-01-01 at 00:00:00"),
            (1_709_164_800_123, "SSS", "123"),
            (1_709_164_800_005, "S", "5"),
            (1_709_164_800_005, "SS", "05"),
            (-1, "S", "999"),
            (0, "yyyy-MM-dd'T'HH:mm:ss.SSS''", "1970-01-01T00:00:00.000'"),
            (0, "y M d H h m s a", "1970 1 1 0 12 0 0 AM"),
        ];
        for (date_ms, pattern, expected) in cases {
            assert_eq!(format_date_pattern(pattern, date_ms, 0), expected, "{pattern}");
        }
    }

    #[test]
    fn format_date_pattern__offset_and_quotes__shift_calendar_fields() {
        assert_eq!(format_date_pattern("HH:mm dd/MM/yy", 0, 3600), "01:00 01/01/70");
        assert_eq!(format_date_pattern("HH:mm dd/MM/yy", 0, -18_000), "19:00 31/12/69");
        assert_eq!(
            format_date_pattern("yyyy.MM.dd HH:mm:ss", 1_709_164_800_123, 7200),
            "2024.02.29 02:00:00"
        );
        assert_eq!(format_date_pattern("'lit' '' HH", 3600 * 1000, 0), "lit ' 01");
        assert_eq!(format_date_pattern("'unclosed MMM", 0, 0), "unclosed MMM");
        assert_eq!(format_date_pattern("yyy MMM dd", 0, 0), "1970 001 01");
    }

    #[test]
    fn custom_date_format__from_pattern_and_local_format__formats_date() {
        let format = CustomDateFormat::from_pattern("yyyy-MM-dd HH:mm");
        assert_eq!(format.pattern(), "yyyy-MM-dd HH:mm");
        assert_eq!(format.format_with_offset(0, 0), "1970-01-01 00:00");
        let local = format.format(0);
        assert_eq!(local.len(), "1970-01-01 00:00".len());
        assert!(local.contains('-'));
        let (_dir, preferences) = prefs("text-date-from-prefs");
        let from_prefs = CustomDateFormat::from_preferences(&preferences);
        assert_eq!(from_prefs.format_with_offset(0, 0), "01/01/70 12:00 AM");
    }

    #[test]
    fn date_time_from_millis__leap_day_and_pre_epoch__splits_fields() {
        let dt = date_time_from_millis(951_782_400_000, 0);
        assert_eq!((dt.year, dt.month, dt.day), (2000, 2, 29));
        let pre = date_time_from_millis(-1, 0);
        assert_eq!((pre.year, pre.month, pre.day), (1969, 12, 31));
        assert_eq!((pre.hour, pre.minute, pre.second, pre.millis), (23, 59, 59, 999));
        let civil = civil_from_days(-1);
        assert_eq!(civil, (1969, 12, 31));
    }

    #[test]
    fn push_padded__wide_and_narrow__pads_leading_zeroes() {
        let mut out = String::new();
        push_padded(&mut out, 5, 1);
        push_padded(&mut out, 5, 3);
        push_padded(&mut out, 2024, 2);
        assert_eq!(out, "50052024");
        for unsupported in ['q', 'Z'] {
            let mut text = String::new();
            let formatted = format_token(unsupported, 1, &date_time_from_millis(0, 0), &mut text);
            assert!(!formatted);
            assert_eq!(text, "");
        }
    }
}
