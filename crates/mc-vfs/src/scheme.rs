//! Обработчики схем, парсеры URL и явный реестр схем.

use std::collections::BTreeMap;
use std::path::MAIN_SEPARATOR_STR;
use std::sync::Arc;

use crate::credentials::{AuthenticationType, CredentialStore, Credentials};
use crate::error::UrlError;
use crate::factory::{ArchiveResolver, ProtocolProvider};
use crate::file_url::{FileUrl, LOCALHOST};
use crate::path_canonizer::{DefaultPathCanonizer, PathCanonizer};
use crate::protocol;
use crate::url_codec;

/// Разбор строки локации в части URL (`SchemeParser` Java-оригинала).
pub trait SchemeParser: Send + Sync {
    /// Заполняет `file_url` частями, извлечёнными из `location`.
    ///
    /// # Errors
    ///
    /// Возвращает [`UrlError`], если локация не может быть разобрана.
    fn parse(
        &self,
        location: &str,
        file_url: &mut FileUrl,
        registry: &SchemeRegistry,
    ) -> Result<(), UrlError>;

    /// Канонизатор, которым этот парсер канонизирует локальные пути без схемы.
    ///
    /// По умолчанию `None`: тогда используется канонизатор самого парсера,
    /// разбирающего локацию (как `instanceof DefaultSchemeParser` в Java).
    fn local_path_canonizer(&self) -> Option<&dyn PathCanonizer> {
        None
    }
}

/// Парсер URL по умолчанию (`DefaultSchemeParser`): поддерживает схемы,
/// локальные абсолютные пути, `~` и UNC-пути.
pub struct DefaultSchemeParser {
    parse_query: bool,
    path_canonizer: Arc<dyn PathCanonizer>,
}

impl DefaultSchemeParser {
    /// Парсер с разделителем текущей ОС, без `~`-замены и без разбора query.
    #[must_use]
    pub fn new() -> Self {
        Self::with_parse_query(false)
    }

    /// Парсер с разделителем текущей ОС и опциональным разбором query.
    #[must_use]
    pub fn with_parse_query(parse_query: bool) -> Self {
        let canonizer = Arc::new(DefaultPathCanonizer::new(MAIN_SEPARATOR_STR, None));
        Self::with_canonizer(canonizer, parse_query)
    }

    /// Парсер с заданным канонизатором путей и флагом разбора query.
    #[must_use]
    pub fn with_canonizer(path_canonizer: Arc<dyn PathCanonizer>, parse_query: bool) -> Self {
        Self { parse_query, path_canonizer }
    }

    fn handle_local_file_path(
        &self,
        path: &str,
        file_url: &mut FileUrl,
        registry: &SchemeRegistry,
    ) -> Result<(), UrlError> {
        let handler =
            registry.registered_handler(protocol::FILE).ok_or(UrlError::MissingFileHandler)?;
        let canonized = {
            let parser = handler.parser();
            parser.local_path_canonizer().map_or_else(
                || self.path_canonizer.canonize(path),
                |canonizer| canonizer.canonize(path),
            )
        };
        file_url.set_handler(handler);
        file_url.set_scheme(protocol::FILE);
        file_url.set_host(Some(LOCALHOST));
        file_url.set_path(&canonized);
        Ok(())
    }
}

impl Default for DefaultSchemeParser {
    fn default() -> Self {
        Self::new()
    }
}

const fn is_windows() -> bool {
    cfg!(windows)
}

#[cfg(windows)]
fn convert_unc_windows(url: &str, url_len: usize) -> (String, usize) {
    let mut position = None;
    let mut index = 2;
    while index < url_len {
        if url.as_bytes()[index] == b'\\' {
            position = Some(index);
            break;
        }
        index += 1;
    }
    let converted = match position {
        Some(pos) => {
            let tail = if pos + 1 == url_len { "" } else { &url[pos + 1..] };
            format!("{}://{}/{tail}", protocol::FILE, &url[2..pos])
        }
        None => format!("{}://{}", protocol::FILE, &url[2..]),
    };
    (converted, protocol::FILE.len())
}

impl SchemeParser for DefaultSchemeParser {
    fn parse(
        &self,
        location: &str,
        file_url: &mut FileUrl,
        registry: &SchemeRegistry,
    ) -> Result<(), UrlError> {
        let mut url = location.to_owned();
        let mut url_len = url.len();
        let mut scheme_delim_pos = url.find("://");

        if scheme_delim_pos.is_none() {
            if (!is_windows() && url.starts_with('/')) || url.starts_with("~/") || url == "~" {
                return self.handle_local_file_path(&url, file_url, registry);
            }
            #[cfg(windows)]
            if url.find(":\\") == Some(1) || url.find(":/") == Some(1) {
                if url.as_bytes().get(2) == Some(&b'/') {
                    url = url.replace('/', "\\");
                }
                return self.handle_local_file_path(&url, file_url, registry);
            }
            if url.starts_with("\\\\") && url_len > 2 {
                #[cfg(windows)]
                {
                    let converted = convert_unc_windows(&url, url_len);
                    url = converted.0;
                    scheme_delim_pos = Some(converted.1);
                }
                #[cfg(not(windows))]
                {
                    let rest = url[2..].replace('\\', "/");
                    url = format!("{}://{rest}", protocol::SMB);
                    scheme_delim_pos = Some(protocol::SMB.len());
                }
                url_len = url.len();
            } else {
                return Err(UrlError::NotAbsolute(location.to_owned()));
            }
        }

        let scheme_delim_pos = scheme_delim_pos.unwrap_or_default();
        file_url.set_scheme(&url[..scheme_delim_pos]);
        let search_start = scheme_delim_pos + 3;

        let separator_pos = url[search_start..].find('/').map(|offset| search_start + offset);
        let question_mark_pos = if self.parse_query {
            url[search_start..].find('?').map(|offset| search_start + offset)
        } else {
            None
        };
        let host_end_pos = separator_pos.or(question_mark_pos).unwrap_or(url_len);
        let authority = &url[search_start..host_end_pos];

        let mut authority_pos = 0;
        if let Some(at_pos) = authority.rfind('@') {
            let before_separator = separator_pos.is_none_or(|separator| at_pos < separator);
            if before_separator {
                let colon_pos = authority.find(':');
                let login_end = colon_pos.unwrap_or(at_pos);
                let login_raw = authority.get(..login_end).ok_or(UrlError::ParserError)?;
                let login = url_codec::decode(login_raw)?;
                let password = match colon_pos {
                    Some(colon) => {
                        let raw = authority.get(colon + 1..at_pos).ok_or(UrlError::ParserError)?;
                        Some(url_codec::decode(raw)?)
                    }
                    None => None,
                };
                let password_nonempty =
                    matches!(password.as_deref(), Some(value) if !value.is_empty());
                if !login.is_empty() || password_nonempty {
                    file_url.set_credentials(Some(Credentials::new(
                        &login,
                        password.as_deref().unwrap_or_default(),
                    )));
                }
                authority_pos = at_pos + 1;
            }
        }

        let host_port = &authority[authority_pos..];
        let colon_pos = host_port.find(':');
        let (host_raw, port_raw) = colon_pos.map_or((host_port, None), |colon| {
            (&host_port[..colon], Some(&host_port[colon + 1..]))
        });
        if let Some(port_string) = port_raw
            && !port_string.is_empty()
        {
            let Ok(port) = port_string.parse::<i32>() else {
                return Err(UrlError::InvalidPort(port_string.to_owned()));
            };
            file_url.set_port(port);
        }
        let host = if host_raw.is_empty() { None } else { Some(host_raw) };
        file_url.set_host(host);

        let path_end = question_mark_pos.unwrap_or(url_len);
        let path = url.get(host_end_pos..path_end).ok_or(UrlError::ParserError)?;
        let path = if path.is_empty() { "/" } else { path };
        let canonized = self.path_canonizer.canonize(path);
        file_url.set_path(&canonized);

        if let Some(question_mark) = question_mark_pos {
            let query = url.get(question_mark + 1..).ok_or(UrlError::ParserError)?;
            file_url.set_query(Some(query));
        }
        Ok(())
    }

    fn local_path_canonizer(&self) -> Option<&dyn PathCanonizer> {
        Some(self.path_canonizer.as_ref())
    }
}

/// Парсер схемы `find` (`SearchSchemeParser`): host до последнего `/`,
/// путь после него, query после `?`.
struct SearchSchemeParser;

impl SchemeParser for SearchSchemeParser {
    fn parse(
        &self,
        location: &str,
        file_url: &mut FileUrl,
        _registry: &SchemeRegistry,
    ) -> Result<(), UrlError> {
        let url_len = location.len();
        let scheme_delim_pos =
            location.find("://").ok_or_else(|| UrlError::NotAbsolute(location.to_owned()))?;
        file_url.set_scheme(&location[..scheme_delim_pos]);
        let host_start_pos = scheme_delim_pos + 3;
        let host_end_pos = location.rfind('/').ok_or(UrlError::ParserError)?;
        if host_end_pos < host_start_pos {
            return Err(UrlError::ParserError);
        }
        file_url.set_host(Some(&location[host_start_pos..host_end_pos]));
        let question_mark_pos =
            location[host_end_pos..].find('?').map(|offset| host_end_pos + offset);
        let path_end = question_mark_pos.unwrap_or(url_len);
        let path = location.get(host_end_pos + 1..path_end).ok_or(UrlError::ParserError)?;
        file_url.set_path(path);
        if let Some(question_mark) = question_mark_pos {
            let query = location.get(question_mark + 1..).ok_or(UrlError::ParserError)?;
            file_url.set_query(Some(query));
        }
        Ok(())
    }
}

/// Схемо-специфичные свойства и парсер (`SchemeHandler` Java-оригинала).
pub trait SchemeHandler: Send + Sync {
    /// Парсер URL этой схемы.
    fn parser(&self) -> &dyn SchemeParser;
    /// Область действия учётных данных (realm) для `location`.
    fn realm(&self, location: &FileUrl) -> FileUrl;
    /// Гостевые учётные данные схемы, если есть.
    fn guest_credentials(&self) -> Option<&Credentials>;
    /// Тип аутентификации схемы.
    fn authentication_type(&self) -> AuthenticationType;
    /// Разделитель фрагментов пути.
    fn path_separator(&self) -> &str;
    /// Стандартный порт схемы (`-1` — нет).
    fn standard_port(&self) -> i32;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RealmStrategy {
    Root,
    SmbShare,
}

/// Обработчик схемы по умолчанию (`DefaultSchemeHandler`).
pub struct DefaultSchemeHandler {
    parser: Arc<dyn SchemeParser>,
    standard_port: i32,
    path_separator: String,
    authentication_type: AuthenticationType,
    guest_credentials: Option<Credentials>,
    realm_strategy: RealmStrategy,
}

impl DefaultSchemeHandler {
    /// Обработчик с параметрами Java-конструктора без аргументов: разделитель
    /// текущей ОС, порт `-1`, без аутентификации и гостевых данных.
    #[must_use]
    pub fn new() -> Self {
        Self::with_settings(
            Arc::new(DefaultSchemeParser::default()),
            -1,
            MAIN_SEPARATOR_STR,
            AuthenticationType::NoAuthentication,
            None,
        )
    }

    /// Обработчик с явными параметрами (`DefaultSchemeHandler(parser, port, sep, auth, guest)`).
    #[must_use]
    pub fn with_settings(
        parser: Arc<dyn SchemeParser>,
        standard_port: i32,
        path_separator: &str,
        authentication_type: AuthenticationType,
        guest_credentials: Option<Credentials>,
    ) -> Self {
        Self {
            parser,
            standard_port,
            path_separator: path_separator.to_owned(),
            authentication_type,
            guest_credentials,
            realm_strategy: RealmStrategy::Root,
        }
    }

    fn with_smb_realm(parser: Arc<dyn SchemeParser>) -> Self {
        let mut handler = Self::with_settings(
            parser,
            -1,
            "/",
            AuthenticationType::AuthenticationRequired,
            Some(Credentials::new("GUEST", "")),
        );
        handler.realm_strategy = RealmStrategy::SmbShare;
        handler
    }
}

impl Default for DefaultSchemeHandler {
    fn default() -> Self {
        Self::new()
    }
}

impl SchemeHandler for DefaultSchemeHandler {
    fn parser(&self) -> &dyn SchemeParser {
        self.parser.as_ref()
    }

    fn realm(&self, location: &FileUrl) -> FileUrl {
        let mut realm = location.clone();
        match self.realm_strategy {
            RealmStrategy::Root => realm.set_path(location.path_separator()),
            RealmStrategy::SmbShare => {
                let path = location.path();
                let rest = path.get(1..).unwrap_or_default();
                let share_path = rest
                    .find('/')
                    .map_or(path, |offset| path.get(..1 + offset + 1).unwrap_or(path));
                realm.set_path(share_path);
            }
        }
        realm.set_credentials(None);
        realm.set_query(None);
        realm
    }

    fn guest_credentials(&self) -> Option<&Credentials> {
        self.guest_credentials.as_ref()
    }

    fn authentication_type(&self) -> AuthenticationType {
        self.authentication_type
    }

    fn path_separator(&self) -> &str {
        &self.path_separator
    }

    fn standard_port(&self) -> i32 {
        self.standard_port
    }
}

/// Явный реестр обработчиков схем, провайдеров протоколов и аутентификатора.
///
/// Глобального статического реестра нет: каждый экземпляр [`SchemeRegistry`]
/// создаётся и наполняется вызывающим кодом (например,
/// [`SchemeRegistry::with_builtin_handlers`] и регистрацией [`ProtocolProvider`]
/// в `mc-app`). Помимо разбора URL, реестр выполняет роль `FileFactory`
/// Java-оригинала — см. модуль [`crate::factory`].
#[derive(Clone)]
pub struct SchemeRegistry {
    handlers: BTreeMap<String, Arc<dyn SchemeHandler>>,
    default_handler: Arc<dyn SchemeHandler>,
    pub(crate) protocol_providers: BTreeMap<String, Arc<dyn ProtocolProvider>>,
    pub(crate) default_authenticator: Option<Arc<dyn CredentialStore>>,
    pub(crate) archive_resolver: Option<Arc<dyn ArchiveResolver>>,
}

impl SchemeRegistry {
    /// Пустой реестр с обработчиком по умолчанию.
    #[must_use]
    pub fn new() -> Self {
        Self::with_default_handler(Arc::new(DefaultSchemeHandler::default()))
    }

    /// Реестр с заданным обработчиком по умолчанию (без зарегистрированных схем).
    #[must_use]
    pub fn with_default_handler(default_handler: Arc<dyn SchemeHandler>) -> Self {
        Self {
            handlers: BTreeMap::new(),
            default_handler,
            protocol_providers: BTreeMap::new(),
            default_authenticator: None,
            archive_resolver: None,
        }
    }

    /// Реестр со встроенными схемами Java-оригинала; `home` — домашний каталог
    /// для `~`-замены в локальных путях (в Java `user.home`).
    #[must_use]
    pub fn with_builtin_handlers(home: &str) -> Self {
        let mut registry = Self::new();

        let file_parser = Arc::new(DefaultSchemeParser::with_canonizer(
            Arc::new(DefaultPathCanonizer::new(MAIN_SEPARATOR_STR, Some(home))),
            false,
        ));
        registry.register(
            protocol::FILE,
            Arc::new(DefaultSchemeHandler::with_settings(
                file_parser,
                -1,
                MAIN_SEPARATOR_STR,
                AuthenticationType::NoAuthentication,
                None,
            )),
        );

        registry.register(
            protocol::FIND,
            Arc::new(DefaultSchemeHandler::with_settings(
                Arc::new(SearchSchemeParser),
                -1,
                MAIN_SEPARATOR_STR,
                AuthenticationType::NoAuthentication,
                None,
            )),
        );

        let default_parser = || Arc::new(DefaultSchemeParser::default());
        registry.register(
            protocol::FTP,
            Arc::new(DefaultSchemeHandler::with_settings(
                default_parser(),
                21,
                "/",
                AuthenticationType::AuthenticationRequired,
                Some(Credentials::new("anonymous", "anonymous_coward@mucommander.com")),
            )),
        );
        registry.register(
            protocol::SFTP,
            Arc::new(DefaultSchemeHandler::with_settings(
                default_parser(),
                22,
                "/",
                AuthenticationType::AuthenticationRequired,
                None,
            )),
        );
        registry.register(
            protocol::HDFS,
            Arc::new(DefaultSchemeHandler::with_settings(
                Arc::new(DefaultSchemeParser::with_parse_query(true)),
                8020,
                "/",
                AuthenticationType::AuthenticationOptional,
                None,
            )),
        );
        registry.register(
            protocol::HTTP,
            Arc::new(DefaultSchemeHandler::with_settings(
                Arc::new(DefaultSchemeParser::with_parse_query(true)),
                80,
                "/",
                AuthenticationType::AuthenticationOptional,
                None,
            )),
        );
        registry.register(
            protocol::S3,
            Arc::new(DefaultSchemeHandler::with_settings(
                Arc::new(DefaultSchemeParser::with_parse_query(true)),
                443,
                "/",
                AuthenticationType::AuthenticationRequired,
                None,
            )),
        );
        registry.register(
            protocol::WEBDAV,
            Arc::new(DefaultSchemeHandler::with_settings(
                Arc::new(DefaultSchemeParser::with_parse_query(true)),
                80,
                "/",
                AuthenticationType::AuthenticationRequired,
                None,
            )),
        );
        registry.register(
            protocol::HTTPS,
            Arc::new(DefaultSchemeHandler::with_settings(
                Arc::new(DefaultSchemeParser::with_parse_query(true)),
                443,
                "/",
                AuthenticationType::AuthenticationOptional,
                None,
            )),
        );
        registry.register(
            protocol::WEBDAVS,
            Arc::new(DefaultSchemeHandler::with_settings(
                Arc::new(DefaultSchemeParser::with_parse_query(true)),
                443,
                "/",
                AuthenticationType::AuthenticationRequired,
                None,
            )),
        );
        registry.register(
            protocol::NFS,
            Arc::new(DefaultSchemeHandler::with_settings(
                default_parser(),
                2049,
                "/",
                AuthenticationType::NoAuthentication,
                None,
            )),
        );
        registry.register(
            protocol::VSPHERE,
            Arc::new(DefaultSchemeHandler::with_settings(
                Arc::new(DefaultSchemeParser::with_parse_query(true)),
                443,
                "/",
                AuthenticationType::AuthenticationRequired,
                None,
            )),
        );
        registry.register(
            protocol::SMB,
            Arc::new(DefaultSchemeHandler::with_smb_realm(default_parser())),
        );

        registry
    }

    /// Регистрирует (или заменяет) обработчик схемы; имя приводится к нижнему регистру.
    pub fn register(
        &mut self,
        scheme: &str,
        handler: Arc<dyn SchemeHandler>,
    ) -> Option<Arc<dyn SchemeHandler>> {
        self.handlers.insert(scheme.to_lowercase(), handler)
    }

    /// Удаляет обработчик схемы, возвращая прежний (если был).
    pub fn unregister(&mut self, scheme: &str) -> Option<Arc<dyn SchemeHandler>> {
        self.handlers.remove(&scheme.to_lowercase())
    }

    /// Возвращает зарегистрированный обработчик схемы, не подставляя обработчик по умолчанию.
    #[must_use]
    pub fn registered_handler(&self, scheme: &str) -> Option<Arc<dyn SchemeHandler>> {
        self.handlers.get(&scheme.to_lowercase()).cloned()
    }

    /// Возвращает обработчик схемы или обработчик по умолчанию.
    #[must_use]
    pub fn handler_for(&self, scheme: &str) -> Arc<dyn SchemeHandler> {
        self.registered_handler(scheme)
            .map_or_else(|| Arc::clone(&self.default_handler), |handler| handler)
    }

    /// Обработчик по умолчанию для незарегистрированных схем.
    #[must_use]
    pub fn default_handler(&self) -> &Arc<dyn SchemeHandler> {
        &self.default_handler
    }
}

impl Default for SchemeRegistry {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct UpperCanonizer;

    impl PathCanonizer for UpperCanonizer {
        fn canonize(&self, path: &str) -> String {
            path.to_uppercase()
        }
    }

    struct NoCanonizerParser;

    impl SchemeParser for NoCanonizerParser {
        fn parse(
            &self,
            location: &str,
            file_url: &mut FileUrl,
            _registry: &SchemeRegistry,
        ) -> Result<(), UrlError> {
            file_url.set_scheme("custom");
            file_url.set_path(location);
            Ok(())
        }
    }

    fn handler_of(handler: Arc<dyn SchemeHandler>) -> FileUrl {
        FileUrl::with_handler(handler)
    }

    #[test]
    fn default_scheme_handler__new__has_java_defaults() {
        let handler = DefaultSchemeHandler::new();
        assert_eq!(handler.standard_port(), -1);
        assert_eq!(handler.path_separator(), MAIN_SEPARATOR_STR);
        assert_eq!(handler.authentication_type(), AuthenticationType::NoAuthentication);
        assert!(handler.guest_credentials().is_none());
        let url = FileUrl::with_handler(Arc::new(handler));
        let realm = url.realm();
        assert_eq!(realm.path(), "/");
    }

    #[test]
    fn default_scheme_handler__default__same_as_new() {
        let handler = DefaultSchemeHandler::default();
        assert_eq!(handler.standard_port(), -1);
        assert_eq!(handler.authentication_type(), AuthenticationType::NoAuthentication);
    }

    #[test]
    fn default_scheme_handler__with_settings__exposes_values_and_root_realm() {
        let parser = Arc::new(DefaultSchemeParser::new());
        let handler = DefaultSchemeHandler::with_settings(
            parser,
            2121,
            "/",
            AuthenticationType::AuthenticationRequired,
            Some(Credentials::new("guest", "pw")),
        );
        assert_eq!(handler.standard_port(), 2121);
        assert_eq!(handler.path_separator(), "/");
        assert_eq!(handler.authentication_type(), AuthenticationType::AuthenticationRequired);
        assert_eq!(handler.guest_credentials().map(Credentials::login), Some("guest"));
        assert!(handler.parser().local_path_canonizer().is_some());

        let mut url = handler_of(Arc::new(handler));
        url.set_path("/a/b");
        let realm = url.realm();
        assert_eq!(realm.path(), "/");
    }

    #[test]
    fn smb_handler__realm__keeps_share_prefix() {
        let registry = SchemeRegistry::with_builtin_handlers("/home/fixture");
        let url = FileUrl::parse("smb://server/share/dir/file", &registry).expect("parse");
        assert_eq!(url.realm().path(), "/share/");
    }

    #[test]
    fn default_scheme_parser__new_and_default__keep_query_in_path() {
        let registry =
            SchemeRegistry::with_default_handler(Arc::new(DefaultSchemeHandler::with_settings(
                Arc::new(DefaultSchemeParser::new()),
                0,
                "/",
                AuthenticationType::NoAuthentication,
                None,
            )));
        let url = FileUrl::parse("x://host/a?b", &registry).expect("parse");
        assert_eq!(url.path(), "/a?b");
        assert!(url.query().is_none());

        let default_registry =
            SchemeRegistry::with_default_handler(Arc::new(DefaultSchemeHandler::with_settings(
                Arc::new(DefaultSchemeParser::default()),
                0,
                "/",
                AuthenticationType::NoAuthentication,
                None,
            )));
        let url = FileUrl::parse("x://host/a?b", &default_registry).expect("parse");
        assert_eq!(url.path(), "/a?b");
    }

    #[test]
    fn default_scheme_parser__with_parse_query__extracts_query() {
        let registry =
            SchemeRegistry::with_default_handler(Arc::new(DefaultSchemeHandler::with_settings(
                Arc::new(DefaultSchemeParser::with_parse_query(true)),
                0,
                "/",
                AuthenticationType::NoAuthentication,
                None,
            )));
        let url = FileUrl::parse("x://host/a?b", &registry).expect("parse");
        assert_eq!(url.path(), "/a");
        assert_eq!(url.query(), Some("b"));
    }

    #[test]
    fn default_scheme_parser__with_canonizer__uses_custom_canonizer() {
        let registry =
            SchemeRegistry::with_default_handler(Arc::new(DefaultSchemeHandler::with_settings(
                Arc::new(DefaultSchemeParser::with_canonizer(Arc::new(UpperCanonizer), false)),
                0,
                "/",
                AuthenticationType::NoAuthentication,
                None,
            )));
        let url = FileUrl::parse("x://host/a", &registry).expect("parse");
        assert_eq!(url.path(), "/A");
    }

    #[test]
    fn scheme_parser__local_path_canonizer__none_by_default() {
        assert!(NoCanonizerParser.local_path_canonizer().is_none());
        let registry = SchemeRegistry::new();
        let mut url = FileUrl::with_handler(Arc::new(DefaultSchemeHandler::default()));
        NoCanonizerParser.parse("custom://x", &mut url, &registry).expect("parse");
        assert_eq!(url.scheme(), "custom");
        assert_eq!(url.path(), "/custom://x");
    }

    #[test]
    fn default_scheme_parser__local_path_without_file_handler__err() {
        let registry = SchemeRegistry::new();
        let error = FileUrl::parse("/tmp/file", &registry).expect_err("missing file handler");
        assert_eq!(error, UrlError::MissingFileHandler);
    }

    #[test]
    fn default_scheme_parser__file_handler_without_canonizer__uses_parser_canonizer() {
        let mut registry = SchemeRegistry::new();
        registry.register(
            protocol::FILE,
            Arc::new(DefaultSchemeHandler::with_settings(
                Arc::new(NoCanonizerParser),
                -1,
                "/",
                AuthenticationType::NoAuthentication,
                None,
            )),
        );
        let url = FileUrl::parse("/a/../b", &registry).expect("parse local");
        assert_eq!(url.scheme(), "file");
        assert_eq!(url.host(), Some("localhost"));
        assert_eq!(url.path(), "/b");
    }

    #[test]
    fn search_scheme_parser__malformed__err() {
        let parser = SearchSchemeParser;
        let registry = SchemeRegistry::new();
        let mut url = FileUrl::with_handler(Arc::new(DefaultSchemeHandler::default()));
        assert_eq!(parser.parse("find://host", &mut url, &registry), Err(UrlError::ParserError));
        assert_eq!(
            parser.parse("host/path", &mut url, &registry),
            Err(UrlError::NotAbsolute("host/path".to_owned()))
        );
    }

    #[test]
    fn registry__register_unregister__are_case_insensitive() {
        let mut registry = SchemeRegistry::default();
        let handler = Arc::new(DefaultSchemeHandler::new());
        assert!(registry.register("TEST", handler).is_none());
        assert!(registry.registered_handler("test").is_some());
        assert_eq!(registry.handler_for("TeSt").standard_port(), -1);
        assert_eq!(registry.default_handler().standard_port(), -1);
        assert!(registry.unregister("TeSt").is_some());
        assert!(registry.registered_handler("test").is_none());
        assert!(registry.unregister("test").is_none());
    }

    #[test]
    fn registry__with_builtin_handlers__registers_known_schemes() {
        let registry = SchemeRegistry::with_builtin_handlers("/home/fixture");
        for scheme in [
            protocol::FILE,
            protocol::FIND,
            protocol::FTP,
            protocol::SFTP,
            protocol::HDFS,
            protocol::HTTP,
            protocol::S3,
            protocol::WEBDAV,
            protocol::HTTPS,
            protocol::WEBDAVS,
            protocol::NFS,
            protocol::VSPHERE,
            protocol::SMB,
        ] {
            assert!(registry.registered_handler(scheme).is_some(), "missing {scheme}");
        }
        assert!(registry.registered_handler("unknown").is_none());
        assert_eq!(registry.handler_for("unknown").standard_port(), -1);
    }
}
