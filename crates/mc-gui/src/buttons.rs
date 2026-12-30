//! Кнопки UI: порт `ui/button/*` (Java-оригинал, коммит `cb3d4df`).
//!
//! В immediate-mode `egui` нет Swing-компонентов `JButton`/`JPopupMenu`,
//! поэтому перенесены их поведение и состояние:
//!
//! - [`show_button`] — не фокусируемая плоская кнопка с иконкой/подписью и
//!   подсказкой (`NonFocusableButton` + `ToolBar`/`CommandBarButton`);
//! - [`ArrowButton`] — кнопка со стрелкой (иконки `images/common`);
//! - [`CollapseExpandButton`] — раскрытие/сворачивание связанной панели
//!   (`ActionListener` + `KeyListener`);
//! - [`HelpButton`] — контекстная кнопка справки (`GoToDocumentation`);
//! - [`PopupButtonState`] — состояние кнопки с всплывающим меню
//!   (`PopupButton`: правый клик или удержание 300 мс, клик выполняет
//!   основное действие; после закрытия меню короткий период клики игнорируются).
//!
//! Отличия от Java: разметка и всплывающие окна рисуются вызывающим кодом
//! (`egui::Popup`/`Area`), здесь только модель и отрисовка кнопки.

use std::time::{Duration, Instant};

use egui::{Color32, FontId, Id, Key, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, vec2};

use crate::actions::ActionId;
use crate::icons::{IconCache, is_monochrome_icon};
use crate::theme::Palette;

/// Задержка удержания кнопки для показа всплывающего меню
/// (`PopupButton.POPUP_DELAY`).
pub const POPUP_DELAY: Duration = Duration::from_millis(300);

/// Направление стрелки `ArrowButton`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArrowDirection {
    /// Вверх (`UP_DIRECTION`).
    Up,
    /// Вниз (`DOWN_DIRECTION`).
    Down,
    /// Влево (`LEFT_DIRECTION`).
    Left,
    /// Вправо (`RIGHT_DIRECTION`).
    Right,
}

impl ArrowDirection {
    /// Все направления в порядке констант Java.
    pub const ALL: [Self; 4] = [Self::Up, Self::Down, Self::Left, Self::Right];

    /// Имя иконки из набора `images/common` (`ArrowButton.ICONS`).
    #[must_use]
    pub const fn asset(self) -> &'static str {
        match self {
            Self::Up => "arrow_up.png",
            Self::Down => "arrow_down.png",
            Self::Left | Self::Right => "arrow_right.png",
        }
    }

    /// Отразить иконку по горизонтали (для левой стрелки нет отдельного
    /// ресурса в оригинале — используется правая).
    const fn flipped(self) -> bool {
        matches!(self, Self::Left)
    }
}

/// Кнопка со стрелкой (`ArrowButton`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ArrowButton {
    direction: ArrowDirection,
}

impl ArrowButton {
    /// Создать кнопку с указанным направлением стрелки.
    #[must_use]
    pub const fn new(direction: ArrowDirection) -> Self {
        Self { direction }
    }

    /// Текущее направление стрелки.
    #[must_use]
    pub const fn direction(self) -> ArrowDirection {
        self.direction
    }

    /// Изменить направление стрелки (`setArrowDirection`).
    pub const fn set_direction(&mut self, direction: ArrowDirection) {
        self.direction = direction;
    }

    /// Нарисовать кнопку; вернуть `true` при клике.
    pub fn show(
        &self,
        ui: &mut Ui,
        rect: Rect,
        id: Id,
        palette: Palette,
        icons: &mut IconCache,
        enabled: bool,
    ) -> bool {
        let response = ui.interact(rect, id, Sense::click());
        let hovered = enabled && response.hovered();
        if hovered {
            ui.painter().rect_filled(rect, 3.0, palette.tab_active_bg);
        }
        let color = if enabled { palette.text } else { palette.text_weak };
        paint_icon(ui, rect, self.direction.asset(), icons, color, self.direction.flipped());
        enabled && response.clicked()
    }
}

/// Содержимое кнопки для [`show_button`].
#[derive(Debug, Clone, Copy)]
pub struct ButtonSpec<'a> {
    /// Имя иконки из встроенных наборов (`None` — только подпись).
    pub icon: Option<&'static str>,
    /// Подпись (`None` — только иконка).
    pub label: Option<&'a str>,
    /// Всплывающая подсказка.
    pub tooltip: Option<&'a str>,
    /// Доступна ли кнопка.
    pub enabled: bool,
    /// Выделена ли кнопка (открытое всплывающее меню).
    pub selected: bool,
}

/// Не фокусируемая кнопка панели инструментов/команды
/// (`NonFocusableButton`): плоский фон, подсветка при наведении, иконка и/или
/// подпись. Возвращает `true`, если по кнопке кликнули.
pub fn show_button(
    ui: &Ui,
    rect: Rect,
    id: Id,
    palette: Palette,
    icons: &mut IconCache,
    spec: ButtonSpec<'_>,
) -> bool {
    show_button_response(ui, rect, id, palette, icons, spec).0
}

/// То же, что [`show_button`], но возвращает также [`egui::Response`] —
/// для привязки кнопки к `egui::Popup` и контекстному меню.
pub(crate) fn show_button_response(
    ui: &Ui,
    rect: Rect,
    id: Id,
    palette: Palette,
    icons: &mut IconCache,
    spec: ButtonSpec<'_>,
) -> (bool, egui::Response) {
    let response = ui.interact(rect, id, Sense::click());
    let hovered = spec.enabled && response.hovered();
    if spec.selected || hovered {
        let fill = if spec.selected { palette.tab_active_bg } else { palette.panel_alt_bg };
        ui.painter().rect_filled(rect, 3.0, fill);
    }
    if spec.enabled && hovered {
        ui.painter().rect_stroke(rect, 3.0, Stroke::new(1.0, palette.border), StrokeKind::Inside);
    }
    let color = if spec.enabled { palette.text } else { palette.text_weak };
    // Цветные иконки действий (`images/action`) рисуются как есть; белые
    // монохромные иконки (`images/common`) тонируются цветом текста темы.
    let icon_tint = match spec.icon {
        Some(icon) if !is_monochrome_icon(icon) => {
            if spec.enabled {
                Color32::WHITE
            } else {
                Color32::from_white_alpha(96)
            }
        }
        _ => color,
    };
    let font = FontId::proportional(12.0);
    let icon_side = rect.height().clamp(8.0, 16.0);
    let label_galley =
        spec.label.map(|label| ui.painter().layout_no_wrap(label.to_owned(), font.clone(), color));
    let label_width = label_galley.as_ref().map_or(0.0, |galley| galley.size().x);
    let gap = if spec.icon.is_some() && label_galley.is_some() { 4.0 } else { 0.0 };
    let icon_width = if spec.icon.is_some() { icon_side } else { 0.0 };
    let total = icon_width + gap + label_width;
    let start_x = rect.center().x - total / 2.0;
    let mut x = start_x;
    if let Some(icon) = spec.icon {
        let icon_rect = Rect::from_min_size(
            Pos2::new(x, rect.center().y - icon_side / 2.0),
            vec2(icon_side, icon_side),
        );
        paint_icon(ui, icon_rect, icon, icons, icon_tint, false);
        x += icon_side + gap;
    }
    if let Some(galley) = label_galley {
        let pos = egui::Pos2::new(x, rect.center().y - galley.size().y / 2.0);
        ui.painter().with_clip_rect(rect).galley(pos, galley, color);
    }
    let response =
        if let Some(tooltip) = spec.tooltip { response.on_hover_text(tooltip) } else { response };
    (spec.enabled && response.clicked(), response)
}

/// Нарисовать иконку по центру `rect` (с опциональным отражением по X).
fn paint_icon(
    ui: &Ui,
    rect: Rect,
    name: &'static str,
    icons: &mut IconCache,
    tint: Color32,
    flipped: bool,
) {
    let extent = rect.width().min(rect.height()).max(0.0);
    if extent <= 0.0 {
        return;
    }
    let icon_rect = Rect::from_center_size(rect.center(), vec2(extent, extent));
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let pixels = (extent * ui.ctx().pixels_per_point()).round().max(1.0) as u32;
    let uv = if flipped {
        Rect::from_min_max(egui::Pos2::new(1.0, 0.0), egui::Pos2::new(0.0, 1.0))
    } else {
        Rect::from_min_max(egui::Pos2::new(0.0, 0.0), egui::Pos2::new(1.0, 1.0))
    };
    if let Some(texture) = icons.texture(ui.ctx(), name, pixels) {
        ui.painter().image(texture.id(), icon_rect, uv, tint);
    }
}

/// Кнопка раскрытия/сворачивания панели (`CollapseExpandButton`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CollapseExpandButton {
    label: String,
    expanded: bool,
}

impl CollapseExpandButton {
    /// Создать кнопку с подписью и начальным состоянием.
    #[must_use]
    pub fn new(label: impl Into<String>, expanded: bool) -> Self {
        Self { label: label.into(), expanded }
    }

    /// Подпись кнопки.
    #[must_use]
    pub fn label(&self) -> &str {
        &self.label
    }

    /// Развёрнута ли связанная панель.
    #[must_use]
    pub const fn expanded(&self) -> bool {
        self.expanded
    }

    /// Задать состояние (`setExpandedState`).
    pub const fn set_expanded(&mut self, expanded: bool) {
        self.expanded = expanded;
    }

    /// Переключить состояние (клик по кнопке).
    pub const fn toggle(&mut self) {
        self.expanded = !self.expanded;
    }

    /// Стрелка по текущему состоянию: вниз у развёрнутой, вправо у свёрнутой.
    #[must_use]
    pub const fn direction(&self) -> ArrowDirection {
        if self.expanded { ArrowDirection::Down } else { ArrowDirection::Right }
    }

    /// Обработать клавишу (`CollapseExpandButton.keyPressed`): вправо
    /// разворачивает свёрнутую панель, влево сворачивает развёрнутую.
    /// Возвращает `true`, если состояние изменилось.
    pub const fn handle_key(&mut self, key: Key) -> bool {
        match key {
            Key::ArrowRight if !self.expanded => {
                self.expanded = true;
                true
            }
            Key::ArrowLeft if self.expanded => {
                self.expanded = false;
                true
            }
            _ => false,
        }
    }

    /// Нарисовать кнопку (стрелка + подпись); вернуть `true` при клике.
    pub fn show(
        &mut self,
        ui: &mut Ui,
        rect: Rect,
        id: Id,
        palette: Palette,
        icons: &mut IconCache,
    ) -> bool {
        let clicked = show_button(
            ui,
            rect,
            id,
            palette,
            icons,
            ButtonSpec {
                icon: Some(self.direction().asset()),
                label: Some(&self.label),
                tooltip: None,
                enabled: true,
                selected: false,
            },
        );
        if clicked {
            self.toggle();
        }
        clicked
    }
}

/// Контекстная кнопка справки (`HelpButton`): открывает
/// `GoToDocumentation` с необязательной темой.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HelpButton {
    topic: Option<String>,
}

impl HelpButton {
    /// Создать кнопку справки с темой (`None` — базовая документация).
    #[must_use]
    pub const fn new(topic: Option<String>) -> Self {
        Self { topic }
    }

    /// Текущая тема справки.
    #[must_use]
    pub fn topic(&self) -> Option<&str> {
        self.topic.as_deref()
    }

    /// Задать тему справки (`setHelpTopic`).
    pub fn set_topic(&mut self, topic: Option<String>) {
        self.topic = topic;
    }

    /// Действие кнопки — `GoToDocumentation`.
    #[must_use]
    pub fn action_id(&self) -> ActionId {
        ActionId::generic("GoToDocumentation")
    }

    /// Нарисовать кнопку; вернуть `true` при клике.
    pub fn show(
        &self,
        ui: &mut Ui,
        rect: Rect,
        id: Id,
        palette: Palette,
        icons: &mut IconCache,
        tooltip: &str,
    ) -> bool {
        show_button(
            ui,
            rect,
            id,
            palette,
            icons,
            ButtonSpec {
                icon: Some("help.png"),
                label: None,
                tooltip: Some(tooltip),
                enabled: true,
                selected: false,
            },
        )
    }
}

/// Расположение всплывающего меню относительно кнопки (`PopupButton`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PopupLocation {
    /// Под кнопкой.
    #[default]
    Bottom,
    /// Над кнопкой.
    Top,
    /// Слева.
    Left,
    /// Справа.
    Right,
    /// Под кнопкой, выровнено по правому краю.
    BottomLeftOriented,
}

/// Результат клика по кнопке с всплывающим меню.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PopupClick {
    /// Клик проигнорирован (кнопка выключена или меню только что закрылось).
    Ignored,
    /// Выполнить основное действие кнопки.
    Action,
    /// Показать всплывающее меню.
    OpenPopup,
}

/// Состояние `PopupButton`: правый клик или удержание 300 мс открывает
/// меню, обычный клик выполняет основное действие (если оно есть) или
/// открывает меню.
#[derive(Debug, Clone, Default)]
pub struct PopupButtonState {
    popup_visible: bool,
    pressed_at: Option<Instant>,
    closed_at: Option<Instant>,
    location: PopupLocation,
}

impl PopupButtonState {
    /// Создать состояние с расположением меню по умолчанию.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Показано ли меню.
    #[must_use]
    pub const fn is_popup_visible(&self) -> bool {
        self.popup_visible
    }

    /// Расположение меню.
    #[must_use]
    pub const fn popup_location(&self) -> PopupLocation {
        self.location
    }

    /// Задать расположение меню (`setPopupMenuLocation`).
    pub const fn set_popup_location(&mut self, location: PopupLocation) {
        self.location = location;
    }

    /// Изменяемая ссылка на флаг открытого меню для `egui::Popup::open_bool`.
    pub const fn open_flag_mut(&mut self) -> &mut bool {
        &mut self.popup_visible
    }

    /// Игнорировать ли событие мыши (`shouldIgnoreMouseEvent`): меню открыто
    /// или закрылось меньше 300 мс назад.
    #[must_use]
    pub fn should_ignore_mouse(&self, now: Instant) -> bool {
        self.popup_visible
            || self
                .closed_at
                .is_some_and(|closed| now.saturating_duration_since(closed) < POPUP_DELAY)
    }

    /// Нажатие кнопки мыши (`mousePressed`): правый клик сразу открывает
    /// меню, левый запускает ожидание [`POPUP_DELAY`].
    pub fn press(&mut self, now: Instant, right_button: bool, enabled: bool) {
        if !enabled || self.should_ignore_mouse(now) {
            return;
        }
        if right_button {
            self.popup_visible = true;
        } else if self.pressed_at.is_none() {
            self.pressed_at = Some(now);
        }
    }

    /// Отпускание кнопки/уход курсора (`mouseReleased`/`mouseExited`).
    pub const fn release(&mut self) {
        self.pressed_at = None;
    }

    /// Клик по кнопке (`mouseClicked`): если меню не открыто и кнопка
    /// доступна, выполняет действие или открывает меню.
    pub fn click(&mut self, now: Instant, enabled: bool, has_action: bool) -> PopupClick {
        if !enabled || self.should_ignore_mouse(now) {
            return PopupClick::Ignored;
        }
        self.pressed_at = None;
        if has_action {
            PopupClick::Action
        } else {
            self.popup_visible = true;
            PopupClick::OpenPopup
        }
    }

    /// Проверить удержание (`PopupMenuHandler.run`): открыть меню, если
    /// кнопка всё ещё нажата и прошло не меньше [`POPUP_DELAY`].
    pub fn tick(&mut self, now: Instant) -> bool {
        if !self.popup_visible
            && self
                .pressed_at
                .is_some_and(|pressed| now.saturating_duration_since(pressed) >= POPUP_DELAY)
        {
            self.pressed_at = None;
            self.popup_visible = true;
            true
        } else {
            false
        }
    }

    /// Закрыть меню (`popupMenuClosed`): запомнить время закрытия, чтобы
    /// клик по кнопке в течение [`POPUP_DELAY`] не открывал его снова.
    pub const fn close(&mut self, now: Instant) {
        self.popup_visible = false;
        self.closed_at = Some(now);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Context, Event, Modifiers, PointerButton, Pos2, RawInput, Rect, vec2};

    use crate::theme::ThemeKind;

    fn palette() -> Palette {
        ThemeKind::MaterialLight.palette()
    }

    fn frame(ctx: &Context, events: Vec<Event>, mut ui_fn: impl FnMut(&mut Ui)) {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(300.0, 100.0))),
            events,
            ..RawInput::default()
        };
        ctx.run_ui(input, |ui| ui_fn(ui)).drop_without_applying_deltas();
    }

    fn click_at(ctx: &Context, pos: Pos2, mut ui_fn: impl FnMut(&mut Ui)) {
        frame(ctx, vec![Event::PointerMoved(pos)], &mut ui_fn);
        frame(
            ctx,
            vec![Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed: true,
                modifiers: Modifiers::NONE,
            }],
            &mut ui_fn,
        );
        frame(
            ctx,
            vec![Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed: false,
                modifiers: Modifiers::NONE,
            }],
            &mut ui_fn,
        );
    }

    #[test]
    fn arrow_direction__assets_and_flip__match_java_constants() {
        assert_eq!(ArrowDirection::Up.asset(), "arrow_up.png");
        assert_eq!(ArrowDirection::Down.asset(), "arrow_down.png");
        assert_eq!(ArrowDirection::Right.asset(), "arrow_right.png");
        assert_eq!(ArrowDirection::Left.asset(), "arrow_right.png");
        assert!(!ArrowDirection::Up.flipped());
        assert!(ArrowDirection::Left.flipped());
        assert_eq!(ArrowDirection::ALL.len(), 4);
    }

    #[test]
    fn arrow_button__click_and_disabled__returns_flag() {
        let ctx = Context::default();
        let mut icons = IconCache::new();
        let palette = palette();
        let mut button = ArrowButton::new(ArrowDirection::Up);
        assert_eq!(button.direction(), ArrowDirection::Up);
        button.set_direction(ArrowDirection::Down);
        assert_eq!(button.direction(), ArrowDirection::Down);

        let mut clicked = false;
        click_at(&ctx, Pos2::new(12.0, 12.0), |ui| {
            clicked = button.show(
                ui,
                Rect::from_min_size(Pos2::ZERO, vec2(24.0, 24.0)),
                Id::unique("arrow"),
                palette,
                &mut icons,
                true,
            );
        });
        assert!(clicked);

        let mut disabled_clicked = true;
        click_at(&ctx, Pos2::new(12.0, 12.0), |ui| {
            disabled_clicked = button.show(
                ui,
                Rect::from_min_size(Pos2::ZERO, vec2(24.0, 24.0)),
                Id::unique("arrow-disabled"),
                palette,
                &mut icons,
                false,
            );
        });
        assert!(!disabled_clicked);
        // Отрисовка всех направлений и нулевой области (ветка раннего выхода).
        frame(&ctx, vec![], |ui| {
            for dir in ArrowDirection::ALL {
                button.set_direction(dir);
                let _ = button.show(
                    ui,
                    Rect::from_min_size(Pos2::ZERO, vec2(24.0, 24.0)),
                    Id::unique(("arrow-all", dir as usize)),
                    palette,
                    &mut icons,
                    true,
                );
            }
        });
    }

    #[test]
    fn show_button__icon_label_tooltip_and_states__render_and_click() {
        let ctx = Context::default();
        let mut icons = IconCache::new();
        let palette = palette();
        let rect = Rect::from_min_size(Pos2::ZERO, vec2(80.0, 24.0));

        let mut clicked = false;
        click_at(&ctx, Pos2::new(40.0, 12.0), |ui| {
            clicked = show_button(
                ui,
                rect,
                Id::unique("b1"),
                palette,
                &mut icons,
                ButtonSpec {
                    icon: Some("NewTab.png"),
                    label: Some("New tab"),
                    tooltip: Some("New tab (Ctrl+T)"),
                    enabled: true,
                    selected: false,
                },
            );
        });
        assert!(clicked);

        frame(&ctx, vec![Event::PointerMoved(Pos2::new(40.0, 12.0))], |ui| {
            let _ = show_button(
                ui,
                rect,
                Id::unique("b2"),
                palette,
                &mut icons,
                ButtonSpec {
                    icon: Some("missing.png"),
                    label: Some("X"),
                    tooltip: None,
                    enabled: true,
                    selected: true,
                },
            );
        });
        frame(&ctx, vec![], |ui| {
            let _ = show_button(
                ui,
                rect,
                Id::unique("b3"),
                palette,
                &mut icons,
                ButtonSpec {
                    icon: None,
                    label: Some("Disabled"),
                    tooltip: Some("tip"),
                    enabled: false,
                    selected: false,
                },
            );
        });
        // Нулевая высота: paint_icon не рисует (ветка extent <= 0).
        frame(&ctx, vec![], |ui| {
            let _ = show_button(
                ui,
                Rect::from_min_size(Pos2::ZERO, vec2(0.0, 0.0)),
                Id::unique("b4"),
                palette,
                &mut icons,
                ButtonSpec {
                    icon: Some("NewTab.png"),
                    label: None,
                    tooltip: None,
                    enabled: true,
                    selected: false,
                },
            );
        });
    }

    #[test]
    fn collapse_expand_button__state_keys_and_click__toggle() {
        let mut button = CollapseExpandButton::new("Details", false);
        assert_eq!(button.label(), "Details");
        assert!(!button.expanded());
        assert_eq!(button.direction(), ArrowDirection::Right);
        assert!(button.handle_key(Key::ArrowRight));
        assert!(button.expanded());
        assert_eq!(button.direction(), ArrowDirection::Down);
        assert!(!button.handle_key(Key::ArrowRight));
        assert!(button.handle_key(Key::ArrowLeft));
        assert!(!button.expanded());
        assert!(!button.handle_key(Key::ArrowLeft));
        assert!(!button.handle_key(Key::Enter));
        button.set_expanded(true);
        assert!(button.expanded());
        button.toggle();
        assert!(!button.expanded());

        let ctx = Context::default();
        let mut icons = IconCache::new();
        let palette = palette();
        let mut clicked = false;
        click_at(&ctx, Pos2::new(40.0, 10.0), |ui| {
            clicked = button.show(
                ui,
                Rect::from_min_size(Pos2::ZERO, vec2(90.0, 20.0)),
                Id::unique("collapse"),
                palette,
                &mut icons,
            );
        });
        assert!(clicked);
        assert!(button.expanded());
    }

    #[test]
    fn help_button__topic_and_action__set_and_click() {
        let mut button = HelpButton::new(None);
        assert_eq!(button.topic(), None);
        assert_eq!(button.action_id(), ActionId::generic("GoToDocumentation"));
        button.set_topic(Some("file_operations".to_owned()));
        assert_eq!(button.topic(), Some("file_operations"));

        let ctx = Context::default();
        let mut icons = IconCache::new();
        let palette = palette();
        let mut clicked = false;
        click_at(&ctx, Pos2::new(10.0, 10.0), |ui| {
            clicked = button.show(
                ui,
                Rect::from_min_size(Pos2::ZERO, vec2(20.0, 20.0)),
                Id::unique("help"),
                palette,
                &mut icons,
                "Help",
            );
        });
        assert!(clicked);
    }

    #[test]
    fn popup_button_state__press_click_hold_close__matches_java() {
        let t0 = Instant::now();
        let mut state = PopupButtonState::new();
        assert!(!state.is_popup_visible());
        assert_eq!(state.popup_location(), PopupLocation::Bottom);
        state.set_popup_location(PopupLocation::Top);
        assert_eq!(state.popup_location(), PopupLocation::Top);
        assert!(!state.should_ignore_mouse(t0));

        // Выключенная кнопка игнорирует нажатие и клик.
        state.press(t0, true, false);
        assert!(!state.is_popup_visible());
        assert_eq!(state.click(t0, false, true), PopupClick::Ignored);

        // Левый клик без действия открывает меню.
        state.press(t0, false, true);
        state.release();
        state.press(t0, false, true);
        assert_eq!(state.click(t0, true, false), PopupClick::OpenPopup);
        assert!(state.is_popup_visible());
        // Пока меню открыто — события игнорируются.
        state.press(t0, false, true);
        assert_eq!(state.click(t0, true, true), PopupClick::Ignored);
        // Закрытие и пауза 300 мс.
        state.close(t0);
        assert!(!state.is_popup_visible());
        assert!(state.should_ignore_mouse(t0 + Duration::from_millis(299)));
        assert_eq!(state.click(t0, true, true), PopupClick::Ignored);
        let later = t0 + POPUP_DELAY;
        assert!(!state.should_ignore_mouse(later));
        assert_eq!(state.click(later, true, true), PopupClick::Action);

        // Правый клик открывает меню сразу.
        let mut right = PopupButtonState::new();
        right.press(later, true, true);
        assert!(right.is_popup_visible());
        right.close(later);

        // Удержание 300 мс открывает меню; повторный tick — без изменений.
        let mut hold = PopupButtonState::new();
        hold.press(t0, false, true);
        assert!(!hold.tick(t0 + Duration::from_millis(299)));
        assert!(hold.tick(t0 + POPUP_DELAY));
        assert!(!hold.tick(t0 + POPUP_DELAY));
        assert!(hold.is_popup_visible());
        let _ = state.open_flag_mut();
    }
}
