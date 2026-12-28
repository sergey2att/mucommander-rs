//! Property-проверки `mc-archive` (`proptest`): нормализация/безопасность
//! путей записей и целей символических ссылок.
#![forbid(unsafe_code)]
#![allow(non_snake_case)]
// R4: тестовый крейт — expect() допустим.
#![allow(clippy::expect_used)]

use mc_archive::{ArchiveError, LimitKind, sanitize_entry_path, validate_symlink_target};
use proptest::prelude::*;

fn arbitrary_text() -> impl Strategy<Value = String> {
    proptest::collection::vec(
        prop_oneof![
            Just('.'),
            Just('/'),
            Just('\\'),
            Just(':'),
            Just('\0'),
            Just('a'),
            Just('Z'),
            Just('0'),
            Just('ж'),
            Just('😀'),
        ],
        0..24,
    )
    .prop_map(|chars| chars.into_iter().collect::<String>())
}

proptest! {
    #[test]
    fn sanitize_entry_path__arbitrary_text__safe_or_rejected(
        input in arbitrary_text(),
        directory in any::<bool>(),
        max_depth in 0_usize..8,
    ) {
        if let Ok(path) = sanitize_entry_path(&input, directory, max_depth) {
            prop_assert!(!path.contains('\0'));
            prop_assert!(!path.contains('\\'));
            prop_assert!(!path.starts_with('/'));
            let stripped = path.strip_suffix('/').unwrap_or(&path);
            prop_assert!(!stripped.is_empty());
            for component in stripped.split('/') {
                prop_assert!(!component.is_empty());
                prop_assert_ne!(component, ".");
                prop_assert_ne!(component, "..");
            }
            prop_assert_eq!(path.ends_with('/'), directory);
            prop_assert!(stripped.split('/').count() <= max_depth);
            let again = sanitize_entry_path(&path, directory, max_depth).expect("idempotent");
            prop_assert_eq!(again, path);
        }
    }

    #[test]
    fn sanitize_entry_path__safe_components__accepted(
        components in proptest::collection::vec("[A-Za-z0-9_-][A-Za-z0-9._-]{0,11}", 1..6),
        directory in any::<bool>(),
    ) {
        let path = components.join("/");
        let result = sanitize_entry_path(&path, directory, components.len()).expect("safe path");
        let expected = if directory { format!("{path}/") } else { path };
        prop_assert_eq!(result, expected);
    }

    #[test]
    fn sanitize_entry_path__too_many_components__depth_limit(
        components in proptest::collection::vec("[a-z]{1,4}", 2..6),
    ) {
        let path = components.join("/");
        let limit = components.len() - 1;
        let error = sanitize_entry_path(&path, false, limit).expect_err("too deep");
        let limit_u64 = u64::try_from(limit).expect("limit fits u64");
        let exceeded = match error {
            ArchiveError::LimitExceeded { kind: LimitKind::Depth, limit: found_limit, .. } => {
                found_limit == limit_u64
            }
            _ => false,
        };
        prop_assert!(exceeded);
    }

    #[test]
    fn validate_symlink_target__arbitrary__never_panics(
        entry in arbitrary_text(),
        target in arbitrary_text(),
    ) {
        let _ = validate_symlink_target(&entry, &target);
    }

    #[test]
    fn validate_symlink_target__relative_safe_target__accepted(
        parts in proptest::collection::vec("[A-Za-z0-9_-]{1,8}", 1..4),
    ) {
        let target = parts.join("/");
        prop_assert!(validate_symlink_target("dir/sub/link", &target).is_ok());
    }
}
