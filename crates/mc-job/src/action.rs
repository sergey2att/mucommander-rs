//! Действия диалогов задания (`FileJobAction`).

use mc_translator::Translator;

/// Действие пользователя в диалоге задания (`FileJobAction`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FileJobAction {
    /// Пропустить текущий файл.
    Skip,
    /// Пропускать ошибки до конца задания.
    SkipAll,
    /// Повторить операцию.
    Retry,
    /// Отменить задание.
    Cancel,
    /// Дописать файл (продолжить передачу).
    Append,
    /// Подтвердить.
    Ok,
}

impl FileJobAction {
    /// Ключ словаря для названия действия (`Translator.get(actionKey)`).
    #[must_use]
    pub const fn action_key(self) -> &'static str {
        match self {
            Self::Skip => "skip",
            Self::SkipAll => "skip_all",
            Self::Retry => "retry",
            Self::Cancel => "cancel",
            // В Java константа APPEND использует ключ "resume".
            Self::Append => "resume",
            Self::Ok => "ok",
        }
    }

    /// Локализованное название действия (`getActionName`).
    #[must_use]
    pub fn action_name(self, translator: &Translator) -> String {
        translator.get(self.action_key())
    }

    /// Все действия в порядке объявления Java-перечисления.
    pub const ALL: [Self; 6] =
        [Self::Skip, Self::SkipAll, Self::Retry, Self::Cancel, Self::Append, Self::Ok];
}

#[cfg(test)]
mod tests {
    use mc_translator::Locale;

    use super::*;

    #[test]
    fn action_key__every_action__matches_java_keys() {
        let keys: Vec<&str> = FileJobAction::ALL.iter().map(|action| action.action_key()).collect();
        assert_eq!(keys, ["skip", "skip_all", "retry", "cancel", "resume", "ok"]);
    }

    #[test]
    fn action_name__english_translator__localizes_keys() {
        let translator = Translator::bundled(&Locale::english()).expect("translator");
        assert_eq!(FileJobAction::Skip.action_name(&translator), "Skip");
        assert_eq!(FileJobAction::SkipAll.action_name(&translator), "Skip all");
        assert_eq!(FileJobAction::Retry.action_name(&translator), "Retry");
        assert_eq!(FileJobAction::Cancel.action_name(&translator), "Cancel");
        assert_eq!(FileJobAction::Append.action_name(&translator), "Resume");
        assert_eq!(FileJobAction::Ok.action_name(&translator), "OK");
    }
}
