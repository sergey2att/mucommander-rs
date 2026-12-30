//! Реестр действий UI, команды и контекстное меню (`ui/action/*`).
//!
//! Порт `ActionType`, `ActionId`, `ActionDescriptor`, `AbstractActionDescriptor`,
//! `ActionProperties`, `ActionParameters` и `ActionManager` (Java-оригинал,
//! коммит `cb3d4df`). Все встроенные действия регистрируются с категорией,
//! флагом `InvokesDialog` (суффикс `...` в подписи) и признаком наличия
//! иконки; подписи и подсказки берутся из встроенного словаря
//! [`Translator`].
//!
//! Отличия от Java:
//!
//! - нет глобальных статических карт и Swing-фабрик: [`ActionRegistry`] —
//!   обычное значение, принадлежащее [`crate::App`]; экземпляры действий —
//!   функции диспетчеризации в `App`, а не объекты `MuAction`;
//! - пользовательские команды (`CommandAction`) регистрируются из
//!   `mc-command` как действия `OpenWith_<alias>` (команды типа
//!   `NORMAL_COMMAND`);
//! - `ActionParameters` хранит строковые свойства (в Java — `Map<String,Object>`);
//! - исключения `IllegalArgumentException` заменены возвратом `None`/`false`.

use std::collections::BTreeMap;
use std::fmt;
use std::hash::{Hash, Hasher};

use mc_command::{Command, CommandType};
use mc_translator::Translator;

use crate::file_table::Column;

/// Тип идентификатора действия (`ActionId.ActionType`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[allow(clippy::enum_variant_names)]
pub enum ActionKind {
    /// Встроенное действие.
    Generic,
    /// Команда пользователя (`OpenWith_<alias>`).
    Command,
    /// Действие панели команд.
    CommandBar,
    /// Действие панели инструментов.
    Toolbar,
    /// Действие терминала.
    Terminal,
}

/// Идентификатор действия (`ActionId`).
///
/// Как и в Java, равенство и хеш учитывают только строку идентификатора,
/// тип в них не участвует.
#[derive(Debug, Clone)]
pub struct ActionId {
    id: String,
    kind: ActionKind,
}

impl ActionId {
    /// Создать идентификатор с указанным типом.
    #[must_use]
    pub fn new(id: impl Into<String>, kind: ActionKind) -> Self {
        Self { id: id.into(), kind }
    }

    /// Встроенное действие (`ActionId.asGenericAction`).
    #[must_use]
    pub fn generic(id: impl Into<String>) -> Self {
        Self::new(id, ActionKind::Generic)
    }

    /// Действие-команда (`ActionId.asCommandAction`).
    #[must_use]
    pub fn command(id: impl Into<String>) -> Self {
        Self::new(id, ActionKind::Command)
    }

    /// Действие панели команд (`ActionId.asCommandBarAction`).
    #[must_use]
    pub fn command_bar(id: impl Into<String>) -> Self {
        Self::new(id, ActionKind::CommandBar)
    }

    /// Действие панели инструментов (`ActionId.asToolBarAction`).
    #[must_use]
    pub fn toolbar(id: impl Into<String>) -> Self {
        Self::new(id, ActionKind::Toolbar)
    }

    /// Действие терминала (`ActionId.asTerminalAction`).
    #[must_use]
    pub fn terminal(id: impl Into<String>) -> Self {
        Self::new(id, ActionKind::Terminal)
    }

    /// Строка идентификатора (`getActionId`).
    #[must_use]
    pub fn id(&self) -> &str {
        &self.id
    }

    /// Тип идентификатора (`getType`).
    #[must_use]
    pub const fn kind(&self) -> ActionKind {
        self.kind
    }
}

impl PartialEq for ActionId {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

impl Eq for ActionId {}

impl PartialOrd for ActionId {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for ActionId {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.id.cmp(&other.id)
    }
}

impl Hash for ActionId {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.id.hash(state);
    }
}

impl fmt::Display for ActionId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.id)
    }
}

/// Категория действия (`ActionCategory`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ActionCategory {
    /// Все действия.
    All,
    /// Навигация.
    Navigation,
    /// Выделение и отметка.
    Selection,
    /// Вид и сортировка.
    View,
    /// Файловые операции.
    Files,
    /// Окно.
    Window,
    /// Вкладки.
    Tab,
    /// Прочее.
    Misc,
    /// Пользовательские команды.
    Commands,
    /// Терминал.
    Terminal,
}

impl ActionCategory {
    /// Все категории в порядке Java-перечисления.
    pub const ALL: [Self; 10] = [
        Self::All,
        Self::Navigation,
        Self::Selection,
        Self::View,
        Self::Files,
        Self::Window,
        Self::Tab,
        Self::Misc,
        Self::Commands,
        Self::Terminal,
    ];

    /// Ключ описания категории в словаре (`getDescriptionKey`).
    #[must_use]
    pub const fn description_key(self) -> &'static str {
        match self {
            Self::All => "action_categories.all",
            Self::Navigation => "action_categories.navigation",
            Self::Selection => "action_categories.selection",
            Self::View => "action_categories.view",
            Self::Files => "action_categories.file_operations",
            Self::Window => "action_categories.windows",
            Self::Tab => "action_categories.tabs",
            Self::Misc => "action_categories.misc",
            Self::Commands => "action_categories.commands",
            Self::Terminal => "action_categories.terminal",
        }
    }

    /// Локализованное имя категории (`getDescription`).
    #[must_use]
    pub fn description(self, translator: &Translator) -> String {
        translator.get(self.description_key())
    }

    /// Содержит ли категория действие с идентификатором `id`
    /// (`ActionCategory.contains`); `All` содержит любое действие.
    #[must_use]
    pub fn contains(self, registry: &ActionRegistry, id: &ActionId) -> bool {
        if self == Self::All {
            return true;
        }
        registry.category(id) == Some(self)
    }
}

/// Вариант подписи действия.
#[derive(Debug, Clone, PartialEq, Eq)]
enum LabelKind {
    /// Стандартный ключ `<id>.label`.
    Standard,
    /// Фиксированный ключ словаря.
    FixedKey(&'static str),
    /// `ToggleColumn.show/hide` с именем колонки.
    ToggleColumn(Column),
    /// `RecallWindow.label` с номером окна.
    RecallWindow(u8),
    /// Команда: `Open with <имя>`.
    Command(String),
}

/// Описание действия (`ActionDescriptor`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActionDescriptor {
    id: String,
    kind: ActionKind,
    category: Option<ActionCategory>,
    invokes_dialog: bool,
    has_icon: bool,
    label: LabelKind,
}

impl ActionDescriptor {
    /// Идентификатор действия (`getId`).
    #[must_use]
    pub fn id(&self) -> &str {
        &self.id
    }

    /// Тип идентификатора действия.
    #[must_use]
    pub const fn kind(&self) -> ActionKind {
        self.kind
    }

    /// Категория действия (`getCategory`).
    #[must_use]
    pub const fn category(&self) -> Option<ActionCategory> {
        self.category
    }

    /// Вызывает ли действие диалог (`@InvokesDialog`): к подписи экземпляра
    /// добавляется `...`.
    #[must_use]
    pub const fn invokes_dialog(&self) -> bool {
        self.invokes_dialog
    }

    /// Есть ли у действия стандартная иконка (`@NoIcon`).
    #[must_use]
    pub const fn has_icon(&self) -> bool {
        self.has_icon
    }

    /// Ключ подписи в словаре (`getLabelKey`).
    #[must_use]
    pub fn label_key(&self) -> String {
        match &self.label {
            LabelKind::Standard | LabelKind::Command(_) => format!("{}.label", self.id),
            LabelKind::FixedKey(key) => (*key).to_owned(),
            LabelKind::ToggleColumn(_) => "ToggleColumn.show".to_owned(),
            LabelKind::RecallWindow(_) => "RecallWindow.label".to_owned(),
        }
    }

    /// Базовая подпись действия без `...` (`ActionDescriptor.getLabel`;
    /// в Java при отсутствии значения в словаре возвращается ключ).
    #[must_use]
    pub fn label(&self, translator: &Translator) -> String {
        match &self.label {
            LabelKind::Standard => {
                let key = format!("{}.label", self.id);
                if !translator.has_value(&key, true) {
                    key
                } else if self.id == "RevealInDesktop" {
                    // Как `RevealInDesktopAction.Descriptor.getLabel`: подставляем
                    // имя файлового менеджера ОС в «Reveal in {0}».
                    let manager = if cfg!(target_os = "macos") {
                        "Finder".to_owned()
                    } else {
                        translator.get("file_manager")
                    };
                    translator.get_with_params(&key, &[&manager])
                } else {
                    translator.get(&key)
                }
            }
            LabelKind::FixedKey(key) => translator.get(key),
            LabelKind::ToggleColumn(column) => {
                let label = column.label(translator);
                translator.get_with_params("ToggleColumn.show", &[&label])
            }
            LabelKind::RecallWindow(number) => {
                translator.get_with_params("RecallWindow.label", &[&number.to_string()])
            }
            LabelKind::Command(display_name) => {
                let prefix = translator.get("file_menu.open_with");
                format!("{prefix} {display_name}")
            }
        }
    }

    /// Подсказка действия (`getTooltip`): `None`, если в словаре нет
    /// `<id>.tooltip`.
    #[must_use]
    pub fn tooltip(&self, translator: &Translator) -> Option<String> {
        let key = format!("{}.tooltip", self.id);
        translator.has_value(&key, true).then(|| translator.get(&key))
    }

    /// Описание действия (`getDescription`): подсказка, иначе подпись.
    #[must_use]
    pub fn description(&self, translator: &Translator) -> String {
        self.tooltip(translator).unwrap_or_else(|| self.label(translator))
    }
}

/// Свойства экземпляра действия (`ActionParameters`).
///
/// Два набора параметров равны, если совпадают идентификатор и свойства
/// (пустой набор эквивалентен отсутствию свойств, как в Java).
#[derive(Debug, Clone)]
pub struct ActionParameters {
    action_id: ActionId,
    properties: BTreeMap<String, String>,
}

impl ActionParameters {
    /// Параметры без свойств.
    #[must_use]
    pub const fn new(action_id: ActionId) -> Self {
        Self { action_id, properties: BTreeMap::new() }
    }

    /// Параметры со строковым свойством.
    #[must_use]
    pub fn with_property(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.properties.insert(key.into(), value.into());
        self
    }

    /// Идентификатор действия (`getActionId`).
    #[must_use]
    pub const fn action_id(&self) -> &ActionId {
        &self.action_id
    }

    /// Свойства инициализации (`getInitProperties`).
    #[must_use]
    pub const fn properties(&self) -> &BTreeMap<String, String> {
        &self.properties
    }

    /// Значение свойства.
    #[must_use]
    pub fn property(&self, key: &str) -> Option<&str> {
        self.properties.get(key).map(String::as_str)
    }
}

impl PartialEq for ActionParameters {
    fn eq(&self, other: &Self) -> bool {
        self.action_id == other.action_id
            && (self.properties.is_empty() && other.properties.is_empty()
                || self.properties == other.properties)
    }
}

impl Eq for ActionParameters {}

impl Hash for ActionParameters {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.action_id.hash(state);
        if self.properties.is_empty() {
            0_u32.hash(state);
        } else {
            self.properties.hash(state);
        }
    }
}

/// Запись таблицы встроенных действий.
struct BuiltinSpec {
    id: &'static str,
    category: Option<ActionCategory>,
    invokes_dialog: bool,
    has_icon: bool,
}

const fn d(
    id: &'static str,
    category: Option<ActionCategory>,
    invokes_dialog: bool,
    has_icon: bool,
) -> BuiltinSpec {
    BuiltinSpec { id, category, invokes_dialog, has_icon }
}

/// Встроенные действия (`ActionManager.registerActions`), порядок
/// регистрации сохранён для тестов/стабильности.
fn builtin_specs() -> Vec<BuiltinSpec> {
    vec![
        d("AddBookmark", Some(ActionCategory::Navigation), true, true),
        d("NewTab", Some(ActionCategory::Tab), false, true),
        d("BatchRename", Some(ActionCategory::Files), true, false),
        d("BringAllToFront", Some(ActionCategory::Window), false, false),
        d("CalculateChecksum", Some(ActionCategory::Files), true, false),
        d("ChangeDate", Some(ActionCategory::Files), true, false),
        d("ChangeLocation", Some(ActionCategory::Navigation), false, false),
        d("ChangePermissions", Some(ActionCategory::Files), true, false),
        d("CheckForUpdates", Some(ActionCategory::Misc), true, false),
        d("CloneTabToOtherPanel", Some(ActionCategory::Tab), false, false),
        d("CloseDuplicateTabs", Some(ActionCategory::Tab), false, false),
        d("CloseOtherTabs", Some(ActionCategory::Tab), false, false),
        d("CloseWindow", Some(ActionCategory::Window), false, true),
        d("CloseTab", Some(ActionCategory::Tab), false, false),
        d("CompareFolders", Some(ActionCategory::Selection), false, false),
        d("ConnectToServer", Some(ActionCategory::Navigation), true, true),
        d("Copy", Some(ActionCategory::Files), false, true),
        d("CopyFileBaseNames", Some(ActionCategory::Selection), false, false),
        d("CopyFileNames", Some(ActionCategory::Selection), false, false),
        d("CopyFilePaths", Some(ActionCategory::Selection), false, false),
        d("CopyFilesToClipboard", Some(ActionCategory::Selection), false, false),
        d("Find", Some(ActionCategory::Files), true, true),
        d("FocusPrevious", Some(ActionCategory::Navigation), false, false),
        d("FocusNext", Some(ActionCategory::Navigation), false, false),
        d("Delete", Some(ActionCategory::Files), false, true),
        d("Donate", Some(ActionCategory::Misc), false, false),
        d("DuplicateTab", Some(ActionCategory::Tab), false, false),
        d("Edit", Some(ActionCategory::Files), false, true),
        d("EditBookmarks", Some(ActionCategory::Navigation), true, true),
        d("EditCredentials", Some(ActionCategory::Navigation), true, true),
        d("Email", Some(ActionCategory::Files), true, true),
        d("EmptyTrash", Some(ActionCategory::Files), false, false),
        d("ExploreBookmarks", Some(ActionCategory::Navigation), false, false),
        d("GoBack", Some(ActionCategory::Navigation), false, true),
        d("GoForward", Some(ActionCategory::Navigation), false, true),
        d("GoToDocumentation", Some(ActionCategory::Misc), false, true),
        d("GoToForums", Some(ActionCategory::Misc), false, false),
        d("GoToHome", Some(ActionCategory::Navigation), false, true),
        d("GoToParent", Some(ActionCategory::Navigation), false, true),
        d("GoToParentInBothPanels", Some(ActionCategory::Navigation), false, false),
        d("GoToParentInOtherPanel", Some(ActionCategory::Navigation), false, false),
        d("GoToRoot", Some(ActionCategory::Navigation), false, false),
        d("GoToWebsite", Some(ActionCategory::Misc), false, false),
        d("InternalEdit", Some(ActionCategory::Files), false, true),
        d("InternalView", Some(ActionCategory::Files), false, true),
        d("InvertSelection", Some(ActionCategory::Selection), false, false),
        d("LocalCopy", None, false, true),
        d("MarkAll", Some(ActionCategory::Selection), false, false),
        d("MarkExtension", Some(ActionCategory::Selection), false, false),
        d("MarkGroup", Some(ActionCategory::Selection), true, true),
        d("MarkNextBlock", Some(ActionCategory::Selection), false, false),
        d("MarkNextPage", Some(ActionCategory::Selection), false, false),
        d("MarkNextRow", Some(ActionCategory::Selection), false, false),
        d("MarkPreviousBlock", Some(ActionCategory::Selection), false, false),
        d("MarkPreviousPage", Some(ActionCategory::Selection), false, false),
        d("MarkPreviousRow", Some(ActionCategory::Selection), false, false),
        d("MarkSelectedFile", Some(ActionCategory::Selection), false, false),
        d("MarkToFirstRow", Some(ActionCategory::Selection), false, false),
        d("MarkToLastRow", Some(ActionCategory::Selection), false, false),
        d("MaximizeWindow", Some(ActionCategory::Window), false, false),
        d("CombineFiles", Some(ActionCategory::Files), true, false),
        d("MinimizeWindow", Some(ActionCategory::Window), false, false),
        d("Mkdir", Some(ActionCategory::Files), false, true),
        d("Mkfile", Some(ActionCategory::Files), false, true),
        d("Move", Some(ActionCategory::Files), false, true),
        d("MoveTabToOtherPanel", Some(ActionCategory::Tab), false, false),
        d("NewWindow", Some(ActionCategory::Window), false, true),
        d("NextTab", Some(ActionCategory::Tab), false, false),
        d("Open", Some(ActionCategory::Navigation), false, false),
        d("OpenAs", Some(ActionCategory::Navigation), false, false),
        d("OpenCommandPrompt", Some(ActionCategory::Navigation), false, false),
        d("OpenInBothPanels", Some(ActionCategory::Navigation), false, false),
        d("OpenInNewTab", Some(ActionCategory::Navigation), false, false),
        d("OpenInOtherPanel", Some(ActionCategory::Navigation), false, false),
        d("OpenNatively", Some(ActionCategory::Navigation), false, false),
        d("OpenTrash", Some(ActionCategory::Navigation), false, false),
        d("OpenURLInBrowser", None, false, true),
        d("Pack", Some(ActionCategory::Files), true, true),
        d("PasteClipboardFiles", Some(ActionCategory::Selection), false, false),
        d("PermanentDelete", Some(ActionCategory::Files), false, true),
        d("PopupLeftDriveButton", Some(ActionCategory::Navigation), false, false),
        d("PopupRightDriveButton", Some(ActionCategory::Navigation), false, false),
        d("PreviousTab", Some(ActionCategory::Tab), false, false),
        d("QuickFind", Some(ActionCategory::Files), true, false),
        d("Quit", Some(ActionCategory::Window), false, false),
        d("RecallNextWindow", Some(ActionCategory::Window), false, false),
        d("RecallPreviousWindow", Some(ActionCategory::Window), false, false),
        d("RecallWindow10", Some(ActionCategory::Window), false, false),
        d("RecallWindow1", Some(ActionCategory::Window), false, false),
        d("RecallWindow2", Some(ActionCategory::Window), false, false),
        d("RecallWindow3", Some(ActionCategory::Window), false, false),
        d("RecallWindow4", Some(ActionCategory::Window), false, false),
        d("RecallWindow5", Some(ActionCategory::Window), false, false),
        d("RecallWindow6", Some(ActionCategory::Window), false, false),
        d("RecallWindow7", Some(ActionCategory::Window), false, false),
        d("RecallWindow8", Some(ActionCategory::Window), false, false),
        d("RecallWindow9", Some(ActionCategory::Window), false, false),
        d("RecallWindow", Some(ActionCategory::Window), false, true),
        d("Refresh", Some(ActionCategory::View), false, true),
        d("Rename", Some(ActionCategory::Files), false, true),
        d("ReportBug", Some(ActionCategory::Misc), false, true),
        d("RevealInDesktop", Some(ActionCategory::Navigation), false, true),
        d("ReverseSortOrder", Some(ActionCategory::View), false, false),
        d("ShowInEnclosingFolder", Some(ActionCategory::Navigation), false, false),
        d("SelectPreviousBlock", Some(ActionCategory::Selection), false, false),
        d("SelectPreviousPage", Some(ActionCategory::Selection), false, false),
        d("SelectPreviousRow", Some(ActionCategory::Selection), false, false),
        d("SelectNextBlock", Some(ActionCategory::Selection), false, false),
        d("SelectNextPage", Some(ActionCategory::Selection), false, false),
        d("SelectNextRow", Some(ActionCategory::Selection), false, false),
        d("SelectFirstRow", Some(ActionCategory::Selection), false, false),
        d("SelectLastRow", Some(ActionCategory::Selection), false, false),
        d("SetSameFolder", Some(ActionCategory::View), false, true),
        d("SetTabTitle", Some(ActionCategory::Tab), true, false),
        d("ShowAbout", Some(ActionCategory::Misc), false, false),
        d("ShowBookmarksQL", Some(ActionCategory::Navigation), false, false),
        d("CustomizeCommandBar", Some(ActionCategory::View), true, false),
        d("ShowDebugConsole", Some(ActionCategory::Misc), false, false),
        d("ShowFileProperties", Some(ActionCategory::Files), false, true),
        d("ShowFilePopupMenu", Some(ActionCategory::Navigation), false, false),
        d("ShowFoldersSize", Some(ActionCategory::View), false, true),
        d("ShowKeyboardShortcuts", Some(ActionCategory::Misc), false, false),
        d("ShowParentFoldersQL", Some(ActionCategory::Navigation), false, false),
        d("ShowPreferences", Some(ActionCategory::Misc), true, true),
        d("ShowRecentExecutedFilesQL", Some(ActionCategory::Navigation), false, false),
        d("ShowRecentLocationsQL", Some(ActionCategory::Navigation), false, false),
        d("ShowRootFoldersQL", Some(ActionCategory::Navigation), false, false),
        d("ShowServerConnections", Some(ActionCategory::Files), true, true),
        d("ShowTabsQL", Some(ActionCategory::Navigation), false, false),
        d("SortByDate", Some(ActionCategory::View), false, false),
        d("SortByExtension", Some(ActionCategory::View), false, false),
        d("SortByGroup", Some(ActionCategory::View), false, false),
        d("SortByName", Some(ActionCategory::View), false, false),
        d("SortByOwner", Some(ActionCategory::View), false, false),
        d("SortByPermissions", Some(ActionCategory::View), false, false),
        d("SortBySize", Some(ActionCategory::View), false, false),
        d("SplitEqually", Some(ActionCategory::View), false, false),
        d("SplitFile", None, true, false),
        d("SplitHorizontally", Some(ActionCategory::View), false, false),
        d("SplitVertically", Some(ActionCategory::View), false, false),
        d("ToggleUseSinglePanel", Some(ActionCategory::View), false, false),
        d("Stop", Some(ActionCategory::Navigation), false, true),
        d("SwapFolders", Some(ActionCategory::View), false, true),
        d("SwitchActiveTable", Some(ActionCategory::Navigation), false, false),
        d("ToggleAutoSize", Some(ActionCategory::View), false, false),
        d("ToggleCommandBar", Some(ActionCategory::View), false, false),
        d("ToggleDateColumn", Some(ActionCategory::View), false, false),
        d("ToggleExtensionColumn", Some(ActionCategory::View), false, false),
        d("ToggleGroupColumn", Some(ActionCategory::View), false, false),
        d("ToggleHiddenFiles", Some(ActionCategory::View), false, false),
        d("ToggleLockTab", Some(ActionCategory::Tab), false, false),
        d("ToggleOwnerColumn", Some(ActionCategory::View), false, false),
        d("ToggleShowParentFolder", Some(ActionCategory::View), false, false),
        d("TogglePermissionsColumn", Some(ActionCategory::View), false, false),
        d("ToggleShowFoldersFirst", Some(ActionCategory::View), false, false),
        d("ToggleSizeColumn", Some(ActionCategory::View), false, false),
        d("ToggleStatusBar", Some(ActionCategory::View), false, false),
        d("ToggleTerminal", Some(ActionCategory::Navigation), false, true),
        d("ToggleToolBar", Some(ActionCategory::View), false, false),
        d("ToggleTree", Some(ActionCategory::View), false, false),
        d("UnmarkAll", Some(ActionCategory::Selection), false, false),
        d("UnmarkGroup", Some(ActionCategory::Selection), true, true),
        d("Unpack", Some(ActionCategory::Files), true, true),
        d("View", Some(ActionCategory::Files), false, true),
    ]
}

/// Идентификаторы встроенных действий в порядке регистрации `ActionManager`.
///
/// Порядок важен для приоритета совпадающих горячих клавиш по умолчанию:
/// `ActionProperties.addActionDescriptor` добавляет акселераторы по одному.
#[must_use]
pub fn registration_order() -> Vec<&'static str> {
    builtin_specs().iter().map(|spec| spec.id).collect()
}

/// Подпись для встроенного действия по его идентификатору: особые случаи
/// `ToggleColumn`, `RecallWindowN`, `Toggle*Bar` и команды.
fn builtin_label_kind(id: &str) -> LabelKind {
    let column = match id {
        "ToggleExtensionColumn" => Some(Column::Extension),
        "ToggleSizeColumn" => Some(Column::Size),
        "ToggleDateColumn" => Some(Column::Date),
        "TogglePermissionsColumn" => Some(Column::Permissions),
        "ToggleOwnerColumn" => Some(Column::Owner),
        "ToggleGroupColumn" => Some(Column::Group),
        _ => None,
    };
    if let Some(column) = column {
        return LabelKind::ToggleColumn(column);
    }
    if let Some(number) = id.strip_prefix("RecallWindow").and_then(|n| n.parse::<u8>().ok()) {
        return LabelKind::RecallWindow(number);
    }
    match id {
        "ToggleCommandBar" | "ToggleStatusBar" | "ToggleToolBar" => LabelKind::FixedKey(match id {
            "ToggleCommandBar" => "ToggleCommandBar.show",
            "ToggleStatusBar" => "ToggleStatusBar.show",
            _ => "ToggleToolBar.show",
        }),
        _ => LabelKind::Standard,
    }
}

/// Реестр действий и команд (`ActionManager` + `ActionProperties`).
#[derive(Debug, Clone)]
pub struct ActionRegistry {
    descriptors: BTreeMap<String, ActionDescriptor>,
    commands: BTreeMap<String, Command>,
}

impl Default for ActionRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl ActionRegistry {
    /// Создать реестр со всеми встроенными действиями (без команд).
    #[must_use]
    pub fn new() -> Self {
        let mut registry = Self { descriptors: BTreeMap::new(), commands: BTreeMap::new() };
        for spec in &builtin_specs() {
            let descriptor = ActionDescriptor {
                id: spec.id.to_owned(),
                kind: ActionKind::Generic,
                category: spec.category,
                invokes_dialog: spec.invokes_dialog,
                has_icon: spec.has_icon,
                label: builtin_label_kind(spec.id),
            };
            registry.descriptors.insert(spec.id.to_owned(), descriptor);
        }
        registry
    }

    /// Зарегистрировать действие (повторная регистрация заменяет описание).
    pub fn register_descriptor(
        &mut self,
        descriptor: ActionDescriptor,
    ) -> Option<ActionDescriptor> {
        self.descriptors.insert(descriptor.id.clone(), descriptor)
    }

    /// Зарегистрировать пользовательскую команду как действие
    /// `OpenWith_<alias>`; команды не типа `NORMAL_COMMAND` игнорируются,
    /// как в `ActionManager.registerActions`.
    pub fn register_command(&mut self, command: Command) -> bool {
        if command.command_type() != CommandType::Normal {
            return false;
        }
        let id = command_action_id(command.alias());
        let descriptor = ActionDescriptor {
            id: id.clone(),
            kind: ActionKind::Command,
            category: Some(ActionCategory::Commands),
            invokes_dialog: false,
            has_icon: false,
            label: LabelKind::Command(command.display_name().to_owned()),
        };
        self.descriptors.insert(id, descriptor);
        self.commands.insert(command.alias().to_owned(), command);
        true
    }

    /// Пользовательская команда по alias.
    #[must_use]
    pub fn command(&self, alias: &str) -> Option<&Command> {
        self.commands.get(alias)
    }

    /// Обычные пользовательские команды в порядке `Command.compare_java`
    /// (`CommandManager.commands` + фильтр `NORMAL_COMMAND`).
    #[must_use]
    pub fn normal_commands(&self) -> Vec<&Command> {
        let mut commands: Vec<&Command> = self.commands.values().collect();
        commands.sort_by(|first, second| first.compare_java(second));
        commands
    }

    /// Описание действия; для неизвестного идентификатора — `None`
    /// (в Java `NullActionDescriptor` с пустыми полями).
    #[must_use]
    pub fn descriptor(&self, id: &ActionId) -> Option<&ActionDescriptor> {
        self.descriptors.get(id.id())
    }

    /// Все зарегистрированные идентификаторы действий.
    #[must_use]
    pub fn action_ids(&self) -> Vec<ActionId> {
        self.descriptors
            .values()
            .map(|descriptor| ActionId::new(descriptor.id.clone(), descriptor.kind))
            .collect()
    }

    /// Зарегистрировано ли действие (`isActionExist`).
    #[must_use]
    pub fn is_action_exist(&self, id: &ActionId) -> bool {
        self.descriptors.contains_key(id.id())
    }

    /// Категория действия (`getActionCategory`).
    #[must_use]
    pub fn category(&self, id: &ActionId) -> Option<ActionCategory> {
        self.descriptor(id).and_then(ActionDescriptor::category)
    }

    /// Подпись экземпляра действия: с суффиксом `...` для `InvokesDialog`
    /// (`ActionManager.createActionAndIdPair`).
    #[must_use]
    pub fn action_label(&self, id: &ActionId, translator: &Translator) -> Option<String> {
        let descriptor = self.descriptor(id)?;
        let mut label = descriptor.label(translator);
        if descriptor.invokes_dialog() {
            label.push_str("...");
        }
        Some(label)
    }

    /// Ключ подписи действия (`getActionLabelKey`).
    #[must_use]
    pub fn action_label_key(&self, id: &ActionId) -> Option<String> {
        self.descriptor(id).map(ActionDescriptor::label_key)
    }

    /// Подсказка действия (`getActionTooltip`).
    #[must_use]
    pub fn action_tooltip(&self, id: &ActionId, translator: &Translator) -> Option<String> {
        self.descriptor(id).and_then(|descriptor| descriptor.tooltip(translator))
    }

    /// Описание действия (`getActionDescription`).
    #[must_use]
    pub fn action_description(&self, id: &ActionId, translator: &Translator) -> Option<String> {
        self.descriptor(id).map(|descriptor| descriptor.description(translator))
    }

    /// Непустые категории (в которых есть хотя бы одно действие) в порядке
    /// объявления `ActionCategory` (`TreeSet` Java).
    #[must_use]
    pub fn non_empty_categories(&self) -> Vec<ActionCategory> {
        let mut categories: Vec<ActionCategory> = ActionCategory::ALL
            .into_iter()
            .filter(|category| {
                *category != ActionCategory::All
                    && self
                        .descriptors
                        .values()
                        .any(|descriptor| descriptor.category == Some(*category))
            })
            .collect();
        categories.sort();
        categories
    }

    /// Извлечь идентификатор действия из пути класса
    /// (`ActionManager.extrapolateId`): `com.foo.NewTabAction` → `NewTab`.
    #[must_use]
    pub fn extrapolate_id(class_path: &str) -> String {
        let Some((_, after_dot)) = class_path.rsplit_once('.') else {
            return class_path.to_owned();
        };
        let Some(action) = after_dot.strip_suffix("Action") else {
            return class_path.to_owned();
        };
        action.to_owned()
    }
}

/// Идентификатор действия-команды (`OpenWith_<alias>`).
#[must_use]
pub fn command_action_id(alias: &str) -> String {
    format!("OpenWith_{alias}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use mc_translator::Locale;

    fn translator() -> Translator {
        Translator::bundled(&Locale::english()).expect("translator")
    }

    #[test]
    fn action_id__new_and_kinds__id_string_only_equality() {
        let generic = ActionId::generic("Copy");
        let command = ActionId::command("Copy");
        assert_eq!(generic, command);
        assert_eq!(generic.to_string(), "Copy");
        assert_eq!(generic.id(), "Copy");
        assert_eq!(generic.kind(), ActionKind::Generic);
        assert_eq!(command.kind(), ActionKind::Command);
        assert_eq!(ActionId::command_bar("X").kind(), ActionKind::CommandBar);
        assert_eq!(ActionId::toolbar("X").kind(), ActionKind::Toolbar);
        assert_eq!(ActionId::terminal("X").kind(), ActionKind::Terminal);
        assert_eq!(ActionId::new("X", ActionKind::Generic), ActionId::generic("X"));
        let mut set = std::collections::HashSet::new();
        set.insert(generic);
        assert!(set.contains(&command));
    }

    #[test]
    fn action_id__ordering__by_id_string() {
        assert!(ActionId::generic("A") < ActionId::generic("B"));
        assert!(ActionId::generic("Copy") < ActionId::command("OpenWith_x"));
        assert_eq!(
            ActionId::generic("A").partial_cmp(&ActionId::generic("A")),
            Some(std::cmp::Ordering::Equal)
        );
        let mut ids = [ActionId::generic("B"), ActionId::generic("A")];
        ids.sort();
        assert_eq!(ids[0], ActionId::generic("A"));
    }

    #[test]
    fn action_category__descriptions_contains_and_order() {
        let registry = ActionRegistry::new();
        let translator = translator();
        for category in ActionCategory::ALL {
            assert_ne!(category.description(&translator), "");
            assert!(category.description_key().starts_with("action_categories."));
        }
        assert!(ActionCategory::All.contains(&registry, &ActionId::generic("Copy")));
        assert!(ActionCategory::Files.contains(&registry, &ActionId::generic("Copy")));
        assert!(!ActionCategory::View.contains(&registry, &ActionId::generic("Copy")));
        assert!(!ActionCategory::Files.contains(&registry, &ActionId::generic("Unknown")));
        let categories = registry.non_empty_categories();
        assert!(categories.contains(&ActionCategory::Navigation));
        assert!(categories.contains(&ActionCategory::Selection));
        assert!(categories.contains(&ActionCategory::View));
        assert!(categories.contains(&ActionCategory::Files));
        assert!(categories.contains(&ActionCategory::Window));
        assert!(categories.contains(&ActionCategory::Tab));
        assert!(categories.contains(&ActionCategory::Misc));
        assert!(!categories.contains(&ActionCategory::All));
        assert!(!categories.contains(&ActionCategory::Commands));
        assert!(!categories.contains(&ActionCategory::Terminal));
        let mut sorted = categories.clone();
        sorted.sort();
        assert_eq!(categories, sorted);
    }

    #[test]
    fn action_descriptor__labels_tooltips_and_icons() {
        let registry = ActionRegistry::new();
        let translator = translator();
        let copy = ActionId::generic("Copy");
        let descriptor = registry.descriptor(&copy).expect("Copy");
        assert_eq!(descriptor.id(), "Copy");
        assert_eq!(descriptor.kind(), ActionKind::Generic);
        assert_eq!(descriptor.category(), Some(ActionCategory::Files));
        assert!(!descriptor.invokes_dialog());
        assert!(descriptor.has_icon());
        assert_eq!(descriptor.label_key(), "Copy.label");
        assert_eq!(descriptor.label(&translator), translator.get("Copy.label"));
        assert_eq!(descriptor.tooltip(&translator), Some(translator.get("Copy.tooltip")));
        assert_eq!(descriptor.description(&translator), translator.get("Copy.tooltip"));
        let unknown = registry.descriptor(&ActionId::generic("Nope"));
        assert!(unknown.is_none());

        let new_tab = ActionId::generic("NewTab");
        assert_eq!(
            registry.action_label(&new_tab, &translator).expect("label"),
            translator.get("NewTab.label")
        );
        assert_eq!(registry.action_label_key(&new_tab).as_deref(), Some("NewTab.label"));
        let find = ActionId::generic("Find");
        let label = registry.action_label(&find, &translator).expect("label");
        assert!(label.ends_with("..."), "{label}");
        assert!(registry.action_tooltip(&new_tab, &translator).is_some());
        assert!(registry.action_description(&copy, &translator).is_some());
        assert!(registry.action_label(&ActionId::generic("Nope"), &translator).is_none());
        assert!(registry.action_tooltip(&new_tab, &translator).is_some());
        assert!(registry.action_tooltip(&ActionId::generic("NewTab"), &translator).is_some());

        // Действие без tooltip в словаре: description == label.
        let fallback = ActionDescriptor {
            id: "NoSuchAction".to_owned(),
            kind: ActionKind::Generic,
            category: None,
            invokes_dialog: false,
            has_icon: false,
            label: LabelKind::Standard,
        };
        assert_eq!(fallback.label(&translator), "NoSuchAction.label");
        assert!(fallback.tooltip(&translator).is_none());
        assert_eq!(fallback.description(&translator), "NoSuchAction.label");
        let fixed = ActionDescriptor {
            id: "ToggleCommandBar".to_owned(),
            kind: ActionKind::Generic,
            category: Some(ActionCategory::View),
            invokes_dialog: false,
            has_icon: false,
            label: LabelKind::FixedKey("ToggleCommandBar.show"),
        };
        assert_eq!(fixed.label_key(), "ToggleCommandBar.show");
        assert_eq!(fixed.label(&translator), translator.get("ToggleCommandBar.show"));

        // ToggleColumn: подпись с именем колонки.
        let toggle_owner = ActionId::generic("ToggleOwnerColumn");
        let toggle_label = registry.action_label(&toggle_owner, &translator).expect("label");
        assert!(toggle_label.contains(&Column::Owner.label(&translator)));
        // RecallWindowN: подстановка номера окна.
        let recall = ActionId::generic("RecallWindow3");
        let recall_label = registry.action_label(&recall, &translator).expect("label");
        assert!(recall_label.contains('3'), "{recall_label}");
        let recall_param = ActionId::generic("RecallWindow");
        assert!(registry.action_label(&recall_param, &translator).is_some());
    }

    #[test]
    fn action_registry__all_builtins_registered_and_descriptors_consistent() {
        let registry = ActionRegistry::new();
        let ids = registry.action_ids();
        assert_eq!(ids.len(), builtin_specs().len());
        assert!(registry.is_action_exist(&ActionId::generic("Copy")));
        assert!(!registry.is_action_exist(&ActionId::generic("Nope")));
        assert_eq!(registry.category(&ActionId::generic("Copy")), Some(ActionCategory::Files));
        assert_eq!(registry.category(&ActionId::generic("LocalCopy")), None);
        assert_eq!(registry.category(&ActionId::generic("Nope")), None);
        for descriptor in registry.descriptors.values() {
            assert_ne!(descriptor.id, "");
            assert_ne!(descriptor.label_key(), "");
        }
        // Все особые описания и регистрация с перезаписью.
        let mut custom = registry;
        let old = custom.register_descriptor(ActionDescriptor {
            id: "Custom".to_owned(),
            kind: ActionKind::Generic,
            category: Some(ActionCategory::Misc),
            invokes_dialog: true,
            has_icon: false,
            label: LabelKind::Standard,
        });
        assert!(old.is_none());
        let replaced = custom.register_descriptor(ActionDescriptor {
            id: "Custom".to_owned(),
            kind: ActionKind::Generic,
            category: Some(ActionCategory::Misc),
            invokes_dialog: true,
            has_icon: false,
            label: LabelKind::Standard,
        });
        assert!(replaced.is_some());
        assert!(custom.is_action_exist(&ActionId::generic("Custom")));
        let defaulted = ActionRegistry::default();
        assert_eq!(defaulted.action_ids().len(), builtin_specs().len());
    }

    #[test]
    fn action_registry__reveal_in_desktop__uses_file_manager_name() {
        let registry = ActionRegistry::new();
        let translator = translator();
        let label = registry
            .action_label(&ActionId::generic("RevealInDesktop"), &translator)
            .expect("label");
        assert!(!label.contains("{0}"));
        let manager = if cfg!(target_os = "macos") {
            "Finder".to_owned()
        } else {
            translator.get("file_manager")
        };
        assert_eq!(label, format!("Reveal in {manager}"));
    }

    #[test]
    fn action_registry__commands_register_and_labels() {
        let registry = &mut ActionRegistry::new();
        let translator = translator();
        let mut command = Command::new("edit", "$f").with_display_name("Edit file");
        assert!(registry.register_command(command.clone()));
        command = Command::new("sys", "ls").set_type(CommandType::System).with_display_name("Sys");
        assert!(!registry.register_command(command));
        let mut invisible = Command::new("inv", "ls").with_display_name("Inv");
        invisible = invisible.set_type(CommandType::Invisible);
        assert!(!registry.register_command(invisible));
        let id = ActionId::command("OpenWith_edit");
        assert!(registry.is_action_exist(&id));
        let descriptor = registry.descriptor(&id).expect("command descriptor");
        assert_eq!(descriptor.kind(), ActionKind::Command);
        assert_eq!(descriptor.category(), Some(ActionCategory::Commands));
        assert_eq!(registry.action_label(&id, &translator).as_deref(), Some("Open with Edit file"));
        assert!(registry.command("edit").is_some());
        assert!(registry.command("missing").is_none());
        let commands = registry.normal_commands();
        assert_eq!(commands.len(), 1);
        assert_eq!(commands[0].alias(), "edit");
        assert!(registry.non_empty_categories().contains(&ActionCategory::Commands));
        assert_eq!(command_action_id("edit"), "OpenWith_edit");
    }

    #[test]
    fn action_registry__commands_sorted_by_display_name() {
        let registry = &mut ActionRegistry::new();
        registry.register_command(Command::new("z", "z").with_display_name("Bravo"));
        registry.register_command(Command::new("a", "a").with_display_name("Alpha"));
        let commands = registry.normal_commands();
        assert_eq!(commands.iter().map(|c| c.alias()).collect::<Vec<_>>(), vec!["a", "z"]);
    }

    #[test]
    fn action_parameters__equality_and_hash() {
        let first = ActionParameters::new(ActionId::generic("OpenAs"));
        let empty = ActionParameters::new(ActionId::generic("OpenAs"));
        assert_eq!(first, empty);
        assert_eq!(
            std::hash::DefaultHasher::new().finish(),
            std::hash::DefaultHasher::new().finish()
        );
        let ext = first.clone().with_property("extension", ".zip");
        assert_ne!(first, ext);
        assert_eq!(ext.property("extension"), Some(".zip"));
        assert_eq!(ext.property("missing"), None);
        assert_eq!(ext.action_id(), &ActionId::generic("OpenAs"));
        assert_eq!(ext.properties().len(), 1);
        let same =
            ActionParameters::new(ActionId::generic("OpenAs")).with_property("extension", ".zip");
        assert_eq!(ext, same);
        let serialized = format!("{ext:?}");
        assert!(serialized.contains("OpenAs"));
        // Хеши равных пустых параметров совпадают.
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        first.hash(&mut hasher);
        let hash_first = hasher.finish();
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        empty.hash(&mut hasher);
        assert_eq!(hash_first, hasher.finish());
        // Непустые равные параметры дают одинаковый хеш.
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        ext.hash(&mut hasher);
        let hash_ext = hasher.finish();
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        same.hash(&mut hasher);
        assert_eq!(hash_ext, hasher.finish());
    }

    #[test]
    fn extrapolate_id__class_paths__strips_package_and_suffix() {
        assert_eq!(
            ActionRegistry::extrapolate_id("com.mucommander.ui.action.impl.NewTabAction"),
            "NewTab"
        );
        assert_eq!(ActionRegistry::extrapolate_id("NewTabAction"), "NewTabAction");
        assert_eq!(
            ActionRegistry::extrapolate_id("com.foo.NotAnActionClass"),
            "com.foo.NotAnActionClass"
        );
        assert_eq!(ActionRegistry::extrapolate_id("com.foo.Action"), "");
        assert_eq!(ActionRegistry::extrapolate_id(""), "");
    }
}
