//! Property-проверки `mc-archive` (`proptest`): нормализация/безопасность
//! путей записей и целей символических ссылок.
#![forbid(unsafe_code)]
#![allow(non_snake_case)]
// R4: тестовый крейт — expect() допустим.
#![allow(clippy::expect_used)]

use std::io::Read;
use std::sync::Arc;

use mc_archive::{
    ArArchive, Archive, ArchiveError, CpioArchive, IsoArchive, LimitKind, LstArchive, RarArchive,
    RpmArchive, SevenZipArchive, decode_entry_name, sanitize_entry_path, single_entry_path,
    validate_symlink_target,
};
use mc_testkit::TempDir;
use mc_vfs::FileHandle;
use mc_vfs_local::LocalFile;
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
    #[test]
    fn decode_entry_name__arbitrary_bytes__valid_string_without_panics(
        bytes in proptest::collection::vec(any::<u8>(), 0..256),
        utf8_flag in any::<bool>(),
    ) {
        let decoded = decode_entry_name(&bytes, utf8_flag);
        prop_assert!(decoded.chars().count() <= bytes.len());
    }

    #[test]
    fn iso_archive__arbitrary_directory_data__never_panics(
        data in proptest::collection::vec(any::<u8>(), 0..3 * 2048),
        root_size in 0_u32..=6144,
        entries_limit in 1_usize..8,
    ) {
        let sector = 2048_usize;
        let mut image = vec![0_u8; 20 * sector];
        image[16 * sector] = 1;
        image[16 * sector + 1..16 * sector + 6].copy_from_slice(b"CD001");
        // Корневой каталог в секторе 20 (запись с началом по смещению 156).
        let root = 156;
        image[16 * sector + root] = 34;
        image[16 * sector + root + 2..16 * sector + root + 6]
            .copy_from_slice(&20_u32.to_le_bytes());
        image[16 * sector + root + 10..16 * sector + root + 14]
            .copy_from_slice(&root_size.to_le_bytes());
        image[16 * sector + root + 25] = 0x02;
        image[16 * sector + root + 32] = 1;
        image.extend_from_slice(&data);
        image.resize(21 * sector + data.len().max(sector), 0);

        let temp = TempDir::new("iso-prop").expect("temp");
        let path = temp.path().join("image.iso");
        prop_assume!(std::fs::write(&path, &image).is_ok());
        let Some(location) = path.to_str() else {
            return Ok(());
        };
        let Ok(local) = LocalFile::from_absolute_location(location) else {
            return Ok(());
        };
        let archive = IsoArchive::new(FileHandle::new(Arc::new(local)));
        let Ok(mut iterator) = archive.entries() else {
            return Ok(());
        };
        let mut count = 0_usize;
        while count < 64 {
            let Ok(maybe_entry) = iterator.next_entry() else {
                break;
            };
            let Some(entry) = maybe_entry else {
                break;
            };
            if count < entries_limit
                && let Ok(stream) = archive.open_entry(&entry)
            {
                let mut limited = stream.take(4096);
                let mut buffer = [0_u8; 256];
                let _ = limited.read(&mut buffer);
            }
            count += 1;
        }
        let _ = iterator.close();
    }

    #[test]
    fn new_archive_formats__arbitrary_bytes__never_panics(
        bytes in proptest::collection::vec(any::<u8>(), 0..512),
        kind in 0..6_u8,
    ) {
        let temp = TempDir::new("new-formats-prop").expect("temp");
        let (extension, is_lst) = match kind {
            0 => ("ar", false),
            1 => ("cpio", false),
            2 => ("rpm", false),
            3 => ("lst", true),
            4 => ("7z", false),
            _ => ("rar", false),
        };
        let path = temp.path().join(format!("sample.{extension}"));
        prop_assume!(std::fs::write(&path, &bytes).is_ok());
        let Some(location) = path.to_str() else {
            return Ok(());
        };
        let Ok(local) = LocalFile::from_absolute_location(location) else {
            return Ok(());
        };
        let handle = FileHandle::new(Arc::new(local));
        let archive: Box<dyn Archive> = match kind {
            0 => Box::new(ArArchive::new(handle)),
            1 => Box::new(CpioArchive::new(handle)),
            2 => Box::new(RpmArchive::new(handle)),
            3 => Box::new(LstArchive::new(handle)),
            4 => Box::new(SevenZipArchive::new(handle, None)),
            _ => Box::new(RarArchive::new(handle, None)),
        };
        let Ok(mut iterator) = archive.entries() else {
            return Ok(());
        };
        let mut count = 0_usize;
        while count < 16 {
            let Ok(maybe_entry) = iterator.next_entry() else {
                break;
            };
            let Some(entry) = maybe_entry else {
                break;
            };
            if !is_lst
                && let Ok(stream) = archive.open_entry(&entry)
            {
                let mut limited = stream.take(4096);
                let mut buffer = [0_u8; 256];
                let _ = limited.read(&mut buffer);
            }
            count += 1;
        }
        let _ = iterator.close();
    }

    #[test]
    fn single_entry_path__arbitrary_name_and_extension__starts_with_slash(
        name in "[A-Za-z0-9А-Яа-я._-]{0,40}",
        extension in prop_oneof![Just(None), Just(Some("gz")), Just(Some("TGZ")), Just(Some("tar.bz2")), Just(Some("txz")), Just(Some("bin"))],
    ) {
        let path = single_entry_path(&name, extension);
        prop_assert!(path.starts_with('/'));
        prop_assert!(!path.contains('\\'));
    }

}
