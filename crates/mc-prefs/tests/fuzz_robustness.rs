//! Property-проверки разбора значений настроек (`proptest`): произвольные
//! строки не паникуют, а метки и режимы оформления разбираются по контракту.
#![forbid(unsafe_code)]
#![allow(non_snake_case)]
// R4: тестовый крейт — expect() допустим.
#![allow(clippy::expect_used)]

use mc_prefs::{AppearanceMode, MuPreference};
use proptest::prelude::*;

proptest! {
    #[test]
    fn appearance_mode__from_config_value__fallback_contract(input in ".*") {
        let mode = AppearanceMode::from_config_value(&input);
        let trimmed = input.trim_matches(|ch: char| ch <= ' ');
        let expected = if trimmed.eq_ignore_ascii_case("dark") {
            AppearanceMode::Dark
        } else if trimmed.eq_ignore_ascii_case("system") {
            AppearanceMode::System
        } else {
            AppearanceMode::Light
        };
        prop_assert_eq!(mode, expected);
    }

    #[test]
    fn preference__from_label__unknown_strings_are_none_or_roundtrip(label in ".*") {
        match MuPreference::from_label(&label) {
            Some(preference) => prop_assert_eq!(preference.label(), label.as_str()),
            None => prop_assert!(MuPreference::ALL.iter().all(|pref| pref.label() != label)),
        }
    }

    #[test]
    fn preference__all_labels__roundtrip(index in 0usize..MuPreference::ALL.len()) {
        let preference = MuPreference::ALL[index];
        prop_assert_eq!(MuPreference::from_label(preference.label()), Some(preference));
    }
}
