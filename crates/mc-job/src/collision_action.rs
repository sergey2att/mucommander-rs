//! Действия диалога коллизии имён (`FileCollisionDialog.FileCollisionAction`).

use mc_translator::Translator;

/// Действие пользователя при коллизии имён в приёмнике.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FileCollisionAction {
    /// Спрашивать пользователя (значение по умолчанию, не выбор диалога).
    Ask,
    /// Отменить задание.
    Cancel,
    /// Пропустить текущий файл.
    Skip,
    /// Перезаписать приёмник.
    Overwrite,
    /// Перезаписать, если источник новее приёмника.
    OverwriteIfOlder,
    /// Перезаписать, если размеры источника и приёмника различаются.
    OverwriteIfSizeDiffers,
    /// Дописать приёмник (продолжить передачу).
    Resume,
    /// Переименовать файл в приёмнике.
    Rename,
}

impl FileCollisionAction {
    /// Ключ словаря для названия действия (`Translator.get(actionKey)`).
    #[must_use]
    pub const fn action_key(self) -> &'static str {
        match self {
            Self::Ask => "ask",
            Self::Cancel => "cancel",
            Self::Skip => "skip",
            Self::Overwrite => "overwrite",
            Self::OverwriteIfOlder => "overwrite_if_older",
            Self::OverwriteIfSizeDiffers => "overwrite_if_size_differs",
            Self::Resume => "resume",
            Self::Rename => "rename",
        }
    }

    /// Локализованное название действия (`getActionName`).
    #[must_use]
    pub fn action_name(self, translator: &Translator) -> String {
        translator.get(self.action_key())
    }

    /// Все действия в порядке объявления Java-перечисления.
    pub const ALL: [Self; 8] = [
        Self::Ask,
        Self::Cancel,
        Self::Skip,
        Self::Overwrite,
        Self::OverwriteIfOlder,
        Self::OverwriteIfSizeDiffers,
        Self::Resume,
        Self::Rename,
    ];
}

#[cfg(test)]
mod tests {
    use mc_translator::Locale;

    use super::*;

    #[test]
    fn action_key__every_action__matches_java_keys() {
        let keys: Vec<&str> =
            FileCollisionAction::ALL.iter().map(|action| action.action_key()).collect();
        assert_eq!(
            keys,
            [
                "ask",
                "cancel",
                "skip",
                "overwrite",
                "overwrite_if_older",
                "overwrite_if_size_differs",
                "resume",
                "rename",
            ]
        );
    }

    #[test]
    fn action_name__english_translator__localizes_keys() {
        let translator = Translator::bundled(&Locale::english()).expect("translator");
        assert_eq!(FileCollisionAction::Ask.action_name(&translator), "Ask");
        assert_eq!(FileCollisionAction::Cancel.action_name(&translator), "Cancel");
        assert_eq!(FileCollisionAction::Skip.action_name(&translator), "Skip");
        assert_eq!(FileCollisionAction::Overwrite.action_name(&translator), "Overwrite");
        assert_eq!(
            FileCollisionAction::OverwriteIfOlder.action_name(&translator),
            "Overwrite if older"
        );
        assert_eq!(
            FileCollisionAction::OverwriteIfSizeDiffers.action_name(&translator),
            "Overwrite if size differs"
        );
        assert_eq!(FileCollisionAction::Resume.action_name(&translator), "Resume");
        assert_eq!(FileCollisionAction::Rename.action_name(&translator), "Rename");
    }
}
