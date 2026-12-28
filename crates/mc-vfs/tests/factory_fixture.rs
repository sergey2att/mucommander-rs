//! Golden-фикстуры этапа 4.4 (`docs/fixtures/factory/`): `Credentials`,
//! `AuthException`, `ProxyFile`, `CachedFile` и `FileFactory`/`SchemeRegistry`.
#![forbid(unsafe_code)]
#![allow(non_snake_case)]
// R4: тестовый крейт — expect() допустим.
#![allow(clippy::expect_used)]

use std::collections::BTreeMap;
use std::io::{Cursor, Read, Write};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use mc_io::{RandomAccessRead, RandomAccessWrite};
use mc_testkit::fixture_path;
use mc_vfs::{
    AuthException, AuthenticationType, CachedFile, CredentialStore, Credentials,
    DefaultPathCanonizer, DefaultSchemeHandler, DefaultSchemeParser, DummyFile, File, FileError,
    FileFactory, FileHandle, FileOperation, FilePermissions, FileUrl, PermissionAccess,
    PermissionBits, PermissionType, ProtocolProvider, ProxyFile, SchemeRegistry,
    SimpleFilePermissions,
};

fn fixture_lines(relative: &str) -> Vec<String> {
    let text = std::fs::read_to_string(fixture_path(relative)).expect("read fixture");
    text.lines().filter(|line| !line.starts_with('#')).map(str::to_owned).collect()
}

fn fixture_fields(relative: &str) -> Vec<BTreeMap<String, String>> {
    let lines = fixture_lines(relative);
    let header: Vec<&str> = lines[0].split('\t').collect();
    lines[1..]
        .iter()
        .map(|line| {
            let fields: Vec<&str> = line.split('\t').collect();
            assert_eq!(fields.len(), header.len(), "row width: {line}");
            header
                .iter()
                .zip(fields)
                .map(|(key, value)| ((*key).to_owned(), value.to_owned()))
                .collect()
        })
        .collect()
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

fn field_str(value: &str) -> String {
    field(Some(value))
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

fn input_from_field(value: &str) -> String {
    if value == "<empty>" { String::new() } else { unescape_field(value) }
}

fn flag(value: bool) -> String {
    if value { "1".to_owned() } else { "0".to_owned() }
}

fn registry() -> SchemeRegistry {
    SchemeRegistry::with_builtin_handlers("/home/fixture")
}

fn parse_url(location: &str) -> FileUrl {
    FileUrl::parse(location, &registry()).expect("parse fixture url")
}

fn dummy(location: &str) -> FileHandle {
    FileHandle::new(Arc::new(DummyFile::new(parse_url(location))))
}

#[test]
fn credentials__fixture__matches_java() {
    let rows = fixture_lines("factory/credentials.tsv");
    let header: Vec<&str> = rows[0].split('\t').collect();
    for line in &rows[1..] {
        let cols: Vec<&str> = line.split('\t').collect();
        assert_eq!(cols.len(), header.len());
        let case_id = cols[0];
        let kind = cols[1];
        let login_a = input_from_field(cols[2]);
        let password_a = input_from_field(cols[3]);
        let a = Credentials::new(&login_a, &password_a);
        let mut out = vec![
            case_id.to_owned(),
            kind.to_owned(),
            field(Some(a.login())),
            field(Some(a.password())),
        ];
        if kind == "single" {
            out.push("-".to_owned());
            out.push("-".to_owned());
        } else {
            let login_b = input_from_field(cols[4]);
            let password_b = input_from_field(cols[5]);
            let b = Credentials::new(&login_b, &password_b);
            out.push(field(Some(b.login())));
            out.push(field(Some(b.password())));
            // Проверки пар выполняются после общих полей.
            let expected_equals = cols[9] == "1";
            let expected_sensitive = cols[10] == "1";
            let expected_hash_equal = cols[11] == "1";
            assert_eq!(a == b, expected_equals, "{case_id} equals");
            assert_eq!(
                a.equals_with_password(&b, true),
                expected_sensitive,
                "{case_id} password-sensitive equals"
            );
            assert_eq!(
                a.java_hash_code() == b.java_hash_code(),
                expected_hash_equal,
                "{case_id} hash"
            );
        }
        out.push(field(Some(&a.masked_password())));
        out.push(flag(a.is_empty()));
        out.push(a.java_hash_code().to_string());
        if kind == "single" {
            out.push("-".to_owned());
            out.push("-".to_owned());
            out.push("-".to_owned());
        } else {
            out.push(cols[9].to_owned());
            out.push(cols[10].to_owned());
            out.push(cols[11].to_owned());
        }
        out.push(field(Some(&a.to_string())));
        assert_eq!(out.join("\t"), *line, "{case_id}");
    }
}

#[test]
fn auth_exception__fixture__matches_java() {
    let rows = fixture_fields("factory/auth_exception.tsv");
    for row in rows {
        let case_id = &row["case_id"];
        let location = input_from_field(&row["location"]);
        let url = parse_url(&location);
        let exception = match row["message"].as_str() {
            "-" => AuthException::new(url),
            encoded => AuthException::with_message(url, input_from_field(encoded)),
        };
        let expected_url = input_from_field(&row["url"]);
        let expected_message = match row["message_out"].as_str() {
            "-" => None,
            encoded => Some(input_from_field(encoded)),
        };
        assert_eq!(exception.url().to_string_with(false, false), expected_url, "{case_id}");
        assert_eq!(exception.message(), expected_message.as_deref(), "{case_id}");
    }
}

const PROBE_PERMISSIONS: SimpleFilePermissions = SimpleFilePermissions::with_mask(0o750, 0o770);
const PROBE_CHANGEABLE: SimpleFilePermissions = SimpleFilePermissions::with_mask(0o700, 0o700);

#[derive(Debug)]
struct ProbeFile {
    url: FileUrl,
    parent: Mutex<Option<FileHandle>>,
}

impl ProbeFile {
    const fn new(url: FileUrl) -> Self {
        Self { url, parent: Mutex::new(None) }
    }
}

impl File for ProbeFile {
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn url(&self) -> &FileUrl {
        &self.url
    }

    fn resolve_url(&self, url: FileUrl) -> Result<FileHandle, FileError> {
        Ok(FileHandle::new(Arc::new(Self::new(url))))
    }

    fn resolve_canonical(&self, canonical_location: &str) -> Result<FileHandle, FileError> {
        let url = FileUrl::parse(canonical_location, &registry())?;
        Ok(FileHandle::new(Arc::new(Self::new(url))))
    }

    fn canonical_path(&self) -> String {
        "ftp://host/real/file.txt".to_owned()
    }

    fn is_hidden(&self) -> bool {
        true
    }

    fn can_read(&self) -> bool {
        false
    }

    fn root(&self) -> Result<FileHandle, FileError> {
        Ok(dummy("ftp://host/rootdir"))
    }

    fn is_root(&self) -> bool {
        false
    }

    fn volume(&self) -> Result<FileHandle, FileError> {
        Ok(dummy("ftp://host/volumedir"))
    }

    fn is_file_operation_supported(&self, operation: FileOperation) -> bool {
        matches!(
            operation,
            FileOperation::ReadFile | FileOperation::GetFreeSpace | FileOperation::GetTotalSpace
        )
    }

    fn date(&self) -> i64 {
        1_700_000_000_123
    }

    fn change_date(&self, _last_modified_ms: i64) -> Result<(), FileError> {
        Ok(())
    }

    fn size(&self) -> i64 {
        4321
    }

    fn parent(&self) -> Option<FileHandle> {
        self.parent.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone()
    }

    fn set_parent(&self, parent: Option<FileHandle>) {
        *self.parent.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = parent;
    }

    fn exists(&self) -> bool {
        true
    }

    fn owner(&self) -> Option<&str> {
        Some("owner-name")
    }

    fn can_get_owner(&self) -> bool {
        true
    }

    fn group(&self) -> Option<&str> {
        Some("group-name")
    }

    fn can_get_group(&self) -> bool {
        true
    }

    fn permissions(&self) -> &dyn FilePermissions {
        &PROBE_PERMISSIONS
    }

    fn changeable_permissions(&self) -> &dyn PermissionBits {
        &PROBE_CHANGEABLE
    }

    fn change_permission(
        &self,
        _access: PermissionAccess,
        _permission: PermissionType,
        _enabled: bool,
    ) -> Result<(), FileError> {
        Ok(())
    }

    fn permissions_string(&self) -> String {
        "probe-perms".to_owned()
    }

    fn is_directory(&self) -> bool {
        false
    }

    fn is_archive(&self) -> bool {
        true
    }

    fn is_symlink(&self) -> bool {
        true
    }

    fn is_system(&self) -> bool {
        true
    }

    fn children(&self) -> Result<Vec<FileHandle>, FileError> {
        Ok(Vec::new())
    }

    fn mkdir(&self) -> Result<(), FileError> {
        Ok(())
    }

    fn input_stream(&self) -> Result<Box<dyn Read + Send>, FileError> {
        Ok(Box::new(Cursor::new(vec![1_u8, 2, 3])))
    }

    fn output_stream(&self) -> Result<Box<dyn Write + Send>, FileError> {
        Err(FileError::UnsupportedOperation(FileOperation::WriteFile))
    }

    fn append_output_stream(&self) -> Result<Box<dyn Write + Send>, FileError> {
        Err(FileError::UnsupportedOperation(FileOperation::AppendFile))
    }

    fn random_access_input_stream(&self) -> Result<Box<dyn RandomAccessRead + Send>, FileError> {
        Err(FileError::UnsupportedOperation(FileOperation::RandomReadFile))
    }

    fn random_access_output_stream(&self) -> Result<Box<dyn RandomAccessWrite + Send>, FileError> {
        Err(FileError::UnsupportedOperation(FileOperation::RandomWriteFile))
    }

    fn delete(&self) -> Result<(), FileError> {
        Ok(())
    }

    fn rename_to(&self, _dest: &FileHandle) -> Result<(), FileError> {
        Ok(())
    }

    fn copy_remotely_to(&self, _dest: &FileHandle) -> Result<(), FileError> {
        Ok(())
    }

    fn free_space(&self) -> Result<i64, FileError> {
        Ok(123_456)
    }

    fn total_space(&self) -> Result<i64, FileError> {
        Ok(654_321)
    }
}

fn supported_operations(file: &FileHandle) -> String {
    const OPERATIONS: [FileOperation; 14] = [
        FileOperation::ReadFile,
        FileOperation::RandomReadFile,
        FileOperation::WriteFile,
        FileOperation::AppendFile,
        FileOperation::RandomWriteFile,
        FileOperation::CreateDirectory,
        FileOperation::ListChildren,
        FileOperation::Delete,
        FileOperation::CopyRemotely,
        FileOperation::Rename,
        FileOperation::ChangeDate,
        FileOperation::ChangePermission,
        FileOperation::GetFreeSpace,
        FileOperation::GetTotalSpace,
    ];
    let names: Vec<&str> = OPERATIONS
        .into_iter()
        .filter(|operation| file.is_file_operation_supported(*operation))
        .map(FileOperation::as_str)
        .collect();
    if names.is_empty() { "-".to_owned() } else { names.join(",") }
}

fn url_of_opt(file: Option<FileHandle>) -> Option<String> {
    file.map(|handle| handle.absolute_path())
}

fn proxy_row(
    case_id: &str,
    proxy: &FileHandle,
    probe: &FileHandle,
    expected_ancestor: &FileHandle,
    expected_top_is_probe: bool,
) -> String {
    let permissions = proxy.permissions();
    let columns = vec![
        case_id.to_owned(),
        field_str(&proxy.url().to_string_with(false, false)),
        field_str(proxy.name()),
        field(proxy.extension()),
        field_str(proxy.base_name()),
        field_str(&proxy.absolute_path()),
        field_str(&proxy.canonical_path()),
        field_str(proxy.separator()),
        flag(proxy.is_hidden()),
        flag(proxy.can_read()),
        flag(proxy.is_root()),
        flag(proxy.is_directory() || proxy.is_archive()),
        proxy.date().to_string(),
        proxy.size().to_string(),
        field(url_of_opt(proxy.parent()).as_deref()),
        flag(proxy.exists()),
        field(proxy.owner()),
        flag(proxy.can_get_owner()),
        field(proxy.group()),
        flag(proxy.can_get_group()),
        permissions.int_value().to_string(),
        permissions.mask().int_value().to_string(),
        field_str(&proxy.permissions_string()),
        proxy.changeable_permissions().int_value().to_string(),
        flag(proxy.is_directory()),
        flag(proxy.is_archive()),
        flag(proxy.is_symlink()),
        flag(proxy.is_system()),
        proxy.free_space().expect("free space").to_string(),
        proxy.total_space().expect("total space").to_string(),
        field_str(&proxy.root().expect("root").absolute_path()),
        field_str(&proxy.volume().expect("volume").absolute_path()),
        field_str(&supported_operations(proxy)),
        field_str(&proxy.to_string()),
        flag(proxy == probe),
        flag(proxy.java_hash_code() == probe.java_hash_code()),
        flag(proxy.has_ancestor()),
        flag(proxy.ancestor() == *expected_ancestor),
        flag(proxy.top_ancestor().as_any().is::<ProbeFile>() == expected_top_is_probe),
        flag(proxy.has_ancestor_of::<ProxyFile>()),
        flag(proxy.has_ancestor_of::<ProbeFile>()),
        flag(proxy.has_ancestor_of::<String>()),
    ];
    columns.join("\t")
}

#[test]
fn proxy_file__fixture__matches_java() {
    let rows = fixture_lines("factory/proxy.tsv");
    let header = &rows[0];
    let probe = FileHandle::new(Arc::new(ProbeFile::new(parse_url("ftp://host/dir/file.txt"))));
    let direct = FileHandle::new(Arc::new(ProxyFile::new(probe.clone())));
    let middle = FileHandle::new(Arc::new(ProxyFile::new(probe.clone())));
    let top = FileHandle::new(Arc::new(ProxyFile::new(middle.clone())));

    let direct_row = proxy_row("direct", &direct, &probe, &probe, true);
    let chain_row = proxy_row("chain", &top, &probe, &middle, true);
    for line in &rows[1..] {
        let columns: Vec<&str> = line.split('\t').collect();
        assert_eq!(columns.len(), header.split('\t').count());
        match columns[0] {
            "direct" => assert_eq!(direct_row, *line),
            "chain" => assert_eq!(chain_row, *line),
            other => panic!("unexpected proxy case {other}"),
        }
    }
}

#[test]
fn proxy_file__remaining_delegated_methods__work() {
    let probe = FileHandle::new(Arc::new(ProbeFile::new(parse_url("ftp://host/dir/file.txt"))));
    let proxy = FileHandle::new(Arc::new(ProxyFile::new(probe.clone())));
    assert!(proxy.as_any().is::<ProxyFile>());
    assert!(proxy.proxied_file().is_some());
    let resolved = proxy.resolve_url(parse_url("ftp://host/other")).expect("resolve url");
    assert_eq!(resolved.url().path(), "/other");
    let canonical = proxy.resolve_canonical("ftp://host/real/file.txt").expect("resolve canonical");
    assert_eq!(canonical.url().path(), "/real/file.txt");
    let mut reader = proxy.input_stream_at(1).expect("input stream at");
    let mut data = Vec::new();
    reader.read_to_end(&mut data).expect("read stream");
    assert_eq!(data, vec![2, 3]);
    let mut source = Cursor::new(vec![1_u8, 2]);
    assert!(proxy.copy_stream(&mut source, false, Some(2)).is_err());
    assert!(proxy.mkfile().is_err());
    proxy.post_copy_hook();
    assert!(proxy.supports_millisecond_timestamps());
    assert!(proxy.change_date(5).is_ok());
    let parent = dummy("ftp://host/parentdir");
    proxy.set_parent(Some(parent.clone()));
    assert_eq!(proxy.parent().map(|handle| handle.url().clone()), Some(parent.url().clone()));
    assert!(proxy.change_permission(PermissionAccess::User, PermissionType::Write, true).is_ok());
    assert!(proxy.change_permissions(0o700).is_ok());
    assert_eq!(proxy.children().expect("children").len(), 0);
    assert!(proxy.mkdir().is_ok());
    assert!(proxy.input_stream().is_ok());
    assert!(proxy.output_stream().is_err());
    assert!(proxy.append_output_stream().is_err());
    assert!(proxy.random_access_input_stream().is_err());
    assert!(proxy.random_access_output_stream().is_err());
    assert!(proxy.delete().is_ok());
    assert!(proxy.rename_to(&probe).is_ok());
    assert!(proxy.copy_remotely_to(&probe).is_ok());
    let host_only = FileHandle::new(Arc::new(ProbeFile::new(parse_url("ftp://host"))));
    assert_eq!(host_only.name(), "host");
}

#[derive(Debug)]
struct CountingFixtureFile {
    url: FileUrl,
    name: String,
    calls: Mutex<BTreeMap<&'static str, usize>>,
    parent: FileHandle,
    root: FileHandle,
    volume: FileHandle,
    canonical: FileHandle,
    children: Vec<FileHandle>,
}

impl CountingFixtureFile {
    fn new() -> Self {
        Self {
            url: parse_url("http://host/dir/counted.txt"),
            name: "counted.txt".to_owned(),
            calls: Mutex::new(BTreeMap::new()),
            parent: dummy("http://host/dir"),
            root: dummy("http://host/rootdir"),
            volume: dummy("http://host/volumedir"),
            canonical: dummy("http://host/real/counted.txt"),
            children: vec![dummy("http://host/dir/a.txt"), dummy("http://host/dir/b.txt")],
        }
    }

    fn hit(&self, name: &'static str) {
        *self
            .calls
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .entry(name)
            .or_insert(0) += 1;
    }

    fn hits(&self, name: &str) -> usize {
        self.calls
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(name)
            .copied()
            .unwrap_or(0)
    }
}

impl File for CountingFixtureFile {
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn url(&self) -> &FileUrl {
        &self.url
    }

    fn resolve_url(&self, url: FileUrl) -> Result<FileHandle, FileError> {
        let mut copy = Self::new();
        copy.url = url;
        Ok(FileHandle::new(Arc::new(copy)))
    }

    fn resolve_canonical(&self, _canonical_location: &str) -> Result<FileHandle, FileError> {
        self.hit("getCanonicalFile");
        Ok(self.canonical.clone())
    }

    fn name(&self) -> &str {
        self.hit("getName");
        &self.name
    }

    fn extension(&self) -> Option<&str> {
        self.hit("getExtension");
        Some("txt")
    }

    fn absolute_path(&self) -> String {
        self.hit("getAbsolutePath");
        "http://host/dir/counted.txt".to_owned()
    }

    fn canonical_path(&self) -> String {
        self.hit("getCanonicalPath");
        "http://host/real/counted.txt".to_owned()
    }

    fn is_hidden(&self) -> bool {
        self.hit("isHidden");
        true
    }

    fn root(&self) -> Result<FileHandle, FileError> {
        self.hit("getRoot");
        Ok(self.root.clone())
    }

    fn is_root(&self) -> bool {
        self.hit("isRoot");
        false
    }

    fn volume(&self) -> Result<FileHandle, FileError> {
        self.hit("getVolume");
        Ok(self.volume.clone())
    }

    fn is_file_operation_supported(&self, operation: FileOperation) -> bool {
        matches!(
            operation,
            FileOperation::ReadFile | FileOperation::GetFreeSpace | FileOperation::GetTotalSpace
        )
    }

    fn date(&self) -> i64 {
        self.hit("getDate");
        1_700_000_000_123
    }

    fn change_date(&self, _last_modified_ms: i64) -> Result<(), FileError> {
        Ok(())
    }

    fn size(&self) -> i64 {
        self.hit("getSize");
        42
    }

    fn parent(&self) -> Option<FileHandle> {
        self.hit("getParent");
        Some(self.parent.clone())
    }

    fn set_parent(&self, _parent: Option<FileHandle>) {}

    fn exists(&self) -> bool {
        self.hit("exists");
        true
    }

    fn owner(&self) -> Option<&str> {
        self.hit("getOwner");
        Some("owner-name")
    }

    fn can_get_owner(&self) -> bool {
        true
    }

    fn group(&self) -> Option<&str> {
        self.hit("getGroup");
        Some("group-name")
    }

    fn can_get_group(&self) -> bool {
        true
    }

    fn permissions(&self) -> &dyn FilePermissions {
        self.hit("getPermissions");
        &PROBE_PERMISSIONS
    }

    fn changeable_permissions(&self) -> &dyn PermissionBits {
        self.hit("getChangeablePermissions");
        &PROBE_CHANGEABLE
    }

    fn change_permission(
        &self,
        _access: PermissionAccess,
        _permission: PermissionType,
        _enabled: bool,
    ) -> Result<(), FileError> {
        Ok(())
    }

    fn permissions_string(&self) -> String {
        self.hit("getPermissionsString");
        "cached-perms".to_owned()
    }

    fn is_directory(&self) -> bool {
        self.hit("isDirectory");
        true
    }

    fn is_archive(&self) -> bool {
        self.hit("isArchive");
        false
    }

    fn is_symlink(&self) -> bool {
        self.hit("isSymlink");
        false
    }

    fn is_system(&self) -> bool {
        false
    }

    fn children(&self) -> Result<Vec<FileHandle>, FileError> {
        self.hit("ls");
        Ok(self.children.clone())
    }

    fn mkdir(&self) -> Result<(), FileError> {
        Ok(())
    }

    fn input_stream(&self) -> Result<Box<dyn Read + Send>, FileError> {
        Ok(Box::new(Cursor::new(vec![1_u8, 2, 3])))
    }

    fn output_stream(&self) -> Result<Box<dyn Write + Send>, FileError> {
        Err(FileError::UnsupportedOperation(FileOperation::WriteFile))
    }

    fn append_output_stream(&self) -> Result<Box<dyn Write + Send>, FileError> {
        Err(FileError::UnsupportedOperation(FileOperation::AppendFile))
    }

    fn random_access_input_stream(&self) -> Result<Box<dyn RandomAccessRead + Send>, FileError> {
        Err(FileError::UnsupportedOperation(FileOperation::RandomReadFile))
    }

    fn random_access_output_stream(&self) -> Result<Box<dyn RandomAccessWrite + Send>, FileError> {
        Err(FileError::UnsupportedOperation(FileOperation::RandomWriteFile))
    }

    fn delete(&self) -> Result<(), FileError> {
        Ok(())
    }

    fn rename_to(&self, _dest: &FileHandle) -> Result<(), FileError> {
        Ok(())
    }

    fn copy_remotely_to(&self, _dest: &FileHandle) -> Result<(), FileError> {
        Ok(())
    }

    fn free_space(&self) -> Result<i64, FileError> {
        self.hit("getFreeSpace");
        Ok(1000)
    }

    fn total_space(&self) -> Result<i64, FileError> {
        self.hit("getTotalSpace");
        Ok(2000)
    }
}

fn cached_handle(counting: &Arc<CountingFixtureFile>, recurse: bool) -> FileHandle {
    let underlying: Arc<dyn File> = counting.clone();
    FileHandle::new(Arc::new(CachedFile::new(FileHandle::new(underlying), recurse)))
}

fn cached_method_value(cached: &FileHandle, method: &str) -> String {
    match method {
        "getSize" => cached.size().to_string(),
        "getDate" => cached.date().to_string(),
        "isSymlink" => flag(cached.is_symlink()),
        "isDirectory" => flag(cached.is_directory()),
        "isArchive" => flag(cached.is_archive()),
        "isHidden" => flag(cached.is_hidden()),
        "getName" => cached.name().to_owned(),
        "getExtension" => cached.extension().unwrap_or("-").to_owned(),
        "getAbsolutePath" => cached.absolute_path(),
        "getCanonicalPath" => cached.canonical_path(),
        "getFreeSpace" => cached.free_space().expect("free").to_string(),
        "getTotalSpace" => cached.total_space().expect("total").to_string(),
        "exists" => flag(cached.exists()),
        "getPermissions" => {
            let p = cached.permissions();
            format!("{}/{}", p.int_value(), p.mask().int_value())
        }
        "getPermissionsString" => cached.permissions_string(),
        "getOwner" => cached.owner().unwrap_or("-").to_owned(),
        "getGroup" => cached.group().unwrap_or("-").to_owned(),
        "isRoot" => flag(cached.is_root()),
        "getParent" => cached.parent().map_or_else(|| "-".to_owned(), |p| p.absolute_path()),
        "getRoot" => cached.root().expect("root").absolute_path(),
        "getCanonicalFile" => cached.canonical_file().expect("canonical").absolute_path(),
        "getVolume" => cached.volume().expect("volume").absolute_path(),
        "getBaseName" => cached.base_name().to_owned(),
        "getChangeablePermissions" => cached.changeable_permissions().int_value().to_string(),
        other => panic!("unknown cached method {other}"),
    }
}

fn counter_key(method: &str) -> &str {
    if method == "getBaseName" { "getName" } else { method }
}

#[test]
fn cached_file__fixture__matches_java() {
    let rows = fixture_lines("factory/cached.tsv");
    for line in &rows[1..] {
        let cols: Vec<&str> = line.split('\t').collect();
        let method = cols[1];
        let counting = Arc::new(CountingFixtureFile::new());
        let cached = cached_handle(&counting, false);
        let first_value = cached_method_value(&cached, method);
        let first_calls = counting.hits(counter_key(method));
        let second_value = cached_method_value(&cached, method);
        let second_calls = counting.hits(counter_key(method));
        assert_eq!(first_value, second_value, "{method}");
        let generated = format!(
            "{}\t{}\t{}\t{}\t{}",
            cols[0],
            method,
            field_str(&first_value),
            first_calls,
            second_calls
        );
        assert_eq!(generated, *line, "{method}");
    }

    let rows = fixture_lines("factory/cached_recursion.tsv");
    for line in &rows[1..] {
        let cols: Vec<&str> = line.split('\t').collect();
        let scenario = cols[0];
        let method = cols[1];
        let recursive = scenario == "recursive";
        let counting = Arc::new(CountingFixtureFile::new());
        let cached = cached_handle(&counting, recursive);
        let (value, is_cached, counter) = match method {
            "getParent" => {
                let parent = cached.parent().expect("parent");
                let value = parent.absolute_path();
                let is_cached = parent.has_ancestor();
                let first = counting.hits("getParent");
                let again = cached.parent().expect("parent again");
                assert_eq!(again.absolute_path(), value);
                (value, is_cached, ("getParent", first, counting.hits("getParent")))
            }
            "getRoot" => {
                let root = cached.root().expect("root");
                let value = root.absolute_path();
                let is_cached = root.has_ancestor();
                let first = counting.hits("getRoot");
                let _ = cached.root();
                (value, is_cached, ("getRoot", first, counting.hits("getRoot")))
            }
            "getCanonicalFile" => {
                let canonical = cached.canonical_file().expect("canonical");
                let value = canonical.absolute_path();
                let is_cached = canonical.has_ancestor();
                let first = counting.hits("getCanonicalFile");
                let _ = cached.canonical_file();
                (value, is_cached, ("getCanonicalFile", first, counting.hits("getCanonicalFile")))
            }
            "ls" => {
                let children = cached.children().expect("children");
                let names: Vec<String> =
                    children.iter().map(|child| child.name().to_owned()).collect();
                let value = names.join(",");
                let is_cached = children.iter().all(FileHandle::has_ancestor);
                let first = counting.hits("ls");
                let _ = cached.children();
                (value, is_cached, ("ls", first, counting.hits("ls")))
            }
            other => panic!("unexpected recursion method {other}"),
        };
        let generated = format!(
            "{}\t{}\t{}\t{}\t{}\t{}",
            scenario,
            method,
            field_str(&value),
            flag(is_cached),
            counter.1,
            counter.2
        );
        assert_eq!(generated, *line, "{scenario}/{method}");
    }
}

#[test]
fn cached_file__remaining_methods__delegate() {
    let counting = Arc::new(CountingFixtureFile::new());
    let cached = cached_handle(&counting, false);
    assert!(cached.as_any().is::<CachedFile>());
    assert!(cached.proxied_file().is_some());
    assert!(cached.has_ancestor());
    assert!(cached.ancestor_of::<CachedFile>().is_some());
    assert!(!cached.has_ancestor_of::<ProbeFile>());
    assert_eq!(cached.url().path(), "/dir/counted.txt");
    assert_eq!(
        cached.resolve_url(parse_url("http://host/other")).expect("resolve").url().path(),
        "/other"
    );
    assert_eq!(
        cached.resolve_canonical("http://host/real/counted.txt").expect("canonical").url().path(),
        "/real/counted.txt"
    );
    assert_eq!(cached.separator(), "/");
    assert!(cached.can_read());
    assert!(cached.can_get_owner());
    assert!(cached.can_get_group());
    assert!(!cached.is_system());
    assert!(cached.is_file_operation_supported(FileOperation::ReadFile));
    assert!(!cached.is_file_operation_supported(FileOperation::Rename));
    assert!(cached.change_date(1).is_ok());
    cached.set_parent(Some(dummy("http://host/otherdir")));
    assert!(cached.change_permission(PermissionAccess::User, PermissionType::Write, true).is_ok());
    assert!(cached.change_permissions(0o700).is_ok());
    cached.post_copy_hook();
    assert!(cached.supports_millisecond_timestamps());
    assert!(cached.mkfile().is_err());
    assert!(cached.mkdir().is_ok());
    assert!(cached.input_stream().is_ok());
    assert!(cached.output_stream().is_err());
    assert!(cached.append_output_stream().is_err());
    assert!(cached.random_access_input_stream().is_err());
    assert!(cached.random_access_output_stream().is_err());
    let mut input = Cursor::new(vec![1_u8, 2]);
    assert!(cached.copy_stream(&mut input, false, Some(2)).is_err());
    let mut reader = cached.input_stream_at(1).expect("stream at"); // default: skip
    let mut data = Vec::new();
    reader.read_to_end(&mut data).expect("read");
    assert_eq!(data, vec![2, 3]);
    assert!(cached.delete().is_ok());
    let dest = dummy("http://host/dest");
    assert!(cached.rename_to(&dest).is_ok());
    assert!(cached.copy_remotely_to(&dest).is_ok());
    assert_eq!(cached.free_space().expect("free"), 1000);
    assert_eq!(cached.total_space().expect("total"), 2000);
}

#[derive(Debug, Default)]
struct FixtureProvider {
    calls: AtomicUsize,
}

impl FixtureProvider {
    fn calls(&self) -> usize {
        self.calls.load(Ordering::Relaxed)
    }
}

impl ProtocolProvider for FixtureProvider {
    fn get_file(&self, url: FileUrl) -> Result<FileHandle, FileError> {
        self.calls.fetch_add(1, Ordering::Relaxed);
        Ok(FileHandle::new(Arc::new(DummyFile::new(url))))
    }
}

#[derive(Debug, Default)]
struct FixtureAuthenticator {
    calls: AtomicUsize,
}

impl FixtureAuthenticator {
    fn calls(&self) -> usize {
        self.calls.load(Ordering::Relaxed)
    }
}

impl CredentialStore for FixtureAuthenticator {
    fn authenticate(&self, file_url: &mut FileUrl) {
        self.calls.fetch_add(1, Ordering::Relaxed);
        file_url.set_credentials(Some(Credentials::new("saved-user", "saved-pass")));
        file_url.set_property("authprop", Some("yes"));
    }
}

struct FactoryOutcome {
    status: &'static str,
    error: Option<String>,
    login: Option<String>,
    password: Option<String>,
    property: Option<String>,
    file_url: Option<String>,
    provider_calls: usize,
    auth_calls: usize,
    parent_matches: Option<bool>,
}

fn factory_outcome(
    result: Result<FileHandle, FileError>,
    provider_delta: usize,
    auth_delta: usize,
    parent_matches: Option<bool>,
) -> FactoryOutcome {
    match result {
        Ok(file) => {
            let url = file.url();
            FactoryOutcome {
                status: "ok",
                error: None,
                login: url.login().map(str::to_owned),
                password: url.password().map(str::to_owned),
                property: url.property("authprop").map(str::to_owned),
                file_url: Some(url.to_string_with(false, false)),
                provider_calls: provider_delta,
                auth_calls: auth_delta,
                parent_matches,
            }
        }
        Err(error) => FactoryOutcome {
            status: "err",
            error: Some(error.to_string()),
            login: None,
            password: None,
            property: None,
            file_url: None,
            provider_calls: provider_delta,
            auth_calls: auth_delta,
            parent_matches,
        },
    }
}

fn deltas(provider: &FixtureProvider, auth: &FixtureAuthenticator) -> (usize, usize) {
    (provider.calls(), auth.calls())
}

fn record_outcome(
    actual: &mut BTreeMap<(String, String), String>,
    case_id: &str,
    outcome: &FactoryOutcome,
) {
    let mut insert = |key: &str, value: Option<&str>| {
        actual.insert((case_id.to_owned(), key.to_owned()), field(value));
    };
    insert("status", Some(outcome.status));
    insert("error", outcome.error.as_deref());
    insert("login", outcome.login.as_deref());
    insert("password", outcome.password.as_deref());
    insert("property", outcome.property.as_deref());
    insert("file_url", outcome.file_url.as_deref());
    insert("provider_calls", Some(&outcome.provider_calls.to_string()));
    insert("auth_calls", Some(&outcome.auth_calls.to_string()));
    insert("parent_matches", outcome.parent_matches.map(flag).as_deref());
}

fn run_factory_case(
    actual: &mut BTreeMap<(String, String), String>,
    case_id: &str,
    factory: &SchemeRegistry,
    provider: &Arc<FixtureProvider>,
    authenticator: &Arc<FixtureAuthenticator>,
    action: impl FnOnce(&SchemeRegistry) -> Result<FileHandle, FileError>,
    parent_matches: Option<bool>,
) {
    let before = deltas(provider, authenticator);
    let result = action(factory);
    let provider_delta = provider.calls() - before.0;
    let auth_delta = authenticator.calls() - before.1;
    let outcome = factory_outcome(result, provider_delta, auth_delta, parent_matches);
    record_outcome(actual, case_id, &outcome);
}

#[test]
fn file_factory__fixture__matches_java() {
    let fixture = fixture_fields("factory/file_factory.tsv");
    let mut expected: BTreeMap<(String, String), String> = BTreeMap::new();
    for row in fixture {
        expected.insert((row["case_id"].clone(), row["key"].clone()), row["value"].clone());
    }
    let mut actual: BTreeMap<(String, String), String> = BTreeMap::new();
    let mut record = |case_id: &str, key: &str, value: Option<&str>| {
        actual.insert((case_id.to_owned(), key.to_owned()), field(value));
    };

    let mut factory = FileFactory::with_builtin_handlers("/home/fixture");
    record(
        "protocol_registration",
        "before_registered",
        Some(&flag(factory.is_registered_protocol("Fixture"))),
    );
    let first = Arc::new(FixtureProvider::default());
    let second = Arc::new(FixtureProvider::default());
    record(
        "protocol_registration",
        "old_is_null",
        Some(&flag(factory.register_protocol("FiXtUrE", first.clone()).is_none())),
    );
    record(
        "protocol_registration",
        "registered_lower",
        Some(&flag(factory.is_registered_protocol("fixture"))),
    );
    record(
        "protocol_registration",
        "registered_upper",
        Some(&flag(factory.is_registered_protocol("FIXTURE"))),
    );
    {
        let first_dyn: Arc<dyn ProtocolProvider> = first;
        let provider = factory.protocol_provider("FIXTURE").expect("provider");
        record(
            "protocol_registration",
            "provider_is_first",
            Some(&flag(Arc::ptr_eq(&provider, &first_dyn))),
        );
    }
    record(
        "protocol_registration",
        "in_protocols",
        Some(&flag(factory.protocols().any(|name| name == "fixture"))),
    );
    record(
        "protocol_registration",
        "replace_returns_first",
        Some(&flag(factory.register_protocol("fixture", second.clone()).is_some())),
    );
    {
        let second_dyn: Arc<dyn ProtocolProvider> = second;
        let provider = factory.protocol_provider("fixture").expect("provider");
        record(
            "protocol_registration",
            "provider_is_second",
            Some(&flag(Arc::ptr_eq(&provider, &second_dyn))),
        );
    }
    record(
        "protocol_registration",
        "unregister_returns_second",
        Some(&flag(factory.unregister_protocol("fIxTuRe").is_some())),
    );
    record(
        "protocol_registration",
        "after_unregister",
        Some(&flag(factory.is_registered_protocol("fixture"))),
    );
    record(
        "protocol_registration",
        "in_protocols_after",
        Some(&flag(factory.protocols().any(|name| name == "fixture"))),
    );
    record(
        "protocol_registration",
        "unregister_missing_is_null",
        Some(&flag(factory.unregister_protocol("fixture").is_none())),
    );

    let authenticator = Arc::new(FixtureAuthenticator::default());
    factory.set_default_authenticator(Some(authenticator.clone()));
    let ftp = Arc::new(FixtureProvider::default());
    let http = Arc::new(FixtureProvider::default());
    let nfs = Arc::new(FixtureProvider::default());
    factory.register_protocol("ftp", ftp.clone());
    factory.register_protocol("http", http.clone());
    factory.register_protocol("nfs", nfs.clone());

    run_factory_case(
        &mut actual,
        "auth_required_no_credentials",
        &factory,
        &ftp,
        &authenticator,
        |registry| registry.get_file(&parse_url_with(registry, "ftp://host/s1/path")),
        None,
    );
    run_factory_case(
        &mut actual,
        "auth_optional_no_credentials",
        &factory,
        &http,
        &authenticator,
        |registry| registry.get_file(&parse_url_with(registry, "http://host/s2/path")),
        None,
    );
    run_factory_case(
        &mut actual,
        "no_auth_scheme",
        &factory,
        &nfs,
        &authenticator,
        |registry| registry.get_file(&parse_url_with(registry, "nfs://host/s3/path")),
        None,
    );
    run_factory_case(
        &mut actual,
        "existing_credentials",
        &factory,
        &ftp,
        &authenticator,
        |registry| registry.get_file(&parse_url_with(registry, "ftp://given:pw@host/s4/path")),
        None,
    );
    run_factory_case(
        &mut actual,
        "explicit_null_authenticator",
        &factory,
        &ftp,
        &authenticator,
        |registry| {
            registry.get_file_with(&parse_url_with(registry, "ftp://host/s5/path"), None, None)
        },
        None,
    );
    {
        let case_id = "default_authenticator_null";
        factory.set_default_authenticator(None);
        let url = parse_url_with(&factory, "ftp://host/s6/path");
        run_factory_case(
            &mut actual,
            case_id,
            &factory,
            &ftp,
            &authenticator,
            |registry| registry.get_file(&url),
            None,
        );
        factory.set_default_authenticator(Some(authenticator.clone()));
    }
    {
        let case_id = "parent";
        let url = parse_url_with(&factory, "ftp://host/s7/path");
        let parent = dummy("ftp://host/parentdir");
        let before = deltas(&ftp, &authenticator);
        let result = factory.get_file_with_parent(&url, Some(&parent));
        let parent_matches = result.as_ref().ok().map(|file| {
            file.parent().map(|found| found.url().clone()) == Some(parent.url().clone())
        });
        let outcome = factory_outcome(
            result,
            ftp.calls() - before.0,
            authenticator.calls() - before.1,
            parent_matches,
        );
        record_outcome(&mut actual, case_id, &outcome);
    }
    {
        let case_id = "local_file_skips_auth";
        factory.register(
            mc_vfs::protocol::FILE,
            Arc::new(DefaultSchemeHandler::with_settings(
                Arc::new(DefaultSchemeParser::with_canonizer(
                    Arc::new(DefaultPathCanonizer::new("/", None)),
                    false,
                )),
                -1,
                "/",
                AuthenticationType::AuthenticationRequired,
                None,
            )),
        );
        let local = Arc::new(FixtureProvider::default());
        factory.register_protocol(mc_vfs::protocol::FILE, local.clone());
        let url = parse_url_with(&factory, "file:///tmp/factory-local");
        run_factory_case(
            &mut actual,
            case_id,
            &factory,
            &local,
            &authenticator,
            |registry| registry.get_file(&url),
            None,
        );
    }
    {
        let case_id = "unknown_protocol";
        let url = parse_url_with(&factory, "nosuch://host/s8/path");
        let before_auth = authenticator.calls();
        let result = factory.get_file(&url);
        let outcome = factory_outcome(result, 0, authenticator.calls() - before_auth, None);
        record_outcome(&mut actual, case_id, &outcome);
    }

    assert_eq!(actual, expected);
}

fn parse_url_with(registry: &SchemeRegistry, location: &str) -> FileUrl {
    FileUrl::parse(location, registry).expect("parse url")
}
