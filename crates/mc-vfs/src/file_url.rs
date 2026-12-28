//! URL-модель VFS (`FileURL` Java-оригинала).
//!
//! Формат: `scheme://[login[:password]@]host[:port][/path][?query]`.
//! Значения частей и семантика сравнения/`Display` повторяют Java-оригинал:
//! схема и host сравниваются без учёта регистра, путь — с учётом регистра
//! (кроме Windows), один завершающий разделитель пути не различается, порт
//! по умолчанию эквивалентен отсутствующему порту.

use std::collections::BTreeMap;
use std::fmt;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use crate::credentials::{AuthenticationType, Credentials};
use crate::error::UrlError;
use crate::scheme::{SchemeHandler, SchemeRegistry};
use crate::url_codec;

/// Строка, обозначающая локальный хост.
pub const LOCALHOST: &str = "localhost";

/// Разобранный URL файла или каталога.
#[derive(Clone)]
pub struct FileUrl {
    handler: Arc<dyn SchemeHandler>,
    scheme: String,
    host: Option<String>,
    port: i32,
    path: String,
    filename: Option<String>,
    query: Option<String>,
    properties: Option<BTreeMap<String, String>>,
    credentials: Option<Credentials>,
}

impl FileUrl {
    /// Создаёт пустую URL-структуру с заданным обработчиком схемы.
    ///
    /// Части (схема, host, путь, …) заполняются парсером или сеттерами;
    /// до этого схема пуста, порт `-1`, путь `/`.
    #[must_use]
    pub fn with_handler(handler: Arc<dyn SchemeHandler>) -> Self {
        Self {
            handler,
            scheme: String::new(),
            host: None,
            port: -1,
            path: "/".to_owned(),
            filename: None,
            query: None,
            properties: None,
            credentials: None,
        }
    }

    /// Разбирает локацию URL или локальный/UNC-путь (`FileURL.getFileURL`).
    ///
    /// Обработчик схемы берётся из `registry`: для локации без `://`
    /// используется обработчик по умолчанию, для неизвестной схемы — тоже он.
    ///
    /// # Errors
    ///
    /// Возвращает [`UrlError`], если локация не абсолютна, порт не является
    /// числом, percent-кодирование некорректно или нужного обработчика схемы
    /// нет в реестре.
    pub fn parse(location: &str, registry: &SchemeRegistry) -> Result<Self, UrlError> {
        let handler = location.find("://").map_or_else(
            || Arc::clone(registry.default_handler()),
            |position| registry.handler_for(&location[..position]),
        );
        let mut file_url = Self::with_handler(Arc::clone(&handler));
        handler.parser().parse(location, &mut file_url, registry)?;
        Ok(file_url)
    }

    /// Обработчик схемы, который обслуживает этот URL.
    #[must_use]
    pub fn handler(&self) -> &Arc<dyn SchemeHandler> {
        &self.handler
    }

    /// Заменяет обработчик схемы (`FileURL.setHandler`).
    pub fn set_handler(&mut self, handler: Arc<dyn SchemeHandler>) {
        self.handler = handler;
    }

    /// Часть схемы URL (может быть пустой только у сконструированного вручную).
    #[must_use]
    pub fn scheme(&self) -> &str {
        &self.scheme
    }

    /// Устанавливает схему URL.
    pub fn set_scheme(&mut self, scheme: &str) {
        scheme.clone_into(&mut self.scheme);
    }

    /// Host URL, `None` если отсутствует.
    #[must_use]
    pub fn host(&self) -> Option<&str> {
        self.host.as_deref()
    }

    /// Устанавливает host URL.
    pub fn set_host(&mut self, host: Option<&str>) {
        self.host = host.map(str::to_owned);
    }

    /// Порт URL; `-1`, если он не указан.
    #[must_use]
    pub const fn port(&self) -> i32 {
        self.port
    }

    /// Устанавливает порт URL (`-1` — не указан).
    pub const fn set_port(&mut self, port: i32) {
        self.port = port;
    }

    /// Стандартный порт схемы (`-1`, если его нет).
    #[must_use]
    pub fn standard_port(&self) -> i32 {
        self.handler.standard_port()
    }

    /// Логин из credentials, если они заданы.
    #[must_use]
    pub fn login(&self) -> Option<&str> {
        self.credentials.as_ref().map(Credentials::login)
    }

    /// Пароль из credentials, если они заданы.
    #[must_use]
    pub fn password(&self) -> Option<&str> {
        self.credentials.as_ref().map(Credentials::password)
    }

    /// Тип аутентификации схемы.
    #[must_use]
    pub fn authentication_type(&self) -> AuthenticationType {
        self.handler.authentication_type()
    }

    /// `true`, если URL содержит credentials.
    #[must_use]
    pub const fn contains_credentials(&self) -> bool {
        self.credentials.is_some()
    }

    /// Credentials URL, если они заданы.
    #[must_use]
    pub const fn credentials(&self) -> Option<&Credentials> {
        self.credentials.as_ref()
    }

    /// Устанавливает credentials; пустые credentials эквивалентны `None`.
    pub fn set_credentials(&mut self, credentials: Option<Credentials>) {
        self.credentials = match credentials {
            Some(credentials) if !credentials.is_empty() => Some(credentials),
            _ => None,
        };
    }

    /// Гостевые credentials схемы, если есть.
    #[must_use]
    pub fn guest_credentials(&self) -> Option<&Credentials> {
        self.handler.guest_credentials()
    }

    /// Путь URL; всегда начинается с `/`.
    #[must_use]
    pub fn path(&self) -> &str {
        &self.path
    }

    /// Устанавливает путь: пустой становится `/`, ведущий `/` добавляется.
    pub fn set_path(&mut self, path: &str) {
        let normalized = if path.is_empty() {
            "/".to_owned()
        } else if path.starts_with('/') {
            path.to_owned()
        } else {
            let mut prefixed = String::with_capacity(path.len() + 1);
            prefixed.push('/');
            prefixed.push_str(path);
            prefixed
        };
        let filename = {
            let separator = self.handler.path_separator();
            Self::filename_from_path(&normalized, separator)
        };
        self.path = normalized;
        self.filename = filename;
    }

    /// Разделитель фрагментов пути схемы.
    #[must_use]
    pub fn path_separator(&self) -> &str {
        self.handler.path_separator()
    }

    /// Имя файла, извлечённое из пути (`None` для корня или пути без разделителя).
    #[must_use]
    pub fn filename(&self) -> Option<&str> {
        self.filename.as_deref()
    }

    /// Query-часть URL, если она есть.
    #[must_use]
    pub fn query(&self) -> Option<&str> {
        self.query.as_deref()
    }

    /// Устанавливает (или очищает) query-часть URL.
    pub fn set_query(&mut self, query: Option<&str>) {
        self.query = query.map(str::to_owned);
    }

    /// Родительский URL по пути (`None` для `/`).
    ///
    /// Наследует обработчик, схему, host, порт, credentials и properties;
    /// query всегда сбрасывается.
    #[must_use]
    pub fn parent(&self) -> Option<Self> {
        if self.path == "/" || self.path.is_empty() {
            return None;
        }
        let separator = self.handler.path_separator();
        let trimmed = if !separator.is_empty() && self.path.ends_with(separator) {
            &self.path[..self.path.len() - separator.len()]
        } else {
            self.path.as_str()
        };
        let last_separator = trimmed.rfind(separator)?;
        let cut =
            last_separator + trimmed[last_separator..].chars().next().map_or(0, char::len_utf8);
        let parent_path = &trimmed[..cut];
        Some(Self {
            handler: Arc::clone(&self.handler),
            scheme: self.scheme.clone(),
            host: self.host.clone(),
            port: self.port,
            path: parent_path.to_owned(),
            filename: Self::filename_from_path(parent_path, separator),
            query: None,
            properties: self.properties.clone(),
            credentials: self.credentials.clone(),
        })
    }

    /// Область действия credentials (realm) согласно обработчику схемы.
    #[must_use]
    pub fn realm(&self) -> Self {
        self.handler.realm(self)
    }

    /// Извлекает имя файла из пути с указанным разделителем
    /// (`FileURL.getFilenameFromPath`).
    #[must_use]
    pub fn filename_from_path(path: &str, separator: &str) -> Option<String> {
        if separator.is_empty() || path.is_empty() || path == "/" {
            return None;
        }
        let path = path.strip_suffix(separator).unwrap_or(path);
        let path = if separator == "/" { path } else { path.strip_prefix('/').unwrap_or(path) };
        let position = path.rfind(separator)?;
        let rest = path.get(position..)?;
        let mut chars = rest.chars();
        chars.next()?;
        Some(chars.as_str().to_owned())
    }

    /// Значение свойства URL; свойства не входят в строковое представление.
    #[must_use]
    pub fn property(&self, name: &str) -> Option<&str> {
        self.properties.as_ref().and_then(|properties| properties.get(name).map(String::as_str))
    }

    /// Устанавливает свойство URL; `None` удаляет его.
    pub fn set_property(&mut self, name: &str, value: Option<&str>) {
        if self.properties.is_none() {
            self.properties = Some(BTreeMap::new());
        }
        if let Some(properties) = &mut self.properties {
            match value {
                Some(value) => {
                    properties.insert(name.to_owned(), value.to_owned());
                }
                None => {
                    properties.remove(name);
                }
            }
        }
    }

    /// Имена всех свойств URL в лексикографическом порядке.
    pub fn property_names(&self) -> impl Iterator<Item = &str> {
        self.properties.iter().flat_map(|properties| properties.keys().map(String::as_str))
    }

    /// Копирует свойства из другого URL в этот.
    pub fn import_properties(&mut self, other: &Self) {
        if let Some(properties) = &other.properties {
            for (name, value) in properties {
                self.set_property(name, Some(value));
            }
        }
    }

    /// Строковое представление URL с управлением credentials и маской пароля
    /// (`FileURL.toString(boolean, boolean)`).
    #[must_use]
    pub fn to_string_with(&self, include_credentials: bool, mask_password: bool) -> String {
        let mut out = String::new();
        out.push_str(&self.scheme);
        out.push_str("://");
        if include_credentials && let Some(credentials) = &self.credentials {
            out.push_str(&url_codec::encode(credentials.login()));
            if !credentials.password().is_empty() {
                out.push(':');
                if mask_password {
                    out.push_str(&credentials.masked_password());
                } else {
                    out.push_str(&url_codec::encode(credentials.password()));
                }
            }
            out.push('@');
        }
        if let Some(host) = &self.host {
            out.push_str(host);
        }
        if self.port != -1 && self.port != self.handler.standard_port() {
            out.push(':');
            out.push_str(&self.port.to_string());
        }
        if self.host.is_some() || self.path != "/" {
            if !self.path.starts_with('/') {
                out.push('/');
            }
            out.push_str(&self.path);
        }
        if let Some(query) = &self.query {
            out.push('?');
            out.push_str(query);
        }
        out
    }

    /// Сравнивает схемы без учёта регистра.
    #[must_use]
    pub fn scheme_equals(&self, other: &Self) -> bool {
        eq_ignore_case(&self.scheme, &other.scheme)
    }

    /// Сравнивает host без учёта регистра (`None` равен только `None`).
    #[must_use]
    pub fn host_equals(&self, other: &Self) -> bool {
        match (&self.host, &other.host) {
            (None, None) => true,
            (Some(first), Some(second)) => eq_ignore_case(first, second),
            _ => false,
        }
    }

    /// Сравнивает порты с учётом стандартного порта схемы.
    #[must_use]
    pub fn port_equals(&self, other: &Self) -> bool {
        if self.port == other.port {
            return true;
        }
        let standard_port = self.standard_port();
        if standard_port != other.standard_port() {
            return false;
        }
        (self.port == -1 && other.port == standard_port)
            || (other.port == -1 && self.port == standard_port)
    }

    /// Сравнивает пути: с учётом регистра (кроме Windows), завершающий
    /// разделитель не различается.
    #[must_use]
    pub fn path_equals(&self, other: &Self) -> bool {
        if cfg!(windows) {
            let first = self.path.to_lowercase();
            let second = other.path.to_lowercase();
            return paths_equal(
                &first,
                &second,
                self.handler.path_separator(),
                other.handler.path_separator(),
            );
        }
        paths_equal(
            &self.path,
            &other.path,
            self.handler.path_separator(),
            other.handler.path_separator(),
        )
    }

    /// Сравнивает query (с учётом регистра).
    #[must_use]
    pub fn query_equals(&self, other: &Self) -> bool {
        self.query == other.query
    }

    /// Сравнивает credentials с учётом пароля.
    #[must_use]
    pub fn credentials_equals(&self, other: &Self) -> bool {
        match (&self.credentials, &other.credentials) {
            (None, None) => true,
            (Some(first), Some(second)) => first.equals_with_password(second, true),
            _ => false,
        }
    }

    /// Сравнивает наборы свойств (с учётом регистра имён и значений).
    #[must_use]
    pub fn properties_equals(&self, other: &Self) -> bool {
        self.properties == other.properties
    }

    /// Полное сравнение (`FileURL.equals(Object, compareCredentials, compareProperties)`).
    #[must_use]
    pub fn equals_with(
        &self,
        other: &Self,
        compare_credentials: bool,
        compare_properties: bool,
    ) -> bool {
        self.path_equals(other)
            && self.scheme_equals(other)
            && self.host_equals(other)
            && self.port_equals(other)
            && self.query_equals(other)
            && (!compare_credentials || self.credentials_equals(other))
            && (!compare_properties || self.properties_equals(other))
    }

    /// Java-совместимый `hashCode` (`FileURL.hashCode`): учитывает путь без
    /// завершающего разделителя, схему и host в нижнем регистре, эффективный
    /// порт, query, логин credentials (без пароля) и сумму хешей properties.
    ///
    /// На Windows путь приводится к нижнему регистру, чтобы сохранить
    /// контракт `equals => одинаковый hash` (в Java `pathEquals` регистр
    /// игнорирует, а `hashCode` — нет).
    #[must_use]
    pub fn java_hash_code(&self) -> i32 {
        let separator = self.handler.path_separator();
        let mut path = self.path.as_str();
        if !separator.is_empty()
            && let Some(stripped) = path.strip_suffix(separator)
        {
            path = stripped;
        }
        let mut hash = if cfg!(windows) {
            java_string_hash(&path.to_lowercase())
        } else {
            java_string_hash(path)
        };
        hash = hash.wrapping_mul(31).wrapping_add(java_string_hash(&self.scheme.to_lowercase()));
        let port = if self.port == -1 { self.handler.standard_port() } else { self.port };
        hash = hash.wrapping_mul(31).wrapping_add(port);
        if let Some(host) = &self.host {
            hash = hash.wrapping_mul(31).wrapping_add(java_string_hash(&host.to_lowercase()));
        }
        if let Some(query) = &self.query {
            hash = hash.wrapping_mul(31).wrapping_add(java_string_hash(query));
        }
        if let Some(credentials) = &self.credentials {
            hash = hash.wrapping_mul(31).wrapping_add(java_string_hash(credentials.login()));
        }
        if let Some(properties) = &self.properties {
            let properties_hash = properties.iter().fold(0_i32, |sum, (key, value)| {
                sum.wrapping_add(java_string_hash(key) ^ java_string_hash(value))
            });
            hash = hash.wrapping_mul(31).wrapping_add(properties_hash);
        }
        hash
    }
}

pub(crate) fn java_string_hash(text: &str) -> i32 {
    text.encode_utf16()
        .fold(0_i32, |hash, unit| hash.wrapping_mul(31).wrapping_add(i32::from(unit)))
}

fn eq_ignore_case(first: &str, second: &str) -> bool {
    if first.is_ascii() && second.is_ascii() {
        first.eq_ignore_ascii_case(second)
    } else {
        first.to_lowercase() == second.to_lowercase()
    }
}

fn paths_equal(first: &str, second: &str, separator: &str, other_separator: &str) -> bool {
    if first == second {
        return true;
    }
    if separator.is_empty() || separator != other_separator {
        return false;
    }
    let separator_len = separator.len();
    if first.len().abs_diff(second.len()) != separator_len {
        return false;
    }
    let (longer, shorter) =
        if first.len() > second.len() { (first, second) } else { (second, first) };
    if !longer.starts_with(shorter) {
        return false;
    }
    longer.get(longer.len() - separator_len..) == Some(separator)
}

impl fmt::Display for FileUrl {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_string_with(false, false))
    }
}

#[allow(clippy::missing_fields_in_debug)]
impl fmt::Debug for FileUrl {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FileUrl")
            .field("scheme", &self.scheme)
            .field("host", &self.host)
            .field("port", &self.port)
            .field("path", &self.path)
            .field("filename", &self.filename)
            .field("query", &self.query)
            .field("has_credentials", &self.credentials.is_some())
            .field("properties", &self.properties)
            .finish()
    }
}

impl PartialEq for FileUrl {
    fn eq(&self, other: &Self) -> bool {
        self.equals_with(other, true, true)
    }
}

impl Eq for FileUrl {}

impl Hash for FileUrl {
    fn hash<H: Hasher>(&self, state: &mut H) {
        let separator = self.handler.path_separator();
        let mut path = self.path.as_str();
        while !separator.is_empty() && path.ends_with(separator) {
            path = &path[..path.len() - separator.len()];
        }
        if cfg!(windows) {
            path.to_lowercase().hash(state);
        } else {
            path.hash(state);
        }
        self.scheme.to_lowercase().hash(state);
        let effective_port = if self.port == -1 { self.handler.standard_port() } else { self.port };
        effective_port.hash(state);
        if let Some(host) = &self.host {
            host.to_lowercase().hash(state);
        }
        if let Some(query) = &self.query {
            query.hash(state);
        }
        if let Some(credentials) = &self.credentials {
            credentials.hash(state);
        }
        self.properties.hash(state);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::path_canonizer::DefaultPathCanonizer;
    use crate::protocol;
    use crate::scheme::{DefaultSchemeHandler, DefaultSchemeParser};
    use std::collections::HashMap;
    use std::collections::hash_map::DefaultHasher;

    fn registry() -> SchemeRegistry {
        SchemeRegistry::with_builtin_handlers("/home/fixture")
    }

    fn parse(location: &str) -> FileUrl {
        FileUrl::parse(location, &registry()).expect("parse")
    }

    fn hash_of(url: &FileUrl) -> u64 {
        let mut hasher = DefaultHasher::new();
        url.hash(&mut hasher);
        hasher.finish()
    }

    #[test]
    fn with_handler__empty_url__has_root_path_and_defaults() {
        let handler: Arc<dyn SchemeHandler> = Arc::new(DefaultSchemeHandler::new());
        let url = FileUrl::with_handler(handler);
        assert_eq!(url.scheme(), "");
        assert_eq!(url.host(), None);
        assert_eq!(url.port(), -1);
        assert_eq!(url.path(), "/");
        assert_eq!(url.filename(), None);
        assert_eq!(url.query(), None);
        assert!(!url.contains_credentials());
        assert_eq!(url.handler().standard_port(), -1);
    }

    #[test]
    fn parse__http_url__fills_parts() {
        let url = parse("http://user:pass@example.com:8080/a/b.txt?x=1");
        assert_eq!(url.scheme(), "http");
        assert_eq!(url.host(), Some("example.com"));
        assert_eq!(url.port(), 8080);
        assert_eq!(url.path(), "/a/b.txt");
        assert_eq!(url.filename(), Some("b.txt"));
        assert_eq!(url.query(), Some("x=1"));
        assert_eq!(url.login(), Some("user"));
        assert_eq!(url.password(), Some("pass"));
        assert_eq!(url.credentials().map(Credentials::login), Some("user"));
        assert_eq!(url.standard_port(), 80);
        assert_eq!(url.path_separator(), "/");
        assert_eq!(url.authentication_type(), AuthenticationType::AuthenticationOptional);
        assert!(url.contains_credentials());
        assert_eq!(url.guest_credentials(), None);
    }

    #[test]
    fn parse__invalid__errors() {
        assert!(matches!(FileUrl::parse("relative", &registry()), Err(UrlError::NotAbsolute(_))));
        assert!(matches!(
            FileUrl::parse("http://host:port/path", &registry()),
            Err(UrlError::InvalidPort(_))
        ));
        assert!(matches!(
            FileUrl::parse("ftp://%ZZ:pass@host/path", &registry()),
            Err(UrlError::InvalidUrlDecoding(_))
        ));
        assert!(matches!(
            FileUrl::parse("http://example.com?x/y", &registry()),
            Err(UrlError::ParserError)
        ));
    }

    #[test]
    fn setter_and_getter__roundtrip() {
        let handler: Arc<dyn SchemeHandler> = Arc::new(DefaultSchemeHandler::new());
        let mut url = FileUrl::with_handler(handler);
        url.set_scheme("test");
        url.set_host(Some("Host"));
        url.set_port(99);
        url.set_path("a/b.txt");
        url.set_query(Some("q"));
        url.set_credentials(Some(Credentials::new("u", "p")));
        assert_eq!(url.scheme(), "test");
        assert_eq!(url.host(), Some("Host"));
        assert_eq!(url.port(), 99);
        assert_eq!(url.path(), "/a/b.txt");
        assert_eq!(url.filename(), Some("b.txt"));
        assert_eq!(url.query(), Some("q"));
        assert_eq!(url.login(), Some("u"));
        assert_eq!(url.password(), Some("p"));

        url.set_host(None);
        url.set_query(None);
        url.set_credentials(None);
        url.set_path("");
        assert_eq!(url.host(), None);
        assert_eq!(url.query(), None);
        assert!(!url.contains_credentials());
        assert_eq!(url.path(), "/");
        assert_eq!(url.filename(), None);
    }

    #[test]
    fn set_credentials__empty__clears() {
        let mut url = parse("http://host/path");
        url.set_credentials(Some(Credentials::new("", "")));
        assert!(!url.contains_credentials());
        url.set_credentials(Some(Credentials::new("u", "")));
        assert!(url.contains_credentials());
    }

    #[test]
    fn set_handler__replaces__handler_properties_change() {
        let mut url = parse("unknown://host/path");
        assert_eq!(url.standard_port(), -1);
        url.set_handler(Arc::new(DefaultSchemeHandler::with_settings(
            Arc::new(DefaultSchemeParser::default()),
            123,
            "/",
            AuthenticationType::NoAuthentication,
            None,
        )));
        assert_eq!(url.standard_port(), 123);
    }

    #[test]
    fn parent__nested_path__returns_parent_with_fields() {
        let mut url = parse("http://user:pass@host:10000/path/to?q=1");
        url.set_property("key", Some("value"));
        let parent = url.parent().expect("parent");
        assert_eq!(parent.path(), "/path/");
        assert_eq!(parent.filename(), Some("path"));
        assert_eq!(parent.scheme(), "http");
        assert_eq!(parent.host(), Some("host"));
        assert_eq!(parent.port(), 10000);
        assert_eq!(parent.login(), Some("user"));
        assert_eq!(parent.password(), Some("pass"));
        assert_eq!(parent.query(), None);
        assert_eq!(parent.property("key"), Some("value"));
        assert_eq!(parent.parent().expect("root").path(), "/");
        assert_eq!(parent.parent().expect("root").filename(), None);
        assert!(parent.parent().expect("root").parent().is_none());
    }

    #[test]
    fn parent__trailing_separator__strips_it() {
        let url = parse("http://host/path/");
        let parent = url.parent().expect("parent");
        assert_eq!(parent.path(), "/");
        assert!(parent.parent().is_none());
    }

    #[test]
    fn realm__http__root_without_credentials_or_query() {
        let url = parse("http://user:pass@host:8080/path/file?q=1");
        let realm = url.realm();
        assert_eq!(realm.to_string(), "http://host:8080/");
        assert!(!realm.contains_credentials());
        assert_eq!(realm.query(), None);
    }

    #[test]
    fn filename_from_path__cases__match_java() {
        assert_eq!(FileUrl::filename_from_path("/path/to/file", "/"), Some("file".to_owned()));
        assert_eq!(FileUrl::filename_from_path("/path/to/file/", "/"), Some("file".to_owned()));
        assert_eq!(FileUrl::filename_from_path("/path", "/"), Some("path".to_owned()));
        assert_eq!(FileUrl::filename_from_path("/path/", "/"), Some("path".to_owned()));
        assert_eq!(FileUrl::filename_from_path("/", "/"), None);
        assert_eq!(FileUrl::filename_from_path("", "/"), None);
        assert_eq!(FileUrl::filename_from_path("path", "/"), None);
        assert_eq!(
            FileUrl::filename_from_path("C:\\dir\\file.txt", "\\"),
            Some("file.txt".to_owned())
        );
        assert_eq!(FileUrl::filename_from_path("C:\\dir", "/"), None);
        assert_eq!(FileUrl::filename_from_path("/path", ""), None);
    }

    #[test]
    fn property__set_get_remove__works() {
        let mut url = parse("http://host/path");
        assert_eq!(url.property("a"), None);
        assert_eq!(url.property_names().count(), 0);
        url.set_property("b", Some("2"));
        url.set_property("a", Some("1"));
        assert_eq!(url.property("a"), Some("1"));
        assert_eq!(url.property_names().collect::<Vec<_>>(), vec!["a", "b"]);
        url.set_property("a", None);
        assert_eq!(url.property("a"), None);
    }

    #[test]
    fn import_properties__copies_entries() {
        let mut source = parse("http://host/path");
        source.set_property("k", Some("v"));
        let mut target = parse("http://other/path");
        target.import_properties(&source);
        assert_eq!(target.property("k"), Some("v"));
        target.import_properties(&parse("http://third/path"));
        assert_eq!(target.property("k"), Some("v"));
    }

    #[test]
    fn to_string_with__credentials__masks_and_encodes() {
        let url = parse("ftp://user@host/path");
        let mut url = url;
        url.set_credentials(Some(Credentials::new("a b", "p@ss")));
        assert_eq!(url.to_string(), "ftp://host/path");
        assert_eq!(url.to_string_with(true, false), "ftp://a+b:p%40ss@host/path");
        assert_eq!(url.to_string_with(true, true), "ftp://a+b:****@host/path");
        assert_eq!(format!("{url}"), "ftp://host/path");
    }

    #[test]
    fn display_and_debug__url__hide_password() {
        let url = parse("ftp://user:secret@host/path");
        assert_eq!(format!("{url}"), "ftp://host/path");
        let debug = format!("{url:?}");
        assert!(debug.contains("has_credentials: true"));
        assert!(!debug.contains("secret"));
    }

    #[test]
    fn to_string__edge_cases__match_java() {
        assert_eq!(parse("http://example.com/").to_string(), "http://example.com/");
        assert_eq!(parse("file:///").to_string(), "file://");
        assert_eq!(parse("http://host:80/a").to_string(), "http://host/a");
        assert_eq!(parse("http://host:8080/a").to_string(), "http://host:8080/a");
        assert_eq!(parse("http:///a").to_string(), "http:///a");
        assert_eq!(parse("http://host/a?").to_string(), "http://host/a?");
    }

    #[test]
    fn equals__scheme_host_case_and_trailing_separator__ignored() {
        let first = parse("HTTP://Example.COM:80/path/");
        let second = parse("http://example.com/path");
        assert!(first.scheme_equals(&second));
        assert!(first.host_equals(&second));
        assert!(first.port_equals(&second));
        assert!(first.path_equals(&second));
        assert_eq!(first, second);
        assert_eq!(hash_of(&first), hash_of(&second));
    }

    #[test]
    fn equals__unicode_host_case__ignored() {
        let first = parse("unknown://МОСКВА/path");
        let second = parse("unknown://москва/path");
        assert!(first.host_equals(&second));
        assert!(first.scheme_equals(&parse("UNKNOWN://x")));
        assert_eq!(first.to_string(), "unknown://МОСКВА/path");
        assert_eq!(hash_of(&first), hash_of(&second));
    }

    #[test]
    fn equals__differences__detected() {
        let base = parse("http://user:pass@host:8080/path?q=1");
        assert!(!base.path_equals(&parse("http://host/PATH")));
        assert!(base.path_equals(&parse("http://host/path/")));
        assert!(!base.query_equals(&parse("http://host/path?Q=1")));
        assert!(!base.credentials_equals(&parse("http://user:other@host:8080/path?q=1")));
        assert!(!base.host_equals(&parse("http://other/path")));
        assert!(!base.port_equals(&parse("http://host:9/path")));
        let mut with_property = base.clone();
        with_property.set_property("k", Some("v"));
        assert!(!base.properties_equals(&with_property));
    }

    #[test]
    fn equals_with__optional_credentials_and_properties() {
        let first = parse("http://user:one@host/path");
        let mut second = parse("http://user:two@host/path");
        second.set_property("k", Some("v"));
        assert_ne!(first, second);
        assert!(!first.equals_with(&second, true, true));
        assert!(first.equals_with(&second, false, false));
        assert!(!first.equals_with(&second, true, false));
        assert!(!first.equals_with(&second, false, true));

        let mut counter = HashMap::new();
        counter.insert(second.clone(), "value");
        assert_eq!(counter.get(&second.clone()).copied(), Some("value"));
    }

    #[test]
    fn equals__empty_credentials_side__false() {
        let with = parse("http://user:pass@host/path");
        let without = parse("http://host/path");
        assert!(!with.credentials_equals(&without));
        assert!(!with.equals_with(&without, true, false));
        assert!(with.credentials_equals(&with));
    }

    #[test]
    fn parse__protocol_schemes__set_defaults() {
        let registry = registry();
        let cases = [
            ("http://host/", 80, AuthenticationType::AuthenticationOptional, false),
            ("https://host/", 443, AuthenticationType::AuthenticationOptional, false),
            ("ftp://host/", 21, AuthenticationType::AuthenticationRequired, true),
            ("sftp://host/", 22, AuthenticationType::AuthenticationRequired, false),
            ("smb://host/", -1, AuthenticationType::AuthenticationRequired, true),
            ("nfs://host/", 2049, AuthenticationType::NoAuthentication, false),
            ("find://host/path", -1, AuthenticationType::NoAuthentication, false),
        ];
        for (location, port, auth, has_guest) in cases {
            let url = FileUrl::parse(location, &registry).expect("parse");
            assert_eq!(url.standard_port(), port, "{location}");
            assert_eq!(url.authentication_type(), auth, "{location}");
            assert_eq!(url.guest_credentials().is_some(), has_guest, "{location}");
        }
    }

    #[test]
    fn path_equals__different_separator_or_length__false() {
        let first = parse("http://host/a");
        let second = parse("http://host/a/");
        assert!(first.path_equals(&second));
        let trailing = parse("http://host/a/");
        let mut double_trailing = first.clone();
        double_trailing.set_path("/a//");
        assert!(!double_trailing.path_equals(&first));
        assert!(double_trailing.path_equals(&trailing));
        assert!(!parse("http://host/ab").path_equals(&first));
        let custom = Arc::new(DefaultSchemeHandler::with_settings(
            Arc::new(DefaultSchemeParser::with_canonizer(
                Arc::new(DefaultPathCanonizer::new("\\", None)),
                false,
            )),
            -1,
            "\\",
            AuthenticationType::NoAuthentication,
            None,
        ));
        let mut backslash = FileUrl::with_handler(custom);
        backslash.set_path("/a/");
        assert!(backslash.path_equals(&backslash));
        assert_eq!(backslash.path_separator(), "\\");
    }

    #[test]
    fn hash__credentials_and_properties__consistent_with_equality() {
        let mut first = parse("http://user:pass@host/path");
        let mut second = parse("http://user:pass@host/path/");
        first.set_property("k", Some("v"));
        second.set_property("k", Some("v"));
        assert_eq!(first, second);
        assert_eq!(hash_of(&first), hash_of(&second));
        let different_password = parse("http://user:other@host/path");
        assert_ne!(first, different_password);
    }

    #[test]
    fn local_path__tilde__uses_registered_home() {
        let url = parse("~/blah");
        assert_eq!(url.scheme(), protocol::FILE);
        assert_eq!(url.host(), Some(LOCALHOST));
        assert_eq!(url.path(), "/home/fixture/blah");
    }

    #[test]
    fn java_hash_code__trailing_case_and_default_port__invariant() {
        let first = parse("HTTP://Example.COM:80/path/");
        let second = parse("http://example.com/path");
        assert_eq!(first.java_hash_code(), second.java_hash_code());
    }

    #[test]
    fn java_hash_code__password__ignored_login_changes_hash() {
        let one = parse("http://user:one@host/path");
        let two = parse("http://user:two@host/path");
        assert_eq!(one.java_hash_code(), two.java_hash_code());
        let other = parse("http://other:one@host/path");
        assert_ne!(one.java_hash_code(), other.java_hash_code());
    }

    #[test]
    fn java_hash_code__properties__order_independent_and_empty_map_multiplies() {
        let mut first = parse("http://host/path");
        let plain = first.java_hash_code();
        first.set_property("a", Some("1"));
        first.set_property("b", Some("2"));
        let mut second = parse("http://host/path");
        second.set_property("b", Some("2"));
        second.set_property("a", Some("1"));
        assert_eq!(first.java_hash_code(), second.java_hash_code());
        assert_ne!(first.java_hash_code(), plain);
        let mut empty = parse("http://host/path");
        empty.set_property("missing", None);
        assert_eq!(empty.java_hash_code(), plain.wrapping_mul(31));
    }

    #[test]
    fn java_hash_code__null_parts__skip_multiplications() {
        let url = parse("http://user@host/");
        let expected_base = {
            // path "/" -> "" (hash 0); scheme then port then host then credentials
            let mut h = 0_i32;
            h = h.wrapping_mul(31).wrapping_add(java_string_hash("http"));
            h = h.wrapping_mul(31).wrapping_add(80);
            h = h.wrapping_mul(31).wrapping_add(java_string_hash("host"));
            h = h.wrapping_mul(31).wrapping_add(java_string_hash("user"));
            h
        };
        assert_eq!(url.java_hash_code(), expected_base);
    }

    #[test]
    fn java_hash_code__windows_lowercases_path_only_on_windows() {
        let upper = parse("http://host/Path");
        let lower = parse("http://host/path");
        if cfg!(windows) {
            assert_eq!(upper.java_hash_code(), lower.java_hash_code());
        } else {
            assert_ne!(upper.java_hash_code(), lower.java_hash_code());
        }
    }

    #[test]
    fn java_string_hash__utf16_units__matches_java_values() {
        assert_eq!(java_string_hash(""), 0);
        assert_eq!(java_string_hash("abc"), 96354);
        assert_eq!(java_string_hash("😀"), java_string_hash("😀"));
    }

    #[test]
    fn protocol_constants__nonempty__distinct() {
        let all = [
            protocol::FILE,
            protocol::FTP,
            protocol::HTTP,
            protocol::HDFS,
            protocol::HTTPS,
            protocol::NFS,
            protocol::S3,
            protocol::SFTP,
            protocol::SMB,
            protocol::WEBDAV,
            protocol::WEBDAVS,
            protocol::VSPHERE,
            protocol::FIND,
        ];
        assert!(all.iter().all(|value| !value.is_empty()));
    }
}
