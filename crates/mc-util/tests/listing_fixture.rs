//! Example consumer of the `listing` golden fixture captured from the Java original.
//!
//! Rebuilds the `docs/fixtures/listing/tree.tsv` tree with `std::fs`, lists it with the
//! same semantics as `LocalFile.ls()` + `AbstractFile` attributes (user rwx bits only,
//! Java `String.compareTo` order), and compares the result byte-for-byte with
//! `docs/fixtures/listing/listing.tsv`. This is the stage 0.3 smoke check that the
//! fixture infrastructure works end-to-end.
#![cfg(unix)]
#![forbid(unsafe_code)]
#![allow(non_snake_case)]
// R4: тестовый крейт — expect() допустим.
#![allow(clippy::expect_used)]

use mc_testkit::{TempDir, fixture_path};
use std::cmp::Reverse;
use std::fmt::Write as _;
use std::fs::{self, File, FileTimes, Permissions};
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::Path;
use std::time::{Duration, UNIX_EPOCH};

struct TreeRow {
    path: String,
    kind: String,
    mode: u32,
    mtime_ms: Option<u64>,
    content_or_target: String,
}

fn parse_tree() -> Vec<TreeRow> {
    let text = fs::read_to_string(fixture_path("listing/tree.tsv")).expect("read tree.tsv");
    text.lines()
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .skip(1)
        .map(|line| {
            let cols: Vec<&str> = line.split('\t').collect();
            assert_eq!(cols.len(), 5, "tree.tsv row: {line}");
            TreeRow {
                path: cols[0].to_owned(),
                kind: cols[1].to_owned(),
                mode: u32::from_str_radix(cols[2], 8).expect("octal mode"),
                mtime_ms: if cols[3] == "-" { None } else { Some(cols[3].parse().expect("mtime")) },
                content_or_target: cols[4].to_owned(),
            }
        })
        .collect()
}

fn set_mtime(path: &Path, millis: u64) {
    let file = File::open(path).expect("open path for set_times");
    let time = UNIX_EPOCH + Duration::from_millis(millis);
    file.set_times(FileTimes::new().set_modified(time)).expect("set mtime");
}

fn build_tree(root: &Path, rows: &[TreeRow]) {
    for row in rows {
        if row.kind == "dir" {
            fs::create_dir_all(root.join(&row.path)).expect("create dir");
        }
    }
    for row in rows {
        if row.kind == "file" {
            let path = root.join(&row.path);
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent).expect("create parent dir");
            }
            let content =
                if row.content_or_target == "-" { "" } else { row.content_or_target.as_str() };
            fs::write(&path, content).expect("write file");
        }
    }
    for row in rows {
        if row.kind == "symlink" {
            symlink(&row.content_or_target, root.join(&row.path)).expect("create symlink");
        }
    }
    for row in rows {
        if row.kind == "file" {
            if let Some(millis) = row.mtime_ms {
                set_mtime(&root.join(&row.path), millis);
            }
        }
    }
    let mut dirs: Vec<&TreeRow> = rows.iter().filter(|row| row.kind == "dir").collect();
    dirs.sort_by_key(|row| Reverse(row.path.len()));
    for row in dirs {
        if let Some(millis) = row.mtime_ms {
            set_mtime(&root.join(&row.path), millis);
        }
    }
    for row in rows {
        if row.kind != "symlink" {
            fs::set_permissions(root.join(&row.path), Permissions::from_mode(row.mode))
                .expect("set mode");
        }
    }
}

fn utf16_key(name: &str) -> Vec<u16> {
    name.encode_utf16().collect()
}

fn format_local_permissions(is_dir: bool, is_symlink: bool, mode: u32) -> String {
    let prefix = if is_symlink {
        'l'
    } else if is_dir {
        'd'
    } else {
        '-'
    };
    let mut out = String::with_capacity(4);
    out.push(prefix);
    for (mask, ch) in [(0o400, 'r'), (0o200, 'w'), (0o100, 'x')] {
        out.push(if mode & mask != 0 { ch } else { '-' });
    }
    out
}

fn list_tsv(root: &Path) -> String {
    let mut entries: Vec<(String, std::path::PathBuf)> = fs::read_dir(root)
        .expect("read fixture dir")
        .map(|entry| {
            let entry = entry.expect("read entry");
            let name = entry.file_name().into_string().expect("utf8 fixture name");
            (name, entry.path())
        })
        .collect();
    entries.sort_by_key(|entry| utf16_key(&entry.0));

    let mut out = String::from(
        "name\tdir\tsymlink\thidden\texists\tsize\tdate_ms\tperms\tperm_int\tperm_mask\n",
    );
    for (name, path) in entries {
        let metadata = fs::metadata(&path).expect("follow symlink metadata");
        let link_metadata = fs::symlink_metadata(&path).expect("lstat metadata");
        let is_dir = metadata.is_dir();
        let is_symlink = link_metadata.file_type().is_symlink();
        let hidden = name.starts_with('.');
        let exists = path.exists();
        let size = if is_dir { "-".to_owned() } else { metadata.len().to_string() };
        let date_ms = metadata
            .modified()
            .expect("mtime")
            .duration_since(UNIX_EPOCH)
            .expect("mtime after epoch")
            .as_millis();
        let mode = metadata.permissions().mode() & 0o700;
        let perms = format_local_permissions(is_dir, is_symlink, mode);
        writeln!(
            out,
            "{name}\t{}\t{}\t{}\t{}\t{size}\t{date_ms}\t{perms}\t{mode:04o}\t0700",
            u8::from(is_dir),
            u8::from(is_symlink),
            u8::from(hidden),
            u8::from(exists),
        )
        .expect("write TSV row");
    }
    out
}

#[test]
fn listing_fixture__rebuilt_tree__matches_java_golden() {
    let rows = parse_tree();
    let dir = TempDir::new("listing-fixture").expect("create temp dir");
    build_tree(dir.path(), &rows);
    let actual = list_tsv(dir.path());

    let golden = fs::read_to_string(fixture_path("listing/listing.tsv")).expect("read listing.tsv");
    let expected =
        golden.lines().filter(|line| !line.starts_with('#')).collect::<Vec<_>>().join("\n") + "\n";
    assert_eq!(actual, expected);
}
