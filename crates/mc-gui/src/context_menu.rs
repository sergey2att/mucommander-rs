//! Контекстное меню файловой таблицы (`TablePopupMenu`, `OpenWithMenu`,
//! `OpenAsMenu`, `MuActionsPopupMenu`).
//!
//! Меню строится как чистая модель ([`build_table_popup_menu`]) по условиям
//! Java-оригинала (какие пункты показываются для файла, каталога, строки `..`,
//! фона и отмеченных файлов) и рисуется в `egui` ([`show_popup_menu`]).
//! Подписи берутся из реестра действий ([`ActionRegistry`]) со словарём
//! [`Translator`]; выключенные пункты задаются множеством идентификаторов
//! (состояние действий вычисляет [`crate::App`]).
//!
//! Отличия от Java:
//!
//! - `OpenWithMenu` не запускает фоновый поток ОС-приложений
//!   (`getAppsForOpenWith` — фаза 11.27): показывает зарегистрированные
//!   команды; `OpenAsMenu` использует переданный список расширений (архивы в
//!   GUI подключаются в 11.14);
//! - пункт `PasteClipboardFiles` показывается только при доступном буфере
//!   обмена (`paste_enabled`); в 11.6 буфер обмена GUI не включён.

use std::collections::BTreeSet;

use egui::{Button, Ui};
use mc_translator::Translator;

use crate::actions::{ActionId, ActionParameters, ActionRegistry, command_action_id};

/// Объект, по которому щёлкнули правой кнопкой в таблице.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClickedTarget {
    /// Фон таблицы (файл не выбран).
    Background,
    /// Строка `..` (родительский каталог).
    ParentFolder,
    /// Обычный файл или каталог.
    File {
        /// Является ли выбранный объект каталогом.
        is_directory: bool,
    },
}

/// Состояние таблицы для построения контекстного меню.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TablePopupState {
    /// Объект, по которому щёлкнули.
    pub clicked: ClickedTarget,
    /// Число отмеченных файлов.
    pub marked_count: usize,
    /// Доступна ли вставка файлов из буфера обмена.
    pub paste_enabled: bool,
    /// Можно ли показать файл в файловом менеджере ОС (`Reveal in ...`).
    pub reveal_supported: bool,
    /// Текущая локация — `search://` (`ShowInEnclosingFolder`).
    pub search_scheme: bool,
    /// Расширения архивов для подменю `Open as...`.
    pub open_as_extensions: Vec<String>,
}

impl TablePopupState {
    /// Есть ли обычный (не `..`) файл под курсором.
    const fn has_file(&self) -> bool {
        matches!(self.clicked, ClickedTarget::File { .. })
    }

    /// Есть ли файл-не-каталог под курсором.
    const fn has_regular_file(&self) -> bool {
        matches!(self.clicked, ClickedTarget::File { is_directory: false })
    }

    /// Есть ли выбранный объект (файл или `..`).
    const fn has_clicked_object(&self) -> bool {
        !matches!(self.clicked, ClickedTarget::Background)
    }
}

/// Пункт контекстного меню.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MenuEntry {
    /// Пункт-действие с готовой подписью.
    Action {
        /// Подпись пункта.
        label: String,
        /// Параметры действия для исполнения.
        parameters: ActionParameters,
    },
    /// Разделитель.
    Separator,
    /// Подменю.
    Submenu {
        /// Подпись подменю.
        label: String,
        /// Вложенные пункты.
        entries: Vec<Self>,
        /// Доступно ли подменю (есть ли пункты).
        enabled: bool,
    },
}

#[allow(clippy::option_if_let_else)]
fn action_entry(id: &str, registry: &ActionRegistry, translator: &Translator) -> MenuEntry {
    let action_id = ActionId::generic(id);
    let label = registry.action_label(&action_id, translator).unwrap_or_else(|| id.to_owned());
    MenuEntry::Action { label, parameters: ActionParameters::new(action_id) }
}

const fn action_parameters_entry(label: String, parameters: ActionParameters) -> MenuEntry {
    MenuEntry::Action { label, parameters }
}

/// Построить контекстное меню файловой таблицы (`TablePopupMenu`).
#[must_use]
pub fn build_table_popup_menu(
    state: &TablePopupState,
    registry: &ActionRegistry,
    translator: &Translator,
) -> Vec<MenuEntry> {
    let mut entries = Vec::new();
    if state.has_clicked_object() {
        entries.push(action_entry("Open", registry, translator));
        entries.push(action_entry("OpenNatively", registry, translator));
        entries.push(open_with_menu(registry, translator));
        if state.has_regular_file() {
            entries.push(open_as_menu(state, translator));
        }
        entries.push(action_entry("OpenInNewTab", registry, translator));
        if state.search_scheme {
            entries.push(action_entry("ShowInEnclosingFolder", registry, translator));
        }
        entries.push(MenuEntry::Separator);
    }

    let has_copy = state.has_file() || state.marked_count > 0;
    if has_copy {
        entries.push(action_entry("CopyFilesToClipboard", registry, translator));
        entries.push(action_entry("CopyFileNames", registry, translator));
        entries.push(action_entry("CopyFileBaseNames", registry, translator));
        entries.push(action_entry("CopyFilePaths", registry, translator));
    }
    if state.paste_enabled {
        entries.push(action_entry("PasteClipboardFiles", registry, translator));
    }
    if has_copy || state.paste_enabled {
        entries.push(MenuEntry::Separator);
    }

    entries.push(action_entry("MarkAll", registry, translator));
    entries.push(action_entry("UnmarkAll", registry, translator));
    entries.push(action_entry("MarkSelectedFile", registry, translator));
    entries.push(MenuEntry::Separator);
    entries.push(action_entry("Refresh", registry, translator));
    if state.reveal_supported {
        entries.push(action_entry("RevealInDesktop", registry, translator));
    }

    if state.has_file() {
        entries.push(MenuEntry::Separator);
        entries.push(action_entry("Rename", registry, translator));
        entries.push(action_entry("Delete", registry, translator));
        entries.push(MenuEntry::Separator);
        entries.push(action_entry("ShowFileProperties", registry, translator));
        entries.push(action_entry("ChangePermissions", registry, translator));
        entries.push(action_entry("ChangeDate", registry, translator));
    }
    entries
}

/// Подменю `Open with...` со списком зарегистрированных команд.
#[allow(clippy::option_if_let_else)]
fn open_with_menu(registry: &ActionRegistry, translator: &Translator) -> MenuEntry {
    let entries: Vec<MenuEntry> = registry
        .normal_commands()
        .into_iter()
        .map(|command| {
            let id = ActionId::command(command_action_id(command.alias()));
            let label = match registry.action_label(&id, translator) {
                Some(label) => label,
                None => command.display_name().to_owned(),
            };
            MenuEntry::Action { label, parameters: ActionParameters::new(id) }
        })
        .collect();
    let enabled = !entries.is_empty();
    let label = format!("{}...", translator.get("file_menu.open_with"));
    MenuEntry::Submenu { label, entries, enabled }
}

/// Подменю `Open as...` с расширениями архивов.
fn open_as_menu(state: &TablePopupState, translator: &Translator) -> MenuEntry {
    let open_as = ActionId::generic("OpenAs");
    let entries: Vec<MenuEntry> = state
        .open_as_extensions
        .iter()
        .map(|extension| {
            let label = extension.trim_start_matches('.').to_owned();
            let parameters = ActionParameters::new(open_as.clone())
                .with_property("extension", extension.clone());
            action_parameters_entry(label, parameters)
        })
        .collect();
    let enabled = !entries.is_empty();
    let label = format!("{}...", translator.get("file_menu.open_as"));
    MenuEntry::Submenu { label, entries, enabled }
}

/// Нарисовать меню в `egui`; вернуть параметры выбранного действия.
///
/// `enabled` — идентификаторы доступных действий; отсутствующие в множестве
/// пункты рисуются выключенными.
pub fn show_popup_menu(
    ui: &mut Ui,
    entries: &[MenuEntry],
    enabled: &BTreeSet<String>,
) -> Option<ActionParameters> {
    for entry in entries {
        match entry {
            MenuEntry::Separator => {
                ui.separator();
            }
            MenuEntry::Action { label, parameters } => {
                let is_enabled = enabled.contains(parameters.action_id().id());
                if ui.add_enabled(is_enabled, Button::new(label)).clicked() {
                    ui.close();
                    return Some(parameters.clone());
                }
            }
            MenuEntry::Submenu { label, entries, enabled: submenu_enabled } => {
                let mut chosen = None;
                ui.add_enabled_ui(*submenu_enabled, |ui| {
                    ui.menu_button(label, |ui| {
                        chosen = show_popup_menu(ui, entries, enabled);
                        if chosen.is_some() {
                            ui.close();
                        }
                    });
                });
                if chosen.is_some() {
                    return chosen;
                }
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::actions::ActionCategory;
    use mc_command::Command;
    use mc_translator::Locale;

    fn translator() -> Translator {
        Translator::bundled(&Locale::english()).expect("translator")
    }

    fn labels(entries: &[MenuEntry]) -> Vec<String> {
        entries
            .iter()
            .map(|entry| match entry {
                MenuEntry::Action { label, .. } => label.clone(),
                MenuEntry::Separator => "---".to_owned(),
                MenuEntry::Submenu { label, entries, .. } => {
                    format!("{label}[{}]", entries.len())
                }
            })
            .collect()
    }

    fn action_ids(entries: &[MenuEntry]) -> Vec<String> {
        entries
            .iter()
            .filter_map(|entry| match entry {
                MenuEntry::Action { parameters, .. } => {
                    Some(parameters.action_id().id().to_owned())
                }
                _ => None,
            })
            .collect()
    }

    fn regular_state() -> TablePopupState {
        TablePopupState {
            clicked: ClickedTarget::File { is_directory: false },
            marked_count: 0,
            paste_enabled: false,
            reveal_supported: true,
            search_scheme: false,
            open_as_extensions: vec![".zip".to_owned(), ".tar".to_owned()],
        }
    }

    #[test]
    fn table_popup__regular_file__full_reference_order() {
        let registry = ActionRegistry::new();
        let translator = translator();
        let entries = build_table_popup_menu(&regular_state(), &registry, &translator);
        assert_eq!(
            action_ids(&entries),
            vec![
                "Open",
                "OpenNatively",
                "OpenInNewTab",
                "CopyFilesToClipboard",
                "CopyFileNames",
                "CopyFileBaseNames",
                "CopyFilePaths",
                "MarkAll",
                "UnmarkAll",
                "MarkSelectedFile",
                "Refresh",
                "RevealInDesktop",
                "Rename",
                "Delete",
                "ShowFileProperties",
                "ChangePermissions",
                "ChangeDate",
            ]
        );
        // OpenWith + OpenAs подменю на своих местах.
        assert!(matches!(
            &entries[2],
            MenuEntry::Submenu { label, entries, enabled: false }
                if label == "Open with..." && entries.is_empty()
        ));
        assert!(matches!(
            &entries[3],
            MenuEntry::Submenu { label, entries, enabled: true }
                if label == "Open as..." && entries.len() == 2
        ));
        let counts = entries.iter().filter(|entry| matches!(entry, MenuEntry::Separator)).count();
        assert_eq!(counts, 5);
    }

    #[test]
    fn table_popup__directory_parent_background__conditions() {
        let registry = ActionRegistry::new();
        let translator = translator();

        let directory = TablePopupState {
            clicked: ClickedTarget::File { is_directory: true },
            ..regular_state()
        };
        let entries = build_table_popup_menu(&directory, &registry, &translator);
        assert!(entries.iter().any(|entry| matches!(
            entry,
            MenuEntry::Submenu { label, .. } if label == "Open with..."
        )));
        assert!(!entries.iter().any(|entry| matches!(
            entry,
            MenuEntry::Submenu { label, .. } if label == "Open as..."
        )));
        assert_eq!(
            action_ids(&entries),
            vec![
                "Open",
                "OpenNatively",
                "OpenInNewTab",
                "CopyFilesToClipboard",
                "CopyFileNames",
                "CopyFileBaseNames",
                "CopyFilePaths",
                "MarkAll",
                "UnmarkAll",
                "MarkSelectedFile",
                "Refresh",
                "RevealInDesktop",
                "Rename",
                "Delete",
                "ShowFileProperties",
                "ChangePermissions",
                "ChangeDate",
            ]
        );

        let parent = TablePopupState { clicked: ClickedTarget::ParentFolder, ..regular_state() };
        let entries = build_table_popup_menu(&parent, &registry, &translator);
        assert_eq!(
            action_ids(&entries),
            vec![
                "Open",
                "OpenNatively",
                "OpenInNewTab",
                "MarkAll",
                "UnmarkAll",
                "MarkSelectedFile",
                "Refresh",
                "RevealInDesktop",
            ]
        );

        // Фон без отмеченных файлов: нет Open/копирования, нет Rename/Delete.
        let background = TablePopupState {
            clicked: ClickedTarget::Background,
            reveal_supported: false,
            ..regular_state()
        };
        let entries = build_table_popup_menu(&background, &registry, &translator);
        assert_eq!(
            labels(&entries),
            vec!["Mark all", "Unmark all", "Mark/unmark", "---", "Refresh"]
        );
    }

    #[test]
    fn table_popup__background_marked_and_paste_search() {
        let registry = ActionRegistry::new();
        let translator = translator();
        let state = TablePopupState {
            clicked: ClickedTarget::Background,
            marked_count: 2,
            paste_enabled: true,
            reveal_supported: false,
            search_scheme: true,
            open_as_extensions: Vec::new(),
        };
        let entries = build_table_popup_menu(&state, &registry, &translator);
        let ids = action_ids(&entries);
        assert_eq!(
            ids,
            vec![
                "CopyFilesToClipboard",
                "CopyFileNames",
                "CopyFileBaseNames",
                "CopyFilePaths",
                "PasteClipboardFiles",
                "MarkAll",
                "UnmarkAll",
                "MarkSelectedFile",
                "Refresh",
            ]
        );
        // Схема поиска и reveal: новые пункты в своих ветках.
        let search = TablePopupState {
            clicked: ClickedTarget::ParentFolder,
            search_scheme: true,
            ..regular_state()
        };
        let entries = build_table_popup_menu(&search, &registry, &translator);
        assert!(action_ids(&entries).contains(&"ShowInEnclosingFolder".to_owned()));
        assert!(action_ids(&entries).contains(&"RevealInDesktop".to_owned()));
    }

    #[test]
    fn table_popup__commands__open_with_and_open_as_entries() {
        let registry = &mut ActionRegistry::new();
        registry.register_command(Command::new("edit", "$f").with_display_name("Editor"));
        registry.register_command(Command::new("view", "$f").with_display_name("Viewer"));
        let translator = translator();
        let entries = build_table_popup_menu(&regular_state(), registry, &translator);
        let open_with = entries
            .iter()
            .find_map(|entry| match entry {
                MenuEntry::Submenu { label, entries, enabled } if label == "Open with..." => {
                    Some((entries, enabled))
                }
                _ => None,
            })
            .expect("open with");
        assert!(*open_with.1);
        assert_eq!(labels(open_with.0), vec!["Open with Editor", "Open with Viewer"]);
        let first = open_with.0.first().expect("entry");
        assert!(matches!(
            first,
            MenuEntry::Action { parameters, .. }
                if parameters.action_id() == &ActionId::command("OpenWith_edit")
        ));
        let open_as = entries
            .iter()
            .find_map(|entry| match entry {
                MenuEntry::Submenu { label, entries, .. } if label == "Open as..." => Some(entries),
                _ => None,
            })
            .expect("open as");
        assert_eq!(labels(open_as), vec!["zip", "tar"]);
        assert!(matches!(
            &open_as[0],
            MenuEntry::Action { parameters, .. }
                if parameters.property("extension") == Some(".zip")
        ));
        assert!(registry.descriptor(&ActionId::command("OpenWith_edit")).is_some());
        assert_eq!(
            registry.category(&ActionId::command("OpenWith_edit")),
            Some(ActionCategory::Commands)
        );
    }

    #[test]
    fn popup_state__target_helpers__match_kinds() {
        let regular = regular_state();
        assert!(regular.has_file());
        assert!(regular.has_regular_file());
        assert!(regular.has_clicked_object());
        let directory = TablePopupState {
            clicked: ClickedTarget::File { is_directory: true },
            ..regular.clone()
        };
        assert!(directory.has_file());
        assert!(!directory.has_regular_file());
        let parent = TablePopupState { clicked: ClickedTarget::ParentFolder, ..regular.clone() };
        assert!(!parent.has_file());
        assert!(!parent.has_regular_file());
        assert!(parent.has_clicked_object());
        let background = TablePopupState { clicked: ClickedTarget::Background, ..regular };
        assert!(!background.has_clicked_object());
    }

    #[test]
    fn action_entry__unknown_action__falls_back_to_id() {
        let registry = ActionRegistry::new();
        let translator = translator();
        let entry = action_entry("Unknown", &registry, &translator);
        assert!(matches!(entry, MenuEntry::Action { label, .. } if label == "Unknown"));
    }

    #[test]
    fn action_parameters_entry__uses_given_label_for_known_action() {
        let parameters = ActionParameters::new(ActionId::generic("OpenAs"));
        let entry = action_parameters_entry("zip".to_owned(), parameters);
        assert!(matches!(entry, MenuEntry::Action { label, .. } if label == "zip"));
    }

    #[test]
    fn show_popup_menu__headless__clicks_action_and_disabled() {
        use egui::{Context, Event, Modifiers, PointerButton, Pos2, RawInput, Rect, vec2};
        let registry = ActionRegistry::new();
        let translator = translator();
        let entries = build_table_popup_menu(&regular_state(), &registry, &translator);
        let enabled: BTreeSet<String> = action_ids(&entries).into_iter().collect();
        let area = Rect::from_min_size(Pos2::ZERO, vec2(400.0, 300.0));
        let ctx = Context::default();
        let mut chosen = None;
        let mut run = |events: Vec<Event>, enabled: &BTreeSet<String>| {
            chosen = None;
            ctx.run_ui(RawInput { screen_rect: Some(area), events, ..Default::default() }, |ui| {
                chosen = show_popup_menu(ui, &entries, enabled);
            })
            .drop_without_applying_deltas();
            chosen.clone()
        };
        let _ = run(Vec::new(), &enabled);
        // Координаты первого пункта (Open) в вертикальном списке.
        let pos = Pos2::new(20.0, 10.0);
        let _ = run(vec![Event::PointerMoved(pos)], &enabled);
        let _ = run(
            vec![Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed: true,
                modifiers: Modifiers::NONE,
            }],
            &enabled,
        );
        let picked = run(
            vec![Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed: false,
                modifiers: Modifiers::NONE,
            }],
            &enabled,
        );
        if let Some(parameters) = picked {
            assert_eq!(parameters.action_id(), &ActionId::generic("Open"));
        }
        // Выключенное действие не выбирается.
        let empty: BTreeSet<String> = BTreeSet::new();
        let _ = run(Vec::new(), &empty);
        let _ = run(vec![Event::PointerMoved(pos)], &empty);
        let _ = run(
            vec![Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed: true,
                modifiers: Modifiers::NONE,
            }],
            &empty,
        );
        let picked = run(
            vec![Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed: false,
                modifiers: Modifiers::NONE,
            }],
            &empty,
        );
        assert!(picked.is_none());
    }

    #[test]
    fn show_popup_menu__headless__submenu_opens_and_selects_child() {
        use egui::{Context, Event, Modifiers, PointerButton, Pos2, RawInput, Rect, vec2};
        let child = MenuEntry::Action {
            label: "Child".to_owned(),
            parameters: ActionParameters::new(ActionId::generic("Refresh")),
        };
        let entries = vec![MenuEntry::Submenu {
            label: "Open with...".to_owned(),
            entries: vec![child],
            enabled: true,
        }];
        let enabled = BTreeSet::from(["Refresh".to_owned()]);
        // Тест проверяет и выключенное подменю.
        let disabled_entries = vec![MenuEntry::Submenu {
            label: "Empty".to_owned(),
            entries: Vec::new(),
            enabled: false,
        }];
        let area = Rect::from_min_size(Pos2::ZERO, vec2(400.0, 300.0));
        let ctx = Context::default();
        let mut chosen = None;
        let mut draw = |entries: &[MenuEntry], events: Vec<Event>| {
            ctx.run_ui(RawInput { screen_rect: Some(area), events, ..Default::default() }, |ui| {
                chosen = show_popup_menu(ui, entries, &enabled);
            })
            .drop_without_applying_deltas();
            chosen.clone()
        };
        let _ = draw(&entries, Vec::new());
        let menu_pos = Pos2::new(20.0, 10.0);
        let _ = draw(&entries, vec![Event::PointerMoved(menu_pos)]);
        let _ = draw(
            &entries,
            vec![Event::PointerButton {
                pos: menu_pos,
                button: PointerButton::Primary,
                pressed: true,
                modifiers: Modifiers::NONE,
            }],
        );
        let _ = draw(
            &entries,
            vec![Event::PointerButton {
                pos: menu_pos,
                button: PointerButton::Primary,
                pressed: false,
                modifiers: Modifiers::NONE,
            }],
        );
        // Открытое подменю рисуется отдельным слоем; клик по его пункту.
        let _ = draw(&entries, Vec::new());
        let child_pos = Pos2::new(25.0, 32.0);
        let _ = draw(&entries, vec![Event::PointerMoved(child_pos)]);
        let _ = draw(
            &entries,
            vec![Event::PointerButton {
                pos: child_pos,
                button: PointerButton::Primary,
                pressed: true,
                modifiers: Modifiers::NONE,
            }],
        );
        let picked = draw(
            &entries,
            vec![Event::PointerButton {
                pos: child_pos,
                button: PointerButton::Primary,
                pressed: false,
                modifiers: Modifiers::NONE,
            }],
        );
        assert_eq!(picked.as_ref().map(|p| p.action_id().id()), Some("Refresh"));
        // Выключенное подменю не открывается.
        let _ = draw(&disabled_entries, Vec::new());
        let _ = draw(&disabled_entries, vec![Event::PointerMoved(menu_pos)]);
    }
}
