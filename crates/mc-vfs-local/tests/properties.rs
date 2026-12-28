//! Property-based проверки `LocalFile` (этап 4.5): пути из случайных сегментов
//! нормализуются одинаково при создании из локации и из `FileUrl`.
#![forbid(unsafe_code)]
#![allow(non_snake_case)]

use mc_vfs::file::File;
use mc_vfs::file_url::FileUrl;
use mc_vfs::scheme::SchemeRegistry;
use mc_vfs_local::LocalFile;
use proptest::prelude::*;

proptest! {
    #[test]
    fn local_file__arbitrary_segments__normalized_path_and_name_match(
        segments in prop::collection::vec("[a-zA-Z0-9_-]{1,8}", 0..5),
        double_slash in any::<bool>(),
    ) {
        let separator = if double_slash { "//" } else { "/" };
        let location = if segments.is_empty() {
            "/".to_owned()
        } else {
            format!("/{}", segments.join(separator))
        };
        let file = LocalFile::from_absolute_location(&location).expect("local file");
        let registry = SchemeRegistry::with_builtin_handlers("");
        let url = FileUrl::parse(&location, &registry).expect("file url");
        let via_url = LocalFile::from_url(url).expect("local file via url");

        prop_assert_eq!(file.absolute_path(), via_url.absolute_path());
        prop_assert_eq!(file.name(), via_url.name());
        prop_assert!(file.absolute_path().starts_with('/'));
        prop_assert!(!file.absolute_path().contains("//"));
        if segments.is_empty() {
            prop_assert_eq!(file.name(), "/");
            prop_assert_eq!(file.absolute_path(), "/");
        } else {
            prop_assert_eq!(file.name(), segments.last().map(String::as_str).unwrap_or_default());
            prop_assert_eq!(file.absolute_path(), format!("/{}", segments.join("/")));
        }
    }
}
