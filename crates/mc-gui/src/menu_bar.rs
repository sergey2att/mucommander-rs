//! Главное меню окна (`ui/main/menu/MainMenuBar.java`).
//!
//! Меню строится как модель ([`build_menu_bar`]) в порядке Java-оригинала:
//! `File`, `Mark`, `View`, `Go`, `Bookmarks`, `Window`, `Help` — с
//! разделителями, подменю (`Open with...`, `Show/Hide columns`,
//! `Quick lists`) и помечаемыми пунктами (критерий сортировки, переключатели
//! вида). Рендер — [`show_menu_bar`] поверх `egui::MenuBar`: подписи берутся
//! из [`ActionRegistry`] со словарём [`Translator`], горячие клавиши — из
//! [`ActionKeymap`], доступность и отметки — из множеств идентификаторов,
//! которые вычисляет [`crate::App`].
//!
//! Отличия от Java (см. `docs/BACKLOG.md`):
//!
//! - динамические части меню не добавляются до своих этапов: тома в `Go`
//!   (11.11/11.19), закладки в `Bookmarks` (11.17), окна в `Window`
//!   (11.20);
//! - у пунктов нет мнемоник (в `egui` их нет);
//! - на macOS скрываются дублирующие пункты `Show preferences` и `Quit`
//!   (в Java — есть в меню приложения), `Show about` — как в Java.

use std::collections::BTreeSet;

use egui::{Button, Ui};
use mc_translator::Translator;

use crate::actions::{ActionId, ActionParameters, ActionRegistry, command_action_id};
use crate::file_table::Column;
use crate::icons::{self, IconCache};
use crate::keymap::ActionKeymap;

/// Пункт меню.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MenuEntry {
    /// Пункт-действие (`JMenuItem`).
    Action(ActionId),
    /// Пункт с отметкой (`JCheckBoxMenuItem`): сортировка и переключатели вида.
    Toggle(ActionId),
    /// Разделитель.
    Separator,
    /// Подменю (`JMenu`).
    Submenu {
        /// Подпись подменю.
        title: String,
        /// Вложенные пункты.
        entries: Vec<Self>,
    },
    /// Динамическое подменю `Open with...`: заполняется при отрисовке из
    /// зарегистрированных команд (как `OpenWithMenu.refresh` в Java).
    OpenWith,
    /// Динамическое подменю `Themes` (`Window` → список доступных тем,
    /// `MainMenuBar.themesMenu`).
    Themes,
}

/// Меню верхнего уровня (`JMenu`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Menu {
    /// Подпись меню.
    pub title: String,
    /// Пункты меню.
    pub entries: Vec<MenuEntry>,
}

/// Пункт-действие по идентификатору.
fn action(id: &str) -> MenuEntry {
    MenuEntry::Action(ActionId::generic(id))
}

/// Помечаемый пункт-переключатель по идентификатору.
fn toggle(id: &str) -> MenuEntry {
    MenuEntry::Toggle(ActionId::generic(id))
}

/// Идентификатор действия сортировки для колонки (`Column.getSortByColumnActionId`).
pub(crate) const fn sort_by_action(column: Column) -> &'static str {
    match column {
        Column::Extension => "SortByExtension",
        Column::Name => "SortByName",
        Column::Size => "SortBySize",
        Column::Date => "SortByDate",
        Column::Permissions => "SortByPermissions",
        Column::Owner => "SortByOwner",
        Column::Group => "SortByGroup",
    }
}

/// Идентификатор действия показа/скрытия колонки (`Column.getToggleColumnActionId`).
pub(crate) const fn toggle_column_action(column: Column) -> &'static str {
    match column {
        Column::Extension | Column::Name => "ToggleExtensionColumn",
        Column::Size => "ToggleSizeColumn",
        Column::Date => "ToggleDateColumn",
        Column::Permissions => "TogglePermissionsColumn",
        Column::Owner => "ToggleOwnerColumn",
        Column::Group => "ToggleGroupColumn",
    }
}

/// Построить главное меню (`MainMenuBar`): меню, пункты, разделители и
/// подменю в порядке Java-оригинала.
#[must_use]
pub fn build_menu_bar(translator: &Translator) -> Vec<Menu> {
    let macos = cfg!(target_os = "macos");
    let mut menus = Vec::with_capacity(7);

    // File
    let mut file = vec![
        action("NewWindow"),
        action("NewTab"),
        MenuEntry::Separator,
        action("Open"),
        action("OpenNatively"),
        MenuEntry::OpenWith,
        action("OpenInNewTab"),
        action("OpenInOtherPanel"),
        action("OpenInBothPanels"),
        action("RevealInDesktop"),
        MenuEntry::Separator,
        action("Find"),
        action("ToggleTerminal"),
        action("Pack"),
        action("Unpack"),
        action("Email"),
        action("BatchRename"),
        action("SplitFile"),
        action("CombineFiles"),
        MenuEntry::Separator,
        action("ShowFileProperties"),
        action("CalculateChecksum"),
        action("ChangePermissions"),
        action("ChangeDate"),
    ];
    if !macos {
        file.push(MenuEntry::Separator);
        file.push(action("ShowPreferences"));
    }
    file.push(MenuEntry::Separator);
    file.push(action("CloseWindow"));
    if !macos {
        file.push(action("Quit"));
    }
    menus.push(Menu { title: translator.get("file_menu"), entries: file });

    // Mark
    menus.push(Menu {
        title: translator.get("mark_menu"),
        entries: vec![
            action("MarkSelectedFile"),
            action("MarkGroup"),
            action("UnmarkGroup"),
            action("MarkAll"),
            action("UnmarkAll"),
            action("MarkExtension"),
            action("InvertSelection"),
            MenuEntry::Separator,
            action("CopyFilesToClipboard"),
            action("CopyFileNames"),
            action("CopyFileBaseNames"),
            action("CopyFilePaths"),
            action("PasteClipboardFiles"),
            MenuEntry::Separator,
            action("CompareFolders"),
        ],
    });

    // View
    let mut view = vec![
        action("SwapFolders"),
        action("SetSameFolder"),
        MenuEntry::Separator,
        toggle("ToggleShowFoldersFirst"),
        toggle("ToggleHiddenFiles"),
        toggle("ToggleShowParentFolder"),
        toggle("ToggleTree"),
        toggle("ToggleUseSinglePanel"),
        action("ShowFoldersSize"),
        MenuEntry::Separator,
    ];
    view.extend(Column::ALL.into_iter().map(|column| toggle(sort_by_action(column))));
    view.push(MenuEntry::Separator);
    view.push(toggle("ReverseSortOrder"));
    view.push(MenuEntry::Separator);
    view.push(MenuEntry::Submenu {
        title: translator.get("view_menu.show_hide_columns"),
        entries: Column::ALL
            .into_iter()
            .filter(|column| *column != Column::Name)
            .map(|column| toggle(toggle_column_action(column)))
            .collect(),
    });
    view.push(toggle("ToggleAutoSize"));
    view.push(MenuEntry::Separator);
    view.push(action("ToggleToolBar"));
    view.push(action("ToggleStatusBar"));
    view.push(action("ToggleCommandBar"));
    view.push(action("CustomizeCommandBar"));
    menus.push(Menu { title: translator.get("view_menu"), entries: view });

    // Go
    menus.push(Menu {
        title: translator.get("go_menu"),
        entries: vec![
            action("GoBack"),
            action("GoForward"),
            MenuEntry::Separator,
            action("GoToParent"),
            action("GoToParentInOtherPanel"),
            action("GoToParentInBothPanels"),
            action("GoToRoot"),
            MenuEntry::Separator,
            action("ChangeLocation"),
            action("ConnectToServer"),
            action("ShowServerConnections"),
            MenuEntry::Separator,
            MenuEntry::Submenu {
                title: translator.get("quick_lists_menu"),
                entries: vec![
                    action("ShowParentFoldersQL"),
                    action("ShowRecentLocationsQL"),
                    action("ShowRecentExecutedFilesQL"),
                    action("ShowBookmarksQL"),
                    action("ShowRootFoldersQL"),
                    action("ShowTabsQL"),
                ],
            },
        ],
    });

    // Bookmarks
    menus.push(Menu {
        title: translator.get("bookmarks_menu"),
        entries: vec![
            action("AddBookmark"),
            action("EditBookmarks"),
            action("ExploreBookmarks"),
            MenuEntry::Separator,
            action("EditCredentials"),
            MenuEntry::Separator,
        ],
    });

    // Window
    let mut window = Vec::new();
    if macos {
        window.push(action("MinimizeWindow"));
        window.push(action("MaximizeWindow"));
        window.push(MenuEntry::Separator);
    }
    window.push(action("SplitEqually"));
    window.push(toggle("SplitVertically"));
    window.push(toggle("SplitHorizontally"));
    window.push(MenuEntry::Separator);
    window.push(MenuEntry::Themes);
    window.push(MenuEntry::Separator);
    window.push(action("RecallPreviousWindow"));
    window.push(action("RecallNextWindow"));
    window.push(action("BringAllToFront"));
    window.push(MenuEntry::Separator);
    menus.push(Menu { title: translator.get("window_menu"), entries: window });

    // Help
    let mut help = vec![
        action("GoToDocumentation"),
        action("ShowKeyboardShortcuts"),
        action("ShowDebugConsole"),
        MenuEntry::Separator,
        action("GoToWebsite"),
        action("GoToForums"),
        action("ReportBug"),
        action("Donate"),
        MenuEntry::Separator,
        action("CheckForUpdates"),
    ];
    if !macos {
        help.push(MenuEntry::Separator);
        help.push(action("ShowAbout"));
    }
    menus.push(Menu { title: translator.get("help_menu"), entries: help });

    menus
}

/// Подменю `Open with...` со списком зарегистрированных команд
/// (`OpenWithMenu` в главном меню).
fn open_with_entries(registry: &ActionRegistry) -> Vec<MenuEntry> {
    registry
        .normal_commands()
        .into_iter()
        .map(|command| MenuEntry::Action(ActionId::command(command_action_id(command.alias()))))
        .collect()
}

/// Фон отмеченного пункта-переключателя: приглушённый оттенок акцента
/// (18 %) поверх фона меню — вместо сплошного акцента `Button::selected`.
#[must_use]
pub(crate) fn toggle_fill(background: egui::Color32, accent: egui::Color32) -> egui::Color32 {
    background.lerp_to_gamma(accent, 0.18)
}

/// Идентификаторы всех действий, встречающихся в меню (включая подменю).
#[must_use]
pub fn action_ids(menus: &[Menu]) -> BTreeSet<String> {
    fn collect(entries: &[MenuEntry], ids: &mut BTreeSet<String>) {
        for entry in entries {
            match entry {
                MenuEntry::Action(id) | MenuEntry::Toggle(id) => {
                    ids.insert(id.id().to_owned());
                }
                MenuEntry::Separator | MenuEntry::OpenWith | MenuEntry::Themes => {}
                MenuEntry::Submenu { entries, .. } => collect(entries, ids),
            }
        }
    }
    let mut ids = BTreeSet::new();
    for menu in menus {
        collect(&menu.entries, &mut ids);
    }
    ids
}

/// Нарисовать строку меню; вернуть параметры выбранного пункта.
///
/// `enabled` — идентификаторы доступных действий (остальные рисуются
/// выключенными), `checked` — идентификаторы помеченных переключателей.
#[allow(clippy::too_many_arguments)]
pub fn show_menu_bar(
    ui: &mut Ui,
    menus: &[Menu],
    registry: &ActionRegistry,
    translator: &Translator,
    keymap: &ActionKeymap,
    enabled: &BTreeSet<String>,
    checked: &BTreeSet<String>,
    theme_names: &[String],
    current_theme: &str,
    icons: &mut IconCache,
) -> Option<ActionParameters> {
    let mut chosen = None;
    egui::MenuBar::new().ui(ui, |ui| {
        for menu in menus {
            if chosen.is_some() {
                break;
            }
            ui.menu_button(&menu.title, |ui| {
                chosen = show_menu_entries(
                    ui,
                    &menu.entries,
                    registry,
                    translator,
                    keymap,
                    enabled,
                    checked,
                    theme_names,
                    current_theme,
                    icons,
                );
                if chosen.is_some() {
                    ui.close();
                }
            });
        }
    });
    chosen
}

/// Подпись пункта меню: у переключателей панелей (`Toggle*Bar`), колонок
/// (`ToggleColumn`) и замка вкладки (`ToggleLockTab`) она зависит от текущего
/// состояния (`*hide`/`*show`, `lock`/`unlock`).
fn entry_label(
    id: &ActionId,
    registry: &ActionRegistry,
    translator: &Translator,
    checked: &BTreeSet<String>,
) -> String {
    if matches!(id.id(), "ToggleToolBar" | "ToggleCommandBar" | "ToggleStatusBar") {
        let key = if checked.contains(id.id()) {
            format!("{}.hide", id.id())
        } else {
            format!("{}.show", id.id())
        };
        return translator.get(&key);
    }
    if id.id() == "ToggleLockTab" {
        let key = if checked.contains("ToggleLockTab") {
            "ToggleLockTab.unlock"
        } else {
            "ToggleLockTab.lock"
        };
        return translator.get(key);
    }
    if let Some(column) =
        Column::ALL.into_iter().find(|column| toggle_column_action(*column) == id.id())
    {
        let key = if checked.contains(id.id()) { "ToggleColumn.hide" } else { "ToggleColumn.show" };
        let label = column.label(translator);
        return translator.get_with_params(key, &[&label]);
    }
    registry.action_label(id, translator).unwrap_or_else(|| id.id().to_owned())
}

/// Нарисовать пункты меню (рекурсивно для подменю).
#[allow(clippy::too_many_arguments)]
fn show_menu_entries(
    ui: &mut Ui,
    entries: &[MenuEntry],
    registry: &ActionRegistry,
    translator: &Translator,
    keymap: &ActionKeymap,
    enabled: &BTreeSet<String>,
    checked: &BTreeSet<String>,
    theme_names: &[String],
    current_theme: &str,
    icons: &mut IconCache,
) -> Option<ActionParameters> {
    for entry in entries {
        match entry {
            MenuEntry::Separator => {
                ui.separator();
            }
            MenuEntry::Action(id) | MenuEntry::Toggle(id) => {
                let label = entry_label(id, registry, translator, checked);
                let mut button = if let Some(icon_name) = icons::action_icon_name(id.id())
                    && let Some(texture) = icons.texture(ui.ctx(), icon_name, 16)
                {
                    Button::image_and_text(
                        egui::Image::from_texture(egui::load::SizedTexture::new(
                            texture.id(),
                            egui::vec2(16.0, 16.0),
                        )),
                        label,
                    )
                } else {
                    Button::new(label)
                };
                if let Some(shortcut) = keymap.accelerator(id) {
                    button = button.shortcut_text(shortcut.display());
                }
                // Отметка помечаемого пункта — мягкий оттенок акцента вместо
                // сплошной заливки `Button::selected` (резала глаза — решение
                // владельца); текст остаётся обычного цвета темы.
                if matches!(entry, MenuEntry::Toggle(_)) && checked.contains(id.id()) {
                    let visuals = ui.visuals();
                    button =
                        button.fill(toggle_fill(visuals.panel_fill, visuals.selection.bg_fill));
                }
                if ui.add_enabled(enabled.contains(id.id()), button).clicked() {
                    return Some(ActionParameters::new(id.clone()));
                }
            }
            MenuEntry::Submenu { title, entries } => {
                let mut inner_chosen = None;
                ui.menu_button(title, |ui| {
                    inner_chosen = show_menu_entries(
                        ui,
                        entries,
                        registry,
                        translator,
                        keymap,
                        enabled,
                        checked,
                        theme_names,
                        current_theme,
                        icons,
                    );
                    if inner_chosen.is_some() {
                        ui.close();
                    }
                });
                if inner_chosen.is_some() {
                    return inner_chosen;
                }
            }
            MenuEntry::OpenWith => {
                let entries = open_with_entries(registry);
                let title = format!("{}...", translator.get("file_menu.open_with"));
                let mut inner_chosen = None;
                ui.add_enabled_ui(!entries.is_empty(), |ui| {
                    ui.menu_button(title, |ui| {
                        inner_chosen = show_menu_entries(
                            ui,
                            &entries,
                            registry,
                            translator,
                            keymap,
                            enabled,
                            checked,
                            theme_names,
                            current_theme,
                            icons,
                        );
                        if inner_chosen.is_some() {
                            ui.close();
                        }
                    });
                });
                if inner_chosen.is_some() {
                    return inner_chosen;
                }
            }
            MenuEntry::Themes => {
                let mut inner_chosen = None;
                let title = translator.get("prefs_dialog.themes");
                ui.menu_button(title, |ui| {
                    for name in theme_names {
                        let mut button = Button::new(name.clone());
                        if name == current_theme {
                            let visuals = ui.visuals();
                            button = button
                                .fill(toggle_fill(visuals.panel_fill, visuals.selection.bg_fill));
                        }
                        if ui.add(button).clicked() {
                            inner_chosen = Some(ActionParameters::new(ActionId::generic(format!(
                                "ChangeTheme:{name}"
                            ))));
                            ui.close();
                        }
                    }
                });
                if inner_chosen.is_some() {
                    return inner_chosen;
                }
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Context, Event, Modifiers, PointerButton, Pos2, RawInput, Rect, vec2};
    use mc_translator::Locale;

    fn translator() -> Translator {
        Translator::bundled(&Locale::english()).expect("translator")
    }

    fn flatten(entries: &[MenuEntry], out: &mut Vec<String>) {
        for entry in entries {
            match entry {
                MenuEntry::Action(id) | MenuEntry::Toggle(id) => out.push(id.id().to_owned()),
                MenuEntry::Separator => out.push("---".to_owned()),
                MenuEntry::Submenu { title, entries } => {
                    out.push(format!("[{title}]"));
                    flatten(entries, out);
                }
                MenuEntry::OpenWith => out.push("[Open with...]".to_owned()),
                MenuEntry::Themes => out.push("[Themes]".to_owned()),
            }
        }
    }

    fn ids(entries: &[MenuEntry]) -> Vec<String> {
        let mut out = Vec::new();
        flatten(entries, &mut out);
        out
    }

    fn menu<'a>(menus: &'a [Menu], title: &str) -> &'a Menu {
        menus.iter().find(|menu| menu.title == title).expect("menu")
    }

    #[test]
    fn build_menu_bar__titles_and_item_order__match_java() {
        let translator = translator();
        let menus = build_menu_bar(&translator);
        let titles: Vec<&str> = menus.iter().map(|menu| menu.title.as_str()).collect();
        assert_eq!(titles, vec!["File", "Mark", "View", "Go", "Bookmarks", "Window", "Help"]);

        let macos = cfg!(target_os = "macos");
        let file = ids(&menu(&menus, "File").entries);
        if macos {
            // На macOS пункты Preferences и Quit находятся в меню приложения.
            assert!(!file.contains(&"ShowPreferences".to_owned()));
            assert!(!file.contains(&"Quit".to_owned()));
        }
        let mut expected = vec![
            "NewWindow",
            "NewTab",
            "---",
            "Open",
            "OpenNatively",
            "[Open with...]",
            "OpenInNewTab",
            "OpenInOtherPanel",
            "OpenInBothPanels",
            "RevealInDesktop",
            "---",
            "Find",
            "ToggleTerminal",
            "Pack",
            "Unpack",
            "Email",
            "BatchRename",
            "SplitFile",
            "CombineFiles",
            "---",
            "ShowFileProperties",
            "CalculateChecksum",
            "ChangePermissions",
            "ChangeDate",
        ];
        if !macos {
            expected.push("---");
            expected.push("ShowPreferences");
        }
        expected.push("---");
        expected.push("CloseWindow");
        if !macos {
            expected.push("Quit");
        }
        assert_eq!(file, expected);
        let mark = ids(&menu(&menus, "Mark").entries);
        assert_eq!(
            mark,
            vec![
                "MarkSelectedFile",
                "MarkGroup",
                "UnmarkGroup",
                "MarkAll",
                "UnmarkAll",
                "MarkExtension",
                "InvertSelection",
                "---",
                "CopyFilesToClipboard",
                "CopyFileNames",
                "CopyFileBaseNames",
                "CopyFilePaths",
                "PasteClipboardFiles",
                "---",
                "CompareFolders",
            ]
        );
        let view = ids(&menu(&menus, "View").entries);
        assert_eq!(
            view,
            vec![
                "SwapFolders",
                "SetSameFolder",
                "---",
                "ToggleShowFoldersFirst",
                "ToggleHiddenFiles",
                "ToggleShowParentFolder",
                "ToggleTree",
                "ToggleUseSinglePanel",
                "ShowFoldersSize",
                "---",
                "SortByExtension",
                "SortByName",
                "SortBySize",
                "SortByDate",
                "SortByPermissions",
                "SortByOwner",
                "SortByGroup",
                "---",
                "ReverseSortOrder",
                "---",
                "[Show/Hide columns]",
                "ToggleExtensionColumn",
                "ToggleSizeColumn",
                "ToggleDateColumn",
                "TogglePermissionsColumn",
                "ToggleOwnerColumn",
                "ToggleGroupColumn",
                "ToggleAutoSize",
                "---",
                "ToggleToolBar",
                "ToggleStatusBar",
                "ToggleCommandBar",
                "CustomizeCommandBar",
            ]
        );
        let go = ids(&menu(&menus, "Go").entries);
        assert_eq!(
            go,
            vec![
                "GoBack",
                "GoForward",
                "---",
                "GoToParent",
                "GoToParentInOtherPanel",
                "GoToParentInBothPanels",
                "GoToRoot",
                "---",
                "ChangeLocation",
                "ConnectToServer",
                "ShowServerConnections",
                "---",
                "[Quick lists]",
                "ShowParentFoldersQL",
                "ShowRecentLocationsQL",
                "ShowRecentExecutedFilesQL",
                "ShowBookmarksQL",
                "ShowRootFoldersQL",
                "ShowTabsQL",
            ]
        );
        let bookmarks = ids(&menu(&menus, "Bookmarks").entries);
        assert_eq!(
            bookmarks,
            vec![
                "AddBookmark",
                "EditBookmarks",
                "ExploreBookmarks",
                "---",
                "EditCredentials",
                "---",
            ]
        );
        let mut help = vec![
            "GoToDocumentation",
            "ShowKeyboardShortcuts",
            "ShowDebugConsole",
            "---",
            "GoToWebsite",
            "GoToForums",
            "ReportBug",
            "Donate",
            "---",
            "CheckForUpdates",
        ];
        if !macos {
            help.push("---");
            help.push("ShowAbout");
        }
        assert_eq!(ids(&menu(&menus, "Help").entries), help);
        let mut window = Vec::new();
        if macos {
            window.push("MinimizeWindow");
            window.push("MaximizeWindow");
            window.push("---");
        }
        window.extend([
            "SplitEqually",
            "SplitVertically",
            "SplitHorizontally",
            "---",
            "[Themes]",
            "---",
            "RecallPreviousWindow",
            "RecallNextWindow",
            "BringAllToFront",
            "---",
        ]);
        assert_eq!(ids(&menu(&menus, "Window").entries), window);
    }

    #[test]
    fn build_menu_bar__every_action_is_registered__all_known() {
        let registry = ActionRegistry::new();
        let translator = translator();
        let menus = build_menu_bar(&translator);
        for menu in &menus {
            for entry in &menu.entries {
                if let MenuEntry::Action(id) | MenuEntry::Toggle(id) = entry {
                    assert!(registry.is_action_exist(id), "{id} не зарегистрировано");
                }
            }
        }
    }

    #[test]
    fn build_menu_bar__macos__hides_preferences_quit_about_and_adds_window_items() {
        // Ветка macOS проверяется через подмену `cfg!` — здесь проверяем только
        // инварианты текущей платформы, чтобы тест был осмысленным на обеих ОС.
        let translator = translator();
        let menus = build_menu_bar(&translator);
        let file = ids(&menu(&menus, "File").entries);
        let has_preferences = file.contains(&"ShowPreferences".to_owned());
        let has_quit = file.contains(&"Quit".to_owned());
        assert_eq!(has_preferences, !cfg!(target_os = "macos"));
        assert_eq!(has_quit, !cfg!(target_os = "macos"));
        let help = ids(&menu(&menus, "Help").entries);
        assert_eq!(help.contains(&"ShowAbout".to_owned()), !cfg!(target_os = "macos"));
        let window = ids(&menu(&menus, "Window").entries);
        assert_eq!(window.contains(&"MinimizeWindow".to_owned()), cfg!(target_os = "macos"));
        assert_eq!(window.contains(&"MaximizeWindow".to_owned()), cfg!(target_os = "macos"));
    }

    #[test]
    fn toggle_fill__checked_toggle__soft_tint_between_background_and_accent() {
        let background = egui::Color32::from_rgb(0xFE, 0xF7, 0xFF);
        let accent = egui::Color32::from_rgb(0x67, 0x50, 0xA4);
        let fill = toggle_fill(background, accent);
        assert_ne!(fill, accent);
        assert_ne!(fill, background);
        // Мягкое выделение: сильно ближе к фону, чем к акценту.
        let [red, green, blue, _] = fill.to_array();
        assert!(red > 0xA0 && green > 0x80 && blue > 0xC0);
    }

    #[test]
    fn open_with_entries__registered_commands__command_actions() {
        let registry = &mut ActionRegistry::new();
        assert_eq!(open_with_entries(registry), Vec::new());
        registry
            .register_command(mc_command::Command::new("edit", "$f").with_display_name("Editor"));
        registry
            .register_command(mc_command::Command::new("view", "$f").with_display_name("Viewer"));
        assert_eq!(
            open_with_entries(registry),
            vec![
                MenuEntry::Action(ActionId::command("OpenWith_edit")),
                MenuEntry::Action(ActionId::command("OpenWith_view")),
            ]
        );
    }

    #[test]
    fn toggle_column_action__columns__unique_ids() {
        let mut seen = BTreeSet::new();
        for column in Column::ALL {
            assert!(seen.insert(sort_by_action(column)), "дубль сортировки для {column:?}");
            if column != Column::Name {
                assert!(seen.insert(toggle_column_action(column)), "дубль колонки {column:?}");
            }
        }
        // У колонки NAME нет своего пункта показа/скрытия (как в Java).
        assert_eq!(toggle_column_action(Column::Name), toggle_column_action(Column::Extension));
        assert_eq!(sort_by_action(Column::Name), "SortByName");
    }

    #[test]
    fn show_menu_bar__headless__renders_and_selects_enabled_item() {
        let ctx = Context::default();
        let registry = ActionRegistry::new();
        let translator = translator();
        let keymap = ActionKeymap::new();
        let menus = build_menu_bar(&translator);
        let enabled: BTreeSet<String> =
            registry.action_ids().into_iter().map(|id| id.id().to_owned()).collect();
        let checked = BTreeSet::new();
        let area = Rect::from_min_size(Pos2::ZERO, vec2(600.0, 300.0));
        let mut chosen = None;
        let mut draw = |events: Vec<Event>| {
            ctx.run_ui(RawInput { screen_rect: Some(area), events, ..Default::default() }, |ui| {
                chosen = show_menu_bar(
                    ui,
                    &menus,
                    &registry,
                    &translator,
                    &keymap,
                    &enabled,
                    &checked,
                    &[],
                    "",
                    &mut IconCache::new(),
                );
            })
            .drop_without_applying_deltas();
            chosen.clone()
        };
        let _ = draw(Vec::new());
        // Клик по меню File в строке меню (примерно x=10, y=10).
        let menu_pos = Pos2::new(10.0, 10.0);
        let _ = draw(vec![Event::PointerMoved(menu_pos)]);
        let _ = draw(vec![Event::PointerButton {
            pos: menu_pos,
            button: PointerButton::Primary,
            pressed: true,
            modifiers: Modifiers::NONE,
        }]);
        let _ = draw(vec![Event::PointerButton {
            pos: menu_pos,
            button: PointerButton::Primary,
            pressed: false,
            modifiers: Modifiers::NONE,
        }]);
        // Меню открыто; клик по первому пункту (New window) в выпадающем списке.
        let _ = draw(Vec::new());
        let item_pos = Pos2::new(20.0, 38.0);
        let _ = draw(vec![Event::PointerMoved(item_pos)]);
        let _ = draw(vec![Event::PointerButton {
            pos: item_pos,
            button: PointerButton::Primary,
            pressed: true,
            modifiers: Modifiers::NONE,
        }]);
        let _ = draw(vec![Event::PointerButton {
            pos: item_pos,
            button: PointerButton::Primary,
            pressed: false,
            modifiers: Modifiers::NONE,
        }]);
        // Клик по второму пункту File (New tab) возвращает его действие.
        assert_eq!(chosen.as_ref().map(|p| p.action_id().id()), Some("NewTab"));
    }

    #[test]
    fn show_menu_entries__headless__open_with_selects_registered_command() {
        let ctx = Context::default();
        let registry = &mut ActionRegistry::new();
        registry
            .register_command(mc_command::Command::new("edit", "$f").with_display_name("Editor"));
        let translator = translator();
        let keymap = ActionKeymap::new();
        let entries = vec![MenuEntry::OpenWith];
        let enabled = BTreeSet::from(["OpenWith_edit".to_owned()]);
        let checked = BTreeSet::new();
        let area = Rect::from_min_size(Pos2::ZERO, vec2(400.0, 300.0));
        let mut chosen = None;
        let mut draw = |events: Vec<Event>| {
            ctx.run_ui(RawInput { screen_rect: Some(area), events, ..Default::default() }, |ui| {
                chosen = show_menu_entries(
                    ui,
                    &entries,
                    registry,
                    &translator,
                    &keymap,
                    &enabled,
                    &checked,
                    &[],
                    "",
                    &mut IconCache::new(),
                );
            })
            .drop_without_applying_deltas();
            chosen.clone()
        };
        let click = |draw: &mut dyn FnMut(Vec<Event>) -> Option<ActionParameters>, pos: Pos2| {
            let _ = draw(vec![Event::PointerMoved(pos)]);
            let _ = draw(vec![Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed: true,
                modifiers: Modifiers::NONE,
            }]);
            draw(vec![Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed: false,
                modifiers: Modifiers::NONE,
            }])
        };
        let _ = draw(Vec::new());
        assert!(click(&mut draw, Pos2::new(20.0, 10.0)).is_none());
        let _ = draw(Vec::new());
        let picked = click(&mut draw, Pos2::new(20.0, 30.0));
        assert_eq!(picked.as_ref().map(|p| p.action_id().id()), Some("OpenWith_edit"));
    }

    #[test]
    fn show_menu_entries__headless__unknown_label_and_submenu_selects_child() {
        let ctx = Context::default();
        let registry = ActionRegistry::new();
        let translator = translator();
        let keymap = ActionKeymap::new();
        let entries = vec![
            MenuEntry::Action(ActionId::generic("UnknownAction")),
            MenuEntry::Submenu {
                title: "Sub".to_owned(),
                entries: vec![MenuEntry::Action(ActionId::generic("Refresh"))],
            },
        ];
        let enabled = BTreeSet::from(["Refresh".to_owned()]);
        let checked = BTreeSet::new();
        let area = Rect::from_min_size(Pos2::ZERO, vec2(400.0, 300.0));
        let mut chosen = None;
        let mut draw = |events: Vec<Event>| {
            ctx.run_ui(RawInput { screen_rect: Some(area), events, ..Default::default() }, |ui| {
                chosen = show_menu_entries(
                    ui,
                    &entries,
                    &registry,
                    &translator,
                    &keymap,
                    &enabled,
                    &checked,
                    &[],
                    "",
                    &mut IconCache::new(),
                );
            })
            .drop_without_applying_deltas();
            chosen.clone()
        };
        let _ = draw(Vec::new());
        // Первый пункт — неизвестное действие (запасная подпись = id).
        // Второй — подменю; клик по нему открывает вложенный пункт Refresh.
        let sub_pos = Pos2::new(20.0, 30.0);
        let click = |draw: &mut dyn FnMut(Vec<Event>) -> Option<ActionParameters>, pos: Pos2| {
            let _ = draw(vec![Event::PointerMoved(pos)]);
            let _ = draw(vec![Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed: true,
                modifiers: Modifiers::NONE,
            }]);
            draw(vec![Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed: false,
                modifiers: Modifiers::NONE,
            }])
        };
        assert!(click(&mut draw, sub_pos).is_none());
        let _ = draw(Vec::new());
        let picked = click(&mut draw, Pos2::new(10.0, 54.0));
        assert_eq!(picked.as_ref().map(|p| p.action_id().id()), Some("Refresh"));
    }

    #[test]
    fn show_menu_bar__headless__disabled_items_are_not_selected() {
        let ctx = Context::default();
        let registry = ActionRegistry::new();
        let translator = translator();
        let keymap = ActionKeymap::new();
        let menus = build_menu_bar(&translator);
        let enabled = BTreeSet::new();
        let checked = BTreeSet::new();
        let area = Rect::from_min_size(Pos2::ZERO, vec2(600.0, 300.0));
        let mut chosen = None;
        let mut draw = |events: Vec<Event>| {
            ctx.run_ui(RawInput { screen_rect: Some(area), events, ..Default::default() }, |ui| {
                chosen = show_menu_bar(
                    ui,
                    &menus,
                    &registry,
                    &translator,
                    &keymap,
                    &enabled,
                    &checked,
                    &[],
                    "",
                    &mut IconCache::new(),
                );
            })
            .drop_without_applying_deltas();
            chosen.clone()
        };
        let _ = draw(Vec::new());
        let menu_pos = Pos2::new(10.0, 10.0);
        let _ = draw(vec![Event::PointerMoved(menu_pos)]);
        let _ = draw(vec![Event::PointerButton {
            pos: menu_pos,
            button: PointerButton::Primary,
            pressed: true,
            modifiers: Modifiers::NONE,
        }]);
        let _ = draw(vec![Event::PointerButton {
            pos: menu_pos,
            button: PointerButton::Primary,
            pressed: false,
            modifiers: Modifiers::NONE,
        }]);
        let _ = draw(Vec::new());
        let item_pos = Pos2::new(20.0, 38.0);
        let _ = draw(vec![Event::PointerMoved(item_pos)]);
        let _ = draw(vec![Event::PointerButton {
            pos: item_pos,
            button: PointerButton::Primary,
            pressed: true,
            modifiers: Modifiers::NONE,
        }]);
        let picked = draw(vec![Event::PointerButton {
            pos: item_pos,
            button: PointerButton::Primary,
            pressed: false,
            modifiers: Modifiers::NONE,
        }]);
        assert!(picked.is_none());
    }
    #[test]
    fn entry_label__toggle_bars__depends_on_visibility() {
        let registry = ActionRegistry::new();
        let translator = translator();
        let mut checked = BTreeSet::new();
        let id = ActionId::generic("ToggleToolBar");
        assert_eq!(
            entry_label(&id, &registry, &translator, &checked),
            translator.get("ToggleToolBar.show")
        );
        checked.insert("ToggleToolBar".to_owned());
        assert_eq!(
            entry_label(&id, &registry, &translator, &checked),
            translator.get("ToggleToolBar.hide")
        );
        // ToggleLockTab: подпись по состоянию замка активной вкладки.
        let lock = ActionId::generic("ToggleLockTab");
        assert_eq!(entry_label(&lock, &registry, &translator, &checked), "Lock");
        checked.insert("ToggleLockTab".to_owned());
        assert_eq!(entry_label(&lock, &registry, &translator, &checked), "Unlock");
        // ToggleColumn: Show/Hide по видимости колонки.
        let size = ActionId::generic("ToggleSizeColumn");
        checked.remove("ToggleLockTab");
        assert_eq!(entry_label(&size, &registry, &translator, &checked), "Show Size column");
        checked.insert("ToggleSizeColumn".to_owned());
        assert_eq!(entry_label(&size, &registry, &translator, &checked), "Hide Size column");
        checked.remove("ToggleSizeColumn");
        let regular = ActionId::generic("NewTab");
        assert_eq!(
            entry_label(&regular, &registry, &translator, &checked),
            registry.action_label(&regular, &translator).expect("label")
        );
        let unknown = ActionId::generic("Unknown");
        assert_eq!(entry_label(&unknown, &registry, &translator, &checked), "Unknown");
    }

    #[test]
    #[allow(clippy::cast_precision_loss)]
    fn show_menu_entries__themes__lists_and_selects_theme() {
        let ctx = Context::default();
        let registry = ActionRegistry::new();
        let translator = translator();
        let keymap = ActionKeymap::new();
        let entries = vec![MenuEntry::Themes];
        let enabled = BTreeSet::new();
        let checked = BTreeSet::new();
        let names = vec!["Alpha".to_owned(), "Beta".to_owned()];
        let area = Rect::from_min_size(Pos2::ZERO, vec2(400.0, 300.0));
        let mut chosen = None;
        let mut draw = |events: Vec<Event>| {
            ctx.run_ui(RawInput { screen_rect: Some(area), events, ..Default::default() }, |ui| {
                chosen = show_menu_entries(
                    ui,
                    &entries,
                    &registry,
                    &translator,
                    &keymap,
                    &enabled,
                    &checked,
                    &names,
                    "Alpha",
                    &mut IconCache::new(),
                );
            })
            .drop_without_applying_deltas();
            chosen.clone()
        };
        let click = |draw: &mut dyn FnMut(Vec<Event>) -> Option<ActionParameters>, pos: Pos2| {
            let _ = draw(vec![Event::PointerMoved(pos)]);
            let _ = draw(vec![Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed: true,
                modifiers: Modifiers::NONE,
            }]);
            draw(vec![Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed: false,
                modifiers: Modifiers::NONE,
            }])
        };
        let _ = draw(Vec::new());
        // Открыть подменю тем и выбрать один из пунктов (положение всплывающего
        // меню зависит от раскладки egui — перебираем точки до попадания).
        let mut picked = None;
        'scan: for x in [10.0, 20.0, 30.0, 50.0, 80.0, 120.0] {
            for y in (14..140).step_by(4) {
                let y = y as f32;
                let _ = draw(Vec::new());
                let _ = click(&mut draw, Pos2::new(20.0, 10.0));
                let _ = draw(Vec::new());
                if click(&mut draw, Pos2::new(x, y)).is_some() {
                    picked = chosen.clone();
                    break 'scan;
                }
            }
        }
        let picked = picked.expect("theme item selected");
        assert!(picked.action_id().id().starts_with("ChangeTheme:"));
    }
}
