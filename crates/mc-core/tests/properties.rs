//! Property-based проверки `mc-core`: устойчивость истории локаций и
//! `NullableFile` на произвольных входах.
#![forbid(unsafe_code)]
#![allow(non_snake_case)]

use std::sync::Arc;

use mc_core::{GlobalLocationHistory, LocalLocationHistory, MAX_CAPACITY, NullableFile};
use mc_vfs::{FileUrl, SchemeRegistry};
use mc_vfs_local::LocalProtocolProvider;
use proptest::prelude::*;

fn registry() -> Arc<SchemeRegistry> {
    let mut registry = SchemeRegistry::with_builtin_handlers("");
    LocalProtocolProvider::register(&mut registry);
    Arc::new(registry)
}

fn absolute_paths() -> impl Strategy<Value = String> {
    "/[a-z0-9_./-]{1,40}".prop_map(|path| path.replace("//", "/"))
}

proptest! {
    #[test]
    fn local_history__arbitrary_sequence__bounded_and_contains_last(
        paths in prop::collection::vec(absolute_paths(), 1..150)
    ) {
        let registry = registry();
        let mut history = LocalLocationHistory::new(Arc::clone(&registry));
        let mut last = None;
        for path in &paths {
            let url = FileUrl::parse(&format!("file://{path}"), &registry).expect("url");
            history.try_to_add_to_history(&url);
            last = Some(url);
        }
        let last = last.expect("at least one path");
        prop_assert!(history.history_contains(&last));
        prop_assert!(history.back_folders().len() <= 99);
        prop_assert!(!history.has_forward_folder());
        prop_assert!(history.forward_folders().is_empty());
    }

    #[test]
    fn global_history__arbitrary_sequence__bounded_unique_and_last_added(
        locations in prop::collection::vec("[a-z0-9]{1,8}", 1..140)
    ) {
        let registry = registry();
        let history = GlobalLocationHistory::new();
        let mut last = None;
        for name in &locations {
            let url = FileUrl::parse(&format!("file:///{name}/"), &registry).expect("url");
            history.location_changed(&mc_core::LocationEvent::new(url.clone()));
            last = Some(url);
            prop_assert!(history.history().len() <= MAX_CAPACITY);
        }
        let last = last.expect("at least one location");
        prop_assert!(history.contains(&last));
        let stored = history.history();
        prop_assert_eq!(stored.last(), Some(&last));
        let mut unique = stored.clone();
        unique.sort_by_key(ToString::to_string);
        unique.dedup_by_key(|url| url.to_string());
        prop_assert_eq!(unique.len(), stored.len());
    }

    #[test]
    fn nullable_file__arbitrary_path__getters_never_panic(path in absolute_paths()) {
        let registry = registry();
        let url = FileUrl::parse(&format!("file://{path}"), &registry).expect("url");
        let file = NullableFile::handle(url);
        prop_assert!(!file.exists());
        prop_assert!(!file.is_directory());
        prop_assert!(!file.is_browsable());
        prop_assert_eq!(file.size(), -1);
        prop_assert_eq!(file.date(), 0);
        prop_assert!(file.parent().is_none());
        prop_assert!(file.name().len() <= path.len());
    }

    #[test]
    fn global_history_restore__arbitrary_locations__matches_parse_and_dedup(
        locations in prop::collection::vec("[a-zA-Z0-9_./-]{0,20}", 0..40)
    ) {
        let registry = registry();
        let history = GlobalLocationHistory::new();
        let entries: Vec<Option<String>> = locations
            .iter()
            .enumerate()
            .map(|(index, value)| if index % 5 == 0 { None } else { Some(format!("file:///{value}")) })
            .collect();
        history.restore(&entries, &registry);
        let expected: Vec<FileUrl> = entries
            .iter()
            .flatten()
            .filter_map(|location| FileUrl::parse(location, &registry).ok())
            .fold(Vec::new(), |mut acc, url| {
                if !acc.contains(&url) {
                    acc.push(url);
                }
                acc
            });
        prop_assert_eq!(&history.history(), &expected);
        for url in &expected {
            prop_assert!(history.contains(url));
        }
    }
}

#[test]
fn nullable_file__java_fixture_url__browsable_false() {
    let registry = registry();
    let url = FileUrl::parse("file:///nonexistent/path/missing.txt", &registry).expect("url");
    let file = NullableFile::handle(url);
    assert!(!file.is_browsable());
    assert!(!file.exists());
}
