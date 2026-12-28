//! Операции над путями и разрешение пункта назначения (`PathUtils`
//! Java-оригинала).
//!
//! Функции повторяют семантику `com.mucommander.commons.file.util.PathUtils`:
//! обрезка одного ведущего/завершающего разделителя, сравнение путей без учёта
//! завершающего разделителя, Java-совместимый хеш пути, удаление ведущих
//! фрагментов и глубина пути. [`resolve_destination`] разбирает введённый
//! пользователем путь (абсолютный или относительно базового каталога) в файл и
//! [`DestinationType`].
//!
//! Отличия от Java-оригинала:
//!
//! - глобальной фабрики `FileFactory` нет: реестр [`SchemeRegistry`]
//!   передаётся явно; ошибки разбора/создания файла дают `None`, как `null` в
//!   Java;
//! - `resolveDestination(String, AbstractFile, AbstractFile)` назван
//!   [`resolve_destination_with_parent`] (в Rust нет перегрузок);
//! - Java-операции над индексами символов (`removeLeadingFragments`,
//!   `getDepth`) работают с `char` (BMP совпадает с UTF-16 code unit; для
//!   не-BMP символов порядок может отличаться от Java).

use crate::file::FileHandle;
use crate::file_url::{FileUrl, java_string_hash};
use crate::scheme::SchemeRegistry;

/// Тип разрешённого пункта назначения (`DestinationType` Java-оригинала).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DestinationType {
    /// Существующий каталог (обычный или просматриваемый архив).
    ExistingFolder,
    /// Существующий обычный файл.
    ExistingFile,
    /// Несуществующий файл, родительский каталог которого существует.
    NewFile,
}

impl DestinationType {
    /// Имя константы Java-оригинала (`EXISTING_FOLDER`, …).
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ExistingFolder => "EXISTING_FOLDER",
            Self::ExistingFile => "EXISTING_FILE",
            Self::NewFile => "NEW_FILE",
        }
    }
}

/// Результат разрешения пути (`PathUtils.ResolvedDestination`).
#[derive(Debug, Clone)]
pub struct ResolvedDestination {
    file: FileHandle,
    folder: FileHandle,
    kind: DestinationType,
}

impl ResolvedDestination {
    const fn new(file: FileHandle, kind: DestinationType, folder: FileHandle) -> Self {
        Self { file, folder, kind }
    }

    /// Разрешённый файл назначения (может не существовать).
    #[must_use]
    pub const fn destination_file(&self) -> &FileHandle {
        &self.file
    }

    /// Каталог назначения: сам файл для [`DestinationType::ExistingFolder`],
    /// иначе его родитель.
    #[must_use]
    pub const fn destination_folder(&self) -> &FileHandle {
        &self.folder
    }

    /// Тип разрешённого назначения.
    #[must_use]
    pub const fn destination_type(&self) -> DestinationType {
        self.kind
    }
}

/// Удаляет один ведущий разделитель (`/` или `\`) (`PathUtils.removeLeadingSeparator`).
#[must_use]
pub fn remove_leading_separator(path: &str) -> &str {
    path.strip_prefix(['/', '\\']).unwrap_or(path)
}

/// Удаляет один ведущий разделитель `separator` (`PathUtils.removeLeadingSeparator(String, String)`).
#[must_use]
pub fn remove_leading_separator_with<'a>(path: &'a str, separator: &str) -> &'a str {
    path.strip_prefix(separator).unwrap_or(path)
}

/// Удаляет один завершающий разделитель (`/` или `\`) (`PathUtils.removeTrailingSeparator`).
#[must_use]
pub fn remove_trailing_separator(path: &str) -> &str {
    let bytes = path.as_bytes();
    match bytes.last() {
        Some(b'/' | b'\\') => &path[..path.len() - 1],
        _ => path,
    }
}

/// Удаляет один завершающий разделитель `separator` (`PathUtils.removeTrailingSeparator(String, String)`).
#[must_use]
pub fn remove_trailing_separator_with<'a>(path: &'a str, separator: &str) -> &'a str {
    path.strip_suffix(separator).unwrap_or(path)
}

/// Сравнивает пути без учёта одного завершающего разделителя
/// (`PathUtils.pathEquals`); `None` соответствует `null` и равен только `None`.
#[must_use]
pub fn path_equals(path1: Option<&str>, path2: Option<&str>, separator: &str) -> bool {
    match (path1, path2) {
        (None, None) => true,
        (Some(first), Some(second)) => {
            if first == second {
                return true;
            }
            if let Some(stripped) = first.strip_suffix(separator)
                && stripped == second
            {
                return true;
            }
            if let Some(stripped) = second.strip_suffix(separator)
                && stripped == first
            {
                return true;
            }
            false
        }
        (None, Some(_)) | (Some(_), None) => false,
    }
}

/// Java-совместимый `hashCode` пути, не зависящий от завершающего разделителя
/// (`PathUtils.getPathHashCode`).
#[must_use]
pub fn get_path_hash_code(path: &str, separator: &str) -> i32 {
    java_string_hash(path.strip_suffix(separator).unwrap_or(path))
}

/// Удаляет `nb_fragments` ведущих фрагментов пути и возвращает остаток без
/// ведущего разделителя (`PathUtils.removeLeadingFragments`).
#[must_use]
pub fn remove_leading_fragments(path: &str, separator: &str, nb_fragments: i32) -> String {
    let path: Vec<char> = remove_leading_separator_with(path, separator).chars().collect();
    if nb_fragments == 0 {
        return path.into_iter().collect();
    }

    let sep: Vec<char> = separator.chars().collect();
    let mut pos: Option<usize> = None;
    let mut search_from = 0_usize;
    for _ in 0..nb_fragments.max(0) {
        let Some(found) = find_chars(&path, &sep, search_from) else {
            pos = None;
            break;
        };
        pos = Some(found);
        search_from = found + 1;
    }

    // С пустым разделителем позиция может оказаться за концом пути (Java здесь
    // бросает `StringIndexOutOfBoundsException`) — это тоже пустой остаток.
    pos.and_then(|position| path.get(position + 1..))
        .map_or_else(String::new, |rest| rest.iter().collect())
}

/// Глубина пути по числу разделителей без крайних (`PathUtils.getDepth`).
#[must_use]
pub fn get_depth(path: &str, separator: &str) -> i32 {
    let path: Vec<char> = path.chars().collect();
    let sep: Vec<char> = separator.chars().collect();
    if path.is_empty() || path == sep {
        return 0;
    }

    let mut depth = 1_i32;
    let mut pos = usize::from(path.starts_with(&sep));
    loop {
        let from = pos.saturating_add(1);
        if from > path.len() {
            break;
        }
        let Some(found) = find_chars(&path, &sep, from) else {
            break;
        };
        depth = depth.saturating_add(1);
        pos = found;
    }

    if path.ends_with(&sep) {
        depth -= 1;
    }
    depth
}

/// Ищет `needle` в `haystack`, начиная с `from` (семантика `String.indexOf`).
fn find_chars(haystack: &[char], needle: &[char], from: usize) -> Option<usize> {
    if from > haystack.len() {
        return None;
    }
    if needle.is_empty() {
        return Some(from);
    }
    haystack[from..].windows(needle.len()).position(|window| window == needle).map(|i| i + from)
}

/// Разрешает путь назначения относительно `base_folder`
/// (`PathUtils.resolveDestination(String, AbstractFile)`).
///
/// Возвращает `None`, если путь не абсолютный и базовый каталог не задан, не
/// разбирается в URL, файл не создаётся провайдером или родительский каталог
/// не существует.
#[must_use]
pub fn resolve_destination(
    registry: &SchemeRegistry,
    dest_path: &str,
    base_folder: Option<&FileHandle>,
) -> Option<ResolvedDestination> {
    resolve_destination_with_parent(registry, dest_path, base_folder, None)
}

/// Полная форма [`resolve_destination`] с необязательным заранее известным
/// родителем (`PathUtils.resolveDestination(String, AbstractFile, AbstractFile)`).
#[must_use]
pub fn resolve_destination_with_parent(
    registry: &SchemeRegistry,
    dest_path: &str,
    base_folder: Option<&FileHandle>,
    parent: Option<&FileHandle>,
) -> Option<ResolvedDestination> {
    let dest_url = match FileUrl::parse(dest_path, registry) {
        Ok(url) => url,
        Err(_) => relative_destination_url(registry, dest_path, base_folder)?,
    };

    let dest_file = registry.get_file(&dest_url).ok()?;
    let dest_exists = dest_file.exists();
    if dest_exists
        && (dest_file.is_directory()
            || (dest_path.ends_with(dest_file.separator()) && dest_file.is_browsable()))
    {
        return Some(ResolvedDestination::new(
            dest_file.clone(),
            DestinationType::ExistingFolder,
            dest_file,
        ));
    }

    let dest_parent = dest_file.parent()?;
    if let Some(parent) = parent
        && dest_file.parent().as_ref() == Some(parent)
    {
        dest_file.set_parent(Some(parent.clone()));
    }
    if !dest_parent.exists() {
        return None;
    }

    let kind = if dest_exists { DestinationType::ExistingFile } else { DestinationType::NewFile };
    Some(ResolvedDestination::new(dest_file, kind, dest_parent))
}

/// Строит URL относительного пути поверх URL базового каталога и заново
/// разбирает его, чтобы канонизировать `.`, `..` и `~`.
fn relative_destination_url(
    registry: &SchemeRegistry,
    dest_path: &str,
    base_folder: Option<&FileHandle>,
) -> Option<FileUrl> {
    let base = base_folder?;
    let separator = base.separator();
    let base_url = base.url();
    let mut url = base_url.clone();
    let base_path = url.path().to_owned();
    if !dest_path.is_empty() {
        let mut combined =
            String::with_capacity(base_path.len() + separator.len() + dest_path.len());
        combined.push_str(&base_path);
        if !base_path.ends_with(separator) {
            combined.push_str(separator);
        }
        combined.push_str(dest_path);
        url.set_path(&combined);
    }

    let mut dest_url = FileUrl::parse(&url.to_string_with(false, false), registry).ok()?;
    dest_url.set_credentials(base_url.credentials().cloned());
    dest_url.import_properties(base_url);
    Some(dest_url)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::FileError;
    use crate::factory::ProtocolProvider;
    use crate::file::DummyFile;
    use crate::test_support::CountingFile;
    use std::collections::BTreeMap;
    use std::sync::Arc;

    fn registry() -> SchemeRegistry {
        SchemeRegistry::with_builtin_handlers("/home/fixture")
    }

    #[test]
    fn remove_leading_fragments__empty_separator_past_end__returns_empty() {
        assert_eq!(remove_leading_fragments("\n", "", 2), "");
        assert_eq!(remove_leading_fragments("", "", 1), "");
        assert_eq!(remove_leading_fragments("abc", "", 2), "c");
    }

    #[test]
    fn destination_type__as_str__matches_java_names() {
        assert_eq!(DestinationType::ExistingFolder.as_str(), "EXISTING_FOLDER");
        assert_eq!(DestinationType::ExistingFile.as_str(), "EXISTING_FILE");
        assert_eq!(DestinationType::NewFile.as_str(), "NEW_FILE");
    }

    #[test]
    fn remove_leading_separator__slash_backslash_and_plain__removes_one() {
        assert_eq!(remove_leading_separator("/home"), "home");
        assert_eq!(remove_leading_separator("\\\\server"), "\\server");
        assert_eq!(remove_leading_separator("//home"), "/home");
        assert_eq!(remove_leading_separator("home"), "home");
        assert_eq!(remove_leading_separator(""), "");
    }

    #[test]
    fn remove_leading_separator_with__separator__removes_one_prefix() {
        assert_eq!(remove_leading_separator_with("/home/", "/"), "home/");
        assert_eq!(remove_leading_separator_with("/home/", "\\"), "/home/");
        assert_eq!(remove_leading_separator_with("--home--", "--"), "home--");
        assert_eq!(remove_leading_separator_with("--", "--"), "");
        assert_eq!(remove_leading_separator_with("home", "--"), "home");
    }

    #[test]
    fn remove_trailing_separator__slash_backslash_and_plain__removes_one() {
        assert_eq!(remove_trailing_separator("/home/"), "/home");
        assert_eq!(remove_trailing_separator("C:\\home\\"), "C:\\home");
        assert_eq!(remove_trailing_separator("/home"), "/home");
        assert_eq!(remove_trailing_separator(""), "");
        assert_eq!(remove_trailing_separator("т"), "т");
    }

    #[test]
    fn remove_trailing_separator_with__separator__removes_one_suffix() {
        assert_eq!(remove_trailing_separator_with("/home/", "/"), "/home");
        assert_eq!(remove_trailing_separator_with("/home/", "\\"), "/home/");
        assert_eq!(remove_trailing_separator_with("--home--", "--"), "--home");
        assert_eq!(remove_trailing_separator_with("--", "--"), "");
        assert_eq!(remove_trailing_separator_with("/home", "/"), "/home");
    }

    #[test]
    fn path_equals__trailing_separator_and_none__matches_java() {
        assert!(path_equals(None, None, "/"));
        assert!(!path_equals(None, Some("/home"), "/"));
        assert!(!path_equals(Some("/home"), None, "/"));
        assert!(path_equals(Some("/home/"), Some("/home"), "/"));
        assert!(path_equals(Some("/home"), Some("/home/"), "/"));
        assert!(path_equals(Some("/home/"), Some("/home/"), "/"));
        assert!(path_equals(Some("--home--"), Some("--home"), "--"));
        assert!(path_equals(Some("--home"), Some("--home--"), "--"));
        assert!(!path_equals(Some("/home/"), Some("/home"), "\\"));
        assert!(!path_equals(Some("/"), Some("/home"), "/"));
        assert!(!path_equals(Some("/home//"), Some("/home"), "/"));
    }

    #[test]
    fn get_path_hash_code__trailing_separator__invariant() {
        let with_separator = get_path_hash_code("/home/user/", "/");
        let without_separator = get_path_hash_code("/home/user", "/");
        assert_eq!(with_separator, without_separator);
        assert_eq!(get_path_hash_code("C:\\home\\", "\\"), get_path_hash_code("C:\\home", "\\"));
        assert_ne!(get_path_hash_code("/home/", "\\"), get_path_hash_code("/home/", "/"));
        assert_ne!(get_path_hash_code("/home", "/"), get_path_hash_code("/other", "/"));
    }

    #[test]
    fn remove_leading_fragments__examples__match_java() {
        assert_eq!(remove_leading_fragments("/home/maxence/", "/", 0), "home/maxence/");
        assert_eq!(remove_leading_fragments("/home/maxence/", "/", 1), "maxence/");
        assert_eq!(remove_leading_fragments("/home/maxence/", "/", 2), "");
        assert_eq!(remove_leading_fragments("/home/maxence/", "/", 3), "");
        assert_eq!(remove_leading_fragments("/home/maxence/", "\\", 1), "");
        assert_eq!(remove_leading_fragments("home/maxence", "/", 1), "maxence");
        assert_eq!(remove_leading_fragments("/home/maxence", "/", -1), "");
        assert_eq!(remove_leading_fragments("/a/b", "--", 1), "");
        assert_eq!(remove_leading_fragments("/a/b/c", "", 1), "a/b/c");
    }

    #[test]
    fn get_depth__examples__match_java() {
        assert_eq!(get_depth("/", "/"), 0);
        assert_eq!(get_depth("", "/"), 0);
        assert_eq!(get_depth("/home", "/"), 1);
        assert_eq!(get_depth("/home/", "/"), 1);
        assert_eq!(get_depth("/home/maxence", "/"), 2);
        assert_eq!(get_depth("/home/maxence/", "/"), 2);
        assert_eq!(get_depth("C:\\home", "\\"), 2);
        assert_eq!(get_depth("C:\\", "\\"), 1);
        assert_eq!(get_depth("C:\\home\\maxence", "\\"), 3);
        assert_eq!(get_depth("C:\\home\\maxence\\", "\\"), 3);
        assert_eq!(get_depth("/a", "--"), 1);
    }

    struct ResolveProvider {
        state: BTreeMap<String, (bool, bool)>,
    }

    impl ResolveProvider {
        fn new(entries: &[(&str, bool, bool)]) -> Self {
            Self {
                state: entries
                    .iter()
                    .map(|(path, exists, dir)| ((*path).to_owned(), (*exists, *dir)))
                    .collect(),
            }
        }

        fn state_for(&self, path: &str) -> (bool, bool) {
            let key = if path.len() > 1 { path.trim_end_matches('/') } else { path };
            self.state.get(key).copied().unwrap_or((false, false))
        }

        fn file(&self, url: &FileUrl) -> FileHandle {
            let (exists, dir) = self.state_for(url.path());
            let mut file = CountingFile::new(url.clone(), exists).with_directory(dir);
            if let Some(parent_url) = url.parent() {
                let (parent_exists, parent_dir) = self.state_for(parent_url.path());
                let parent = FileHandle::new(Arc::new(
                    CountingFile::new(parent_url, parent_exists).with_directory(parent_dir),
                ));
                file = file.with_parent(parent);
            }
            FileHandle::new(Arc::new(file))
        }
    }

    impl ProtocolProvider for ResolveProvider {
        fn get_file(&self, url: FileUrl) -> Result<FileHandle, FileError> {
            if url.path().starts_with("/unsupported") {
                return Err(FileError::UnsupportedProtocol("ftp".to_owned()));
            }
            Ok(self.file(&url))
        }
    }

    fn resolve_registry() -> SchemeRegistry {
        let mut registry = registry();
        let provider = ResolveProvider::new(&[
            ("/base", true, true),
            ("/base/sub", true, true),
            ("/base/existing.txt", true, false),
            ("/base/missing", false, false),
            ("/root", true, true),
            ("/root/base", true, true),
            ("/root/base/sub", true, true),
            ("/root/base/existing.txt", true, false),
        ]);
        registry.register_protocol("ftp", Arc::new(provider));
        registry
    }

    fn parse(registry: &SchemeRegistry, location: &str) -> FileUrl {
        FileUrl::parse(location, registry).expect("parse url")
    }

    fn handle(registry: &SchemeRegistry, location: &str) -> FileHandle {
        registry.get_file(&parse(registry, location)).expect("file")
    }

    #[test]
    fn resolve_destination__absolute_existing_folder__returns_folder() {
        let registry = resolve_registry();
        let resolved = resolve_destination(&registry, "ftp://host/base", None).expect("resolved");
        assert_eq!(resolved.destination_type(), DestinationType::ExistingFolder);
        assert_eq!(resolved.destination_file().url().path(), "/base");
        assert_eq!(resolved.destination_folder().url().path(), "/base");
    }

    #[test]
    fn resolve_destination__absolute_existing_file__returns_file_and_parent_folder() {
        let registry = resolve_registry();
        let resolved =
            resolve_destination(&registry, "ftp://host/base/existing.txt", None).expect("resolved");
        assert_eq!(resolved.destination_type(), DestinationType::ExistingFile);
        assert_eq!(resolved.destination_file().url().path(), "/base/existing.txt");
        assert_eq!(resolved.destination_folder().url().path(), "/base/");
    }

    #[test]
    fn resolve_destination__absolute_new_file__returns_new_file_when_parent_exists() {
        let registry = resolve_registry();
        let resolved =
            resolve_destination(&registry, "ftp://host/base/new.txt", None).expect("resolved");
        assert_eq!(resolved.destination_type(), DestinationType::NewFile);
        assert_eq!(resolved.destination_folder().url().path(), "/base/");
    }

    #[test]
    fn resolve_destination__missing_parent_or_file__returns_none() {
        let registry = resolve_registry();
        assert!(resolve_destination(&registry, "ftp://host/base/missing/new.txt", None).is_none());
        assert!(resolve_destination(&registry, "ftp://host/missing/file.txt", None).is_none());
        assert!(resolve_destination(&registry, "ftp://host/unsupported/file.txt", None).is_none());
    }

    #[test]
    fn resolve_destination__relative_path__uses_base_folder_and_inherits_credentials() {
        let registry = resolve_registry();
        let mut base_url = parse(&registry, "ftp://host/base");
        base_url.set_credentials(Some(crate::credentials::Credentials::new("user", "pass")));
        base_url.set_property("key", Some("value"));
        let base = registry.get_file(&base_url).expect("base");

        let resolved = resolve_destination(&registry, "sub", Some(&base)).expect("resolved");
        assert_eq!(resolved.destination_type(), DestinationType::ExistingFolder);
        assert_eq!(resolved.destination_file().url().path(), "/base/sub");
        assert_eq!(resolved.destination_file().url().login(), Some("user"));
        assert_eq!(resolved.destination_file().url().password(), Some("pass"));
        assert_eq!(resolved.destination_file().url().property("key"), Some("value"));

        let new_file = resolve_destination(&registry, "new.txt", Some(&base)).expect("new file");
        assert_eq!(new_file.destination_type(), DestinationType::NewFile);
        assert_eq!(new_file.destination_file().url().path(), "/base/new.txt");
        assert_eq!(new_file.destination_folder().url().path(), "/base/");

        let canonical =
            resolve_destination(&registry, "sub/../existing.txt", Some(&base)).expect("canon");
        assert_eq!(canonical.destination_type(), DestinationType::ExistingFile);
        assert_eq!(canonical.destination_file().url().path(), "/base/existing.txt");

        let empty = resolve_destination(&registry, "", Some(&base)).expect("base itself");
        assert_eq!(empty.destination_type(), DestinationType::ExistingFolder);
        assert_eq!(empty.destination_file().url().path(), "/base");
    }

    #[test]
    fn resolve_destination__relative_without_base__returns_none() {
        let registry = resolve_registry();
        assert!(resolve_destination(&registry, "new.txt", None).is_none());
    }

    #[test]
    fn resolve_destination__base_with_trailing_separator__appends_without_doubling() {
        let registry = resolve_registry();
        let base = handle(&registry, "ftp://host/base");
        let mut base_url = base.url().clone();
        base_url.set_path("/root/base/");
        let base = registry.get_file(&base_url).expect("base");
        let resolved = resolve_destination(&registry, "existing.txt", Some(&base)).expect("res");
        assert_eq!(resolved.destination_file().url().path(), "/root/base/existing.txt");
    }

    #[test]
    fn resolve_destination_with_parent__matching_parent__caches_parent() {
        let registry = resolve_registry();
        let base = handle(&registry, "ftp://host/base");
        let resolved =
            resolve_destination_with_parent(&registry, "new.txt", Some(&base), Some(&base))
                .expect("resolved");
        let cached = resolved.destination_file().parent().expect("parent");
        assert_eq!(cached.url().path(), "/base");
        assert_eq!(resolved.destination_type(), DestinationType::NewFile);
    }

    #[test]
    fn resolved_destination__getters__return_constructor_values() {
        let registry = resolve_registry();
        let base = handle(&registry, "ftp://host/base");
        let resolved =
            ResolvedDestination::new(base.clone(), DestinationType::ExistingFolder, base);
        assert_eq!(resolved.destination_file().url().path(), "/base");
        assert_eq!(resolved.destination_folder().url().path(), "/base");
        assert_eq!(resolved.destination_type(), DestinationType::ExistingFolder);
    }

    #[test]
    fn resolve_destination__dummy_base_with_properties__keeps_base_properties() {
        let registry = resolve_registry();
        let url = parse(&registry, "ftp://host/base");
        let dummy = FileHandle::new(Arc::new(DummyFile::new(url)));
        let resolved = resolve_destination(&registry, "new.txt", Some(&dummy)).expect("resolved");
        assert_eq!(resolved.destination_file().url().path(), "/base/new.txt");
    }
}
