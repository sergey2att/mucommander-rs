//! Форматирование размера (`core/text/SizeFormat`).
//!
//! Битовые маски (`DIGITS_*`, `UNIT_*`, `INCLUDE_SPACE`, `ROUND_TO_KB`)
//! повторяют константы Java-оригинала. Разделители чисел вынесены в
//! [`NumberSymbols`], потому что `DecimalFormat` Java берёт их из системной
//! локали; по умолчанию используются английские (`.` и `,`).

use mc_translator::Translator;

/// Короткие цифры, например `15`.
pub const DIGITS_SHORT: u32 = 1;
/// Средние цифры, например `15,2`.
pub const DIGITS_MEDIUM: u32 = 2;
/// Полные цифры, например `15,204,405`.
pub const DIGITS_FULL: u32 = 4;

/// Без единицы измерения.
pub const UNIT_NONE: u32 = 0;
/// Короткая единица, например `b`.
pub const UNIT_SHORT: u32 = 8;
/// Длинная единица, например `bytes`.
pub const UNIT_LONG: u32 = 16;

/// Байт.
pub const BYTE_UNIT: u32 = 0;
/// Килобайт.
pub const KILOBYTE_UNIT: u32 = 1;
/// Мегабайт.
pub const MEGABYTE_UNIT: u32 = 2;
/// Гигабайт.
pub const GIGABYTE_UNIT: u32 = 3;
/// Терабайт.
pub const TERABYTE_UNIT: u32 = 4;

/// Добавить `/s` к единице измерения.
pub const UNIT_SPEED: u32 = 32;
/// Добавить пробел между числом и единицей измерения.
pub const INCLUDE_SPACE: u32 = 64;
/// Округлить размеры меньше 1 КБ до 1 КБ (кроме нуля).
pub const ROUND_TO_KB: u32 = 128;

const KB_1: i64 = 1024;
const KB_10: i64 = 10_240;
const MB_1: i64 = 1_048_576;
const MB_10: i64 = 10_485_760;
const GB_1: i64 = 1_073_741_824;
const GB_10: i64 = 10_737_418_240;
const TB_1: i64 = 1_099_511_627_776;
const TB_10: i64 = 10_995_116_277_760;

const BYTE_KEY: &str = "unit.byte";
const BYTES_KEY: &str = "unit.bytes";
const BYTES_SHORT_KEY: &str = "unit.bytes_short";
const KB_KEY: &str = "unit.kb";
const MB_KEY: &str = "unit.mb";
const GB_KEY: &str = "unit.gb";
const TB_KEY: &str = "unit.tb";
const SPEED_KEY: &str = "unit.speed";

/// Разделители чисел для [`format_size_with_symbols`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NumberSymbols {
    /// Разделитель целой и дробной части.
    pub decimal_separator: char,
    /// Разделитель групп разрядов.
    pub grouping_separator: char,
}

impl NumberSymbols {
    /// Английские разделители (`1,048,576.5`), как у JVM с локалью `en_US`.
    pub const ENGLISH: Self = Self { decimal_separator: '.', grouping_separator: ',' };
}

impl Default for NumberSymbols {
    fn default() -> Self {
        Self::ENGLISH
    }
}

/// Форматирует размер `size` по битовой маске `format` (английские разделители).
#[must_use]
pub fn format_size(size: i64, format: u32, translator: &Translator) -> String {
    format_size_with_symbols(size, format, translator, NumberSymbols::ENGLISH)
}

/// Форматирует размер `size` по битовой маске `format` с заданными разделителями.
///
/// Отрицательный размер возвращает `"?"` до учёта остальных флагов, как в
/// Java. Арифметика дробной части повторяет `float` для КБ/МБ и `double` для
/// ГБ/ТБ.
#[must_use]
#[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
pub fn format_size_with_symbols(
    size: i64,
    format: u32,
    translator: &Translator,
    symbols: NumberSymbols,
) -> String {
    if size < 0 {
        return "?".to_owned();
    }

    let unit_long = format & UNIT_LONG != 0;
    let unit_short = format & UNIT_SHORT != 0;
    let no_unit = !(unit_long || unit_short);
    let digits_short = format & DIGITS_SHORT != 0;
    let round_to_kb = format & ROUND_TO_KB != 0;

    let bytes_unit = || {
        if unit_long {
            if size <= 1 { translator.get(BYTE_KEY) } else { translator.get(BYTES_KEY) }
        } else if unit_short {
            translator.get(BYTES_SHORT_KEY)
        } else {
            String::new()
        }
    };

    let (digits, mut unit) = if size < KB_1 {
        if round_to_kb {
            let digits = if size == 0 { "0" } else { "1" }.to_owned();
            let unit = if no_unit { String::new() } else { translator.get(KB_KEY) };
            (digits, unit)
        } else {
            (size.to_string(), bytes_unit())
        }
    } else if format & DIGITS_FULL != 0 {
        (
            group_digits(size, symbols.grouping_separator),
            if unit_long {
                translator.get(BYTES_KEY)
            } else if unit_short {
                translator.get(BYTES_SHORT_KEY)
            } else {
                String::new()
            },
        )
    } else if size < KB_10 && !digits_short {
        let n_kb = size as i32 / KB_1 as i32;
        let fraction = ((size - i64::from(n_kb) * KB_1) as f32 / KB_1 as f32 * 10.0) as i32;
        (
            format!("{n_kb}{}{fraction}", symbols.decimal_separator),
            if no_unit { String::new() } else { translator.get(KB_KEY) },
        )
    } else if size < MB_1 {
        ((size / KB_1).to_string(), if no_unit { String::new() } else { translator.get(KB_KEY) })
    } else if size < MB_10 && !digits_short {
        let n_mb = size as i32 / MB_1 as i32;
        let fraction = ((size - i64::from(n_mb) * MB_1) as f32 / MB_1 as f32 * 10.0) as i32;
        (
            format!("{n_mb}{}{fraction}", symbols.decimal_separator),
            if no_unit { String::new() } else { translator.get(MB_KEY) },
        )
    } else if size < GB_1 {
        ((size / MB_1).to_string(), if no_unit { String::new() } else { translator.get(MB_KEY) })
    } else if size < GB_10 && !digits_short {
        let n_gb = size / GB_1;
        let fraction = ((size - n_gb * GB_1) as f64 / GB_1 as f64 * 10.0) as i64;
        (
            format!("{n_gb}{}{fraction}", symbols.decimal_separator),
            if no_unit { String::new() } else { translator.get(GB_KEY) },
        )
    } else if size < TB_1 {
        ((size / GB_1).to_string(), if no_unit { String::new() } else { translator.get(GB_KEY) })
    } else if size < TB_10 && !digits_short {
        let n_tb = size / TB_1;
        let fraction = ((size - n_tb * TB_1) as f64 / TB_1 as f64 * 10.0) as i64;
        (
            format!("{n_tb}{}{fraction}", symbols.decimal_separator),
            if no_unit { String::new() } else { translator.get(TB_KEY) },
        )
    } else {
        ((size / TB_1).to_string(), if no_unit { String::new() } else { translator.get(TB_KEY) })
    };

    if format & UNIT_SPEED != 0 {
        unit = translator.get_with_params(SPEED_KEY, &[&unit]);
    }

    let space = if format & INCLUDE_SPACE != 0 { " " } else { "" };
    format!("{digits}{space}{unit}")
}

/// Вставляет разделитель групп разрядов в неотрицательное число.
fn group_digits(size: i64, separator: char) -> String {
    let digits = size.to_string();
    let mut grouped = String::with_capacity(digits.len() + digits.len() / 3);
    for (index, ch) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index) % 3 == 0 {
            grouped.push(separator);
        }
        grouped.push(ch);
    }
    grouped
}

/// Локализованная единица измерения для `unit` (`SizeFormat.getUnitString`).
///
/// Неизвестный номер единицы возвращает пустую строку, даже если запрошен
/// `speed_unit`: в Java `switch` выходит до обёртки `/s`.
#[must_use]
pub fn get_unit_string(unit: u32, speed_unit: bool, translator: &Translator) -> String {
    let unit_string = match unit {
        BYTE_UNIT => translator.get(BYTES_SHORT_KEY),
        KILOBYTE_UNIT => translator.get(KB_KEY),
        MEGABYTE_UNIT => translator.get(MB_KEY),
        GIGABYTE_UNIT => translator.get(GB_KEY),
        TERABYTE_UNIT => translator.get(TB_KEY),
        _ => return String::new(),
    };
    if speed_unit { translator.get_with_params(SPEED_KEY, &[&unit_string]) } else { unit_string }
}

/// Размер единицы `unit` в байтах (`SizeFormat.getUnitBytes`); неизвестная — `0`.
#[must_use]
pub const fn get_unit_bytes(unit: u32) -> i64 {
    match unit {
        BYTE_UNIT => 1,
        KILOBYTE_UNIT => KB_1,
        MEGABYTE_UNIT => MB_1,
        GIGABYTE_UNIT => GB_1,
        TERABYTE_UNIT => TB_1,
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use mc_translator::Locale;

    use super::*;

    fn english() -> Translator {
        Translator::bundled(&Locale::english()).expect("translator")
    }

    #[test]
    fn format_size__negative__question_mark_before_flags() {
        let translator = english();
        for format in [0, DIGITS_FULL | UNIT_LONG | UNIT_SPEED | INCLUDE_SPACE, ROUND_TO_KB] {
            assert_eq!(format_size(-1, format, &translator), "?");
        }
    }

    #[test]
    fn format_size__under_one_kb__handles_units_and_rounding() {
        let translator = english();
        let none = DIGITS_SHORT | UNIT_NONE;
        assert_eq!(format_size(0, none, &translator), "0");
        assert_eq!(format_size(1, none, &translator), "1");
        assert_eq!(format_size(1023, none, &translator), "1023");
        assert_eq!(format_size(0, DIGITS_SHORT | UNIT_LONG, &translator), "0byte");
        assert_eq!(format_size(1, DIGITS_SHORT | UNIT_LONG, &translator), "1byte");
        assert_eq!(format_size(2, DIGITS_SHORT | UNIT_LONG, &translator), "2bytes");
        assert_eq!(
            format_size(2, DIGITS_SHORT | UNIT_LONG | INCLUDE_SPACE, &translator),
            "2 bytes"
        );
        assert_eq!(format_size(2, DIGITS_SHORT | UNIT_SHORT, &translator), "2B");
        assert_eq!(format_size(2, DIGITS_SHORT | UNIT_SHORT | INCLUDE_SPACE, &translator), "2 B");
        assert_eq!(format_size(2, DIGITS_SHORT | UNIT_NONE | INCLUDE_SPACE, &translator), "2 ");
        assert_eq!(format_size(1023, DIGITS_FULL, &translator), "1023");
        assert_eq!(format_size(1023, DIGITS_FULL | UNIT_LONG, &translator), "1023bytes");

        for digits in [DIGITS_SHORT, DIGITS_MEDIUM, DIGITS_FULL] {
            let format = digits | ROUND_TO_KB;
            assert_eq!(format_size(0, format | UNIT_NONE, &translator), "0");
            assert_eq!(format_size(1, format | UNIT_NONE, &translator), "1");
            assert_eq!(format_size(1023, format | UNIT_NONE, &translator), "1");
            assert_eq!(format_size(1, format | UNIT_SHORT, &translator), "1KB");
            assert_eq!(format_size(1, format | UNIT_LONG | INCLUDE_SPACE, &translator), "1 KB");
        }
    }

    #[test]
    fn format_size__medium_units__matches_java_boundaries() {
        let translator = english();
        let medium = DIGITS_MEDIUM;
        assert_eq!(format_size(1024, medium | UNIT_NONE, &translator), "1.0");
        assert_eq!(format_size(1536, medium | UNIT_SHORT, &translator), "1.5KB");
        assert_eq!(format_size(1536, medium | UNIT_SHORT | INCLUDE_SPACE, &translator), "1.5 KB");
        assert_eq!(format_size(1024 * 10 - 1, medium, &translator), "9.9");
        assert_eq!(format_size(1024 * 10, medium, &translator), "10");
        assert_eq!(format_size(1024 * 436, medium | UNIT_SHORT, &translator), "436KB");
        assert_eq!(format_size(MB_1, medium, &translator), "1.0");
        assert_eq!(
            format_size(4_509_715, medium | UNIT_LONG | INCLUDE_SPACE, &translator),
            "4.3 MB"
        );
        assert_eq!(format_size(MB_10, medium, &translator), "10");
        assert_eq!(format_size(GB_1, medium, &translator), "1.0");
        assert_eq!(format_size(GB_1 + GB_1 / 5, medium | UNIT_SHORT, &translator), "1.1GB");
        assert_eq!(format_size(GB_10, medium, &translator), "10");
        assert_eq!(format_size(TB_1, medium, &translator), "1.0");
        assert_eq!(format_size(TB_1 * 5, medium | UNIT_SHORT, &translator), "5.0TB");
        assert_eq!(format_size(TB_10, medium, &translator), "10");
        assert_eq!(
            format_size(i64::MAX, medium | UNIT_SHORT | UNIT_SPEED, &translator),
            "8388607TB/s"
        );
    }

    #[test]
    fn format_size__short_and_full_digits__skip_fractions_and_group_thousands() {
        let translator = english();
        assert_eq!(format_size(9 * 1024 + 512, DIGITS_SHORT | UNIT_SHORT, &translator), "9KB");
        assert_eq!(format_size(9 * MB_1, DIGITS_SHORT | UNIT_SHORT, &translator), "9MB");
        assert_eq!(format_size(GB_1 + GB_1 / 2, DIGITS_SHORT | UNIT_SHORT, &translator), "1GB");
        assert_eq!(format_size(1024, DIGITS_FULL | UNIT_SHORT, &translator), "1,024B");
        assert_eq!(
            format_size(1024 * 1024, DIGITS_FULL | UNIT_LONG | INCLUDE_SPACE, &translator),
            "1,048,576 bytes"
        );
        assert_eq!(
            format_size(i64::MAX, DIGITS_FULL | UNIT_NONE, &translator),
            "9,223,372,036,854,775,807"
        );
        let russian_symbols = NumberSymbols { decimal_separator: ',', grouping_separator: ' ' };
        assert_eq!(
            format_size_with_symbols(1024 * 1024, DIGITS_FULL, &translator, russian_symbols),
            "1 048 576"
        );
        assert_eq!(
            format_size_with_symbols(1536, DIGITS_MEDIUM, &translator, russian_symbols),
            "1,5"
        );
        assert_eq!(NumberSymbols::default(), NumberSymbols::ENGLISH);
    }

    #[test]
    fn format_size__speed_and_space__wrap_any_unit() {
        let translator = english();
        assert_eq!(format_size(1536, DIGITS_MEDIUM | UNIT_SPEED, &translator), "1.5/s");
        assert_eq!(
            format_size(1536, DIGITS_MEDIUM | UNIT_SHORT | UNIT_SPEED | INCLUDE_SPACE, &translator),
            "1.5 KB/s"
        );
        assert_eq!(
            format_size(3, DIGITS_SHORT | UNIT_LONG | UNIT_SPEED | INCLUDE_SPACE, &translator),
            "3 bytes/s"
        );
        assert_eq!(format_size(512, ROUND_TO_KB | UNIT_SHORT | UNIT_SPEED, &translator), "1KB/s");
    }

    #[test]
    fn format_size__russian_translator__localizes_units_and_speed() {
        let translator = Translator::bundled(&Locale::for_language_tag("ru")).expect("translator");
        assert_eq!(
            format_size(2, DIGITS_SHORT | UNIT_LONG | INCLUDE_SPACE, &translator),
            "2 байтов"
        );
        assert_eq!(
            format_size(1536, DIGITS_MEDIUM | UNIT_SHORT | UNIT_SPEED | INCLUDE_SPACE, &translator),
            "1.5 Кб/сек"
        );
        let russian_symbols = NumberSymbols { decimal_separator: ',', grouping_separator: ' ' };
        assert_eq!(
            format_size_with_symbols(
                1536,
                DIGITS_MEDIUM | UNIT_SHORT | UNIT_SPEED | INCLUDE_SPACE,
                &translator,
                russian_symbols,
            ),
            "1,5 Кб/сек"
        );
    }

    #[test]
    fn get_unit_string__all_units_unknown_and_speed__match_java() {
        let translator = english();
        assert_eq!(get_unit_string(BYTE_UNIT, false, &translator), "B");
        assert_eq!(get_unit_string(KILOBYTE_UNIT, false, &translator), "KB");
        assert_eq!(get_unit_string(MEGABYTE_UNIT, false, &translator), "MB");
        assert_eq!(get_unit_string(GIGABYTE_UNIT, false, &translator), "GB");
        assert_eq!(get_unit_string(TERABYTE_UNIT, false, &translator), "TB");
        assert_eq!(get_unit_string(5, false, &translator), "");
        assert_eq!(get_unit_string(KILOBYTE_UNIT, true, &translator), "KB/s");
        assert_eq!(get_unit_string(5, true, &translator), "");
    }

    #[test]
    fn get_unit_bytes__all_units_unknown__returns_factor_or_zero() {
        assert_eq!(get_unit_bytes(BYTE_UNIT), 1);
        assert_eq!(get_unit_bytes(KILOBYTE_UNIT), KB_1);
        assert_eq!(get_unit_bytes(MEGABYTE_UNIT), MB_1);
        assert_eq!(get_unit_bytes(GIGABYTE_UNIT), GB_1);
        assert_eq!(get_unit_bytes(TERABYTE_UNIT), TB_1);
        assert_eq!(get_unit_bytes(99), 0);
    }

    #[test]
    fn group_digits__various_lengths__inserts_separator_every_three() {
        assert_eq!(group_digits(0, ','), "0");
        assert_eq!(group_digits(999, ','), "999");
        assert_eq!(group_digits(1000, ','), "1,000");
        assert_eq!(group_digits(1_234_567, ' '), "1 234 567");
    }
}
