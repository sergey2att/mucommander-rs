//! Property-based проверки `mc-process`: разбор строки команды как
//! `StringTokenizer` Java.
#![forbid(unsafe_code)]
// R3: имена тестов вида `метод__условие__ожидание` (не snake_case).
#![allow(non_snake_case)]

use mc_process::split_command;
use proptest::prelude::*;

const DELIMITERS: [char; 5] = [' ', '\t', '\n', '\r', '\u{000C}'];

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    #[test]
    fn split_command__arbitrary_command__tokens_have_no_delimiters_and_roundtrip(
        command in any::<String>()
    ) {
        let tokens = split_command(&command);
        for token in &tokens {
            prop_assert!(!token.is_empty());
            prop_assert!(!token.chars().any(|ch| DELIMITERS.contains(&ch)));
        }
        let joined = tokens.join(" ");
        prop_assert_eq!(split_command(&joined), tokens);
    }

    #[test]
    fn split_command__surrounding_delimiters__ignored(command in any::<String>()) {
        let padded = format!(" \t{command}\n\r\u{000C} ");
        prop_assert_eq!(split_command(&padded), split_command(&command));
    }
}
