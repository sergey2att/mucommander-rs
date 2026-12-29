//! Golden-сверка абстракции архива с Java-оригиналом (этап 5.1):
//! `docs/fixtures/archives/{formats,normalize,entries,tree_nodes,tree_find}.tsv`.

use std::fs;
use std::io::Read;
use std::path::Path;
use std::sync::Arc;
use std::time::UNIX_EPOCH;

use mc_testkit::{TempDir, fixture_path};
use mc_vfs::{
    FileHandle, FilePermissions, PermissionBits, SimpleFilePermissions, format_permissions,
};
use mc_vfs_local::LocalFile;

use crate::ar::ArArchive;
use crate::archive::{Archive, ArchiveRegistry, OpenOptions};
use crate::compressed::{CompressedFormat, SingleCompressedArchive};
use crate::cpio::CpioArchive;
use crate::entry::ArchiveEntry;
use crate::format::{ArchiverFormat, normalize_entry_path};
use crate::iso::IsoArchive;
use crate::lst::LstArchive;
use crate::rar::RarArchive;
use crate::rpm::RpmArchive;
use crate::sevenz::SevenZipArchive;
use crate::tar::TarArchive;
use crate::tree::ArchiveEntryTree;
use crate::zip::ZipArchive;

fn fixture_rows(relative: &str) -> Vec<Vec<String>> {
    let text = fs::read_to_string(fixture_path(relative)).expect("read fixture");
    text.lines()
        .filter(|line| !line.starts_with('#'))
        .skip(1)
        .map(|line| line.split('\t').map(str::to_owned).collect())
        .collect()
}

fn unescape_field(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut chars = value.chars();
    while let Some(ch) = chars.next() {
        if ch != '\\' {
            out.push(ch);
            continue;
        }
        match chars.next() {
            Some('\\') | None => out.push('\\'),
            Some('t') => out.push('\t'),
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            Some(other) => {
                out.push('\\');
                out.push(other);
            }
        }
    }
    out
}

fn optional_field(value: &str) -> Option<String> {
    if value == "-" { None } else { Some(unescape_field(value)) }
}

fn flag(value: &str) -> bool {
    value == "1"
}

#[test]
fn formats_fixture__archiver_table__matches_java() {
    let rows = fixture_rows("archives/formats.tsv");
    assert_eq!(rows.len(), 8);
    for cols in rows {
        assert_eq!(cols.len(), 8, "row: {cols:?}");
        let format = ArchiverFormat::from_java_id(cols[0].parse().expect("id")).expect("format");
        assert_eq!(format.name(), cols[1]);
        assert_eq!(format.extension(), cols[2]);
        assert_eq!(format.supports_many_entries(), flag(&cols[3]));
        assert_eq!(format.supports_comment(), flag(&cols[4]));
        assert_eq!(format.supports_password(), flag(&cols[5]));
        assert_eq!(ArchiverFormat::single_entry_formats().contains(&format), flag(&cols[6]));
        assert_eq!(ArchiverFormat::many_entries_formats().contains(&format), flag(&cols[7]));
    }
}

#[test]
fn normalize_fixture__entry_paths__match_java() {
    for cols in fixture_rows("archives/normalize.tsv") {
        assert_eq!(cols.len(), 4, "row: {cols:?}");
        let path = unescape_field(&cols[1]);
        let directory = flag(&cols[2]);
        let expected = unescape_field(&cols[3]);
        assert_eq!(normalize_entry_path(&path, directory), expected, "case {}", cols[0]);
    }
}

#[test]
fn entries_fixture__archive_entry__matches_java() {
    let rows = fixture_rows("archives/entries.tsv");
    assert_eq!(rows.len(), 7);
    for cols in rows {
        assert_eq!(cols.len(), 16, "row: {cols:?}");
        let case_id = cols[0].as_str();
        let entry = match case_id {
            "e0" => ArchiveEntry::new("top.txt", false, 1_700_000_000_000, 42, true),
            "e1" => ArchiveEntry::new("dir/", true, 1_700_000_001_000, 0, true),
            "e2" => ArchiveEntry::new("dir/sub/file.bin", false, 10, -1, false),
            "e3" => {
                let mut entry = ArchiveEntry::new("custom.txt", false, 5, 6, true);
                entry.set_permissions(SimpleFilePermissions::new(0o640));
                entry.set_owner(Some("alice".to_owned()));
                entry.set_group(Some("staff".to_owned()));
                entry.set_symlink(true);
                entry.set_link_target(Some("target.txt".to_owned()));
                entry.set_date(7);
                entry.set_size(8);
                entry.set_path("renamed/custom.txt");
                entry
            }
            "e4" => ArchiveEntry::new("папка/файл.txt", false, 0, 0, true),
            "e5" => ArchiveEntry::new("a//b", false, 0, 0, true),
            "e6" => ArchiveEntry::new("./a", false, 0, 0, true),
            other => panic!("unknown case {other}"),
        };
        assert_eq!(entry.path(), unescape_field(&cols[1]), "case {case_id} path");
        assert_eq!(entry.exists(), flag(&cols[5]), "case {case_id} exists");
        assert_eq!(entry.is_directory(), flag(&cols[2]), "case {case_id} dir");
        assert_eq!(entry.date().to_string(), cols[3], "case {case_id} date");
        assert_eq!(entry.size().to_string(), cols[4], "case {case_id} size");
        assert_eq!(
            entry.permissions().int_value(),
            i32::from_str_radix(&cols[6], 8).expect("perm")
        );
        assert_eq!(
            entry.permissions().mask().int_value(),
            i32::from_str_radix(&cols[7], 8).expect("mask")
        );
        assert_eq!(entry.owner().map(str::to_owned), optional_field(&cols[8]));
        assert_eq!(entry.group().map(str::to_owned), optional_field(&cols[9]));
        assert_eq!(entry.is_symlink(), flag(&cols[10]));
        assert_eq!(entry.link_target().map(str::to_owned), optional_field(&cols[11]));
        assert_eq!(entry.name(), unescape_field(&cols[12]));
        assert_eq!(entry.depth().to_string(), cols[13]);
        let slash_comparison =
            ArchiveEntry::new(format!("{}/", entry.path()), entry.is_directory(), 0, 0, true);
        assert_eq!(entry == slash_comparison, flag(&cols[14]), "case {case_id} equals slash");
        let other = ArchiveEntry::new("other", false, 0, 0, true);
        assert_eq!(entry == other, flag(&cols[15]), "case {case_id} equals other");
    }
}

fn build_tree() -> ArchiveEntryTree {
    let mut tree = ArchiveEntryTree::new();
    let entries = [
        ArchiveEntry::new("dir/hello.txt", false, 10, 2, true),
        ArchiveEntry::new("dir/sub/deep.txt", false, 20, 3, true),
        ArchiveEntry::new("dir/", true, 99, 0, false),
        ArchiveEntry::new("top.txt", false, 30, 1, true),
        ArchiveEntry::new("dup.txt", false, 40, 4, true),
        ArchiveEntry::new("dup.txt", false, 41, 5, true),
        ArchiveEntry::new("ghost/child.txt", false, 50, 6, true),
    ];
    for entry in entries {
        tree.add_archive_entry(entry);
    }
    tree
}

fn collect_nodes(tree: &ArchiveEntryTree, path: &str, rows: &mut Vec<Vec<String>>) {
    let Some(children) = tree.children_of(path) else {
        return;
    };
    let children: Vec<ArchiveEntry> = children.into_iter().cloned().collect();
    for entry in children {
        rows.push(vec![
            entry.path().to_owned(),
            if entry.is_directory() { "1" } else { "0" }.to_owned(),
            if entry.exists() { "1" } else { "0" }.to_owned(),
            entry.date().to_string(),
            entry.size().to_string(),
        ]);
        collect_nodes(tree, entry.path(), rows);
    }
}

#[test]
fn tree_nodes_fixture__tree_structure__matches_java() {
    let tree = build_tree();
    let mut actual = Vec::new();
    collect_nodes(&tree, "", &mut actual);
    let expected: Vec<Vec<String>> = fixture_rows("archives/tree_nodes.tsv");
    assert_eq!(actual, expected);
}

#[test]
fn tree_find_fixture__lookups__match_java() {
    let tree = build_tree();
    for cols in fixture_rows("archives/tree_find.tsv") {
        assert_eq!(cols.len(), 5, "row: {cols:?}");
        let probe = unescape_field(&cols[0]);
        match tree.find_entry(&probe) {
            Some(entry) => {
                assert_eq!(entry.path(), unescape_field(&cols[1]), "probe {probe:?}");
                assert_eq!(entry.is_directory(), flag(&cols[2]), "probe {probe:?}");
                assert_eq!(entry.date().to_string(), cols[3], "probe {probe:?}");
                assert_eq!(entry.size().to_string(), cols[4], "probe {probe:?}");
            }
            None => assert_eq!(cols[1], "-", "probe {probe:?} should be missing"),
        }
    }
}

fn local_handle(path: &Path) -> FileHandle {
    let location = path.to_str().expect("utf-8 path");
    FileHandle::new(Arc::new(LocalFile::from_absolute_location(location).expect("local file")))
}

fn fixture_handle(relative: &str) -> FileHandle {
    local_handle(&fixture_path(relative))
}

fn hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        use std::fmt::Write;
        write!(out, "{byte:02x}").expect("hex");
    }
    out
}

fn octal4(value: i32) -> String {
    format!("{value:04o}")
}

fn extracted_rows(archive: &dyn Archive) -> Vec<String> {
    let mut iterator = archive.entries().expect("entries");
    let mut entries = Vec::new();
    while let Some(entry) = iterator.next_entry().expect("next") {
        entries.push(entry);
    }
    iterator.close().expect("close");
    entries.sort_by(|left, right| left.path().cmp(right.path()));
    let mut rows = Vec::new();
    for entry in entries {
        let directory = entry.is_directory();
        let path = entry.path().trim_end_matches('/').to_owned();
        let content = if directory {
            "-".to_owned()
        } else {
            let mut data = Vec::new();
            archive.open_entry(&entry).expect("stream").read_to_end(&mut data).expect("read");
            hex(&data)
        };
        let permissions = entry.permissions();
        rows.push(
            [
                path,
                u8::from(directory).to_string(),
                (if directory { 0 } else { entry.size() }).to_string(),
                format_permissions(permissions, directory, false),
                octal4(permissions.int_value()),
                octal4(permissions.mask().int_value()),
                content,
            ]
            .join("\t"),
        );
    }
    rows
}

fn fixture_lines(relative: &str) -> Vec<String> {
    let text = fs::read_to_string(fixture_path(relative)).expect("read fixture");
    text.lines().filter(|line| !line.starts_with('#')).skip(1).map(str::to_owned).collect()
}

#[test]
fn zip_sample_fixture__extracted_entries__match_java() {
    let archive = ZipArchive::new(fixture_handle("archives/sample.zip"), None);
    assert_eq!(extracted_rows(&archive), fixture_lines("archives/zip-extracted.tsv"));
}

#[test]
fn tar_sample_fixture__extracted_entries__match_java() {
    let archive = TarArchive::new(fixture_handle("archives/sample.tar"));
    assert_eq!(extracted_rows(&archive), fixture_lines("archives/tar-extracted.tsv"));
}

#[test]
fn providers_fixture__builtin_extensions__match_java() {
    let registry = ArchiveRegistry::with_builtin_providers();
    let rows = fixture_rows("archives/providers.tsv");
    assert_eq!(rows.len(), 12);
    let names: Vec<&str> = registry.format_names().collect();
    let expected_names: Vec<String> = rows.iter().map(|cols| cols[1].clone()).collect();
    assert_eq!(names, expected_names);
    for cols in rows {
        assert_eq!(cols.len(), 3, "row: {cols:?}");
        let provider = registry.provider(&cols[1]).expect("provider");
        let expected = if cols[1] == "iso" {
            // Расхождение с Java (бэклог #67): .nrg не портирован, в оригинале
            // NrgParser читает неинициализированный буфер и не имеет образцов.
            assert_eq!(cols[2], ".iso,.nrg");
            ".iso"
        } else {
            cols[2].as_str()
        };
        assert_eq!(provider.extensions().join(","), expected, "{}", cols[0]);
        assert_eq!(provider.name(), cols[1]);
    }
}

fn decode_hex(text: &str) -> Vec<u8> {
    text.as_bytes()
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| {
            let pair = std::str::from_utf8(pair).expect("hex pair");
            u8::from_str_radix(pair, 16).expect("hex byte")
        })
        .collect()
}

fn assert_archive_fixture_rows(archive: &dyn Archive, case_id: &str, rows: &[Vec<String>]) {
    let mut iterator = archive.entries().expect("entries");
    let mut expected = rows.iter().filter(|cols| cols[0] == case_id);
    let mut checked = 0_usize;
    loop {
        let entry = iterator.next_entry().expect("next");
        let next_expected = expected.next();
        match (entry, next_expected) {
            (None, None) => break,
            (Some(entry), Some(cols)) => {
                assert_eq!(cols.len(), 6, "row: {cols:?}");
                assert_eq!(entry.path(), unescape_field(&cols[1]), "case {case_id} path");
                assert_eq!(flag(&cols[2]), entry.is_directory(), "case {case_id} dir");
                assert_eq!(entry.date().to_string(), cols[3], "case {case_id} date");
                assert_eq!(entry.size().to_string(), cols[4], "case {case_id} size");
                let content = if entry.is_directory() {
                    assert_eq!(cols[5], "-");
                    "-".to_owned()
                } else {
                    let mut data = Vec::new();
                    archive
                        .open_entry(&entry)
                        .expect("stream")
                        .read_to_end(&mut data)
                        .expect("read");
                    hex(&data)
                };
                assert_eq!(content, cols[5], "case {case_id} content of {}", entry.path());
                checked += 1;
            }
            (entry, expected) => panic!("case {case_id}: entry {entry:?} vs row {expected:?}"),
        }
    }
    iterator.close().expect("close");
    assert!(expected.next().is_none(), "case {case_id}: extra fixture rows");
    assert!(checked > 0, "case {case_id}: no rows checked");
}

#[test]
fn ar_entries_fixture__entries_and_contents__match_java() {
    let rows = fixture_rows("archives/ar_entries.tsv");
    for case in ["plain", "bsd_names", "gnu_names"] {
        let archive = ArArchive::new(fixture_handle(&format!("archives/ar-cases/{case}.ar")));
        assert_archive_fixture_rows(&archive, case, &rows);
    }
}

#[test]
fn cpio_entries_fixture__entries_and_contents__match_java() {
    let rows = fixture_rows("archives/cpio_entries.tsv");
    let archive = CpioArchive::new(fixture_handle("archives/cpio-cases/basic.cpio"));
    assert_archive_fixture_rows(&archive, "basic", &rows);
}

#[test]
fn rpm_entries_fixture__entries_and_contents__match_java() {
    let rows = fixture_rows("archives/rpm_entries.tsv");
    for case in ["basic", "fallback"] {
        let archive = RpmArchive::new(fixture_handle(&format!("archives/rpm-cases/{case}.rpm")));
        assert_archive_fixture_rows(&archive, case, &rows);
    }
}

#[test]
fn lst_entries_fixture__entries_and_contents__match_java() {
    let rows = fixture_rows("archives/lst_entries.tsv");
    let temp = TempDir::new("fixture-lst").expect("temp");
    let base = temp.path().join("base");
    fs::create_dir_all(&base).expect("mkdir base");
    for cols in &rows {
        assert_eq!(cols[0], "basic");
        assert_eq!(cols.len(), 6, "row: {cols:?}");
        let path = unescape_field(&cols[1]);
        if flag(&cols[2]) {
            fs::create_dir_all(base.join(path.trim_end_matches('/'))).expect("mkdir row");
        } else {
            let target = base.join(&path);
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent).expect("mkdir parent");
            }
            fs::write(&target, decode_hex(&cols[5])).expect("write target");
        }
    }
    let template = fs::read_to_string(fixture_path("archives/lst-cases/basic.lst"))
        .expect("read lst template");
    let list_path = temp.path().join("basic.lst");
    let base_text = base.display().to_string();
    fs::write(&list_path, template.replace("<BASE>", &base_text)).expect("write lst");
    let archive = LstArchive::new(local_handle(&list_path));
    assert_archive_fixture_rows(&archive, "basic", &rows);
    assert_eq!(archive.file().name(), "basic.lst");
}

#[test]
fn iso_entries_fixture__entries_and_contents__match_java() {
    let rows = fixture_rows("archives/iso_entries.tsv");
    let cases = ["plain", "joliet", "raw2352", "raw2336"];
    let mut checked = 0_usize;
    for case in cases {
        let archive = IsoArchive::new(fixture_handle(&format!("archives/iso-cases/{case}.iso")));
        let mut iterator = archive.entries().expect("entries");
        let mut expected_rows = rows.iter().filter(|cols| cols[0] == case);
        loop {
            let entry = iterator.next_entry().expect("next");
            let expected = expected_rows.next();
            match (entry, expected) {
                (None, None) => break,
                (Some(entry), Some(cols)) => {
                    assert_eq!(cols.len(), 6, "row: {cols:?}");
                    assert_eq!(entry.path(), unescape_field(&cols[1]), "case {case} path");
                    assert_eq!(flag(cols[2].as_str()), entry.is_directory(), "case {case} dir");
                    assert_eq!(
                        entry.date() / 1000,
                        cols[3].parse::<i64>().expect("date"),
                        "case {case} date"
                    );
                    assert_eq!(entry.size().to_string(), cols[4], "case {case} size");
                    let content = if entry.is_directory() {
                        assert_eq!(cols[5], "-");
                        "-".to_owned()
                    } else {
                        let mut data = Vec::new();
                        archive
                            .open_entry(&entry)
                            .expect("stream")
                            .read_to_end(&mut data)
                            .expect("read");
                        hex(&data)
                    };
                    assert_eq!(content, cols[5], "case {case} content of {}", entry.path());
                    checked += 1;
                }
                (entry, expected) => panic!("case {case}: entry {entry:?} vs row {expected:?}"),
            }
        }
        iterator.close().expect("close");
        assert!(expected_rows.next().is_none(), "case {case}: extra fixture rows");
    }
    assert_eq!(checked, rows.len());
}

#[test]
fn single_names_fixture__entry_names_dates__match_java() {
    let temp = TempDir::new("fixture-single-names").expect("temp");
    for cols in fixture_rows("archives/single_names.tsv") {
        assert_eq!(cols.len(), 8, "row: {cols:?}");
        let format = match cols[1].as_str() {
            "gzip" => CompressedFormat::Gzip,
            "bzip2" => CompressedFormat::Bzip2,
            "xz" => CompressedFormat::Xz,
            other => panic!("unknown format {other}"),
        };
        let path = temp.path().join(&cols[2]);
        fs::write(&path, b"x").expect("write");
        let file = fs::File::options().write(true).open(&path).expect("open");
        file.set_modified(UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000))
            .expect("mtime");
        let archive = SingleCompressedArchive::new(local_handle(&path), format);
        let mut iterator = archive.entries().expect("entries");
        let entry = iterator.next_entry().expect("next").expect("entry");
        assert_eq!(entry.path(), unescape_field(&cols[3]), "case {}", cols[0]);
        assert_eq!(entry.name(), unescape_field(&cols[4]), "case {}", cols[0]);
        assert_eq!(entry.size().to_string(), cols[5], "case {}", cols[0]);
        assert_eq!(u8::from(entry.is_directory()).to_string(), cols[6], "case {}", cols[0]);
        assert_eq!(entry.date().to_string(), cols[7], "case {}", cols[0]);
    }
}

#[test]
fn zip_names_fixture__names_and_attributes__match_java_or_documented_divergence() {
    let rows = fixture_rows("archives/zip_names.tsv");
    assert_eq!(rows.len(), 12);
    for cols in rows {
        assert_eq!(cols.len(), 11, "row: {cols:?}");
        let case_id = cols[0].as_str();
        let relative = format!("archives/zip-cases/{case_id}.zip");
        let archive = ZipArchive::new(fixture_handle(&relative), None);
        let mut iterator = archive.entries().expect("entries");
        let entry = iterator.next_entry().expect("next").expect("entry");
        let mut content = Vec::new();
        archive.open_entry(&entry).expect("stream").read_to_end(&mut content).expect("read");
        assert_eq!(hex(&content), cols[10], "case {case_id} content");

        let java_path = unescape_field(&cols[4]);
        let java_name = unescape_field(&cols[5]);
        let java_perm = i32::from_str_radix(&cols[6], 8).expect("perm");
        let java_mask = i32::from_str_radix(&cols[7], 8).expect("mask");
        let java_symlink = flag(&cols[8]);
        let java_link = match cols[9].as_str() {
            "-" => None,
            "<empty>" => Some(String::new()),
            value => Some(unescape_field(value)),
        };
        match case_id {
            "cp437" => assert_eq!(entry.path(), "café.txt"),
            "cp866" => assert_eq!(entry.path(), "папка/файл.txt"),
            "unicode_extra" => assert_eq!(entry.path(), "новое.txt"),
            _ => {
                assert_eq!(entry.path(), java_path, "case {case_id} path");
                assert_eq!(entry.name(), java_name, "case {case_id} name");
            }
        }
        assert_eq!(entry.permissions().int_value(), java_perm, "case {case_id} perm");
        assert_eq!(entry.permissions().mask().int_value(), java_mask, "case {case_id} mask");
        assert_eq!(entry.is_symlink(), java_symlink, "case {case_id} symlink");
        assert_eq!(entry.link_target().map(str::to_owned), java_link, "case {case_id} link");
        assert_eq!(entry.date(), 315_532_800_000, "case {case_id} date (1980-01-01 UTC)");
        let _ = archive.comment().expect("comment");
        let _ = archive.has_encrypted_entries().expect("encrypted");
        let _ = OpenOptions::new();
    }
}

#[test]
fn sevenz_entries_fixture__entries_and_contents__match_java() {
    let rows = fixture_rows("archives/sevenz_entries.tsv");
    let cases: [(&str, &str, Option<&str>); 7] = [
        ("plain", "archives/sevenz-cases/plain.7z", None),
        ("bzip2", "archives/sevenz-cases/bzip2.7z", None),
        ("ppmd", "archives/sevenz-cases/ppmd.7z", None),
        ("copy", "archives/sevenz-cases/copy.7z", None),
        ("data_encrypted", "archives/sevenz-cases/data_encrypted.7z", Some("secret")),
        ("headers_encrypted", "archives/sevenz-cases/headers_encrypted.7z", Some("secret")),
        ("split", "archives/sevenz-cases/split.7z.001", None),
    ];
    for (case_id, relative, password) in cases {
        let archive = SevenZipArchive::new(fixture_handle(relative), password);
        assert_archive_fixture_rows(&archive, case_id, &rows);
    }
}

#[test]
fn rar_entries_fixture__entries_and_contents__match_java() {
    let rows = fixture_rows("archives/rar_entries.tsv");
    let cases: [(&str, &str, Option<&str>, bool); 7] = [
        ("rar4_store", "archives/rar-cases/rar4_store.rar", None, true),
        ("rar5_store", "archives/rar-cases/rar5_store.rar", None, false),
        ("rar5_multipart", "archives/rar-cases/rar5_multipart.part1.rar", None, false),
        ("crypted", "archives/rar-cases/crypted.rar", Some("unrar"), true),
        ("solid", "archives/rar-cases/solid.rar", None, false),
        (
            "header_encrypted",
            "archives/rar-cases/comment-hpw-password.rar",
            Some("password"),
            false,
        ),
        ("unicode", "archives/rar-cases/unicode-entry.rar", None, false),
    ];
    for (case_id, relative, password, dos_time) in cases {
        let archive = RarArchive::new(fixture_handle(relative), password);
        let mut iterator = archive.entries().expect("entries");
        let mut expected = rows.iter().filter(|cols| cols[0] == case_id);
        loop {
            let entry = iterator.next_entry().expect("next");
            let next_expected = expected.next();
            match (entry, next_expected) {
                (None, None) => break,
                (Some(entry), Some(cols)) => {
                    assert_eq!(cols.len(), 6, "row: {cols:?}");
                    assert_eq!(entry.path(), unescape_field(&cols[1]), "case {case_id} path");
                    assert_eq!(flag(&cols[2]), entry.is_directory(), "case {case_id} dir");
                    let expected_date: i64 = cols[3].parse().expect("date");
                    if dos_time {
                        // RAR4 хранит DOS-дату без зоны: `unrar-rs` трактует её в
                        // локальной зоне хоста, golden снят с JVM TZ=UTC — сверяем с
                        // допуском на смещение зоны (бэклог #69).
                        assert!(
                            (entry.date() - expected_date).abs() <= 14 * 3_600_000_i64,
                            "case {case_id} date {} vs {expected_date}",
                            entry.date()
                        );
                    } else {
                        assert_eq!(entry.date(), expected_date, "case {case_id} date");
                    }
                    assert_eq!(entry.size().to_string(), cols[4], "case {case_id} size");
                    let content = if entry.is_directory() {
                        assert_eq!(cols[5], "-");
                        "-".to_owned()
                    } else {
                        let mut data = Vec::new();
                        archive
                            .open_entry(&entry)
                            .expect("stream")
                            .read_to_end(&mut data)
                            .expect("read");
                        hex(&data)
                    };
                    assert_eq!(content, cols[5], "case {case_id} content of {}", entry.path());
                }
                other => panic!("case {case_id}: entry {other:?}"),
            }
        }
        iterator.close().expect("close");
        assert!(expected.next().is_none(), "case {case_id}: extra fixture rows");
    }
}
