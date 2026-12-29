//! Property-based проверки `mc-os-macos`: парсер бинарного plist не падает
//! на произвольных байтах, экранирование `AppleScript` всегда даёт корректный
//! строковый литерал.
#![forbid(unsafe_code)]
#![allow(non_snake_case)]

use mc_os_macos::{escape_string, parse_binary_plist_string};
use proptest::prelude::*;

proptest! {
    #[test]
    fn parse_binary_plist_string__arbitrary_bytes__never_panics(
        bytes in proptest::collection::vec(any::<u8>(), 0..256)
    ) {
        let _ = parse_binary_plist_string(&bytes);
    }

    #[test]
    fn parse_binary_plist_string__bplist00_prefix__never_panics(
        rest in proptest::collection::vec(any::<u8>(), 0..256)
    ) {
        let mut bytes = b"bplist00".to_vec();
        bytes.extend_from_slice(&rest);
        let _ = parse_binary_plist_string(&bytes);
    }

    #[test]
    fn escape_string__arbitrary_text__leaves_no_unescaped_quote_or_backslash(text in ".*") {
        let escaped = escape_string(&text);
        let mut chars = escaped.chars();
        while let Some(ch) = chars.next() {
            if ch == '\\' {
                prop_assert!(matches!(chars.next(), Some('\\' | '"')));
            } else {
                prop_assert_ne!(ch, '"');
            }
        }
    }
}
