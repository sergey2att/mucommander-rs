//! Property-based проверки `mc-job` (R3): устойчивость форматирования и
//! тривиальные инварианты коллизий.
#![forbid(unsafe_code)]
#![allow(non_snake_case)]

use std::sync::Arc;

use mc_job::{FileCollision, check_for_collision, format_duration, infinite_symbol};
use mc_translator::{Locale, Translator};
use mc_vfs::{DummyFile, FileHandle, FileUrl, SchemeRegistry};
use proptest::prelude::*;

proptest! {
    #[test]
    fn format_duration__arbitrary_ms__never_panics_and_returns_text(ms in any::<i64>()) {
        let translator = Translator::bundled(&Locale::english()).expect("translator");
        let output = format_duration(ms, &translator);
        prop_assert!(!output.is_empty());
        if ms / 1000 > i64::from(i32::MAX) {
            prop_assert_eq!(output, infinite_symbol(&translator));
        }
    }

    #[test]
    fn check_for_collision__same_handle__always_same_source(name in "[a-zA-Z0-9._-]{1,16}") {
        let registry = SchemeRegistry::with_builtin_handlers("");
        let url = FileUrl::parse(&format!("file:///{name}"), &registry).expect("url");
        let handle = FileHandle::new(Arc::new(DummyFile::new(url)));
        prop_assert_eq!(
            check_for_collision(Some(&handle), &handle),
            FileCollision::SameSourceAndDestination
        );
    }
}
