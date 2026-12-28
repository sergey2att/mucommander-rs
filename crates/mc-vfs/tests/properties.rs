//! Property-проверки `mc-vfs` (`proptest`): устойчивость парсера URL,
//! round-trip `url_codec` и идемпотентность канонизации путей.
#![forbid(unsafe_code)]
#![allow(non_snake_case)]
// R4: тестовый крейт — expect() допустим.
#![allow(clippy::expect_used)]

use mc_vfs::url_codec::{decode, encode};
use mc_vfs::{
    CachedFile, Credentials, DefaultPathCanonizer, DummyFile, FileHandle, FilePermissions, FileUrl,
    PathCanonizer, PermissionAccess, PermissionBits, PermissionType, ProxyFile, SchemeRegistry,
    SimpleFilePermissions, format_permissions, java_string_compare,
};
use proptest::prelude::*;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

fn registry() -> SchemeRegistry {
    SchemeRegistry::with_builtin_handlers("/home/fixture")
}

fn arbitrary_text() -> impl Strategy<Value = String> {
    proptest::collection::vec(any::<char>(), 0..80)
        .prop_map(|chars| chars.into_iter().collect::<String>())
}

fn special_text() -> impl Strategy<Value = String> {
    proptest::collection::vec(
        prop_oneof![
            Just('%'),
            Just('@'),
            Just(':'),
            Just('/'),
            Just('\\'),
            Just('?'),
            Just('#'),
            Just(' '),
            Just('~'),
            Just('.'),
            Just('0'),
            Just('a'),
            Just('Z'),
            Just('-'),
            Just('_'),
            Just('é'),
            Just('Ж'),
        ],
        0..80,
    )
    .prop_map(|chars| chars.into_iter().collect::<String>())
}

proptest! {
    #[test]
    fn file_url__arbitrary_text__parse_never_panics(input in special_text()) {
        let registry = registry();
        let result = FileUrl::parse(&input, &registry);
        if let Ok(url) = result {
            prop_assert!(url.path().starts_with('/'));
            let expected_filename =
                FileUrl::filename_from_path(url.path(), url.path_separator());
            prop_assert_eq!(url.filename(), expected_filename.as_deref());
            let _ = url.to_string_with(false, false);
            let _ = url.to_string_with(true, true);
            let _ = url.parent();
            let _ = url.realm();
            let copy = url.clone();
            prop_assert_eq!(&url, &copy);
        }
    }

    #[test]
    fn file_url__structured_url__roundtrips(input in structured_url()) {
        let registry = registry();
        let url = FileUrl::parse(&input, &registry).expect("structured url parses");
        prop_assert_eq!(url.path(), expected_path(&input));
        let rendered = url.to_string_with(false, false);
        let reparsed = FileUrl::parse(&rendered, &registry).expect("rendered url parses");
        prop_assert_eq!(&url, &reparsed);
    }

    #[test]
    fn url_codec__arbitrary_unicode__roundtrips(input in arbitrary_text()) {
        let encoded = encode(&input);
        prop_assert!(encoded.is_ascii());
        prop_assert_eq!(decode(&encoded).expect("decode encoded"), input);
    }

    #[test]
    fn url_codec__arbitrary_text__decode_never_panics(input in special_text()) {
        let _ = decode(&input);
    }

    #[test]
    fn java_string_compare__arbitrary_unicode__matches_utf16_lexicographic(
        left in arbitrary_text(),
        right in arbitrary_text(),
    ) {
        let expected = left.encode_utf16().cmp(right.encode_utf16());
        prop_assert_eq!(java_string_compare(&left, &right), expected);
        prop_assert_eq!(
            java_string_compare(&left, &right).reverse(),
            java_string_compare(&right, &left)
        );
    }

    #[test]
    fn file_handle__equal_urls__same_hash(left in structured_url(), right in structured_url()) {
        let registry = registry();
        let left_url = FileUrl::parse(&left, &registry).expect("left parses");
        let right_url = FileUrl::parse(&right, &registry).expect("right parses");
        let left_handle = FileHandle::new(Arc::new(DummyFile::new(left_url.clone())));
        let right_handle = FileHandle::new(Arc::new(DummyFile::new(right_url.clone())));
        prop_assert_eq!(left_handle == right_handle, left_url == right_url);
        if left_handle == right_handle {
            prop_assert_eq!(left_handle.java_hash_code(), right_handle.java_hash_code());
            let mut left_hash = DefaultHasher::new();
            left_handle.hash(&mut left_hash);
            let mut right_hash = DefaultHasher::new();
            right_handle.hash(&mut right_hash);
            prop_assert_eq!(left_hash.finish(), right_hash.finish());
        }
    }

    #[test]
    fn simple_file_permissions__arbitrary_bits__match_int_and_format(
        permissions in 0i32..512,
        mask in 0i32..512,
        directory in any::<bool>(),
        symlink in any::<bool>(),
    ) {
        let actual = SimpleFilePermissions::with_mask(permissions, mask);
        prop_assert_eq!(actual.int_value(), permissions);
        prop_assert_eq!(actual.mask().int_value(), mask);
        let mut bit_shift = 0;
        for access in PermissionAccess::values() {
            for kind in PermissionType::values() {
                let expected = (permissions & (1 << bit_shift)) != 0;
                prop_assert_eq!(actual.bit_value(access, kind), expected);
                bit_shift += 1;
            }
        }
        let rendered = format_permissions(&actual, directory, symlink);
        let expected_len = 4
            + if mask & 0o070 != 0 { 3 } else { 0 }
            + if mask & 0o007 != 0 { 3 } else { 0 };
        prop_assert_eq!(rendered.chars().count(), expected_len);
        let prefix = if symlink { 'l' } else if directory { 'd' } else { '-' };
        prop_assert_eq!(rendered.chars().next(), Some(prefix));
    }

    #[test]
    fn pad_permissions__arbitrary_values__merge_masked_bits(
        source in 0i32..512,
        source_mask in 0i32..512,
        default in 0i32..512,
        default_mask in 0i32..512,
    ) {
        let source_permissions = SimpleFilePermissions::with_mask(source, source_mask);
        let default_permissions = SimpleFilePermissions::with_mask(default, default_mask);
        let padded = SimpleFilePermissions::pad_permissions(&source_permissions, &default_permissions);
        prop_assert_eq!(
            padded.int_value(),
            (source & source_mask) | (!source_mask & default)
        );
        prop_assert_eq!(padded.mask().int_value(), default_mask);
        prop_assert_eq!(
            SimpleFilePermissions::pad_permissions_int(source, source_mask, default),
            padded.int_value()
        );
    }

    #[test]
    fn credentials__arbitrary_login_password__equality_and_hash(
        login_a in arbitrary_text(),
        password_a in arbitrary_text(),
        login_b in arbitrary_text(),
        password_b in arbitrary_text(),
    ) {
        let a = Credentials::new(&login_a, &password_a);
        let b = Credentials::new(&login_b, &password_b);
        prop_assert_eq!(a == b, login_a == login_b);
        prop_assert_eq!(
            a.equals_with_password(&b, true),
            login_a == login_b && password_a == password_b
        );
        let expected_hash = login_a
            .encode_utf16()
            .fold(0_i32, |hash, unit| hash.wrapping_mul(31).wrapping_add(i32::from(unit)));
        prop_assert_eq!(a.java_hash_code(), expected_hash);
        if login_a == login_b {
            prop_assert_eq!(a.java_hash_code(), b.java_hash_code());
        }
        prop_assert_eq!(a.masked_password().chars().count(), password_a.chars().count());
    }

    #[test]
    fn proxy_file__arbitrary_url__delegates_identity_and_ancestors(input in structured_url()) {
        let registry = registry();
        let url = FileUrl::parse(&input, &registry).expect("url parses");
        let base = FileHandle::new(Arc::new(DummyFile::new(url)));
        let middle = FileHandle::new(Arc::new(ProxyFile::new(base.clone())));
        let top = FileHandle::new(Arc::new(ProxyFile::new(middle.clone())));
        let cached = FileHandle::new(Arc::new(CachedFile::new(base.clone(), false)));
        prop_assert_eq!(&top, &base);
        prop_assert_eq!(top.java_hash_code(), base.java_hash_code());
        prop_assert_eq!(top.absolute_path(), base.absolute_path());
        prop_assert_eq!(top.name(), base.name());
        prop_assert!(top.has_ancestor());
        prop_assert_eq!(top.ancestor(), middle);
        prop_assert!(top.ancestor_of::<ProxyFile>().is_some());
        prop_assert_eq!(top.ancestor_of::<DummyFile>(), Some(base.clone()));
        prop_assert!(!top.has_ancestor_of::<String>());
        prop_assert_eq!(cached.name(), base.name());
        prop_assert_eq!(cached.absolute_path(), base.absolute_path());
        prop_assert!(!cached.has_ancestor_of::<ProxyFile>());
        prop_assert_eq!(top.top_ancestor(), base);
    }

    #[test]
    fn path_canonizer__arbitrary_path__clean_and_idempotent(input in special_text(), tilde in prop::option::of("[a-z/]{1,8}")) {
        let canonizer = DefaultPathCanonizer::new("/", tilde.as_deref());
        let output = canonizer.canonize(&input);
        for fragment in output.split('/') {
            prop_assert_ne!(fragment, ".");
            prop_assert_ne!(fragment, "..");
        }
        prop_assert_eq!(canonizer.canonize(&output), output);
    }
}

fn structured_url() -> impl Strategy<Value = String> {
    (
        prop_oneof![Just("http"), Just("https"), Just("ftp"), Just("unknown")],
        "[A-Za-z0-9.-]{1,12}",
        prop::option::of(1i32..65535),
        proptest::collection::vec("[A-Za-z0-9_-]{1,8}", 0..4),
        prop::option::of("[A-Za-z0-9=&%-]{0,12}"),
    )
        .prop_map(|(scheme, host, port, segments, query)| {
            let mut url = format!("{scheme}://{host}");
            if let Some(port) = port {
                url.push(':');
                url.push_str(&port.to_string());
            }
            if segments.is_empty() {
                url.push('/');
            } else {
                for segment in &segments {
                    url.push('/');
                    url.push_str(segment);
                }
            }
            if let Some(query) = query {
                url.push('?');
                url.push_str(&query);
            }
            url
        })
}

fn expected_path(input: &str) -> &str {
    let scheme_end = input.find("://").expect("scheme") + 3;
    let path_start = input[scheme_end..].find('/').expect("slash") + scheme_end;
    let query = input[path_start..].find('?').map(|offset| path_start + offset);
    let scheme = &input[..scheme_end - 3];
    if scheme.starts_with("http") {
        query.map_or(&input[path_start..], |position| &input[path_start..position])
    } else {
        &input[path_start..]
    }
}
