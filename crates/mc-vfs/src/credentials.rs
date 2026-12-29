//! Учётные данные, тип аутентификации схемы и трейт [`CredentialStore`].

use std::fmt;
use std::hash::{Hash, Hasher};

use crate::file_url::FileUrl;

/// Пара логин/пароль (`Credentials` Java-оригинала).
///
/// `PartialEq`/`Hash` намеренно учитывают только логин — как
/// `Credentials.equals(Object)`/`hashCode()` в Java. Для сравнения с паролем
/// используйте [`Credentials::equals_with_password`].
#[derive(Debug, Clone)]
pub struct Credentials {
    login: String,
    password: String,
}

impl Credentials {
    /// Создаёт пару логин/пароль; `null` в Java соответствуют пустые строки.
    #[must_use]
    pub fn new(login: &str, password: &str) -> Self {
        Self { login: login.to_owned(), password: password.to_owned() }
    }

    /// Логин; пустая строка допустима.
    #[must_use]
    pub fn login(&self) -> &str {
        &self.login
    }

    /// Пароль; пустая строка допустима.
    #[must_use]
    pub fn password(&self) -> &str {
        &self.password
    }

    /// Пароль, в котором каждый символ заменён на `*`
    /// (`Credentials.getMaskedPassword`: Java `replaceAll(".", "*")`).
    ///
    /// Как и Java-regex `.`, не заменяет символы-разделители строк
    /// (`\n`, `\r`, `\u{0085}`, `\u{2028}`, `\u{2029}`); суррогатная
    /// пара (эмодзи) считается одним символом.
    #[must_use]
    pub fn masked_password(&self) -> String {
        self.password
            .chars()
            .map(|ch| {
                if matches!(ch, '\n' | '\r' | '\u{0085}' | '\u{2028}' | '\u{2029}') {
                    ch
                } else {
                    '*'
                }
            })
            .collect()
    }

    /// Java-совместимый `hashCode` (`Credentials.hashCode`: хеш логина по
    /// кодовым единицам UTF-16, пароль не учитывается).
    #[must_use]
    pub fn java_hash_code(&self) -> i32 {
        crate::file_url::java_string_hash(&self.login)
    }

    /// `true`, если и логин, и пароль пусты.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.login.is_empty() && self.password.is_empty()
    }

    /// Сравнивает логины и (при `password_sensitive`) пароли.
    #[must_use]
    pub fn equals_with_password(&self, other: &Self, password_sensitive: bool) -> bool {
        self.login == other.login && (!password_sensitive || self.password == other.password)
    }
}

/// Источник учётных данных для URL (`Authenticator` Java-оригинала).
///
/// Вызывается фабрикой файлов перед созданием файла для схем с
/// [`AuthenticationType`] не [`AuthenticationType::NoAuthentication`], если URL
/// ещё не содержит credentials. Реализация подставляет credentials (и, при
/// необходимости, свойства URL).
pub trait CredentialStore: Send + Sync {
    /// Аутентифицирует `file_url`, изменяя его на месте.
    fn authenticate(&self, file_url: &mut FileUrl);
}

impl PartialEq for Credentials {
    fn eq(&self, other: &Self) -> bool {
        self.login == other.login
    }
}

impl Eq for Credentials {}

impl Hash for Credentials {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.login.hash(state);
    }
}

impl fmt::Display for Credentials {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.login)
    }
}

/// Тип аутентификации, используемый протоколом схемы (`AuthenticationType`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AuthenticationType {
    /// Аутентификация не используется.
    NoAuthentication,
    /// Аутентификация возможна, но не обязательна.
    AuthenticationOptional,
    /// Аутентификация обязательна.
    AuthenticationRequired,
}

impl AuthenticationType {
    /// Имя константы Java-оригинала (`NO_AUTHENTICATION`, …).
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::NoAuthentication => "NO_AUTHENTICATION",
            Self::AuthenticationOptional => "AUTHENTICATION_OPTIONAL",
            Self::AuthenticationRequired => "AUTHENTICATION_REQUIRED",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::hash_map::DefaultHasher;

    fn hash_of(value: &impl Hash) -> u64 {
        let mut hasher = DefaultHasher::new();
        value.hash(&mut hasher);
        hasher.finish()
    }

    #[test]
    fn new__stores_login_and_password() {
        let credentials = Credentials::new("user", "secret");
        assert_eq!(credentials.login(), "user");
        assert_eq!(credentials.password(), "secret");
    }

    #[test]
    fn is_empty__both_blank__true() {
        assert!(Credentials::new("", "").is_empty());
        assert!(!Credentials::new("user", "").is_empty());
        assert!(!Credentials::new("", "secret").is_empty());
    }

    #[test]
    fn masked_password__replaces_each_char__same_length() {
        assert_eq!(Credentials::new("u", "secret").masked_password(), "******");
        assert_eq!(Credentials::new("u", "пароль").masked_password(), "******");
        assert_eq!(Credentials::new("u", "").masked_password(), "");
    }

    #[test]
    fn equals_with_password__password_sensitive__compares_both() {
        let first = Credentials::new("user", "one");
        let second = Credentials::new("user", "two");
        assert!(!first.equals_with_password(&second, true));
        assert!(first.equals_with_password(&second, false));
    }

    #[test]
    fn equals_and_hash__same_login__ignore_password() {
        let first = Credentials::new("user", "one");
        let second = Credentials::new("user", "two");
        assert_eq!(first, second);
        assert_eq!(hash_of(&first), hash_of(&second));
        assert_ne!(first, Credentials::new("other", "one"));
    }

    #[test]
    fn display__credentials__prints_login_only() {
        assert_eq!(Credentials::new("user", "secret").to_string(), "user");
    }

    #[test]
    fn authentication_type__as_str__matches_java_names() {
        assert_eq!(AuthenticationType::NoAuthentication.as_str(), "NO_AUTHENTICATION");
        assert_eq!(AuthenticationType::AuthenticationOptional.as_str(), "AUTHENTICATION_OPTIONAL");
        assert_eq!(AuthenticationType::AuthenticationRequired.as_str(), "AUTHENTICATION_REQUIRED");
    }
}
