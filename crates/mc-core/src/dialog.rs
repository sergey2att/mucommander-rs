//! Головные замены диалогов и аутентификации смены каталога.
//!
//! В Java `BrowseLocationThread` и `LocationChanger` показывают
//! `InformationDialog`/`QuestionDialog`/`DownloadDialog`/`AuthDialog` и просят
//! `CredentialsManager` подобрать/сохранить учётные данные. В Rust диалоги
//! вынесены в трейт [`LocationDialogs`], а аутентификация — в трейт
//! [`LocationAuth`] (полноценный `CredentialsManager`/`AuthDialog` —
//! `mc-auth`, этап 8.7).
//!
//! [`CredentialsMapping`] и [`AuthAnswer`] — временные типы этапа 8.6 до
//! `mc-auth` (см. `docs/BACKLOG.md` #77).

use mc_translator::Translator;
use mc_vfs::{Credentials, FileHandle, FileUrl};

/// Действие вопроса «просмотреть или загрузить файл?»
/// (`BrowseLocationThread.BrowseLocationThreadAction`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrowseLocationAction {
    /// Отмена (`CANCEL`, ключ `cancel`).
    Cancel,
    /// Просмотр содержимого архива (`BROWSE`, ключ `browse`).
    Browse,
    /// Загрузка файла (`DOWNLOAD`, ключ `download`).
    Download,
}

impl BrowseLocationAction {
    /// Варианты диалога в порядке Java (`BROWSE`, `DOWNLOAD`, `CANCEL`).
    pub const ALL: [Self; 3] = [Self::Browse, Self::Download, Self::Cancel];

    /// Ключ словаря (`actionKey`).
    #[must_use]
    pub const fn action_key(self) -> &'static str {
        match self {
            Self::Cancel => "cancel",
            Self::Browse => "browse",
            Self::Download => "download",
        }
    }

    /// Локализованное имя действия (`getActionName`).
    #[must_use]
    pub fn action_name(self, translator: &Translator) -> String {
        translator.get(self.action_key())
    }
}

/// Обработчики диалогов смены каталога (headless-замена Swing-диалогов
/// `InformationDialog`, `QuestionDialog` и `DownloadDialog`).
///
/// Тексты (`title`, `message`, `detail`) уже переведены ядром через
/// [`Translator`]; `ask_download_or_browse` возвращает `None` для закрытого
/// диалога (`DIALOG_DISPOSED_ACTION`).
pub trait LocationDialogs: Send + Sync {
    /// `showFolderDoesNotExistDialog`: каталог не существует или недоступен.
    fn show_folder_does_not_exist(&self, title: &str, message: &str);

    /// `showFailedToReadFolderDialog`: каталог не читается.
    fn show_failed_to_read_folder(&self, title: &str, message: &str);

    /// `showAccessErrorDialog`: ошибка доступа к каталогу с подробностью
    /// (`Exception.getMessage()` в Java).
    fn show_access_error(&self, title: &str, message: &str, detail: Option<&str>);

    /// Вопрос «Would you like to browse or download this file ?»
    /// (`QuestionDialog` с вариантами `BROWSE`/`DOWNLOAD`/`CANCEL`).
    fn ask_download_or_browse(
        &self,
        file: &FileHandle,
        message: &str,
        actions: &[BrowseLocationAction],
    ) -> Option<BrowseLocationAction>;

    /// Показывает диалог загрузки файла (`showDownloadDialog`).
    fn show_download_dialog(&self, file: &FileHandle);
}

/// Заглушка диалогов: сообщения игнорируются, вопрос считается закрытым
/// (смена каталога к browsable-файлу молча отменяется, как при закрытом
/// `QuestionDialog`).
#[derive(Debug, Default, Clone, Copy)]
pub struct NoopDialogs;

impl LocationDialogs for NoopDialogs {
    fn show_folder_does_not_exist(&self, _title: &str, _message: &str) {}

    fn show_failed_to_read_folder(&self, _title: &str, _message: &str) {}

    fn show_access_error(&self, _title: &str, _message: &str, _detail: Option<&str>) {}

    fn ask_download_or_browse(
        &self,
        _file: &FileHandle,
        _message: &str,
        _actions: &[BrowseLocationAction],
    ) -> Option<BrowseLocationAction> {
        None
    }

    fn show_download_dialog(&self, _file: &FileHandle) {}
}

/// Учётные данные, привязанные к realm локации (`CredentialsMapping` до
/// `mc-auth` этапа 8.7).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CredentialsMapping {
    credentials: Credentials,
    realm: FileUrl,
    persistent: bool,
}

impl CredentialsMapping {
    /// Создаёт отображение; `realm` приводится к realm локации
    /// (`realm.getRealm()` в конструкторе Java).
    #[must_use]
    pub fn new(credentials: Credentials, realm: &FileUrl, persistent: bool) -> Self {
        Self { credentials, realm: realm.realm(), persistent }
    }

    /// Учётные данные (`getCredentials`).
    #[must_use]
    pub const fn credentials(&self) -> &Credentials {
        &self.credentials
    }

    /// Realm локации без пути и credentials (`getRealm`).
    #[must_use]
    pub const fn realm(&self) -> &FileUrl {
        &self.realm
    }

    /// Сохранять ли учётные данные на диск (`isPersistent`).
    #[must_use]
    pub const fn is_persistent(&self) -> bool {
        self.persistent
    }
}

/// Ответ диалога аутентификации (`AuthDialog`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AuthAnswer {
    /// Выбранные/введённые учётные данные; `None` — пользователь отменил
    /// диалог (`getCredentialsMapping() == null`).
    pub mapping: Option<CredentialsMapping>,
    /// Выбрана ли гостевая аутентификация (`guestCredentialsSelected`).
    pub guest_credentials_selected: bool,
}

impl AuthAnswer {
    /// Отмена диалога.
    #[must_use]
    pub fn cancelled() -> Self {
        Self::default()
    }

    /// Диалог вернул учётные данные.
    #[must_use]
    pub const fn with_credentials(
        mapping: CredentialsMapping,
        guest_credentials_selected: bool,
    ) -> Self {
        Self { mapping: Some(mapping), guest_credentials_selected }
    }
}

/// Аутентификация при смене каталога (замена `AuthDialog` и
/// `CredentialsManager` этапа 8.7).
///
/// Методы по умолчанию соответствуют пустому менеджеру учётных данных:
/// сохранённых данных нет, диалог отменён, `authenticate` применяет
/// переданный mapping как `CredentialsManager.authenticate`.
pub trait LocationAuth: Send + Sync {
    /// Есть ли сохранённые учётные данные для локации
    /// (`CredentialsManager.getMatchingCredentials(url).length > 0`).
    fn has_matching_credentials(&self, _url: &FileUrl) -> bool {
        false
    }

    /// Есть ли для локации SFTP-учётные данные с приватным ключом
    /// (`BrowseLocationThread.isSftpWithPrivateKey`).
    fn is_sftp_with_private_key(&self, _url: &FileUrl) -> bool {
        false
    }

    /// Применяет учётные данные к URL (`CredentialsManager.authenticate`):
    /// устанавливает credentials и копирует отсутствующие properties realm.
    fn authenticate(&self, url: &mut FileUrl, mapping: &CredentialsMapping) {
        url.set_credentials(Some(mapping.credentials().clone()));
        let realm = mapping.realm();
        let properties: Vec<(String, Option<String>)> = realm
            .property_names()
            .map(|name| (name.to_owned(), realm.property(name).map(str::to_owned)))
            .collect();
        for (name, value) in properties {
            if url.property(&name).is_none() {
                url.set_property(&name, value.as_deref());
            }
        }
    }

    /// Запоминает проверенные учётные данные (`CredentialsManager.addCredentials`).
    /// Как и в Java, пустые credentials игнорируются.
    fn add_credentials(&self, _mapping: &CredentialsMapping) {}

    /// Диалог аутентификации (`AuthDialog`): `None` в ответе — отмена.
    fn ask_credentials(
        &self,
        _url: &FileUrl,
        _auth_failed: bool,
        _error_message: Option<&str>,
    ) -> AuthAnswer {
        AuthAnswer::cancelled()
    }
}

/// Заглушка аутентификации: сохранённых учётных данных нет, диалог отменяется.
#[derive(Debug, Default, Clone, Copy)]
pub struct NoopAuth;

impl LocationAuth for NoopAuth {}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::english;
    use mc_vfs::SchemeRegistry;

    fn url(location: &str) -> FileUrl {
        FileUrl::parse(location, &SchemeRegistry::with_builtin_handlers("")).expect("url")
    }

    #[test]
    fn action_key_and_name__english__match_java_fixture() {
        let translator = english();
        let cases = [
            (BrowseLocationAction::Cancel, "cancel", "Cancel"),
            (BrowseLocationAction::Browse, "browse", "Browse"),
            (BrowseLocationAction::Download, "download", "Download"),
        ];
        for (action, key, name) in cases {
            assert_eq!(action.action_key(), key);
            assert_eq!(action.action_name(&translator), name);
        }
        assert_eq!(
            BrowseLocationAction::ALL,
            [
                BrowseLocationAction::Browse,
                BrowseLocationAction::Download,
                BrowseLocationAction::Cancel,
            ]
        );
    }

    #[test]
    fn noop_dialogs__all_methods__ignore() {
        let dialogs = NoopDialogs;
        let file = FileHandle::new(std::sync::Arc::new(mc_vfs::DummyFile::new(url("file:///x"))));
        dialogs.show_folder_does_not_exist("t", "m");
        dialogs.show_failed_to_read_folder("t", "m");
        dialogs.show_access_error("t", "m", Some("detail"));
        assert_eq!(dialogs.ask_download_or_browse(&file, "m", &BrowseLocationAction::ALL), None);
        dialogs.show_download_dialog(&file);
    }

    #[test]
    fn credentials_mapping__new__normalizes_realm_and_exposes_fields() {
        let realm = url("ftp://user:secret@host:2121/dir/file?q=1");
        let mapping = CredentialsMapping::new(Credentials::new("u", "p"), &realm, true);
        assert_eq!(mapping.credentials().login(), "u");
        assert_eq!(mapping.credentials().password(), "p");
        assert_eq!(mapping.realm().to_string(), "ftp://host:2121/");
        assert!(!mapping.realm().contains_credentials());
        assert!(mapping.is_persistent());
        assert_eq!(mapping.clone(), mapping);
    }

    #[test]
    fn auth_answer__cancelled_and_with_credentials__expose_fields() {
        let cancelled = AuthAnswer::cancelled();
        assert_eq!(cancelled.mapping, None);
        assert!(!cancelled.guest_credentials_selected);
        let mapping =
            CredentialsMapping::new(Credentials::new("g", ""), &url("ftp://host/"), false);
        let answer = AuthAnswer::with_credentials(mapping.clone(), true);
        assert_eq!(answer.mapping, Some(mapping));
        assert!(answer.guest_credentials_selected);
    }

    #[test]
    fn noop_auth__defaults__no_credentials_and_default_authenticate() {
        let auth = NoopAuth;
        let mut target = url("ftp://host/dir");
        assert!(!auth.has_matching_credentials(&target));
        assert!(!auth.is_sftp_with_private_key(&target));

        let mut realm = url("sftp://host/");
        realm.set_property("privateKeyPath", Some("/key"));
        realm.set_property("port", Some("2222"));
        let mapping = CredentialsMapping::new(Credentials::new("user", "pw"), &realm, true);
        auth.authenticate(&mut target, &mapping);
        assert_eq!(target.login(), Some("user"));
        assert_eq!(target.password(), Some("pw"));
        assert_eq!(target.property("privateKeyPath"), Some("/key"));
        assert_eq!(target.property("port"), Some("2222"));

        // Существующее свойство URL не перезаписывается (как в Java).
        let mut realm2 = url("ftp://host/");
        realm2.set_property("key", Some("from-realm"));
        let mapping2 = CredentialsMapping::new(Credentials::new("u2", "p2"), &realm2, false);
        let mut target2 = url("ftp://host/dir");
        target2.set_property("key", Some("own"));
        auth.authenticate(&mut target2, &mapping2);
        assert_eq!(target2.property("key"), Some("own"));

        auth.add_credentials(&mapping);
        let answer = auth.ask_credentials(&target, true, Some("denied"));
        assert_eq!(answer, AuthAnswer::cancelled());
    }
}
