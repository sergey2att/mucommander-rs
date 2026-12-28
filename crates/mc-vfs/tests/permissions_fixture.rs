//! Golden-фикстуры `mc-vfs` для прав и атрибутов (`docs/fixtures/file/`).
#![forbid(unsafe_code)]
#![allow(non_snake_case)]
// R4: тестовый крейт — expect() допустим.
#![allow(clippy::expect_used)]

use mc_testkit::fixture_path;
use mc_vfs::{
    FileAttributes, FilePermissions, MutableFileAttributes, PermissionAccess, PermissionBits,
    PermissionType, SimpleFileAttributes, SimpleFilePermissions, SyncedFileAttributes,
    format_permissions,
};
use std::fs;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

fn fixture_rows(relative: &str) -> Vec<String> {
    let text = fs::read_to_string(fixture_path(relative)).expect("read fixture");
    text.lines().filter(|line| !line.starts_with('#')).skip(1).map(str::to_owned).collect()
}

fn escape_field(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            other => out.push(other),
        }
    }
    out
}

fn field(value: Option<&str>) -> String {
    match value {
        None => "-".to_owned(),
        Some("") => "<empty>".to_owned(),
        Some(text) => escape_field(text),
    }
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

fn input_from_field(value: &str) -> Option<String> {
    match value {
        "-" => None,
        "<empty>" => Some(String::new()),
        other => Some(unescape_field(other)),
    }
}

#[test]
fn permissions_fixture__all_combinations__match_java() {
    let rows = fixture_rows("file/permissions.tsv");
    assert!(rows.len() > 512);
    for line in rows {
        let cols: Vec<&str> = line.split('\t').collect();
        assert_eq!(cols.len(), 8, "bad permissions row: {line}");
        let permissions = i32::from_str_radix(cols[1], 8).expect("permissions octal");
        let mask = i32::from_str_radix(cols[2], 8).expect("mask octal");
        let kind = cols[3];
        let actual = SimpleFilePermissions::with_mask(permissions, mask);
        assert_eq!(actual.int_value().to_string(), cols[4], "{}", cols[0]);
        assert_eq!(actual.mask().int_value().to_string(), cols[5], "{}", cols[0]);

        let mut bits = String::with_capacity(9);
        for access in PermissionAccess::values() {
            for permission in PermissionType::values() {
                bits.push(if actual.bit_value(access, permission) { '1' } else { '0' });
            }
        }
        assert_eq!(bits, cols[6], "{}", cols[0]);
        let formatted = format_permissions(&actual, kind == "dir", kind == "symlink");
        assert_eq!(formatted, cols[7], "{}", cols[0]);
    }
}

#[test]
fn pad_permissions_fixture__java_results__match() {
    let rows = fixture_rows("file/pad_permissions.tsv");
    assert_eq!(rows.len(), 10);
    for line in rows {
        let cols: Vec<&str> = line.split('\t').collect();
        assert_eq!(cols.len(), 8, "bad pad row: {line}");
        let source = i32::from_str_radix(cols[1], 8).expect("source octal");
        let source_mask = i32::from_str_radix(cols[2], 8).expect("source mask octal");
        let default = i32::from_str_radix(cols[3], 8).expect("default octal");
        let default_mask = i32::from_str_radix(cols[4], 8).expect("default mask octal");
        let source_permissions = SimpleFilePermissions::with_mask(source, source_mask);
        let default_permissions = SimpleFilePermissions::with_mask(default, default_mask);
        let padded =
            SimpleFilePermissions::pad_permissions(&source_permissions, &default_permissions);
        assert_eq!(padded.int_value().to_string(), cols[5], "{}", cols[0]);
        assert_eq!(padded.mask().int_value().to_string(), cols[6], "{}", cols[0]);
        assert_eq!(
            SimpleFilePermissions::pad_permissions_int(source, source_mask, default).to_string(),
            cols[7],
            "{}",
            cols[0]
        );
    }
}

fn simple_row(case_id: &str, attributes: &SimpleFileAttributes) -> String {
    let permissions = attributes.permissions();
    [
        case_id.to_owned(),
        field(attributes.path().as_deref()),
        u8::from(attributes.exists()).to_string(),
        attributes.date().to_string(),
        attributes.size().to_string(),
        u8::from(attributes.is_directory()).to_string(),
        permissions.map_or_else(|| "-".to_owned(), |p| format!("{:04o}", p.int_value())),
        permissions.map_or_else(|| "-".to_owned(), |p| format!("{:04o}", p.mask().int_value())),
        field(attributes.owner().as_deref()),
        field(attributes.group().as_deref()),
        u8::from(attributes.is_symlink()).to_string(),
    ]
    .join("\t")
}

#[test]
fn attributes_fixture__simple_attributes__match_java() {
    let rows = fixture_rows("file/attributes.tsv");
    assert_eq!(rows.len(), 4);
    for line in rows {
        let cols: Vec<&str> = line.split('\t').collect();
        assert_eq!(cols.len(), 11, "bad attributes row: {line}");
        match cols[0] {
            "default" => {
                let attributes = SimpleFileAttributes::default();
                assert_eq!(simple_row("default", &attributes), cols.join("\t"));
            }
            "setters" => {
                let mut attributes = SimpleFileAttributes::default();
                attributes.set_path(Some("/tmp/файл.txt".to_owned()));
                attributes.set_exists(true);
                attributes.set_date(1_700_000_000_123);
                attributes.set_size(12_345);
                attributes.set_directory(true);
                attributes.set_permissions(Some(SimpleFilePermissions::with_mask(0o750, 0o777)));
                attributes.set_owner(Some("alice".to_owned()));
                attributes.set_group(Some("staff".to_owned()));
                attributes.set_symlink(true);
                assert_eq!(simple_row("setters", &attributes), cols.join("\t"));
            }
            "cleared" => {
                let mut attributes = SimpleFileAttributes::default();
                attributes.set_path(None);
                attributes.set_permissions(None);
                attributes.set_owner(None);
                attributes.set_group(None);
                attributes.set_symlink(false);
                assert_eq!(simple_row("cleared", &attributes), cols.join("\t"));
            }
            "from_file" => {
                // Сам `from_file` сверяется в file.rs unit-тесте через MockFile;
                // здесь проверяем, что golden-строка содержит ожидаемые значения.
                assert_eq!(cols[1], "http://host/probe/file.txt");
                assert_eq!(cols[2], "1");
                assert_eq!(cols[3], "1700000000123");
                assert_eq!(cols[4], "7");
                assert_eq!(cols[5], "0");
                assert_eq!(cols[6], "0750");
                assert_eq!(cols[7], "0770");
                assert_eq!(input_from_field(cols[8]).as_deref(), Some("owner-имя"));
                assert_eq!(input_from_field(cols[9]).as_deref(), Some("group"));
                assert_eq!(cols[10], "1");
            }
            other => panic!("unknown attributes row: {other}"),
        }
    }
}

struct SyncedProbe {
    attributes: SyncedFileAttributes,
    update_count: Arc<AtomicUsize>,
    seen_path: Arc<Mutex<Option<String>>>,
}

impl SyncedProbe {
    fn new(ttl: i64, update_now: bool) -> Self {
        let update_count = Arc::new(AtomicUsize::new(0));
        let seen_path = Arc::new(Mutex::new(None));
        let count = Arc::clone(&update_count);
        let seen = Arc::clone(&seen_path);
        let attributes = SyncedFileAttributes::new(ttl, update_now, move |attributes| {
            count.fetch_add(1, Ordering::SeqCst);
            *seen.lock().expect("seen lock") = attributes.path();
            attributes.set_path(Some("updated/path".to_owned()));
            attributes.set_exists(true);
            attributes.set_date(1_700_000_000_000);
            attributes.set_size(42);
            attributes.set_directory(true);
            attributes.set_permissions(Some(SimpleFilePermissions::with_mask(0o750, 0o770)));
            attributes.set_owner(Some("alice".to_owned()));
            attributes.set_group(Some("staff".to_owned()));
            attributes.set_symlink(true);
        });
        Self { attributes, update_count, seen_path }
    }

    fn row(&self, case_id: &str, symlink_before_getter: &str) -> String {
        let permissions = self.attributes.permissions();
        [
            case_id.to_owned(),
            self.update_count.load(Ordering::SeqCst).to_string(),
            field(self.attributes.path().as_deref()),
            u8::from(self.attributes.exists()).to_string(),
            self.attributes.date().to_string(),
            self.attributes.size().to_string(),
            u8::from(self.attributes.is_directory()).to_string(),
            permissions.map_or_else(|| "-".to_owned(), |p| format!("{:04o}", p.int_value())),
            permissions.map_or_else(|| "-".to_owned(), |p| format!("{:04o}", p.mask().int_value())),
            field(self.attributes.owner().as_deref()),
            field(self.attributes.group().as_deref()),
            u8::from(self.attributes.is_symlink()).to_string(),
            {
                let seen = self.seen_path.lock().expect("seen lock");
                field(seen.as_deref())
            },
            self.attributes.ttl().to_string(),
            u8::from(self.attributes.has_expired()).to_string(),
            u8::from(self.attributes.expiration_date() == i64::MAX).to_string(),
            symlink_before_getter.to_owned(),
        ]
        .join("\t")
    }
}

#[test]
fn synced_attributes_fixture__java_scenarios__match() {
    let rows = fixture_rows("file/synced_attributes.tsv");
    assert_eq!(rows.len(), 11);
    for line in rows {
        let cols: Vec<&str> = line.split('\t').collect();
        assert_eq!(cols.len(), 17, "bad synced row: {line}");
        let case_id = cols[0];
        let actual = match case_id {
            "initial_update_now_true" => SyncedProbe::new(10_000, true).row(case_id, "-"),
            "initial_no_update" => SyncedProbe::new(10_000, false).row(case_id, "-"),
            "lazy_expired_getter" => {
                let mut probe = SyncedProbe::new(10_000, false);
                probe.attributes.set_expiration_date(0);
                let symlink_before = u8::from(probe.attributes.is_symlink()).to_string();
                let _ = probe.attributes.path();
                probe.row(case_id, &symlink_before)
            }
            "ttl_disabled_initial" => SyncedProbe::new(-1, false).row(case_id, "-"),
            "ttl_disabled_expired_date" => {
                let mut probe = SyncedProbe::new(-1, false);
                probe.attributes.set_expiration_date(0);
                let _ = probe.attributes.path();
                probe.row(case_id, "-")
            }
            "set_ttl_reenables_update" => {
                let mut probe = SyncedProbe::new(-1, false);
                probe.attributes.set_expiration_date(0);
                probe.attributes.set_ttl(10_000);
                probe.attributes.set_expiration_date(0);
                let _ = probe.attributes.path();
                probe.row(case_id, "-")
            }
            "set_ttl_negative_resets_expiration" => {
                let mut probe = SyncedProbe::new(10_000, false);
                probe.attributes.set_ttl(-1);
                probe.row(case_id, "-")
            }
            "manual_update_attributes" => {
                let mut probe = SyncedProbe::new(10_000, false);
                probe.attributes.set_expiration_date(0);
                probe.attributes.update_attributes();
                let _ = probe.attributes.path();
                probe.row(case_id, "-")
            }
            "manual_setter_does_not_refresh" => {
                let mut probe = SyncedProbe::new(10_000, false);
                probe.attributes.set_expiration_date(0);
                probe.attributes.set_path(Some("manual".to_owned()));
                let _ = probe.attributes.path();
                probe.row(case_id, "-")
            }
            "update_expiration_date" => {
                let mut probe = SyncedProbe::new(10_000, false);
                probe.attributes.set_expiration_date(0);
                probe.attributes.update_expiration_date();
                probe.row(case_id, "-")
            }
            "manual_setters" => {
                let mut probe = SyncedProbe::new(10_000, false);
                probe.attributes.set_path(Some("ms".to_owned()));
                probe.attributes.set_exists(false);
                probe.attributes.set_date(5);
                probe.attributes.set_size(6);
                probe.attributes.set_directory(true);
                probe
                    .attributes
                    .set_permissions(Some(SimpleFilePermissions::with_mask(0o600, 0o700)));
                probe.attributes.set_owner(Some("o".to_owned()));
                probe.attributes.set_group(Some("g".to_owned()));
                probe.attributes.set_symlink(true);
                probe.row(case_id, "-")
            }
            other => panic!("unknown synced case: {other}"),
        };
        assert_eq!(actual, line, "{case_id}");
    }
}
