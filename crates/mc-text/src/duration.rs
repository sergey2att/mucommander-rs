//! Форматирование длительности (`core/text/DurationFormat`).

use mc_translator::Translator;

const SECONDS_KEY: &str = "duration.seconds";
const MINUTES_KEY: &str = "duration.minutes";
const HOURS_KEY: &str = "duration.hours";
const DAYS_KEY: &str = "duration.days";
const MONTHS_KEY: &str = "duration.months";
const YEARS_KEY: &str = "duration.years";

const SECONDS_IN_MINUTE: i32 = 60;
const SECONDS_IN_HOUR: i32 = 3600;
const SECONDS_IN_DAY: i32 = 86_400;
const SECONDS_IN_MONTH: i32 = 2_592_000;
const SECONDS_IN_YEAR: i32 = 31_104_000;

/// Символ бесконечного времени (`DurationFormat.getInfiniteSymbol`).
#[must_use]
pub fn infinite_symbol(translator: &Translator) -> String {
    translator.get("duration.infinite")
}

/// Форматирует длительность в миллисекундах как `DurationFormat.format`.
///
/// Отрицательное время/потерянная точность обрабатываются так же, как в Java:
/// деление на 1000 усекается к нулю в проверке переполнения, а округление до
/// секунд повторяет `Math.round(float)` (`floor(x + 0.5)`).
#[must_use]
#[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
pub fn format_duration(duration_ms: i64, translator: &Translator) -> String {
    if duration_ms / 1000 > i64::from(i32::MAX) {
        return infinite_symbol(translator);
    }

    let mut remainder_sec = ((duration_ms as f32) / 1000.0 + 0.5).floor() as i32;
    let keys = [YEARS_KEY, MONTHS_KEY, DAYS_KEY, HOURS_KEY, MINUTES_KEY];
    let seconds =
        [SECONDS_IN_YEAR, SECONDS_IN_MONTH, SECONDS_IN_DAY, SECONDS_IN_HOUR, SECONDS_IN_MINUTE];
    let mut text = String::new();

    for (key, unit_seconds) in keys.into_iter().zip(seconds) {
        let count = remainder_sec / unit_seconds;
        if count > 0 {
            if !text.is_empty() {
                text.push(' ');
            }
            let count = count.to_string();
            text.push_str(&translator.get_with_params(key, &[&count]));
            remainder_sec %= unit_seconds;
        }
    }

    // Секунды не добавляются, если остаток равен нулю и уже есть старшая часть.
    if remainder_sec > 0 || text.is_empty() {
        if remainder_sec == 0 {
            text = format!("<{}", translator.get_with_params(SECONDS_KEY, &["1"]));
        } else {
            if !text.is_empty() {
                text.push(' ');
            }
            let count = remainder_sec.to_string();
            text.push_str(&translator.get_with_params(SECONDS_KEY, &[&count]));
        }
    }

    text
}

#[cfg(test)]
mod tests {
    use mc_translator::Locale;

    use super::*;

    fn english() -> Translator {
        Translator::bundled(&Locale::english()).expect("translator")
    }

    #[test]
    fn format_duration__units__combines_in_java_order() {
        let translator = english();
        assert_eq!(format_duration(0, &translator), "<1s");
        assert_eq!(format_duration(1_000, &translator), "1s");
        assert_eq!(format_duration(61_000, &translator), "1m 1s");
        assert_eq!(format_duration(3_661_000, &translator), "1h 1m 1s");
        assert_eq!(format_duration(90_061_000, &translator), "1d 1h 1m 1s");
        let month_and_day = (i64::from(SECONDS_IN_MONTH) + 90_061) * 1000;
        assert_eq!(format_duration(month_and_day, &translator), "1mo 1d 1h 1m 1s");
        let year_month_day = (i64::from(SECONDS_IN_YEAR + SECONDS_IN_MONTH) + 90_061) * 1000;
        // Java Math.round((float)durationMs / 1000) теряет точность f32 на
        // больших значениях — 1s пропадает и в Java-оригинале.
        assert_eq!(format_duration(year_month_day, &translator), "1y 1mo 1d 1h 1m");
    }

    #[test]
    fn format_duration__rounding_and_overflow__match_java() {
        let translator = english();
        assert_eq!(format_duration(500, &translator), "1s");
        assert_eq!(format_duration(499, &translator), "<1s");
        assert_eq!(format_duration(1_500, &translator), "2s");
        assert_eq!(format_duration(-1_500, &translator), "-1s");
        assert_eq!(format_duration(i64::from(i32::MAX) * 1001 * 1000, &translator), "∞");
        assert_eq!(infinite_symbol(&translator), "∞");
    }

    #[test]
    fn format_duration__russian_translator__uses_localized_units() {
        let translator = Translator::bundled(&Locale::for_language_tag("ru")).expect("translator");
        assert_eq!(format_duration(0, &translator), "<1с");
        assert_eq!(format_duration(61_000, &translator), "1м 1с");
        assert_eq!(format_duration(i64::from(i32::MAX) * 1001 * 1000, &translator), "∞");
    }
}
