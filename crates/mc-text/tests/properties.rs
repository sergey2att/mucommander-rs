//! Property-based проверки `mc-text` (R3): устойчивость форматирования на
//! произвольных входах.
#![forbid(unsafe_code)]
#![allow(non_snake_case)]
#![allow(clippy::expect_used)]

use mc_text::{format_date_pattern, format_duration, format_size, infinite_symbol};
use mc_translator::{Locale, Translator};
use proptest::prelude::*;

fn english() -> Translator {
    Translator::bundled(&Locale::english()).expect("translator")
}

proptest! {
    #[test]
    fn format_duration__arbitrary_ms__never_panics_and_returns_text(ms in any::<i64>()) {
        let translator = english();
        let output = format_duration(ms, &translator);
        prop_assert!(!output.is_empty());
        if ms / 1000 > i64::from(i32::MAX) {
            prop_assert_eq!(output, infinite_symbol(&translator));
        }
    }

    #[test]
    fn format_size__arbitrary_size_and_mask__never_panics(size in any::<i64>(), format in any::<u32>()) {
        let translator = english();
        let output = format_size(size, format, &translator);
        if size < 0 {
            prop_assert_eq!(output, "?");
        }
    }

    #[test]
    fn format_date_pattern__arbitrary_pattern_and_time__never_panics(
        pattern in "[yMdHhmsSa' /.:_-]{0,40}",
        date_ms in any::<i64>(),
        offset in -50_400_i32..=50_400_i32,
    ) {
        let output = format_date_pattern(&pattern, date_ms, offset);
        prop_assert!(output.len() <= 4096);
    }
}
