#![no_main]

use libfuzzer_sys::fuzz_target;
use mc_vfs::{DefaultPathCanonizer, FileUrl, PathCanonizer, SchemeRegistry};
use std::sync::LazyLock;

static REGISTRY: LazyLock<SchemeRegistry> =
    LazyLock::new(|| SchemeRegistry::with_builtin_handlers("/home/user"));

fuzz_target!(|data: &[u8]| {
    if let Ok(text) = std::str::from_utf8(data) {
        let _ = mc_vfs::url_codec::decode(text);
        let canonizer = DefaultPathCanonizer::new("/", Some("/home/user"));
        let _ = canonizer.canonize(text);
        if let Ok(url) = FileUrl::parse(text, &REGISTRY) {
            assert!(url.path().starts_with('/'));
            let expected_filename =
                FileUrl::filename_from_path(url.path(), url.path_separator());
            assert_eq!(url.filename(), expected_filename.as_deref());
            let _ = url.to_string_with(false, false);
            let _ = url.to_string_with(true, true);
            let _ = url.parent();
            let _ = url.realm();
            assert_eq!(&url, &url.clone());
        }
    }
});
