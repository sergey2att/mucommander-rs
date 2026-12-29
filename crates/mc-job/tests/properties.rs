//! Property-based проверки `mc-job` (R3): тривиальные инварианты коллизий.
#![forbid(unsafe_code)]
#![allow(non_snake_case)]

use std::sync::Arc;

use mc_job::{FileCollision, check_for_collision};
use mc_vfs::{DummyFile, FileHandle, FileUrl, SchemeRegistry};
use proptest::prelude::*;

proptest! {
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
