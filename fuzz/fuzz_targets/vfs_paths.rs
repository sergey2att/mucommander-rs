#![no_main]

//! Путевые утилиты VFS и нормализация пути `LocalFile` на произвольных
//! входах: первая строка — разделитель, остальное — путь.

use libfuzzer_sys::fuzz_target;
use mc_vfs::util::path_utils;
use mc_vfs::{
    DefaultPathCanonizer, File, PathCanonizer, PathTokenizer, sanitize_windows_filename,
};
use mc_vfs_local::LocalFile;

fuzz_target!(|data: &str| {
    let Some((separator, path)) = data.split_once('\n') else {
        return;
    };

    let _ = path_utils::remove_leading_separator(path);
    let _ = path_utils::remove_leading_separator_with(path, separator);
    let _ = path_utils::remove_trailing_separator(path);
    let _ = path_utils::remove_trailing_separator_with(path, separator);
    assert!(path_utils::path_equals(Some(path), Some(path), separator));
    let _ = path_utils::get_path_hash_code(path, separator);
    let _ = path_utils::remove_leading_fragments(path, separator, 2);
    let _ = path_utils::get_depth(path, separator);

    for reverse in [false, true] {
        let mut tokenizer = PathTokenizer::with_options(path, separator, reverse);
        while tokenizer.next_filename().is_some() {
            let _ = (tokenizer.current_path(), tokenizer.last_separator());
        }
    }

    let _ = DefaultPathCanonizer::new(separator, Some("~/home")).canonize(path);
    assert!(!sanitize_windows_filename(path).contains(['<', '>', '"', '|', '?', '*']));

    if let Ok(file) = LocalFile::from_absolute_location(path) {
        let normalized = file.path().to_string_lossy().into_owned();
        assert!(normalized.starts_with('/'));
        assert!(!normalized.contains("//"));
        let _ = (file.name(), file.url().parent());
    }
});
