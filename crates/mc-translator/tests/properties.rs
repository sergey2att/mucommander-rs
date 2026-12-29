//! Property-based проверки парсеров `mc-translator` (R3).
#![allow(non_snake_case)]

use mc_translator::{Dictionary, Locale, format_message};

use proptest::prelude::*;

proptest! {
    #[test]
    fn format_message__arbitrary_pattern_and_params__never_panics(
        pattern in any::<String>(),
        params in prop::collection::vec(any::<String>(), 0..4),
    ) {
        let param_refs: Vec<&str> = params.iter().map(String::as_str).collect();
        let _ = format_message(&pattern, &param_refs);
    }

    #[test]
    fn dictionary__arbitrary_properties_text__never_panics(text in any::<String>()) {
        if let Ok(dictionary) = Dictionary::parse(&text) {
            let resolved = dictionary.resolve_variables();
            for key in resolved.keys() {
                let _ = resolved.get(key);
            }
        }
    }

    #[test]
    fn locale__arbitrary_tag__roundtrips_language_prefix(tag in "[a-zA-Z0-9_-]{0,24}") {
        let locale = Locale::for_language_tag(&tag);
        prop_assert!(locale.tag().is_ascii());
        if !locale.is_empty() {
            prop_assert!(locale.tag().starts_with(locale.language()));
        }
    }
}
