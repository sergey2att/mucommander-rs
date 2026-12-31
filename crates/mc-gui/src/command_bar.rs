//! Нижняя панель команд: порт `ui/main/commandbar/*` (`CommandBar`,
//! `CommandBarButton`, `CommandBarAttributes`, `CommandBarIO`/`Reader`/`Writer`)
//! (Java-оригинал, коммит `cb3d4df`).
//!
//! Панель состоит из восьми кнопок по умолчанию (`View`, `Edit`, `Copy`,
//! `Move`, `Mkdir`, `Delete`, `Refresh`, `CloseWindow`); при удержании
//! модификатора (`Shift` по умолчанию) кнопки с альтернативным действием
//! показывают его (`LocalCopy`, `Rename`, `Mkfile`, `PermanentDelete`).
//! Подпись кнопки содержит горячую клавишу в квадратных скобках
//! (`CommandBarButton.setText`), правый клик по панели открывает меню
//! `ToggleCommandBar`/`CustomizeCommandBar`.
//!
//! Отличия от Java (см. `docs/BACKLOG.md`): `command_bar.xml` читается и
//! пишется чистыми функциями, загрузка из каталога настроек — этап 11.16;
//! `CustomizeCommandBar` — диалоговое действие (11.16).

use std::collections::BTreeSet;
use std::fmt::Write as _;

use egui::{Color32, Id, Pos2, Rect, Sense, Stroke, Ui, vec2};
use mc_translator::Translator;

use crate::actions::{ActionId, ActionParameters, ActionRegistry};
use crate::buttons::{ButtonSpec, show_button_response};
use crate::icons::{IconCache, action_icon_name};
use crate::keymap::ActionKeymap;
use crate::theme::Palette;

/// Высота панели команд в логических пикселях.
pub const COMMAND_BAR_HEIGHT: f32 = 30.0;

/// Модификатор, при удержании которого показываются альтернативные действия
/// (`CommandBarAttributes.modifier`, по умолчанию `Shift`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CommandBarModifier {
    /// `Shift`.
    #[default]
    Shift,
    /// `Ctrl`.
    Ctrl,
    /// `Alt`.
    Alt,
    /// `Meta` (`Cmd` на macOS).
    Meta,
}

impl CommandBarModifier {
    /// Все модификаторы.
    pub const ALL: [Self; 4] = [Self::Shift, Self::Ctrl, Self::Alt, Self::Meta];

    /// Разобрать строку `modifier="..."` (`KeyStroke.getKeyStroke`).
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "shift" => Some(Self::Shift),
            "ctrl" | "control" => Some(Self::Ctrl),
            "alt" => Some(Self::Alt),
            "meta" => Some(Self::Meta),
            _ => None,
        }
    }

    /// Строка для `command_bar.xml` (`KeyStrokeUtils.getKeyStrokeRepresentation`).
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Shift => "shift",
            Self::Ctrl => "ctrl",
            Self::Alt => "alt",
            Self::Meta => "meta",
        }
    }

    /// Нажат ли модификатор в текущем кадре.
    #[must_use]
    pub const fn is_down(self, modifiers: &egui::Modifiers) -> bool {
        match self {
            Self::Shift => modifiers.shift,
            Self::Ctrl => modifiers.ctrl,
            Self::Alt => modifiers.alt,
            Self::Meta => modifiers.mac_cmd,
        }
    }
}

/// Действия панели команд по умолчанию (`DEFAULT_ACTION_IDS`).
#[must_use]
pub fn default_actions() -> Vec<ActionId> {
    ["View", "Edit", "Copy", "Move", "Mkdir", "Delete", "Refresh", "CloseWindow"]
        .into_iter()
        .map(ActionId::command_bar)
        .collect()
}

/// Альтернативные действия по умолчанию (`DEFAULT_ALTERNATE_ACTION_IDS`).
#[must_use]
pub fn default_alternate_actions() -> Vec<Option<ActionId>> {
    vec![
        None,
        None,
        Some(ActionId::command_bar("LocalCopy")),
        Some(ActionId::command_bar("Rename")),
        Some(ActionId::command_bar("Mkfile")),
        Some(ActionId::command_bar("PermanentDelete")),
        None,
        None,
    ]
}

/// Атрибуты панели команд (`CommandBarAttributes`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandBarAttributes {
    actions: Vec<ActionId>,
    alternate_actions: Vec<Option<ActionId>>,
    modifier: CommandBarModifier,
    default: bool,
}

impl Default for CommandBarAttributes {
    fn default() -> Self {
        Self::new()
    }
}

impl CommandBarAttributes {
    /// Атрибуты по умолчанию.
    #[must_use]
    pub fn new() -> Self {
        Self {
            actions: default_actions(),
            alternate_actions: default_alternate_actions(),
            modifier: CommandBarModifier::default(),
            default: true,
        }
    }

    /// Вернуть атрибуты по умолчанию (`restoreDefault`).
    pub fn restore_default(&mut self) {
        *self = Self::new();
    }

    /// Равны ли атрибуты значениям по умолчанию (`areDefaultAttributes`).
    #[must_use]
    pub fn are_default_attributes(&self) -> bool {
        self.actions == default_actions()
            && self.alternate_actions == default_alternate_actions()
            && self.modifier == CommandBarModifier::Shift
    }

    /// Задать действия, альтернативы и модификатор (`setAttributes`).
    pub fn set_attributes(
        &mut self,
        actions: Vec<ActionId>,
        alternate_actions: Vec<Option<ActionId>>,
        modifier: CommandBarModifier,
    ) {
        self.actions = actions;
        self.alternate_actions = alternate_actions;
        self.modifier = modifier;
        self.default = false;
    }

    /// Действия кнопок.
    #[must_use]
    pub fn actions(&self) -> &[ActionId] {
        &self.actions
    }

    /// Альтернативные действия (индекс совпадает с [`Self::actions`]).
    #[must_use]
    pub fn alternate_actions(&self) -> &[Option<ActionId>] {
        &self.alternate_actions
    }

    /// Модификатор показа альтернатив.
    #[must_use]
    pub const fn modifier(&self) -> CommandBarModifier {
        self.modifier
    }

    /// Были ли атрибуты изменены (для писателя настроек).
    #[must_use]
    pub const fn is_default(&self) -> bool {
        self.default
    }
}

/// Результат разбора `command_bar.xml` (`CommandBarReader`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedCommandBar {
    /// Действия кнопок.
    pub actions: Vec<ActionId>,
    /// Альтернативные действия.
    pub alternate_actions: Vec<Option<ActionId>>,
    /// Модификатор.
    pub modifier: CommandBarModifier,
    /// Версия файла отличается от текущей (`setModified`).
    pub modified: bool,
}

impl ParsedCommandBar {
    /// Есть ли в файле действия (`actionsPresent`: оба списка непусты).
    #[must_use]
    pub const fn actions_present(&self) -> bool {
        !self.actions.is_empty() && !self.alternate_actions.is_empty()
    }
}

/// Разобрать `command_bar.xml` (`CommandBarReader`).
#[must_use]
pub fn parse_command_bar_xml(xml: &str, registry: &ActionRegistry) -> ParsedCommandBar {
    let mut actions = Vec::new();
    let mut alternate_actions = Vec::new();
    let mut modifier = CommandBarModifier::default();
    let mut version_changed = false;
    for chunk in xml.split('<').skip(1) {
        let Some(end) = chunk.find('>') else {
            continue;
        };
        let tag = &chunk[..end];
        let name = tag.split_whitespace().next().unwrap_or("").trim_end_matches('/');
        if name == "command_bar" {
            if let Some(value) = crate::toolbar::attribute(tag, "modifier") {
                modifier = CommandBarModifier::parse(&value).unwrap_or_default();
            }
            if crate::toolbar::attribute(tag, "version").as_deref()
                != Some(env!("CARGO_PKG_VERSION"))
            {
                version_changed = true;
            }
        } else if name == "button" {
            let primary = crate::toolbar::attribute(tag, "action_id")
                .map(ActionId::command_bar)
                .or_else(|| {
                    crate::toolbar::attribute(tag, "action")
                        .map(|class| ActionId::command_bar(ActionRegistry::extrapolate_id(&class)))
                });
            let Some(primary) = primary.filter(|id| registry.is_action_exist(id)) else {
                continue;
            };
            let alternate = crate::toolbar::attribute(tag, "alt_action_id")
                .map(ActionId::command_bar)
                .or_else(|| {
                    crate::toolbar::attribute(tag, "alt_action")
                        .map(|class| ActionId::command_bar(ActionRegistry::extrapolate_id(&class)))
                })
                .filter(|id| registry.is_action_exist(id));
            actions.push(primary);
            alternate_actions.push(alternate);
        }
    }
    ParsedCommandBar { actions, alternate_actions, modifier, modified: version_changed }
}

/// Сериализовать панель команд в `command_bar.xml` (`CommandBarWriter`).
#[must_use]
pub fn to_command_bar_xml(attributes: &CommandBarAttributes) -> String {
    let mut xml = String::new();
    xml.push_str(
        "<!-- See http://trac.mucommander.com/wiki/CommandBar for information on how to customize this file -->\n",
    );
    let _ = writeln!(
        xml,
        "<command_bar modifier=\"{}\" version=\"{}\">",
        attributes.modifier.as_str(),
        env!("CARGO_PKG_VERSION")
    );
    for (index, action) in attributes.actions.iter().enumerate() {
        match attributes.alternate_actions.get(index).and_then(Option::as_ref) {
            Some(alternate) => {
                let _ = writeln!(
                    xml,
                    "  <button action_id=\"{}\" alt_action_id=\"{}\"/>",
                    action.id(),
                    alternate.id()
                );
            }
            None => {
                let _ = writeln!(xml, "  <button action_id=\"{}\"/>", action.id());
            }
        }
    }
    xml.push_str("</command_bar>\n");
    xml
}

/// Контекст отрисовки панели команд.
pub struct CommandBarFrame<'a> {
    /// Реестр действий.
    pub registry: &'a ActionRegistry,
    /// Переводчик.
    pub translator: &'a Translator,
    /// Карта горячих клавиш.
    pub keymap: &'a ActionKeymap,
    /// Палитра темы.
    pub palette: Palette,
    /// Доступные действия.
    pub enabled: &'a BTreeSet<String>,
    /// Кэш иконок.
    pub icons: &'a mut IconCache,
}

/// Панель команд (`CommandBar`).
#[derive(Debug, Clone, Default)]
pub struct CommandBar {
    attributes: CommandBarAttributes,
}

impl CommandBar {
    /// Создать панель с действиями по умолчанию.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Текущие атрибуты.
    #[must_use]
    pub const fn attributes(&self) -> &CommandBarAttributes {
        &self.attributes
    }

    /// Задать атрибуты (`CommandBarAttributes.setAttributes` + listeners).
    pub fn set_attributes(
        &mut self,
        actions: Vec<ActionId>,
        alternate_actions: Vec<Option<ActionId>>,
        modifier: CommandBarModifier,
    ) {
        self.attributes.set_attributes(actions, alternate_actions, modifier);
    }

    /// Подпись кнопки с горячей клавишей (`CommandBarButton.setText`).
    #[must_use]
    pub fn button_label(
        id: &ActionId,
        registry: &ActionRegistry,
        translator: &Translator,
        keymap: &ActionKeymap,
    ) -> String {
        let mut label = registry.action_label(id, translator).unwrap_or_else(|| id.id().to_owned());
        if let Some(accelerator) = keymap.accelerator(id) {
            let _ = write!(label, " [{}]", accelerator.display());
        }
        label
    }

    /// Показать панель; вернуть выбранное действие.
    #[allow(clippy::needless_pass_by_value, clippy::cast_precision_loss, clippy::or_fun_call)]
    pub fn show(
        &mut self,
        ui: &mut Ui,
        rect: Rect,
        frame: CommandBarFrame<'_>,
    ) -> Option<ActionParameters> {
        if rect.width() <= 0.0 || rect.height() <= 0.0 || self.attributes.actions.is_empty() {
            return None;
        }
        let palette = frame.palette;
        ui.painter().rect_filled(rect, 0.0, palette.tab_bar_bg);
        ui.painter()
            .line_segment([rect.left_top(), rect.right_top()], Stroke::new(1.0, palette.border));
        let mut chosen = None;
        let background = ui.interact(rect, Id::unique("mc-command-bar"), Sense::click());
        let toggle_label = frame
            .registry
            .action_label(&ActionId::generic("ToggleCommandBar"), frame.translator)
            .unwrap_or(String::from("Toggle command bar"));
        let customize_label = frame
            .registry
            .action_label(&ActionId::generic("CustomizeCommandBar"), frame.translator)
            .unwrap_or(String::from("Customize command bar..."));
        show_command_bar_menu(&background, &toggle_label, &customize_label, &mut chosen);

        let modifiers = ui.input(|input| input.modifiers);
        let alternate_mode = self.attributes.modifier.is_down(&modifiers);
        let entries =
            self.button_entries(alternate_mode, frame.registry, frame.translator, frame.keymap);
        let rects = layout_button_rects(ui, rect, &entries);
        for (index, ((chosen_id, label, icon), button_rect)) in
            entries.into_iter().zip(rects).enumerate()
        {
            let enabled = frame.enabled.contains(chosen_id.id());
            let (clicked, response) = show_button_response(
                ui,
                button_rect,
                Id::unique(("mc-command-button", index)),
                palette,
                frame.icons,
                ButtonSpec { icon, label: Some(&label), tooltip: None, enabled, selected: false },
            );
            show_command_bar_menu(&response, &toggle_label, &customize_label, &mut chosen);
            if clicked {
                chosen = Some(ActionParameters::new(chosen_id));
            }
        }
        chosen
    }

    /// Текущие кнопки панели: действие, подпись и иконка (с учётом
    /// альтернативного режима модификатора).
    fn button_entries(
        &self,
        alternate_mode: bool,
        registry: &ActionRegistry,
        translator: &Translator,
        keymap: &ActionKeymap,
    ) -> Vec<(ActionId, String, Option<&'static str>)> {
        self.attributes
            .actions
            .iter()
            .enumerate()
            .map(|(index, action)| {
                let chosen_id = if alternate_mode {
                    self.attributes
                        .alternate_actions
                        .get(index)
                        .and_then(Option::as_ref)
                        .unwrap_or(action)
                } else {
                    action
                };
                let label = Self::button_label(chosen_id, registry, translator, keymap);
                (chosen_id.clone(), label, action_icon_name(chosen_id.id()))
            })
            .collect()
    }
}

/// Разложить кнопки панели по ширине: естественная ширина считается по
/// подписи и иконке, при нехватке места ширина пропорционально сжимается.
fn layout_button_rects(
    ui: &Ui,
    rect: Rect,
    entries: &[(ActionId, String, Option<&'static str>)],
) -> Vec<Rect> {
    if entries.is_empty() {
        return Vec::new();
    }
    let font = egui::FontId::proportional(12.0);
    let icon_side = rect.height().clamp(8.0, 16.0);
    let natural: Vec<f32> = entries
        .iter()
        .map(|(_, label, icon)| {
            let label_width =
                ui.painter().layout_no_wrap(label.clone(), font.clone(), Color32::WHITE).size().x;
            let icon_part = if icon.is_some() { icon_side + 4.0 } else { 0.0 };
            // Небольшие боковые отступы, чтобы иконка и подпись не упирались
            // в границы соседних кнопок.
            icon_part + label_width + 10.0
        })
        .collect();
    let total: f32 = natural.iter().sum();
    let scale = if total > rect.width() && total > 0.0 { rect.width() / total } else { 1.0 };
    let mut x = rect.min.x;
    natural
        .into_iter()
        .map(|width| {
            let width = width * scale;
            let button = Rect::from_min_size(Pos2::new(x, rect.min.y), vec2(width, rect.height()));
            x += width;
            button
        })
        .collect()
}

/// Контекстное меню панели команд: `ToggleCommandBar` и `CustomizeCommandBar`
/// (`CommandBar` вешает слушатель на панель и на каждую кнопку).
fn show_command_bar_menu(
    response: &egui::Response,
    toggle_label: &str,
    customize_label: &str,
    chosen: &mut Option<ActionParameters>,
) {
    response.context_menu(|ui| {
        if ui.button(toggle_label).clicked() {
            *chosen = Some(ActionParameters::new(ActionId::generic("ToggleCommandBar")));
            ui.close();
        } else if ui.button(customize_label).clicked() {
            *chosen = Some(ActionParameters::new(ActionId::generic("CustomizeCommandBar")));
            ui.close();
        }
    });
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

    fn frame_input(
        ctx: &Context,
        events: Vec<Event>,
        modifiers: Modifiers,
        mut ui_fn: impl FnMut(&mut Ui),
    ) {
        let mut all_events = vec![Event::ModifiersChanged(modifiers)];
        all_events.extend(events);
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(480.0, 60.0))),
            events: all_events,
            ..RawInput::default()
        };
        ctx.run_ui(input, |ui| ui_fn(ui)).drop_without_applying_deltas();
    }

    #[test]
    fn defaults_and_modifier__match_java() {
        let _default_bar = CommandBar::default();
        let attributes = CommandBarAttributes::new();
        assert_eq!(
            attributes.actions().iter().map(ActionId::id).collect::<Vec<_>>(),
            vec!["View", "Edit", "Copy", "Move", "Mkdir", "Delete", "Refresh", "CloseWindow"]
        );
        assert_eq!(attributes.alternate_actions().len(), 8);
        assert_eq!(attributes.alternate_actions()[2].as_ref().map(ActionId::id), Some("LocalCopy"));
        assert_eq!(
            attributes.alternate_actions()[5].as_ref().map(ActionId::id),
            Some("PermanentDelete")
        );
        assert_eq!(attributes.modifier(), CommandBarModifier::Shift);
        assert!(attributes.are_default_attributes());
        assert!(attributes.is_default());
        for modifier in CommandBarModifier::ALL {
            assert_eq!(CommandBarModifier::parse(modifier.as_str()), Some(modifier));
        }
        assert_eq!(CommandBarModifier::parse("control"), Some(CommandBarModifier::Ctrl));
        assert_eq!(CommandBarModifier::parse("unknown"), None);
        let mut modifiers = Modifiers::NONE;
        assert!(!CommandBarModifier::Shift.is_down(&modifiers));
        modifiers.shift = true;
        assert!(CommandBarModifier::Shift.is_down(&modifiers));
        modifiers.ctrl = true;
        assert!(CommandBarModifier::Ctrl.is_down(&modifiers));
        modifiers.alt = true;
        assert!(CommandBarModifier::Alt.is_down(&modifiers));
        modifiers.mac_cmd = true;
        assert!(CommandBarModifier::Meta.is_down(&modifiers));
    }

    #[test]
    fn attributes__set_and_restore__default_flag() {
        let mut attributes = CommandBarAttributes::new();
        let custom = vec![ActionId::command_bar("View")];
        attributes.set_attributes(custom.clone(), vec![None], CommandBarModifier::Ctrl);
        assert!(!attributes.are_default_attributes());
        assert!(!attributes.is_default());
        assert_eq!(attributes.actions(), custom.as_slice());
        assert_eq!(attributes.modifier(), CommandBarModifier::Ctrl);
        attributes.restore_default();
        assert!(attributes.are_default_attributes());
        assert!(attributes.is_default());
    }

    #[test]
    fn xml_parse_and_write__roundtrip_and_errors() {
        let registry = registry();
        let attributes = CommandBarAttributes::new();
        let xml = to_command_bar_xml(&attributes);
        assert!(xml.contains("<command_bar modifier=\"shift\" version=\""));
        assert!(xml.contains("action_id=\"Copy\" alt_action_id=\"LocalCopy\""));
        let parsed = parse_command_bar_xml(&xml, &registry);
        assert!(!parsed.modified);
        assert_eq!(parsed.modifier, CommandBarModifier::Shift);
        assert_eq!(parsed.actions, attributes.actions());
        assert_eq!(parsed.alternate_actions, attributes.alternate_actions());
        assert!(parsed.actions_present());

        let legacy = "<command_bar version=\"0.0.1\" modifier=\"ctrl\">\
            <button action_id=\"Copy\" alt_action_id=\"Nope\"/>\
            <button action=\"com.mucommander.ui.action.impl.RenameAction\" \
                    alt_action=\"com.mucommander.ui.action.impl.MoveAction\"/>\
            <button action_id=\"Unknown\"/>\
            <button action_id=\"View\"/></command_bar>";
        let parsed = parse_command_bar_xml(legacy, &registry);
        assert!(parsed.modified);
        assert_eq!(parsed.modifier, CommandBarModifier::Ctrl);
        assert_eq!(
            parsed.actions.iter().map(ActionId::id).collect::<Vec<_>>(),
            vec!["Copy", "Rename", "View"]
        );
        assert_eq!(parsed.alternate_actions, vec![None, Some(ActionId::command_bar("Move")), None]);
        // Пустой файл: списки пусты, actions_present == false.
        let empty = parse_command_bar_xml("<command_bar>", &registry);
        assert!(!empty.actions_present());
        // Некорректный модификатор откатывается на Shift.
        let invalid = parse_command_bar_xml(
            "<command_bar version=\"0.1.0\" modifier=\"super\"></command_bar>",
            &registry,
        );
        assert_eq!(invalid.modifier, CommandBarModifier::Shift);
        assert!(!invalid.modified);
    }

    #[test]
    fn button_label__with_and_without_accelerator__formats() {
        let registry = registry();
        let translator = translator();
        let keymap = ActionKeymap::new();
        let view = ActionId::command_bar("View");
        let label = CommandBar::button_label(&view, &registry, &translator, &keymap);
        assert!(label.starts_with("View"));
        // У NewTab есть акселератор Ctrl+T/Cmd+T — проверяем формат с ним.
        let new_tab = ActionId::generic("NewTab");
        let label = CommandBar::button_label(&new_tab, &registry, &translator, &keymap);
        assert!(label.contains(" ["));
        // Неизвестное действие — подпись по id.
        let unknown = ActionId::command_bar("Nope");
        assert_eq!(CommandBar::button_label(&unknown, &registry, &translator, &keymap), "Nope");
    }

    fn pointer_event(pos: Pos2, button: PointerButton, pressed: bool) -> Event {
        Event::PointerButton { pos, button, pressed, modifiers: Modifiers::NONE }
    }

    fn click_frames(
        ctx: &Context,
        pos: Pos2,
        button: PointerButton,
        modifiers: Modifiers,
        mut ui_fn: impl FnMut(&mut Ui),
    ) {
        frame_input(ctx, vec![Event::PointerMoved(pos)], modifiers, &mut ui_fn);
        frame_input(ctx, vec![pointer_event(pos, button, true)], modifiers, &mut ui_fn);
        frame_input(ctx, vec![pointer_event(pos, button, false)], modifiers, &mut ui_fn);
    }

    #[test]
    fn layout_button_rects__wide_bar__labels_fit_with_icons() {
        let ctx = Context::default();
        let bar = CommandBar::new();
        let registry = registry();
        let translator = translator();
        let keymap = ActionKeymap::new();
        let rect = Rect::from_min_size(Pos2::ZERO, vec2(1000.0, COMMAND_BAR_HEIGHT));
        let mut fixtures: Vec<(String, Option<&'static str>)> = Vec::new();
        let mut rects = Vec::new();
        frame_input(&ctx, vec![], Modifiers::NONE, |ui| {
            let entries = bar.button_entries(false, &registry, &translator, &keymap);
            for (_, label, icon) in &entries {
                fixtures.push((label.clone(), *icon));
            }
            rects = layout_button_rects(ui, rect, &entries);
        });
        assert_eq!(rects.len(), fixtures.len());
        let font = egui::FontId::proportional(12.0);
        let mut total = 0.0;
        for ((label, icon), button) in fixtures.iter().zip(&rects) {
            let text_width = ctx.fonts_mut(|fonts| {
                fonts.layout_no_wrap(label.clone(), font.clone(), Color32::WHITE).size().x
            });
            let needed = text_width + if icon.is_some() { 16.0 + 4.0 } else { 0.0 };
            assert!(button.width() >= needed, "{label}: {} < {needed}", button.width());
            total += button.width();
        }
        assert!(total <= rect.width() + 0.01, "кнопки не должны выходить за панель");
    }

    #[test]
    #[allow(clippy::cast_precision_loss)]
    fn command_bar_show__click_alternate_and_context__returns_action() {
        let ctx = Context::default();
        let palette = ThemeKind::MaterialLight.palette();
        let registry = registry();
        let translator = translator();
        let keymap = ActionKeymap::new();
        let enabled = enabled_all();
        let mut icons = IconCache::new();
        let mut bar = CommandBar::new();
        let rect = Rect::from_min_size(Pos2::ZERO, vec2(480.0, COMMAND_BAR_HEIGHT));
        let mut positions = Vec::new();
        frame_input(&ctx, vec![], Modifiers::NONE, |ui| {
            let entries = bar.button_entries(false, &registry, &translator, &keymap);
            positions = layout_button_rects(ui, rect, &entries)
                .into_iter()
                .map(|button| button.center())
                .collect();
        });
        let button_pos = |index: usize| positions[index];

        let mut result = None;
        click_frames(&ctx, button_pos(0), PointerButton::Primary, Modifiers::NONE, |ui| {
            result = bar.show(
                ui,
                rect,
                CommandBarFrame {
                    registry: &registry,
                    translator: &translator,
                    keymap: &keymap,
                    palette,
                    enabled: &enabled,
                    icons: &mut icons,
                },
            );
        });
        assert_eq!(result, Some(ActionParameters::new(ActionId::command_bar("View"))));

        // Shift зажат: кнопка Copy показывает LocalCopy.
        let mut result = None;
        let shift = Modifiers { shift: true, ..Modifiers::NONE };
        click_frames(&ctx, button_pos(2), PointerButton::Primary, shift, |ui| {
            result = bar.show(
                ui,
                rect,
                CommandBarFrame {
                    registry: &registry,
                    translator: &translator,
                    keymap: &keymap,
                    palette,
                    enabled: &enabled,
                    icons: &mut icons,
                },
            );
        });
        assert_eq!(result, Some(ActionParameters::new(ActionId::command_bar("LocalCopy"))));

        let mut none = None;
        frame_input(&ctx, vec![], Modifiers::NONE, |ui| {
            none = bar.show(
                ui,
                Rect::ZERO,
                CommandBarFrame {
                    registry: &registry,
                    translator: &translator,
                    keymap: &keymap,
                    palette,
                    enabled: &enabled,
                    icons: &mut icons,
                },
            );
        });
        assert!(none.is_none());
        bar.set_attributes(Vec::new(), Vec::new(), CommandBarModifier::Shift);
        frame_input(&ctx, vec![], Modifiers::NONE, |ui| {
            none = bar.show(
                ui,
                rect,
                CommandBarFrame {
                    registry: &registry,
                    translator: &translator,
                    keymap: &keymap,
                    palette,
                    enabled: &enabled,
                    icons: &mut icons,
                },
            );
        });
        assert!(none.is_none());

        // Правый клик по панели открывает контекстное меню; пункт выбирается
        // кликом в точке меню.
        bar.set_attributes(
            vec![ActionId::command_bar("View")],
            vec![None],
            CommandBarModifier::Shift,
        );
        let mut context_chosen = None;
        click_frames(
            &ctx,
            Pos2::new(200.0, 10.0),
            PointerButton::Secondary,
            Modifiers::NONE,
            |ui| {
                if let Some(parameters) = bar.show(
                    ui,
                    rect,
                    CommandBarFrame {
                        registry: &registry,
                        translator: &translator,
                        keymap: &keymap,
                        palette,
                        enabled: &enabled,
                        icons: &mut icons,
                    },
                ) {
                    context_chosen = Some(parameters.action_id().id().to_owned());
                }
            },
        );
        click_frames(&ctx, Pos2::new(220.0, 20.0), PointerButton::Primary, Modifiers::NONE, |ui| {
            if let Some(parameters) = bar.show(
                ui,
                rect,
                CommandBarFrame {
                    registry: &registry,
                    translator: &translator,
                    keymap: &keymap,
                    palette,
                    enabled: &enabled,
                    icons: &mut icons,
                },
            ) {
                context_chosen = Some(parameters.action_id().id().to_owned());
            }
        });
        assert_eq!(context_chosen.as_deref(), Some("ToggleCommandBar"));

        // Повторное открытие и выбор второго пункта (CustomizeCommandBar).
        click_frames(
            &ctx,
            Pos2::new(200.0, 10.0),
            PointerButton::Secondary,
            Modifiers::NONE,
            |ui| {
                let _ = bar.show(
                    ui,
                    rect,
                    CommandBarFrame {
                        registry: &registry,
                        translator: &translator,
                        keymap: &keymap,
                        palette,
                        enabled: &enabled,
                        icons: &mut icons,
                    },
                );
            },
        );
        click_frames(&ctx, Pos2::new(220.0, 38.0), PointerButton::Primary, Modifiers::NONE, |ui| {
            if let Some(parameters) = bar.show(
                ui,
                rect,
                CommandBarFrame {
                    registry: &registry,
                    translator: &translator,
                    keymap: &keymap,
                    palette,
                    enabled: &enabled,
                    icons: &mut icons,
                },
            ) {
                context_chosen = Some(parameters.action_id().id().to_owned());
            }
        });
        assert_eq!(context_chosen.as_deref(), Some("CustomizeCommandBar"));
    }
}
