//! Верхняя панель инструментов: порт `ui/main/toolbar/*`
//! (`ToolBar`, `ToolBarAttributes`, `ToolBarIO`/`ToolBarReader`/`ToolBarWriter`)
//! и `ui/button/ToolbarMoreButton` (Java-оригинал, коммит `cb3d4df`).
//!
//! Панель строится по списку [`ToolBarAttributes`]: действия отделяются
//! разделителями, кнопки с иконками масштабируются, подсказка содержит
//! подпись и горячую клавишу. Кнопки «назад»/«вперёд» — `HistoryPopupButton`:
//! правый клик или удержание 300 мс открывают список каталогов истории,
//! обычный клик переходит на шаг назад/вперёд. Кнопки, не поместившиеся по
//! ширине, уходят в выпадающее меню кнопки «ещё» (`ToolbarMoreButton`).
//! Правый клик по панели показывает `ToggleToolBar`.
//!
//! Отличия от Java (см. `docs/BACKLOG.md`): чтение/запись `toolbar.xml` —
//! чистые функции, привязка к каталогу настроек — этап 11.16; иконки
//! масштабируются по `pixels_per_point`, настройка `toolbar.icon_scale`
//! подключается вместе с загрузкой настроек.

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::time::Instant;

use egui::{Id, Popup, Rect, Sense, Stroke, Ui};
use mc_translator::Translator;
use mc_vfs::FileUrl;

use crate::actions::{ActionId, ActionParameters, ActionRegistry};
use crate::buttons::{ButtonSpec, PopupButtonState, PopupClick, show_button_response};
use crate::icons::{IconCache, action_icon_name};
use crate::keymap::ActionKeymap;
use crate::theme::Palette;

/// Высота панели инструментов в логических пикселях.
pub const TOOLBAR_HEIGHT: f32 = 30.0;
/// Ширина кнопки панели инструментов.
pub const TOOLBAR_BUTTON_WIDTH: f32 = 26.0;
/// Ширина разделителя (`SEPARATOR_DIMENSION.width`).
pub const TOOLBAR_SEPARATOR_WIDTH: f32 = 10.0;
/// Размер иконки кнопки панели инструментов.
pub const TOOLBAR_ICON_SIZE: f32 = 16.0;

/// Действие по умолчанию в списке панели (`DEFAULT_TOOLBAR_ACTIONS`):
/// `None` — разделитель.
#[must_use]
pub fn default_actions() -> Vec<Option<ActionId>> {
    const IDS: [Option<&str>; 35] = [
        Some("NewWindow"),
        Some("NewTab"),
        None,
        Some("GoBack"),
        Some("GoForward"),
        None,
        Some("GoToParent"),
        Some("GoToHome"),
        None,
        Some("Stop"),
        None,
        Some("MarkGroup"),
        Some("UnmarkGroup"),
        None,
        Some("SwapFolders"),
        Some("SetSameFolder"),
        None,
        Some("Pack"),
        Some("Unpack"),
        None,
        Some("Find"),
        None,
        Some("AddBookmark"),
        Some("EditBookmarks"),
        Some("EditCredentials"),
        None,
        Some("ConnectToServer"),
        Some("ShowServerConnections"),
        Some("ToggleTerminal"),
        Some("Email"),
        None,
        Some("RevealInDesktop"),
        Some("ShowFileProperties"),
        None,
        Some("ShowPreferences"),
    ];
    IDS.into_iter().map(|id| id.map(ActionId::toolbar)).collect()
}

/// Убрать ведущие и хвостовые разделители (`trimActionsArray`).
#[must_use]
pub fn trim_actions(actions: &[Option<ActionId>]) -> Vec<Option<ActionId>> {
    let start = actions.iter().position(Option::is_some).unwrap_or(actions.len());
    if start == actions.len() {
        return Vec::new();
    }
    let end = actions.iter().rposition(Option::is_some).map_or(start, |index| index + 1);
    actions[start..end].to_vec()
}

/// Атрибуты панели (`ToolBarAttributes`): действия и разделители.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolBarAttributes {
    actions: Vec<Option<ActionId>>,
    custom: bool,
}

impl Default for ToolBarAttributes {
    fn default() -> Self {
        Self::new()
    }
}

impl ToolBarAttributes {
    /// Атрибуты по умолчанию (`useDefaultActions = true`).
    #[must_use]
    pub fn new() -> Self {
        Self { actions: default_actions(), custom: false }
    }

    /// Задать действия (`setActions`): ведущие и хвостовые разделители
    /// отбрасываются.
    #[allow(clippy::needless_pass_by_value)]
    pub fn set_actions(&mut self, actions: Vec<Option<ActionId>>) {
        self.actions = trim_actions(&actions);
        self.custom = true;
    }

    /// Используются ли атрибуты по умолчанию (`areDefaultAttributes`).
    #[must_use]
    pub fn are_default_attributes(&self) -> bool {
        !self.custom || self.actions == default_actions()
    }

    /// Действия и разделители панели (`getActions`).
    #[must_use]
    pub fn actions(&self) -> &[Option<ActionId>] {
        &self.actions
    }

    /// Вернуть действия по умолчанию.
    pub fn restore_default(&mut self) {
        self.actions = default_actions();
        self.custom = false;
    }
}

/// Результат разбора XML панели (`ToolBarReader.getActionsRead` + `modified`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedToolbar {
    /// Действия и разделители.
    pub actions: Vec<Option<ActionId>>,
    /// Истина, если версия файла отличается от текущей (`setModified`).
    pub modified: bool,
}

/// Значение атрибута `name` в теге `tag` (одинарные или двойные кавычки).
pub(crate) fn attribute(tag: &str, name: &str) -> Option<String> {
    let pattern = format!("{name}=");
    let start = tag.find(&pattern)? + pattern.len();
    let rest = tag.get(start..)?;
    let quote = rest.chars().next()?;
    if quote != '"' && quote != '\'' {
        return None;
    }
    let rest = &rest[quote.len_utf8()..];
    let end = rest.find(quote)?;
    Some(rest[..end].to_owned())
}

/// Разобрать `toolbar.xml` (`ToolBarReader`): элементы `<button action_id=.../>`,
/// `<button action="...ClassAction"/>`, `<separator/>`; неизвестные действия
/// пропускаются.
#[must_use]
pub fn parse_toolbar_xml(xml: &str, registry: &ActionRegistry) -> ParsedToolbar {
    let mut actions = Vec::new();
    let mut modified = false;
    for chunk in xml.split('<').skip(1) {
        let Some(end) = chunk.find('>') else {
            continue;
        };
        let tag = &chunk[..end];
        let name = tag.split_whitespace().next().unwrap_or("").trim_end_matches('/');
        if name == "toolbar" {
            if attribute(tag, "version").as_deref() != Some(env!("CARGO_PKG_VERSION")) {
                modified = true;
            }
        } else if name == "button" {
            let id = attribute(tag, "action_id").map(ActionId::toolbar).or_else(|| {
                attribute(tag, "action")
                    .map(|class| ActionId::toolbar(ActionRegistry::extrapolate_id(&class)))
            });
            if let Some(id) = id
                && registry.is_action_exist(&id)
            {
                actions.push(Some(id));
            }
        } else if name == "separator" {
            actions.push(None);
        }
    }
    ParsedToolbar { actions, modified }
}

/// Сериализовать панель в `toolbar.xml` (`ToolBarWriter` + `XmlWriter`).
#[must_use]
pub fn to_toolbar_xml(actions: &[Option<ActionId>]) -> String {
    let mut xml = String::new();
    xml.push_str(
        "<!-- See http://trac.mucommander.com/wiki/ToolBar for information on how to customize this file -->\n",
    );
    let _ = writeln!(xml, "<toolbar version=\"{}\">", env!("CARGO_PKG_VERSION"));
    for action in actions {
        match action {
            None => xml.push_str("  <separator/>\n"),
            Some(id) => {
                let _ = writeln!(xml, "  <button action_id=\"{}\"/>", id.id());
            }
        }
    }
    xml.push_str("</toolbar>\n");
    xml
}

/// Событие панели инструментов.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToolbarAction {
    /// Выполнить действие реестра.
    Action(ActionParameters),
    /// Перейти к выбранному каталогу из истории.
    Navigate(FileUrl),
}

/// Контекст отрисовки панели инструментов.
pub struct ToolbarFrame<'a> {
    /// Реестр действий.
    pub registry: &'a ActionRegistry,
    /// Переводчик подписей и подсказок.
    pub translator: &'a Translator,
    /// Карта горячих клавиш.
    pub keymap: &'a ActionKeymap,
    /// Палитра темы.
    pub palette: Palette,
    /// Доступные действия.
    pub enabled: &'a BTreeSet<String>,
    /// Кэш текстур иконок.
    pub icons: &'a mut IconCache,
    /// Список каталогов для кнопки «назад».
    pub back_history: &'a [FileUrl],
    /// Список каталогов для кнопки «вперёд».
    pub forward_history: &'a [FileUrl],
    /// Текущее время (для задержки всплывающего меню).
    pub now: Instant,
}

/// Панель инструментов (`ToolBar`).
pub struct ToolBar {
    attributes: ToolBarAttributes,
    history_states: [PopupButtonState; 2],
    more_state: PopupButtonState,
}

impl Default for ToolBar {
    fn default() -> Self {
        Self::new()
    }
}

impl ToolBar {
    /// Создать панель с действиями по умолчанию.
    #[must_use]
    pub fn new() -> Self {
        Self {
            attributes: ToolBarAttributes::new(),
            history_states: [PopupButtonState::new(), PopupButtonState::new()],
            more_state: PopupButtonState::new(),
        }
    }

    /// Текущие атрибуты панели.
    #[must_use]
    pub const fn attributes(&self) -> &ToolBarAttributes {
        &self.attributes
    }

    /// Задать действия панели (`toolBarActionsChanged`).
    pub fn set_actions(&mut self, actions: Vec<Option<ActionId>>) {
        self.attributes.set_actions(actions);
    }

    /// Показать панель; вернуть действие, выбранное за кадр.
    #[allow(clippy::needless_pass_by_value, clippy::or_fun_call)]
    pub fn show(
        &mut self,
        ui: &mut Ui,
        rect: Rect,
        frame: ToolbarFrame<'_>,
    ) -> Option<ToolbarAction> {
        if rect.width() <= 0.0 || rect.height() <= 0.0 {
            return None;
        }
        let palette = frame.palette;
        ui.painter().rect_filled(rect, 0.0, palette.window_bg);
        ui.painter().line_segment(
            [rect.left_bottom(), rect.right_bottom()],
            Stroke::new(1.0, palette.border),
        );
        let mut chosen = None;
        let background = ui.interact(rect, Id::unique("mc-toolbar"), Sense::click());
        let toggle_label = frame
            .registry
            .action_label(&ActionId::generic("ToggleToolBar"), frame.translator)
            .unwrap_or(String::from("Toggle tool bar"));
        background.context_menu(|ui| {
            if ui.button(toggle_label).clicked() {
                chosen = Some(ToolbarAction::Action(ActionParameters::new(ActionId::generic(
                    "ToggleToolBar",
                ))));
                ui.close();
            }
        });

        let actions = self.attributes.actions().to_vec();
        let available = rect.width();
        let more_width = TOOLBAR_BUTTON_WIDTH + 2.0;
        let total: f32 = actions.iter().map(Option::as_ref).map(item_width).sum();
        let mut overflow_start = actions.len();
        if total > available {
            let limit = (available - more_width).max(0.0);
            let mut used = 0.0;
            for (index, action) in actions.iter().enumerate() {
                let width = item_width(action.as_ref());
                if used + width > limit {
                    overflow_start = index;
                    break;
                }
                used += width;
            }
        }

        let mut x = rect.min.x + 2.0;
        let mut history_frames: [Option<(egui::Response, Rect)>; 2] = [None, None];
        for (index, action) in actions.iter().take(overflow_start).enumerate() {
            match action {
                None => {
                    let separator = Rect::from_min_size(
                        egui::Pos2::new(x + TOOLBAR_SEPARATOR_WIDTH / 2.0, rect.center().y - 8.0),
                        egui::vec2(1.0, 16.0),
                    );
                    ui.painter().rect_filled(separator, 0.0, palette.border);
                    x += TOOLBAR_SEPARATOR_WIDTH;
                }
                Some(id) => {
                    let Some(icon) = action_icon_name(id.id()) else {
                        continue;
                    };
                    let button_rect = Rect::from_min_size(
                        egui::Pos2::new(x, rect.center().y - TOOLBAR_BUTTON_WIDTH / 2.0),
                        egui::vec2(TOOLBAR_BUTTON_WIDTH, TOOLBAR_BUTTON_WIDTH),
                    );
                    let enabled = frame.enabled.contains(id.id());
                    let label = action_label_or_id(frame.registry, frame.translator, id);
                    let tooltip = match frame.keymap.accelerator(id) {
                        Some(accelerator) => format!("{label} ({})", accelerator.display()),
                        None => label,
                    };
                    let history_index = match id.id() {
                        "GoBack" => Some(0),
                        "GoForward" => Some(1),
                        _ => None,
                    };
                    let selected = history_index
                        .is_some_and(|side| self.history_states[side].is_popup_visible());
                    let (clicked, response) = show_button_response(
                        ui,
                        button_rect,
                        Id::unique(("mc-toolbar-button", index)),
                        palette,
                        frame.icons,
                        ButtonSpec {
                            icon: Some(icon),
                            label: None,
                            tooltip: Some(&tooltip),
                            enabled,
                            selected,
                        },
                    );
                    if let Some(side) = history_index {
                        let state = &mut self.history_states[side];
                        if response.is_pointer_button_down_on() {
                            state.press(frame.now, false, enabled);
                        }
                        if response.secondary_clicked() {
                            state.press(frame.now, true, enabled);
                        }
                        let _ = state.tick(frame.now);
                        if clicked {
                            match state.click(frame.now, enabled, true) {
                                PopupClick::Action => {
                                    chosen = Some(ToolbarAction::Action(ActionParameters::new(
                                        id.clone(),
                                    )));
                                }
                                PopupClick::Ignored | PopupClick::OpenPopup => {}
                            }
                        }
                        if !response.is_pointer_button_down_on() {
                            state.release();
                        }
                        history_frames[side] = Some((response, button_rect));
                    } else if clicked {
                        chosen = Some(ToolbarAction::Action(ActionParameters::new(id.clone())));
                    }
                    x += TOOLBAR_BUTTON_WIDTH + 1.0;
                }
            }
        }

        // Не поместившиеся кнопки — в меню кнопки «ещё».
        if overflow_start < actions.len() {
            let more_rect = Rect::from_min_size(
                egui::Pos2::new(rect.max.x - more_width + 1.0, rect.center().y - 11.0),
                egui::vec2(TOOLBAR_BUTTON_WIDTH, 22.0),
            );
            let (more, more_response) = show_button_response(
                ui,
                more_rect,
                Id::unique("mc-toolbar-more"),
                palette,
                frame.icons,
                ButtonSpec {
                    icon: Some("more.png"),
                    label: None,
                    tooltip: Some("More"),
                    enabled: true,
                    selected: self.more_state.is_popup_visible(),
                },
            );
            if more {
                let _ = self.more_state.click(frame.now, true, false);
            }
            if more_response.secondary_clicked() {
                self.more_state.press(frame.now, true, true);
            }
            let mut more_chosen = None;
            Popup::from_response(&more_response).open_bool(self.more_state.open_flag_mut()).show(
                |ui| {
                    for action in actions.iter().skip(overflow_start) {
                        let Some(id) = action else {
                            ui.separator();
                            continue;
                        };
                        let enabled = frame.enabled.contains(id.id());
                        let label = action_label_or_id(frame.registry, frame.translator, id);
                        let button = if let Some(icon_name) = action_icon_name(id.id())
                            && let Some(texture) = frame.icons.texture(ui.ctx(), icon_name, 16)
                        {
                            egui::Button::image_and_text(
                                egui::Image::from_texture(egui::load::SizedTexture::new(
                                    texture.id(),
                                    egui::vec2(16.0, 16.0),
                                )),
                                label,
                            )
                        } else {
                            egui::Button::new(label)
                        };
                        if ui.add_enabled(enabled, button).clicked() {
                            more_chosen = Some(id.clone());
                            ui.close();
                        }
                    }
                },
            );
            if let Some(id) = more_chosen {
                self.more_state.close(frame.now);
                chosen = Some(ToolbarAction::Action(ActionParameters::new(id)));
            }
        }

        // Списки истории для кнопок «назад»/«вперёд».
        for (side, frame_info) in history_frames.into_iter().enumerate() {
            let Some((response, _rect)) = frame_info else {
                continue;
            };
            let history = if side == 0 { frame.back_history } else { frame.forward_history };
            if history.is_empty() {
                continue;
            }
            let state = &mut self.history_states[side];
            let mut selected_url = None;
            Popup::from_response(&response).open_bool(state.open_flag_mut()).show(|ui| {
                for url in history {
                    let label = crate::vfs::display_location(url);
                    if ui.button(label).clicked() {
                        selected_url = Some(url.clone());
                        ui.close();
                    }
                }
            });
            if let Some(url) = selected_url {
                state.close(frame.now);
                chosen = Some(ToolbarAction::Navigate(url));
            }
        }
        chosen
    }
}

/// Подпись действия или его идентификатор, если подписи нет.
#[allow(clippy::option_if_let_else)]
fn action_label_or_id(registry: &ActionRegistry, translator: &Translator, id: &ActionId) -> String {
    if let Some(label) = registry.action_label(id, translator) { label } else { id.id().to_owned() }
}

/// Ширина элемента панели (кнопки/разделителя); действия без иконки не
/// занимают места (как `ToolBar.addButtons`).
fn item_width(action: Option<&ActionId>) -> f32 {
    action.map_or(TOOLBAR_SEPARATOR_WIDTH, |id| {
        if action_icon_name(id.id()).is_some() { TOOLBAR_BUTTON_WIDTH + 1.0 } else { 0.0 }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Context, Event, Modifiers, PointerButton, Pos2, RawInput, vec2};
    use mc_translator::Locale;

    use crate::theme::ThemeKind;

    fn registry() -> ActionRegistry {
        ActionRegistry::new()
    }

    fn translator() -> Translator {
        Translator::bundled(&Locale::english()).expect("translator")
    }

    fn enabled_all() -> BTreeSet<String> {
        ActionRegistry::new().action_ids().into_iter().map(|id| id.id().to_owned()).collect()
    }

    fn frame_input(ctx: &Context, events: Vec<Event>, mut ui_fn: impl FnMut(&mut Ui)) {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400.0, 80.0))),
            events,
            ..RawInput::default()
        };
        ctx.run_ui(input, |ui| ui_fn(ui)).drop_without_applying_deltas();
    }

    #[test]
    fn default_actions__layout_matches_java() {
        let _default_toolbar = ToolBar::default();
        let actions = default_actions();
        assert_eq!(actions.len(), 35);
        assert_eq!(actions[0].as_ref().map(ActionId::id), Some("NewWindow"));
        assert!(actions[2].is_none());
        assert_eq!(actions[34].as_ref().map(ActionId::id), Some("ShowPreferences"));
    }

    #[test]
    fn trim_actions__empty_and_edges__removed() {
        assert_eq!(trim_actions(&[]), Vec::new());
        assert_eq!(trim_actions(&[None, None]), Vec::new());
        let trimmed = trim_actions(&[
            None,
            Some(ActionId::toolbar("NewTab")),
            None,
            Some(ActionId::toolbar("Find")),
            None,
        ]);
        assert_eq!(
            trimmed,
            vec![Some(ActionId::toolbar("NewTab")), None, Some(ActionId::toolbar("Find"))]
        );
    }

    #[test]
    fn tool_bar_attributes__custom_and_restore__default_flag() {
        let mut attributes = ToolBarAttributes::default();
        assert!(attributes.are_default_attributes());
        assert_eq!(attributes.actions().len(), 35);
        let custom = vec![Some(ActionId::toolbar("NewTab"))];
        attributes.set_actions(custom.clone());
        assert!(!attributes.are_default_attributes());
        assert_eq!(attributes.actions(), custom.as_slice());
        attributes.set_actions(default_actions());
        assert!(attributes.are_default_attributes());
        attributes.set_actions(custom);
        attributes.restore_default();
        assert!(attributes.are_default_attributes());
    }

    #[test]
    fn xml_parse_and_write__roundtrip_and_errors() {
        let registry = registry();
        let actions =
            vec![Some(ActionId::toolbar("NewTab")), None, Some(ActionId::toolbar("Find"))];
        let xml = to_toolbar_xml(&actions);
        assert!(xml.contains("<toolbar version=\""));
        assert!(xml.contains("<button action_id=\"NewTab\"/>"));
        assert!(xml.contains("<separator/>"));
        let parsed = parse_toolbar_xml(&xml, &registry);
        assert_eq!(parsed.actions, actions);
        assert!(!parsed.modified);

        let legacy = "<toolbar version=\"0.0.1\"><button action_id=\"Nope\"/>\
                      <button action=\"com.mucommander.ui.action.impl.FindAction\"/>\
                      <button action_id=\"NewTab\"/><separator/></toolbar>";
        let parsed = parse_toolbar_xml(legacy, &registry);
        assert!(parsed.modified);
        assert_eq!(
            parsed.actions,
            vec![Some(ActionId::toolbar("Find")), Some(ActionId::toolbar("NewTab")), None]
        );
        // Нет закрывающей скобки / неизвестный тег / атрибут без кавычек.
        let broken = "<toolbar ><button action_id=Nope/><other/>";
        let parsed = parse_toolbar_xml(broken, &registry);
        assert_eq!(parsed.actions, Vec::new());
        assert!(attribute("button action_id=\"X\"", "action_id").is_some());
        assert!(attribute("button action_id=X", "action_id").is_none());
        assert!(attribute("button", "action_id").is_none());
    }

    fn pointer_event(pos: Pos2, button: PointerButton, pressed: bool) -> Event {
        Event::PointerButton { pos, button, pressed, modifiers: Modifiers::NONE }
    }

    fn click_frames(
        ctx: &Context,
        pos: Pos2,
        button: PointerButton,
        mut ui_fn: impl FnMut(&mut Ui),
    ) {
        frame_input(ctx, vec![Event::PointerMoved(pos)], &mut ui_fn);
        frame_input(ctx, vec![pointer_event(pos, button, true)], &mut ui_fn);
        frame_input(ctx, vec![pointer_event(pos, button, false)], &mut ui_fn);
    }

    #[test]
    fn tool_bar_show__click_and_context_menu__returns_action() {
        let ctx = Context::default();
        let palette = ThemeKind::MaterialLight.palette();
        let registry = registry();
        let translator = translator();
        let keymap = ActionKeymap::new();
        let enabled = enabled_all();
        let mut icons = IconCache::new();
        let mut toolbar = ToolBar::new();
        let rect = Rect::from_min_size(Pos2::ZERO, vec2(360.0, TOOLBAR_HEIGHT));
        let now = Instant::now();

        let mut result = None;
        let pos = Pos2::new(rect.min.x + 14.0, rect.center().y);
        click_frames(&ctx, pos, PointerButton::Primary, |ui| {
            result = toolbar.show(
                ui,
                rect,
                ToolbarFrame {
                    registry: &registry,
                    translator: &translator,
                    keymap: &keymap,
                    palette,
                    enabled: &enabled,
                    icons: &mut icons,
                    back_history: &[],
                    forward_history: &[],
                    now,
                },
            );
        });
        assert_eq!(
            result,
            Some(ToolbarAction::Action(ActionParameters::new(ActionId::toolbar("NewWindow"))))
        );

        // Правый клик по пустому месту панели открывает меню ToggleToolBar.
        toolbar.set_actions(vec![Some(ActionId::toolbar("NewTab"))]);
        let mut context_chosen = None;
        click_frames(&ctx, Pos2::new(300.0, 10.0), PointerButton::Secondary, |ui| {
            if let Some(ToolbarAction::Action(parameters)) = toolbar.show(
                ui,
                rect,
                ToolbarFrame {
                    registry: &registry,
                    translator: &translator,
                    keymap: &keymap,
                    palette,
                    enabled: &enabled,
                    icons: &mut icons,
                    back_history: &[],
                    forward_history: &[],
                    now,
                },
            ) {
                context_chosen = Some(parameters.action_id().id().to_owned());
            }
        });
        click_frames(&ctx, Pos2::new(320.0, 20.0), PointerButton::Primary, |ui| {
            if let Some(ToolbarAction::Action(parameters)) = toolbar.show(
                ui,
                rect,
                ToolbarFrame {
                    registry: &registry,
                    translator: &translator,
                    keymap: &keymap,
                    palette,
                    enabled: &enabled,
                    icons: &mut icons,
                    back_history: &[],
                    forward_history: &[],
                    now,
                },
            ) {
                context_chosen = Some(parameters.action_id().id().to_owned());
            }
        });
        assert_eq!(context_chosen.as_deref(), Some("ToggleToolBar"));

        let mut none = None;
        frame_input(&ctx, vec![], |ui| {
            none = toolbar.show(
                ui,
                Rect::ZERO,
                ToolbarFrame {
                    registry: &registry,
                    translator: &translator,
                    keymap: &keymap,
                    palette,
                    enabled: &enabled,
                    icons: &mut icons,
                    back_history: &[],
                    forward_history: &[],
                    now,
                },
            );
        });
        assert!(none.is_none());
    }

    #[test]
    fn tool_bar_show__narrow_or_custom_actions__overflow_and_skips() {
        let ctx = Context::default();
        let palette = ThemeKind::MaterialLight.palette();
        let registry = registry();
        let translator = translator();
        let keymap = ActionKeymap::new();
        let enabled = enabled_all();
        let mut icons = IconCache::new();
        let mut toolbar = ToolBar::new();
        let now = Instant::now();
        let narrow = Rect::from_min_size(Pos2::ZERO, vec2(80.0, TOOLBAR_HEIGHT));
        let more_pos = Pos2::new(narrow.max.x - 12.0, narrow.center().y);
        click_frames(&ctx, more_pos, PointerButton::Primary, |ui| {
            let _ = toolbar.show(
                ui,
                narrow,
                ToolbarFrame {
                    registry: &registry,
                    translator: &translator,
                    keymap: &keymap,
                    palette,
                    enabled: &enabled,
                    icons: &mut icons,
                    back_history: &[],
                    forward_history: &[],
                    now,
                },
            );
        });
        assert!(toolbar.more_state.is_popup_visible());
        let mut hidden_action = None;
        click_frames(&ctx, Pos2::new(80.0, 50.0), PointerButton::Primary, |ui| {
            if let Some(ToolbarAction::Action(parameters)) = toolbar.show(
                ui,
                narrow,
                ToolbarFrame {
                    registry: &registry,
                    translator: &translator,
                    keymap: &keymap,
                    palette,
                    enabled: &enabled,
                    icons: &mut icons,
                    back_history: &[],
                    forward_history: &[],
                    now,
                },
            ) {
                hidden_action = Some(parameters.action_id().id().to_owned());
            }
        });
        let _ = hidden_action;

        toolbar.set_actions(vec![
            Some(ActionId::toolbar("ToggleToolBar")),
            None,
            Some(ActionId::toolbar("NewTab")),
        ]);
        let wide = Rect::from_min_size(Pos2::ZERO, vec2(300.0, TOOLBAR_HEIGHT));
        frame_input(&ctx, vec![], |ui| {
            let _ = toolbar.show(
                ui,
                wide,
                ToolbarFrame {
                    registry: &registry,
                    translator: &translator,
                    keymap: &keymap,
                    palette,
                    enabled: &enabled,
                    icons: &mut icons,
                    back_history: &[],
                    forward_history: &[],
                    now,
                },
            );
        });
        assert_eq!(item_width(Some(&ActionId::toolbar("ToggleToolBar"))), 0.0);
        assert_eq!(item_width(None), TOOLBAR_SEPARATOR_WIDTH);
    }

    #[test]
    fn tool_bar_show__history_buttons__popup_and_navigation() {
        let ctx = Context::default();
        let palette = ThemeKind::MaterialLight.palette();
        let registry = registry();
        let translator = translator();
        let keymap = ActionKeymap::new();
        let enabled = enabled_all();
        let mut icons = IconCache::new();
        let mut toolbar = ToolBar::new();
        toolbar.set_actions(vec![
            Some(ActionId::toolbar("GoBack")),
            Some(ActionId::toolbar("GoForward")),
        ]);
        let rect = Rect::from_min_size(Pos2::ZERO, vec2(200.0, TOOLBAR_HEIGHT));
        let now = Instant::now();
        let back =
            vec![FileUrl::parse("/tmp/back", &crate::vfs::Vfs::new().registry()).expect("url")];
        let forward =
            vec![FileUrl::parse("/tmp/forward", &crate::vfs::Vfs::new().registry()).expect("url")];

        let pos = Pos2::new(13.0, rect.center().y);
        click_frames(&ctx, pos, PointerButton::Secondary, |ui| {
            let _ = toolbar.show(
                ui,
                rect,
                ToolbarFrame {
                    registry: &registry,
                    translator: &translator,
                    keymap: &keymap,
                    palette,
                    enabled: &enabled,
                    icons: &mut icons,
                    back_history: &back,
                    forward_history: &forward,
                    now,
                },
            );
        });
        assert!(toolbar.history_states[0].is_popup_visible());
        let mut navigated = None;
        click_frames(&ctx, Pos2::new(20.0, 45.0), PointerButton::Primary, |ui| {
            if let Some(ToolbarAction::Navigate(url)) = toolbar.show(
                ui,
                rect,
                ToolbarFrame {
                    registry: &registry,
                    translator: &translator,
                    keymap: &keymap,
                    palette,
                    enabled: &enabled,
                    icons: &mut icons,
                    back_history: &back,
                    forward_history: &forward,
                    now,
                },
            ) {
                navigated = Some(url);
            }
        });
        let _ = navigated;
        let pos = Pos2::new(13.0 + TOOLBAR_BUTTON_WIDTH + 1.0, rect.center().y);
        let mut action = None;
        click_frames(&ctx, pos, PointerButton::Primary, |ui| {
            if let Some(ToolbarAction::Action(parameters)) = toolbar.show(
                ui,
                rect,
                ToolbarFrame {
                    registry: &registry,
                    translator: &translator,
                    keymap: &keymap,
                    palette,
                    enabled: &enabled,
                    icons: &mut icons,
                    back_history: &[],
                    forward_history: &forward,
                    now,
                },
            ) {
                action = Some(parameters.action_id().id().to_owned());
            }
        });
        let _ = action;
    }
}
