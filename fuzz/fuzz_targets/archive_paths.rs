#![no_main]

//! Безопасность путей архивных записей (`mc-archive`): `sanitize_entry_path`
//! и `validate_symlink_target` не паникуют на произвольных входах; принятый
//! путь не содержит `..`, NUL, обратных слэшей и не абсолютен.

use libfuzzer_sys::fuzz_target;
use mc_archive::{ArchiveLimits, sanitize_entry_path, validate_symlink_target};

fuzz_target!(|data: &str| {
    let (path, target) = data.split_once('\n').unwrap_or((data, ""));
    for directory in [false, true] {
        for max_depth in [0_usize, 1, 8, usize::MAX] {
            if let Ok(sanitized) = sanitize_entry_path(path, directory, max_depth) {
                assert!(!sanitized.contains('\0'));
                assert!(!sanitized.contains('\\'));
                assert!(!sanitized.starts_with('/'));
                let stripped = sanitized.strip_suffix('/').unwrap_or(&sanitized);
                assert!(!stripped.is_empty());
                assert!(stripped.split('/').all(|part| !part.is_empty() && part != "." && part != ".."));
                assert_eq!(sanitized.ends_with('/'), directory);
                assert!(stripped.split('/').count() <= max_depth);
            }
        }
    }
    let _ = validate_symlink_target(path, target);
    let limits = ArchiveLimits::default();
    assert!(limits.max_entries > 0 && limits.max_entry_size > 0 && limits.max_total_size > 0 && limits.max_depth > 0);
});
