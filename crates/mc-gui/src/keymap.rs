//! Горячие клавиши действий: `ActionKeymap`, `AcceleratorMap`,
//! `ActionShortcuts`, `KeyStrokeUtils`, `ActionKeymapIO`/`ActionKeymapReader`/
//! `ActionKeymapWriter` (Java-оригинал, коммит `cb3d4df`).
//!
//! [`ActionKeymap`] хранит привязки действий к [`KeyStroke`]: умолчания по
//! платформе (`ActionShortcuts`: на macOS `Ctrl` заменяется на `Meta`, а
//! исходные комбинации становятся альтернативными), пользовательские
//! переназначения и разрешение конфликтов (клавиша отбирается у другого
//! действия того же типа — терминальные действия не конфликтуют с обычными).
//! [`ActionKeymap::parse_xml`] и [`ActionKeymap::to_xml`] читают и пишут файл
//! `action_keymap.xml` в синтаксисе Java (`keystroke="ctrl C"`).
//!
//! Отличия от Java:
//!
//! - нет статических карт и `InputMap` Swing: [`ActionKeymap`] — обычное
//!   значение с явным жизненным циклом, переназначение меняет только его;
//! - `javax.swing.KeyStroke` заменён собственной структурой [`KeyStroke`]
//!   ([`KeyCode`] + [`Modifiers`]); клавиши, которых нет в `egui` (numpad
//!   `*`/`+`/`-`, `ContextMenu`), разбираются и хранятся, но не приходят из
//!   событий ввода;
//! - чтение `action_keymap.xml` — минимальный сканер атрибутов `<action/>`
//!   без внешних зависимостей (R2); ошибки разбора пропускаются молча, как
//!   в `ActionKeymapReader`;
//! - файл ещё не привязан к каталогу настроек (загрузка/сохранение — этап
//!   11.16): парсинг и сериализация доступны как чистые функции.

use std::collections::BTreeMap;
use std::fmt;
use std::fmt::Write as _;

use egui::{Key, Modifiers as EguiModifiers};

use crate::actions::{ActionId, ActionKind, ActionRegistry};

/// Модификаторы нажатия (`InputEvent.*_DOWN_MASK`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
#[allow(clippy::struct_excessive_bools)]
pub struct Modifiers {
    /// `Ctrl` (`CTRL_DOWN_MASK`).
    pub ctrl: bool,
    /// `Alt` (`ALT_DOWN_MASK`).
    pub alt: bool,
    /// `Shift` (`SHIFT_DOWN_MASK`).
    pub shift: bool,
    /// `Meta` (`META_DOWN_MASK`): на macOS — `Cmd`.
    pub meta: bool,
}

impl Modifiers {
    /// Модификаторы без нажатых клавиш.
    pub const NONE: Self = Self { ctrl: false, alt: false, shift: false, meta: false };

    /// Модификаторы из `egui` (`mac_cmd` — это `Meta`).
    #[must_use]
    pub const fn from_egui(modifiers: &EguiModifiers) -> Self {
        Self {
            ctrl: modifiers.ctrl,
            alt: modifiers.alt,
            shift: modifiers.shift,
            meta: modifiers.mac_cmd,
        }
    }

    /// Нажаты ли какие-либо модификаторы.
    #[must_use]
    pub const fn any(self) -> bool {
        self.ctrl || self.alt || self.shift || self.meta
    }
}

/// Код клавиши (`KeyEvent.VK_*`) в объёме, нужном `ActionShortcuts`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[allow(clippy::upper_case_acronyms)]
pub enum KeyCode {
    /// `A`.
    A,
    /// `B`.
    B,
    /// `C`.
    C,
    /// `D`.
    D,
    /// `E`.
    E,
    /// `F`.
    F,
    /// `G`.
    G,
    /// `H`.
    H,
    /// `I`.
    I,
    /// `J`.
    J,
    /// `K`.
    K,
    /// `L`.
    L,
    /// `M`.
    M,
    /// `N`.
    N,
    /// `O`.
    O,
    /// `P`.
    P,
    /// `Q`.
    Q,
    /// `R`.
    R,
    /// `S`.
    S,
    /// `T`.
    T,
    /// `U`.
    U,
    /// `V`.
    V,
    /// `W`.
    W,
    /// `X`.
    X,
    /// `Y`.
    Y,
    /// `Z`.
    Z,
    /// Цифра `0` основного ряда или numpad.
    Num0,
    /// Цифра `1`.
    Num1,
    /// Цифра `2`.
    Num2,
    /// Цифра `3`.
    Num3,
    /// Цифра `4`.
    Num4,
    /// Цифра `5`.
    Num5,
    /// Цифра `6`.
    Num6,
    /// Цифра `7`.
    Num7,
    /// Цифра `8`.
    Num8,
    /// Цифра `9`.
    Num9,
    /// `F1`.
    F1,
    /// `F2`.
    F2,
    /// `F3`.
    F3,
    /// `F4`.
    F4,
    /// `F5`.
    F5,
    /// `F6`.
    F6,
    /// `F7`.
    F7,
    /// `F8`.
    F8,
    /// `F9`.
    F9,
    /// `F10`.
    F10,
    /// `F11`.
    F11,
    /// `F12`.
    F12,
    /// Стрелка вверх.
    Up,
    /// Стрелка вниз.
    Down,
    /// Стрелка влево.
    Left,
    /// Стрелка вправо.
    Right,
    /// `Home`.
    Home,
    /// `End`.
    End,
    /// `Page Up`.
    PageUp,
    /// `Page Down`.
    PageDown,
    /// `Enter`.
    Enter,
    /// `Backspace`.
    Backspace,
    /// `Tab`.
    Tab,
    /// `Escape`.
    Escape,
    /// Пробел.
    Space,
    /// `Delete`.
    Delete,
    /// `Insert`.
    Insert,
    /// Контекстное меню клавиатуры.
    ContextMenu,
    /// `*` numpad.
    Multiply,
    /// `+` numpad.
    Add,
    /// `-` numpad.
    Subtract,
    /// `-`.
    Minus,
    /// `=`.
    Equals,
    /// `[`.
    OpenBracket,
    /// `]`.
    CloseBracket,
    /// `\`.
    Backslash,
    /// `,`.
    Comma,
    /// `.`.
    Period,
    /// `/`.
    Slash,
    /// `;`.
    Semicolon,
    /// `'`.
    Quote,
}

impl KeyCode {
    /// Имя клавиши в синтаксисе `javax.swing.KeyStroke` (`"BACK_SPACE"`,
    /// `"A"`, `"F5"`).
    #[must_use]
    pub const fn java_name(self) -> &'static str {
        match self {
            Self::A => "A",
            Self::B => "B",
            Self::C => "C",
            Self::D => "D",
            Self::E => "E",
            Self::F => "F",
            Self::G => "G",
            Self::H => "H",
            Self::I => "I",
            Self::J => "J",
            Self::K => "K",
            Self::L => "L",
            Self::M => "M",
            Self::N => "N",
            Self::O => "O",
            Self::P => "P",
            Self::Q => "Q",
            Self::R => "R",
            Self::S => "S",
            Self::T => "T",
            Self::U => "U",
            Self::V => "V",
            Self::W => "W",
            Self::X => "X",
            Self::Y => "Y",
            Self::Z => "Z",
            Self::Num0 => "0",
            Self::Num1 => "1",
            Self::Num2 => "2",
            Self::Num3 => "3",
            Self::Num4 => "4",
            Self::Num5 => "5",
            Self::Num6 => "6",
            Self::Num7 => "7",
            Self::Num8 => "8",
            Self::Num9 => "9",
            Self::F1 => "F1",
            Self::F2 => "F2",
            Self::F3 => "F3",
            Self::F4 => "F4",
            Self::F5 => "F5",
            Self::F6 => "F6",
            Self::F7 => "F7",
            Self::F8 => "F8",
            Self::F9 => "F9",
            Self::F10 => "F10",
            Self::F11 => "F11",
            Self::F12 => "F12",
            Self::Up => "UP",
            Self::Down => "DOWN",
            Self::Left => "LEFT",
            Self::Right => "RIGHT",
            Self::Home => "HOME",
            Self::End => "END",
            Self::PageUp => "PAGE_UP",
            Self::PageDown => "PAGE_DOWN",
            Self::Enter => "ENTER",
            Self::Backspace => "BACK_SPACE",
            Self::Tab => "TAB",
            Self::Escape => "ESCAPE",
            Self::Space => "SPACE",
            Self::Delete => "DELETE",
            Self::Insert => "INSERT",
            Self::ContextMenu => "CONTEXT_MENU",
            Self::Multiply => "MULTIPLY",
            Self::Add => "ADD",
            Self::Subtract => "SUBTRACT",
            Self::Minus => "MINUS",
            Self::Equals => "EQUALS",
            Self::OpenBracket => "OPEN_BRACKET",
            Self::CloseBracket => "CLOSE_BRACKET",
            Self::Backslash => "BACK_SLASH",
            Self::Comma => "COMMA",
            Self::Period => "PERIOD",
            Self::Slash => "SLASH",
            Self::Semicolon => "SEMICOLON",
            Self::Quote => "QUOTE",
        }
    }

    /// Разобрать имя клавиши (`KeyEvent.VK_*` без префикса, регистр не важен).
    #[must_use]
    pub fn from_java_name(name: &str) -> Option<Self> {
        let upper = name.to_ascii_uppercase();
        if upper.len() == 1 {
            let ch = upper.as_bytes()[0];
            if ch.is_ascii_uppercase() {
                return Self::LETTERS
                    .into_iter()
                    .find(|code| code.java_name().as_bytes().first() == Some(&ch));
            }
            if ch.is_ascii_digit() {
                return Self::DIGITS
                    .into_iter()
                    .find(|code| code.java_name().as_bytes().first() == Some(&ch));
            }
        }
        Self::NAMED.into_iter().find(|code| code.java_name() == upper)
    }

    /// Имя клавиши для показа (`KeyEvent.getKeyText`).
    #[must_use]
    pub const fn display_name(self) -> &'static str {
        match self {
            Self::A => "A",
            Self::B => "B",
            Self::C => "C",
            Self::D => "D",
            Self::E => "E",
            Self::F => "F",
            Self::G => "G",
            Self::H => "H",
            Self::I => "I",
            Self::J => "J",
            Self::K => "K",
            Self::L => "L",
            Self::M => "M",
            Self::N => "N",
            Self::O => "O",
            Self::P => "P",
            Self::Q => "Q",
            Self::R => "R",
            Self::S => "S",
            Self::T => "T",
            Self::U => "U",
            Self::V => "V",
            Self::W => "W",
            Self::X => "X",
            Self::Y => "Y",
            Self::Z => "Z",
            Self::Num0 => "0",
            Self::Num1 => "1",
            Self::Num2 => "2",
            Self::Num3 => "3",
            Self::Num4 => "4",
            Self::Num5 => "5",
            Self::Num6 => "6",
            Self::Num7 => "7",
            Self::Num8 => "8",
            Self::Num9 => "9",
            Self::F1 => "F1",
            Self::F2 => "F2",
            Self::F3 => "F3",
            Self::F4 => "F4",
            Self::F5 => "F5",
            Self::F6 => "F6",
            Self::F7 => "F7",
            Self::F8 => "F8",
            Self::F9 => "F9",
            Self::F10 => "F10",
            Self::F11 => "F11",
            Self::F12 => "F12",
            Self::Up => "Up",
            Self::Down => "Down",
            Self::Left => "Left",
            Self::Right => "Right",
            Self::Home => "Home",
            Self::End => "End",
            Self::PageUp => "Page Up",
            Self::PageDown => "Page Down",
            Self::Enter => "Enter",
            Self::Backspace => "Backspace",
            Self::Tab => "Tab",
            Self::Escape => "Escape",
            Self::Space => "Space",
            Self::Delete => "Delete",
            Self::Insert => "Insert",
            Self::ContextMenu => "Context Menu",
            Self::Multiply => "NumPad *",
            Self::Add => "NumPad +",
            Self::Subtract => "NumPad -",
            Self::Minus => "Minus",
            Self::Equals => "Equals",
            Self::OpenBracket => "Open Bracket",
            Self::CloseBracket => "Close Bracket",
            Self::Backslash => "Back Slash",
            Self::Comma => "Comma",
            Self::Period => "Period",
            Self::Slash => "Slash",
            Self::Semicolon => "Semicolon",
            Self::Quote => "Quote",
        }
    }

    /// Буквенные клавиши в порядке алфавита.
    const LETTERS: [Self; 26] = [
        Self::A,
        Self::B,
        Self::C,
        Self::D,
        Self::E,
        Self::F,
        Self::G,
        Self::H,
        Self::I,
        Self::J,
        Self::K,
        Self::L,
        Self::M,
        Self::N,
        Self::O,
        Self::P,
        Self::Q,
        Self::R,
        Self::S,
        Self::T,
        Self::U,
        Self::V,
        Self::W,
        Self::X,
        Self::Y,
        Self::Z,
    ];

    /// Цифровые клавиши.
    const DIGITS: [Self; 10] = [
        Self::Num0,
        Self::Num1,
        Self::Num2,
        Self::Num3,
        Self::Num4,
        Self::Num5,
        Self::Num6,
        Self::Num7,
        Self::Num8,
        Self::Num9,
    ];

    /// Именованные клавиши (без букв и цифр).
    const NAMED: [Self; 41] = [
        Self::F1,
        Self::F2,
        Self::F3,
        Self::F4,
        Self::F5,
        Self::F6,
        Self::F7,
        Self::F8,
        Self::F9,
        Self::F10,
        Self::F11,
        Self::F12,
        Self::Up,
        Self::Down,
        Self::Left,
        Self::Right,
        Self::Home,
        Self::End,
        Self::PageUp,
        Self::PageDown,
        Self::Enter,
        Self::Backspace,
        Self::Tab,
        Self::Escape,
        Self::Space,
        Self::Delete,
        Self::Insert,
        Self::ContextMenu,
        Self::Multiply,
        Self::Add,
        Self::Subtract,
        Self::Minus,
        Self::Equals,
        Self::OpenBracket,
        Self::CloseBracket,
        Self::Backslash,
        Self::Comma,
        Self::Period,
        Self::Slash,
        Self::Semicolon,
        Self::Quote,
    ];

    /// Клавиша `egui` для этого кода; `None`, если клавиши нет в `egui`
    /// (numpad-операторы, `ContextMenu`).
    #[must_use]
    pub const fn from_egui(key: Key) -> Option<Self> {
        let code = match key {
            Key::A => Self::A,
            Key::B => Self::B,
            Key::C => Self::C,
            Key::D => Self::D,
            Key::E => Self::E,
            Key::F => Self::F,
            Key::G => Self::G,
            Key::H => Self::H,
            Key::I => Self::I,
            Key::J => Self::J,
            Key::K => Self::K,
            Key::L => Self::L,
            Key::M => Self::M,
            Key::N => Self::N,
            Key::O => Self::O,
            Key::P => Self::P,
            Key::Q => Self::Q,
            Key::R => Self::R,
            Key::S => Self::S,
            Key::T => Self::T,
            Key::U => Self::U,
            Key::V => Self::V,
            Key::W => Self::W,
            Key::X => Self::X,
            Key::Y => Self::Y,
            Key::Z => Self::Z,
            Key::Num0 => Self::Num0,
            Key::Num1 => Self::Num1,
            Key::Num2 => Self::Num2,
            Key::Num3 => Self::Num3,
            Key::Num4 => Self::Num4,
            Key::Num5 => Self::Num5,
            Key::Num6 => Self::Num6,
            Key::Num7 => Self::Num7,
            Key::Num8 => Self::Num8,
            Key::Num9 => Self::Num9,
            Key::F1 => Self::F1,
            Key::F2 => Self::F2,
            Key::F3 => Self::F3,
            Key::F4 => Self::F4,
            Key::F5 => Self::F5,
            Key::F6 => Self::F6,
            Key::F7 => Self::F7,
            Key::F8 => Self::F8,
            Key::F9 => Self::F9,
            Key::F10 => Self::F10,
            Key::F11 => Self::F11,
            Key::F12 => Self::F12,
            Key::ArrowUp => Self::Up,
            Key::ArrowDown => Self::Down,
            Key::ArrowLeft => Self::Left,
            Key::ArrowRight => Self::Right,
            Key::Home => Self::Home,
            Key::End => Self::End,
            Key::PageUp => Self::PageUp,
            Key::PageDown => Self::PageDown,
            Key::Enter => Self::Enter,
            Key::Backspace => Self::Backspace,
            Key::Tab => Self::Tab,
            Key::Escape => Self::Escape,
            Key::Space => Self::Space,
            Key::Delete => Self::Delete,
            Key::Insert => Self::Insert,
            Key::Minus => Self::Minus,
            Key::Equals => Self::Equals,
            Key::OpenBracket => Self::OpenBracket,
            Key::CloseBracket => Self::CloseBracket,
            Key::Backslash => Self::Backslash,
            Key::Comma => Self::Comma,
            Key::Period => Self::Period,
            Key::Slash => Self::Slash,
            Key::Semicolon => Self::Semicolon,
            Key::Quote => Self::Quote,
            _ => return None,
        };
        Some(code)
    }

    /// Клавиша `egui` (обратное к [`Self::from_egui`]); `None` для клавиш,
    /// которых нет в `egui`.
    #[must_use]
    pub const fn to_egui(self) -> Option<Key> {
        let key = match self {
            Self::A => Key::A,
            Self::B => Key::B,
            Self::C => Key::C,
            Self::D => Key::D,
            Self::E => Key::E,
            Self::F => Key::F,
            Self::G => Key::G,
            Self::H => Key::H,
            Self::I => Key::I,
            Self::J => Key::J,
            Self::K => Key::K,
            Self::L => Key::L,
            Self::M => Key::M,
            Self::N => Key::N,
            Self::O => Key::O,
            Self::P => Key::P,
            Self::Q => Key::Q,
            Self::R => Key::R,
            Self::S => Key::S,
            Self::T => Key::T,
            Self::U => Key::U,
            Self::V => Key::V,
            Self::W => Key::W,
            Self::X => Key::X,
            Self::Y => Key::Y,
            Self::Z => Key::Z,
            Self::Num0 => Key::Num0,
            Self::Num1 => Key::Num1,
            Self::Num2 => Key::Num2,
            Self::Num3 => Key::Num3,
            Self::Num4 => Key::Num4,
            Self::Num5 => Key::Num5,
            Self::Num6 => Key::Num6,
            Self::Num7 => Key::Num7,
            Self::Num8 => Key::Num8,
            Self::Num9 => Key::Num9,
            Self::F1 => Key::F1,
            Self::F2 => Key::F2,
            Self::F3 => Key::F3,
            Self::F4 => Key::F4,
            Self::F5 => Key::F5,
            Self::F6 => Key::F6,
            Self::F7 => Key::F7,
            Self::F8 => Key::F8,
            Self::F9 => Key::F9,
            Self::F10 => Key::F10,
            Self::F11 => Key::F11,
            Self::F12 => Key::F12,
            Self::Up => Key::ArrowUp,
            Self::Down => Key::ArrowDown,
            Self::Left => Key::ArrowLeft,
            Self::Right => Key::ArrowRight,
            Self::Home => Key::Home,
            Self::End => Key::End,
            Self::PageUp => Key::PageUp,
            Self::PageDown => Key::PageDown,
            Self::Enter => Key::Enter,
            Self::Backspace => Key::Backspace,
            Self::Tab => Key::Tab,
            Self::Escape => Key::Escape,
            Self::Space => Key::Space,
            Self::Delete => Key::Delete,
            Self::Insert => Key::Insert,
            Self::Minus => Key::Minus,
            Self::Equals => Key::Equals,
            Self::OpenBracket => Key::OpenBracket,
            Self::CloseBracket => Key::CloseBracket,
            Self::Backslash => Key::Backslash,
            Self::Comma => Key::Comma,
            Self::Period => Key::Period,
            Self::Slash => Key::Slash,
            Self::Semicolon => Key::Semicolon,
            Self::Quote => Key::Quote,
            Self::ContextMenu | Self::Multiply | Self::Add | Self::Subtract => return None,
        };
        Some(key)
    }
}

/// Комбинация клавиши с модификаторами (`javax.swing.KeyStroke`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct KeyStroke {
    /// Код клавиши.
    pub key: KeyCode,
    /// Модификаторы.
    pub modifiers: Modifiers,
}

impl KeyStroke {
    /// Создать комбинацию.
    #[must_use]
    pub const fn new(key: KeyCode, modifiers: Modifiers) -> Self {
        Self { key, modifiers }
    }

    /// Комбинация из события `egui` (без модификаторов-заглушек).
    #[must_use]
    pub const fn from_egui(key: Key, modifiers: &EguiModifiers) -> Option<Self> {
        let Some(code) = KeyCode::from_egui(key) else {
            return None;
        };
        Some(Self { key: code, modifiers: Modifiers::from_egui(modifiers) })
    }

    /// Представление для файла `action_keymap.xml`: синтаксис
    /// `javax.swing.KeyStroke` без префикса `pressed` (`KeyStrokeUtils`):
    /// `"ctrl C"`, `"shift alt H"`, `"shift ctrl BACK_SPACE"`.
    #[must_use]
    pub fn to_java_string(self) -> String {
        let mut parts: Vec<&str> = Vec::with_capacity(5);
        if self.modifiers.shift {
            parts.push("shift");
        }
        if self.modifiers.ctrl {
            parts.push("ctrl");
        }
        if self.modifiers.meta {
            parts.push("meta");
        }
        if self.modifiers.alt {
            parts.push("alt");
        }
        parts.push(self.key.java_name());
        parts.join(" ")
    }

    /// Разобрать строку `KeyStroke` (`"ctrl C"`, `"control shift BACK_SPACE"`).
    /// `None` для неразбираемых строк — как `KeyStroke.getKeyStroke(String)`.
    #[must_use]
    pub fn from_java_string(value: &str) -> Option<Self> {
        let mut modifiers = Modifiers::NONE;
        let mut key = None;
        for token in value.split_whitespace() {
            let lower = token.to_ascii_lowercase();
            match lower.as_str() {
                "shift" => modifiers.shift = true,
                "ctrl" | "control" => modifiers.ctrl = true,
                "alt" => modifiers.alt = true,
                "meta" => modifiers.meta = true,
                _ => {
                    if key.is_some() {
                        return None;
                    }
                    key = Some(KeyCode::from_java_name(token)?);
                }
            }
        }
        Some(Self { key: key?, modifiers })
    }

    /// Представление для показа (`KeyStrokeUtils.getKeyStrokeDisplayableRepresentation`):
    /// порядок модификаторов как на клавиатуре платформы (`Shift+Ctrl+Alt+Meta`
    /// на macOS, `Shift+Ctrl+Meta+Alt` на остальных).
    #[must_use]
    pub fn display(self) -> String {
        self.display_for_platform(cfg!(target_os = "macos"))
    }

    /// Представление для показа с заданным порядком модификаторов
    /// (`macos`: `Shift, Ctrl, Alt, Meta`; иначе `Shift, Ctrl, Meta, Alt`).
    #[must_use]
    pub fn display_for_platform(self, macos: bool) -> String {
        let mut parts: Vec<&str> = Vec::with_capacity(5);
        if self.modifiers.shift {
            parts.push("Shift");
        }
        if self.modifiers.ctrl {
            parts.push("Ctrl");
        }
        if macos {
            if self.modifiers.alt {
                parts.push("Alt");
            }
            if self.modifiers.meta {
                parts.push("Meta");
            }
        } else {
            if self.modifiers.meta {
                parts.push("Meta");
            }
            if self.modifiers.alt {
                parts.push("Alt");
            }
        }
        parts.push(self.key.display_name());
        parts.join("+")
    }
}

impl fmt::Display for KeyStroke {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.display())
    }
}

/// Тип акселератора (`AcceleratorMap.AcceleratorType`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AcceleratorType {
    /// Основной.
    Primary,
    /// Альтернативный.
    Alternative,
}

/// Являются ли действия одного типа (`ActionKeymap.isSameType`): только
/// терминальные действия не конфликтуют с остальными.
fn same_type(first: &ActionId, second: &ActionId) -> bool {
    (first.kind() == ActionKind::Terminal) == (second.kind() == ActionKind::Terminal)
}

/// Карта «комбинация → действия» (`AcceleratorMap`).
///
/// Для одной комбинации хранится не больше одного нетерминального действия
/// (и не больше одного терминального) — новый владелец вытесняет прежнего
/// того же типа.
#[derive(Debug, Clone, Default)]
struct AcceleratorMap {
    map: BTreeMap<KeyStroke, Vec<(ActionId, AcceleratorType)>>,
}

impl AcceleratorMap {
    /// Зарегистрировать комбинацию за действием как основной акселератор.
    fn put_accelerator(&mut self, key_stroke: Option<&KeyStroke>, action_id: &ActionId) {
        self.put(key_stroke, action_id, AcceleratorType::Primary);
    }

    /// Зарегистрировать комбинацию за действием как альтернативный акселератор.
    fn put_alternative_accelerator(
        &mut self,
        key_stroke: Option<&KeyStroke>,
        action_id: &ActionId,
    ) {
        self.put(key_stroke, action_id, AcceleratorType::Alternative);
    }

    /// Добавить комбинацию, вытеснив владельца того же типа.
    fn put(&mut self, key_stroke: Option<&KeyStroke>, action_id: &ActionId, kind: AcceleratorType) {
        let Some(key_stroke) = key_stroke else {
            return;
        };
        let actions = self.map.entry(*key_stroke).or_default();
        actions.retain(|(existing, _)| !same_type(existing, action_id));
        actions.push((action_id.clone(), kind));
    }

    /// Действие, владеющее комбинацией (нетерминальное).
    fn action_id(&self, key_stroke: KeyStroke) -> Option<ActionId> {
        self.entry(key_stroke).map(|(action_id, _)| action_id.clone())
    }

    /// Тип акселератора, зарегистрированного за комбинацией.
    fn accelerator_type(&self, key_stroke: KeyStroke) -> Option<AcceleratorType> {
        self.entry(key_stroke).map(|(_, kind)| kind)
    }

    /// Первая (нетерминальная) пара комбинации.
    fn entry(&self, key_stroke: KeyStroke) -> Option<(&ActionId, AcceleratorType)> {
        self.map.get(&key_stroke)?.iter().find_map(|(action_id, kind)| {
            (action_id.kind() != ActionKind::Terminal).then_some((action_id, *kind))
        })
    }

    /// Убрать комбинацию у всех действий того же типа, что `action_id`.
    fn remove(&mut self, key_stroke: Option<&KeyStroke>, action_id: &ActionId) {
        let Some(key_stroke) = key_stroke else {
            return;
        };
        let Some(actions) = self.map.get_mut(key_stroke) else {
            return;
        };
        actions.retain(|(existing, _)| !same_type(existing, action_id));
        if actions.is_empty() {
            self.map.remove(key_stroke);
        }
    }
}

/// Запись `action_keymap.xml` (`ActionKeymapReader`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeymapEntry {
    /// Идентификатор действия.
    pub action_id: ActionId,
    /// Основной акселератор.
    pub primary: Option<KeyStroke>,
    /// Альтернативный акселератор.
    pub alternate: Option<KeyStroke>,
}

/// Результат разбора `action_keymap.xml`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedKeymap {
    /// Записи действий.
    pub entries: Vec<KeymapEntry>,
    /// Файл требует перезаписи (`wereActionsModified`: версия, `class`
    /// вместо `id`, альтернативный акселератор без основного).
    pub modified: bool,
}

/// Карта горячих клавиш действий (`ActionKeymap`).
#[derive(Debug, Clone)]
pub struct ActionKeymap {
    default_primary: BTreeMap<ActionId, KeyStroke>,
    default_alternate: BTreeMap<ActionId, KeyStroke>,
    default_accelerators: AcceleratorMap,
    custom_primary: BTreeMap<ActionId, Option<KeyStroke>>,
    custom_alternate: BTreeMap<ActionId, Option<KeyStroke>>,
    accelerators: AcceleratorMap,
}

impl Default for ActionKeymap {
    fn default() -> Self {
        Self::new()
    }
}

impl ActionKeymap {
    /// Карта с умолчаниями текущей платформы (`DesktopManager.getActionShortcuts`):
    /// на macOS — вариант с `Meta`, на остальных ОС — основной.
    #[must_use]
    pub fn new() -> Self {
        Self::with_platform(cfg!(target_os = "macos"))
    }

    /// Карта с умолчаниями выбранной платформы (`macos = true` — macOS).
    #[must_use]
    pub fn with_platform(macos: bool) -> Self {
        let (default_primary, default_alternate) = default_tables(macos);
        // Порядок как в Java: `ActionProperties.addActionDescriptor` добавляет
        // основной и альтернативный акселератор каждого действия по очереди,
        // поэтому при совпадении клавиш приоритет определяет порядок
        // регистрации (`meta+W` на macOS — `CloseTab`, а не `CloseWindow`).
        let mut default_accelerators = AcceleratorMap::default();
        for id in crate::actions::registration_order() {
            let action_id = ActionId::generic(id);
            if let Some(key_stroke) = default_primary.get(&action_id) {
                default_accelerators.put_accelerator(Some(key_stroke), &action_id);
            }
            if let Some(key_stroke) = default_alternate.get(&action_id) {
                default_accelerators.put_alternative_accelerator(Some(key_stroke), &action_id);
            }
        }
        Self {
            default_primary,
            default_alternate,
            default_accelerators,
            custom_primary: BTreeMap::new(),
            custom_alternate: BTreeMap::new(),
            accelerators: AcceleratorMap::default(),
        }
    }

    /// Основной акселератор действия (`getAccelerator`).
    #[must_use]
    pub fn accelerator(&self, action_id: &ActionId) -> Option<KeyStroke> {
        if let Some(custom) = self.custom_primary.get(action_id) {
            return *custom;
        }
        self.default_primary.get(action_id).copied()
    }

    /// Альтернативный акселератор действия (`getAlternateAccelerator`).
    #[must_use]
    pub fn alternate_accelerator(&self, action_id: &ActionId) -> Option<KeyStroke> {
        if let Some(custom) = self.custom_alternate.get(action_id) {
            return *custom;
        }
        self.default_alternate.get(action_id).copied()
    }

    /// Действие, за которым закреплена комбинация (`getRegisteredActionIdForKeystroke`).
    #[must_use]
    pub fn registered_action_id_for_keystroke(&self, key_stroke: KeyStroke) -> Option<ActionId> {
        if let Some(action_id) = self.accelerators.action_id(key_stroke) {
            return Some(action_id);
        }
        self.default_accelerators.action_id(key_stroke)
    }

    /// Закреплена ли комбинация за каким-либо действием (`isKeyStrokeRegistered`).
    #[must_use]
    pub fn is_keystroke_registered(&self, key_stroke: KeyStroke) -> bool {
        self.registered_action_id_for_keystroke(key_stroke).is_some()
    }

    /// Есть ли у действия горячая клавиша (`doesActionHaveShortcut`).
    #[must_use]
    pub fn does_action_have_shortcut(&self, action_id: &ActionId) -> bool {
        self.accelerator(action_id).is_some()
    }

    /// Действие для события клавиатуры `egui` — по текущим акселераторам
    /// действий (порт `InputMap` из `ActionKeymap.registerActions`: каждому
    /// действию регистрируются `getAccelerator` и `getAlternateAccelerator`,
    /// поэтому переназначенное действие больше не срабатывает по старой
    /// комбинации, а последнее в порядке регистрации действие вытесняет
    /// предыдущее).
    #[must_use]
    pub fn action_for_event(&self, key: Key, modifiers: &EguiModifiers) -> Option<ActionId> {
        let key_stroke = KeyStroke::from_egui(key, modifiers)?;
        let mut found = None;
        for id in crate::actions::registration_order() {
            let action_id = ActionId::generic(id);
            if self.accelerator(&action_id) == Some(key_stroke)
                || self.alternate_accelerator(&action_id) == Some(key_stroke)
            {
                found = Some(action_id);
            }
        }
        for action_id in self.custom_primary.keys().chain(self.custom_alternate.keys()) {
            if self.accelerator(action_id) == Some(key_stroke)
                || self.alternate_accelerator(action_id) == Some(key_stroke)
            {
                found = Some(action_id.clone());
            }
        }
        found
    }

    /// Тип акселератора комбинации: пользовательский или умолчание.
    fn accelerator_type(&self, key_stroke: KeyStroke) -> Option<AcceleratorType> {
        self.accelerators
            .accelerator_type(key_stroke)
            .or_else(|| self.default_accelerators.accelerator_type(key_stroke))
    }

    /// Переназначить акселераторы действия (`changeActionAccelerators`).
    ///
    /// Если основной акселератор не задан, им становится альтернативный.
    /// Комбинация, занятая другим действием того же типа, отбирается у него
    /// (его собственный акселератор очищается). Возврат к умолчанию убирает
    /// действие из списка изменённых.
    pub fn change_action_accelerators(
        &mut self,
        action_id: &ActionId,
        primary: Option<KeyStroke>,
        alternate: Option<KeyStroke>,
    ) {
        let current_primary = self.accelerator(action_id);
        let current_alternate = self.alternate_accelerator(action_id);
        if primary == current_primary && alternate == current_alternate {
            return;
        }
        if let Some(key_stroke) = primary {
            self.unregister_conflicting(action_id, key_stroke);
        }
        if let Some(key_stroke) = alternate {
            self.unregister_conflicting(action_id, key_stroke);
        }
        self.custom_primary.remove(action_id);
        self.accelerators.remove(current_primary.as_ref(), action_id);
        self.custom_alternate.remove(action_id);
        self.accelerators.remove(current_alternate.as_ref(), action_id);
        self.register_action_accelerators(action_id, primary, alternate);
    }

    /// Очистить акселератор у конфликтующего действия того же типа.
    fn unregister_conflicting(&mut self, action_id: &ActionId, key_stroke: KeyStroke) {
        let Some(previous) = self.registered_action_id_for_keystroke(key_stroke) else {
            return;
        };
        if previous != *action_id && same_type(&previous, action_id) {
            self.unregister_accelerator_from_action(&previous, key_stroke);
        }
    }

    /// Убрать комбинацию у действия, сохранив его второй акселератор.
    fn unregister_accelerator_from_action(&mut self, action_id: &ActionId, key_stroke: KeyStroke) {
        match self.accelerator_type(key_stroke) {
            Some(AcceleratorType::Primary) => {
                let alternate = self.alternate_accelerator(action_id);
                self.register_action_accelerators(action_id, None, alternate);
            }
            Some(AcceleratorType::Alternative) => {
                let primary = self.accelerator(action_id);
                self.register_action_accelerators(action_id, primary, None);
            }
            None => {}
        }
    }

    /// Записать новые акселераторы действия и обновить карту.
    fn register_action_accelerators(
        &mut self,
        action_id: &ActionId,
        accelerator: Option<KeyStroke>,
        alternate_accelerator: Option<KeyStroke>,
    ) {
        let (accelerator, alternate_accelerator) = if accelerator.is_none() {
            (alternate_accelerator, None)
        } else {
            (accelerator, alternate_accelerator)
        };
        let default_accelerator = self.default_primary.get(action_id).copied();
        let default_alternate = self.default_alternate.get(action_id).copied();
        if accelerator == default_accelerator && alternate_accelerator == default_alternate {
            self.custom_primary.remove(action_id);
            self.custom_alternate.remove(action_id);
            self.accelerators.remove(accelerator.as_ref(), action_id);
            self.accelerators.remove(alternate_accelerator.as_ref(), action_id);
        } else {
            self.custom_primary.insert(action_id.clone(), accelerator);
            self.accelerators.put_accelerator(accelerator.as_ref(), action_id);
            self.custom_alternate.insert(action_id.clone(), alternate_accelerator);
            self.accelerators
                .put_alternative_accelerator(alternate_accelerator.as_ref(), action_id);
        }
    }

    /// Действия с переназначенными акселераторами (`getCustomizedActions`).
    #[must_use]
    pub fn customized_actions(&self) -> Vec<ActionId> {
        let mut actions: Vec<ActionId> =
            self.custom_primary.keys().chain(self.custom_alternate.keys()).cloned().collect();
        actions.sort_by(|first, second| first.id().cmp(second.id()));
        actions.dedup();
        actions
    }

    /// Применить записи из `action_keymap.xml` (`ActionKeymap.registerActions`).
    pub fn load_entries(&mut self, entries: &[KeymapEntry]) {
        for entry in entries {
            self.register_action_accelerators(&entry.action_id, entry.primary, entry.alternate);
        }
    }

    /// Сериализовать переназначенные акселераторы в `action_keymap.xml`
    /// (`ActionKeymapWriter`).
    #[must_use]
    pub fn to_xml(&self) -> String {
        let mut xml = format!("<keymap version=\"{}\">\n", env!("CARGO_PKG_VERSION"));
        for action_id in self.customized_actions() {
            let mut attributes = format!(" id=\"{}\"", escape_xml(action_id.id()));
            if let Some(primary) = self.accelerator(&action_id) {
                let _ = write!(attributes, " keystroke=\"{}\"", primary.to_java_string());
            }
            if let Some(alternate) = self.alternate_accelerator(&action_id) {
                let _ = write!(attributes, " alt_keystroke=\"{}\"", alternate.to_java_string());
            }
            let _ = writeln!(xml, "    <action{attributes}/>");
        }
        xml.push_str("</keymap>\n");
        xml
    }

    /// Разобрать `action_keymap.xml` (`ActionKeymapReader`): записи известных
    /// реестру действий; `class` заменяет `id` (`ActionManager.extrapolateId`),
    /// альтернативный акселератор без основного становится основным.
    #[must_use]
    pub fn parse_xml(xml: &str, registry: &ActionRegistry) -> ParsedKeymap {
        let mut entries = Vec::new();
        let mut modified = false;
        let mut rest = xml;
        while let Some(start) = rest.find("<action") {
            rest = &rest[start + "<action".len()..];
            let Some(end) = rest.find('>') else {
                break;
            };
            let tag = &rest[..end];
            rest = &rest[end + 1..];
            let Some(id) = find_attribute(tag, "id").or_else(|| {
                let class = find_attribute(tag, "class")?;
                Some(ActionRegistry::extrapolate_id(&class))
            }) else {
                continue;
            };
            let action_id = ActionId::generic(id);
            if !registry.is_action_exist(&action_id) {
                tracing::warn!(target: "mc_gui::keymap", action = action_id.id(), "unknown action in keymap");
                continue;
            }
            let primary = find_attribute(tag, "keystroke")
                .and_then(|text| KeyStroke::from_java_string(&text));
            let alternate = find_attribute(tag, "alt_keystroke")
                .and_then(|text| KeyStroke::from_java_string(&text));
            let (primary, alternate) = primary.map_or_else(
                || {
                    modified = true;
                    (alternate, None)
                },
                |primary| (Some(primary), alternate),
            );
            entries.push(KeymapEntry { action_id, primary, alternate });
        }
        if find_attribute(xml, "version")
            .is_some_and(|version| version != env!("CARGO_PKG_VERSION"))
        {
            modified = true;
        }
        ParsedKeymap { entries, modified }
    }
}

/// Значение атрибута `name="value"` из XML-тега (простой сканер, без внешних
/// зависимостей).
fn find_attribute(tag: &str, name: &str) -> Option<String> {
    let mut rest = tag;
    while let Some(position) = rest.find(name) {
        let before_ok = rest[..position].chars().next_back().is_some_and(char::is_whitespace);
        let after = rest[position + name.len()..].trim_start();
        if before_ok && let Some(quoted) = after.strip_prefix("=\"") {
            let end = quoted.find('"')?;
            return Some(quoted[..end].to_owned());
        }
        rest = &rest[position + name.len()..];
    }
    None
}

/// Экранирование значения XML-атрибута.
fn escape_xml(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            _ => escaped.push(ch),
        }
    }
    escaped
}

/// Умолчания акселераторов для платформы: (основные, альтернативные).
fn default_tables(macos: bool) -> (BTreeMap<ActionId, KeyStroke>, BTreeMap<ActionId, KeyStroke>) {
    let mut primary: BTreeMap<ActionId, KeyStroke> = GENERIC_PRIMARY
        .iter()
        .map(|(id, key_stroke)| (ActionId::generic(*id), *key_stroke))
        .collect();
    let mut alternate: BTreeMap<ActionId, KeyStroke> = GENERIC_ALTERNATE
        .iter()
        .map(|(id, key_stroke)| (ActionId::generic(*id), *key_stroke))
        .collect();
    if macos {
        for (id, key_stroke) in MACOS_PRIMARY_OVERRIDES {
            primary.insert(ActionId::generic(*id), *key_stroke);
        }
        for (id, key_stroke) in MACOS_ALTERNATE_OVERRIDES {
            alternate.insert(ActionId::generic(*id), *key_stroke);
        }
    }
    (primary, alternate)
}

const GENERIC_PRIMARY: &[(&str, KeyStroke)] = &[
    (
        "AddBookmark",
        KeyStroke {
            key: KeyCode::B,
            modifiers: Modifiers { ctrl: true, alt: false, shift: false, meta: false },
        },
    ),
    (
        "BatchRename",
        KeyStroke {
            key: KeyCode::F6,
            modifiers: Modifiers { ctrl: false, alt: true, shift: false, meta: false },
        },
    ),
    (
        "CalculateChecksum",
        KeyStroke {
            key: KeyCode::K,
            modifiers: Modifiers { ctrl: false, alt: true, shift: true, meta: false },
        },
    ),
    (
        "ChangeDate",
        KeyStroke {
            key: KeyCode::D,
            modifiers: Modifiers { ctrl: false, alt: true, shift: true, meta: false },
        },
    ),
    (
        "ChangeLocation",
        KeyStroke {
            key: KeyCode::G,
            modifiers: Modifiers { ctrl: true, alt: false, shift: false, meta: false },
        },
    ),
    (
        "ChangePermissions",
        KeyStroke {
            key: KeyCode::P,
            modifiers: Modifiers { ctrl: false, alt: true, shift: true, meta: false },
        },
    ),
    (
        "CloseOtherTabs",
        KeyStroke {
            key: KeyCode::W,
            modifiers: Modifiers { ctrl: true, alt: false, shift: true, meta: false },
        },
    ),
    (
        "CloseTab",
        KeyStroke {
            key: KeyCode::W,
            modifiers: Modifiers { ctrl: true, alt: false, shift: false, meta: false },
        },
    ),
    (
        "CloseWindow",
        KeyStroke {
            key: KeyCode::F10,
            modifiers: Modifiers { ctrl: false, alt: false, shift: false, meta: false },
        },
    ),
    (
        "CompareFolders",
        KeyStroke {
            key: KeyCode::M,
            modifiers: Modifiers { ctrl: true, alt: false, shift: false, meta: false },
        },
    ),
    (
        "ConnectToServer",
        KeyStroke {
            key: KeyCode::K,
            modifiers: Modifiers { ctrl: true, alt: false, shift: false, meta: false },
        },
    ),
    (
        "Copy",
        KeyStroke {
            key: KeyCode::F5,
            modifiers: Modifiers { ctrl: false, alt: false, shift: false, meta: false },
        },
    ),
    (
        "CopyFileBaseNames",
        KeyStroke {
            key: KeyCode::C,
            modifiers: Modifiers { ctrl: true, alt: true, shift: false, meta: false },
        },
    ),
    (
        "CopyFileNames",
        KeyStroke {
            key: KeyCode::C,
            modifiers: Modifiers { ctrl: true, alt: false, shift: true, meta: false },
        },
    ),
    (
        "CopyFilePaths",
        KeyStroke {
            key: KeyCode::C,
            modifiers: Modifiers { ctrl: false, alt: true, shift: true, meta: false },
        },
    ),
    (
        "CopyFilesToClipboard",
        KeyStroke {
            key: KeyCode::C,
            modifiers: Modifiers { ctrl: true, alt: false, shift: false, meta: false },
        },
    ),
    (
        "Delete",
        KeyStroke {
            key: KeyCode::F8,
            modifiers: Modifiers { ctrl: false, alt: false, shift: false, meta: false },
        },
    ),
    (
        "DuplicateTab",
        KeyStroke {
            key: KeyCode::D,
            modifiers: Modifiers { ctrl: false, alt: true, shift: false, meta: false },
        },
    ),
    (
        "Edit",
        KeyStroke {
            key: KeyCode::F4,
            modifiers: Modifiers { ctrl: false, alt: false, shift: false, meta: false },
        },
    ),
    (
        "EditCredentials",
        KeyStroke {
            key: KeyCode::K,
            modifiers: Modifiers { ctrl: true, alt: true, shift: false, meta: false },
        },
    ),
    (
        "Email",
        KeyStroke {
            key: KeyCode::S,
            modifiers: Modifiers { ctrl: true, alt: false, shift: false, meta: false },
        },
    ),
    (
        "ExploreBookmarks",
        KeyStroke {
            key: KeyCode::B,
            modifiers: Modifiers { ctrl: true, alt: false, shift: true, meta: false },
        },
    ),
    (
        "Find",
        KeyStroke {
            key: KeyCode::F,
            modifiers: Modifiers { ctrl: true, alt: false, shift: false, meta: false },
        },
    ),
    (
        "GoBack",
        KeyStroke {
            key: KeyCode::Left,
            modifiers: Modifiers { ctrl: false, alt: true, shift: false, meta: false },
        },
    ),
    (
        "GoForward",
        KeyStroke {
            key: KeyCode::Right,
            modifiers: Modifiers { ctrl: false, alt: true, shift: false, meta: false },
        },
    ),
    (
        "GoToParent",
        KeyStroke {
            key: KeyCode::Backspace,
            modifiers: Modifiers { ctrl: false, alt: false, shift: false, meta: false },
        },
    ),
    (
        "GoToParentInBothPanels",
        KeyStroke {
            key: KeyCode::Backspace,
            modifiers: Modifiers { ctrl: true, alt: false, shift: true, meta: false },
        },
    ),
    (
        "GoToParentInOtherPanel",
        KeyStroke {
            key: KeyCode::Backspace,
            modifiers: Modifiers { ctrl: true, alt: false, shift: false, meta: false },
        },
    ),
    (
        "GoToRoot",
        KeyStroke {
            key: KeyCode::Backspace,
            modifiers: Modifiers { ctrl: false, alt: false, shift: true, meta: false },
        },
    ),
    (
        "InvertSelection",
        KeyStroke {
            key: KeyCode::Multiply,
            modifiers: Modifiers { ctrl: false, alt: false, shift: false, meta: false },
        },
    ),
    (
        "LocalCopy",
        KeyStroke {
            key: KeyCode::F5,
            modifiers: Modifiers { ctrl: false, alt: false, shift: true, meta: false },
        },
    ),
    (
        "MarkAll",
        KeyStroke {
            key: KeyCode::A,
            modifiers: Modifiers { ctrl: true, alt: false, shift: false, meta: false },
        },
    ),
    (
        "MarkExtension",
        KeyStroke {
            key: KeyCode::Add,
            modifiers: Modifiers { ctrl: false, alt: false, shift: true, meta: false },
        },
    ),
    (
        "MarkGroup",
        KeyStroke {
            key: KeyCode::Add,
            modifiers: Modifiers { ctrl: false, alt: false, shift: false, meta: false },
        },
    ),
    (
        "MarkNextBlock",
        KeyStroke {
            key: KeyCode::Down,
            modifiers: Modifiers { ctrl: true, alt: false, shift: true, meta: false },
        },
    ),
    (
        "MarkNextPage",
        KeyStroke {
            key: KeyCode::PageDown,
            modifiers: Modifiers { ctrl: false, alt: false, shift: true, meta: false },
        },
    ),
    (
        "MarkNextRow",
        KeyStroke {
            key: KeyCode::Down,
            modifiers: Modifiers { ctrl: false, alt: false, shift: true, meta: false },
        },
    ),
    (
        "MarkPreviousBlock",
        KeyStroke {
            key: KeyCode::Up,
            modifiers: Modifiers { ctrl: true, alt: false, shift: true, meta: false },
        },
    ),
    (
        "MarkPreviousPage",
        KeyStroke {
            key: KeyCode::PageUp,
            modifiers: Modifiers { ctrl: false, alt: false, shift: true, meta: false },
        },
    ),
    (
        "MarkPreviousRow",
        KeyStroke {
            key: KeyCode::Up,
            modifiers: Modifiers { ctrl: false, alt: false, shift: true, meta: false },
        },
    ),
    (
        "MarkSelectedFile",
        KeyStroke {
            key: KeyCode::Space,
            modifiers: Modifiers { ctrl: false, alt: false, shift: false, meta: false },
        },
    ),
    (
        "MarkToFirstRow",
        KeyStroke {
            key: KeyCode::Home,
            modifiers: Modifiers { ctrl: false, alt: false, shift: true, meta: false },
        },
    ),
    (
        "MarkToLastRow",
        KeyStroke {
            key: KeyCode::End,
            modifiers: Modifiers { ctrl: false, alt: false, shift: true, meta: false },
        },
    ),
    (
        "MinimizeWindow",
        KeyStroke {
            key: KeyCode::M,
            modifiers: Modifiers { ctrl: false, alt: false, shift: false, meta: true },
        },
    ),
    (
        "Mkdir",
        KeyStroke {
            key: KeyCode::F7,
            modifiers: Modifiers { ctrl: false, alt: false, shift: false, meta: false },
        },
    ),
    (
        "Mkfile",
        KeyStroke {
            key: KeyCode::F7,
            modifiers: Modifiers { ctrl: false, alt: false, shift: true, meta: false },
        },
    ),
    (
        "Move",
        KeyStroke {
            key: KeyCode::F6,
            modifiers: Modifiers { ctrl: false, alt: false, shift: false, meta: false },
        },
    ),
    (
        "NewTab",
        KeyStroke {
            key: KeyCode::T,
            modifiers: Modifiers { ctrl: true, alt: false, shift: false, meta: false },
        },
    ),
    (
        "NewWindow",
        KeyStroke {
            key: KeyCode::N,
            modifiers: Modifiers { ctrl: true, alt: false, shift: false, meta: false },
        },
    ),
    (
        "NextTab",
        KeyStroke {
            key: KeyCode::PageDown,
            modifiers: Modifiers { ctrl: true, alt: false, shift: false, meta: false },
        },
    ),
    (
        "Open",
        KeyStroke {
            key: KeyCode::Enter,
            modifiers: Modifiers { ctrl: false, alt: false, shift: false, meta: false },
        },
    ),
    (
        "OpenCommandPrompt",
        KeyStroke {
            key: KeyCode::C,
            modifiers: Modifiers { ctrl: false, alt: true, shift: false, meta: false },
        },
    ),
    (
        "OpenInBothPanels",
        KeyStroke {
            key: KeyCode::O,
            modifiers: Modifiers { ctrl: true, alt: false, shift: true, meta: false },
        },
    ),
    (
        "OpenInNewTab",
        KeyStroke {
            key: KeyCode::Enter,
            modifiers: Modifiers { ctrl: true, alt: false, shift: false, meta: false },
        },
    ),
    (
        "OpenInOtherPanel",
        KeyStroke {
            key: KeyCode::O,
            modifiers: Modifiers { ctrl: true, alt: false, shift: false, meta: false },
        },
    ),
    (
        "OpenNatively",
        KeyStroke {
            key: KeyCode::Enter,
            modifiers: Modifiers { ctrl: false, alt: false, shift: true, meta: false },
        },
    ),
    (
        "OpenTrash",
        KeyStroke {
            key: KeyCode::Delete,
            modifiers: Modifiers { ctrl: false, alt: true, shift: false, meta: false },
        },
    ),
    (
        "Pack",
        KeyStroke {
            key: KeyCode::I,
            modifiers: Modifiers { ctrl: true, alt: false, shift: false, meta: false },
        },
    ),
    (
        "PasteClipboardFiles",
        KeyStroke {
            key: KeyCode::V,
            modifiers: Modifiers { ctrl: true, alt: false, shift: false, meta: false },
        },
    ),
    (
        "PermanentDelete",
        KeyStroke {
            key: KeyCode::F8,
            modifiers: Modifiers { ctrl: false, alt: false, shift: true, meta: false },
        },
    ),
    (
        "PopupLeftDriveButton",
        KeyStroke {
            key: KeyCode::F1,
            modifiers: Modifiers { ctrl: false, alt: true, shift: false, meta: false },
        },
    ),
    (
        "PopupRightDriveButton",
        KeyStroke {
            key: KeyCode::F2,
            modifiers: Modifiers { ctrl: false, alt: true, shift: false, meta: false },
        },
    ),
    (
        "PreviousTab",
        KeyStroke {
            key: KeyCode::PageUp,
            modifiers: Modifiers { ctrl: true, alt: false, shift: false, meta: false },
        },
    ),
    (
        "QuickFind",
        KeyStroke {
            key: KeyCode::F,
            modifiers: Modifiers { ctrl: true, alt: false, shift: true, meta: false },
        },
    ),
    (
        "Quit",
        KeyStroke {
            key: KeyCode::Q,
            modifiers: Modifiers { ctrl: true, alt: false, shift: false, meta: false },
        },
    ),
    (
        "RecallNextWindow",
        KeyStroke {
            key: KeyCode::Right,
            modifiers: Modifiers { ctrl: true, alt: false, shift: true, meta: false },
        },
    ),
    (
        "RecallPreviousWindow",
        KeyStroke {
            key: KeyCode::Left,
            modifiers: Modifiers { ctrl: true, alt: false, shift: true, meta: false },
        },
    ),
    (
        "RecallWindow1",
        KeyStroke {
            key: KeyCode::Num1,
            modifiers: Modifiers { ctrl: true, alt: false, shift: false, meta: false },
        },
    ),
    (
        "RecallWindow10",
        KeyStroke {
            key: KeyCode::Num0,
            modifiers: Modifiers { ctrl: true, alt: false, shift: false, meta: false },
        },
    ),
    (
        "RecallWindow2",
        KeyStroke {
            key: KeyCode::Num2,
            modifiers: Modifiers { ctrl: true, alt: false, shift: false, meta: false },
        },
    ),
    (
        "RecallWindow3",
        KeyStroke {
            key: KeyCode::Num3,
            modifiers: Modifiers { ctrl: true, alt: false, shift: false, meta: false },
        },
    ),
    (
        "RecallWindow4",
        KeyStroke {
            key: KeyCode::Num4,
            modifiers: Modifiers { ctrl: true, alt: false, shift: false, meta: false },
        },
    ),
    (
        "RecallWindow5",
        KeyStroke {
            key: KeyCode::Num5,
            modifiers: Modifiers { ctrl: true, alt: false, shift: false, meta: false },
        },
    ),
    (
        "RecallWindow6",
        KeyStroke {
            key: KeyCode::Num6,
            modifiers: Modifiers { ctrl: true, alt: false, shift: false, meta: false },
        },
    ),
    (
        "RecallWindow7",
        KeyStroke {
            key: KeyCode::Num7,
            modifiers: Modifiers { ctrl: true, alt: false, shift: false, meta: false },
        },
    ),
    (
        "RecallWindow8",
        KeyStroke {
            key: KeyCode::Num8,
            modifiers: Modifiers { ctrl: true, alt: false, shift: false, meta: false },
        },
    ),
    (
        "RecallWindow9",
        KeyStroke {
            key: KeyCode::Num9,
            modifiers: Modifiers { ctrl: true, alt: false, shift: false, meta: false },
        },
    ),
    (
        "Refresh",
        KeyStroke {
            key: KeyCode::F9,
            modifiers: Modifiers { ctrl: false, alt: false, shift: false, meta: false },
        },
    ),
    (
        "Rename",
        KeyStroke {
            key: KeyCode::F6,
            modifiers: Modifiers { ctrl: false, alt: false, shift: true, meta: false },
        },
    ),
    (
        "RevealInDesktop",
        KeyStroke {
            key: KeyCode::L,
            modifiers: Modifiers { ctrl: true, alt: false, shift: false, meta: false },
        },
    ),
    (
        "SelectFirstRow",
        KeyStroke {
            key: KeyCode::Home,
            modifiers: Modifiers { ctrl: false, alt: false, shift: false, meta: false },
        },
    ),
    (
        "SelectLastRow",
        KeyStroke {
            key: KeyCode::End,
            modifiers: Modifiers { ctrl: false, alt: false, shift: false, meta: false },
        },
    ),
    (
        "SelectNextBlock",
        KeyStroke {
            key: KeyCode::Down,
            modifiers: Modifiers { ctrl: true, alt: false, shift: false, meta: false },
        },
    ),
    (
        "SelectNextPage",
        KeyStroke {
            key: KeyCode::PageDown,
            modifiers: Modifiers { ctrl: false, alt: false, shift: false, meta: false },
        },
    ),
    (
        "SelectNextRow",
        KeyStroke {
            key: KeyCode::Down,
            modifiers: Modifiers { ctrl: false, alt: false, shift: false, meta: false },
        },
    ),
    (
        "SelectPreviousBlock",
        KeyStroke {
            key: KeyCode::Up,
            modifiers: Modifiers { ctrl: true, alt: false, shift: false, meta: false },
        },
    ),
    (
        "SelectPreviousPage",
        KeyStroke {
            key: KeyCode::PageUp,
            modifiers: Modifiers { ctrl: false, alt: false, shift: false, meta: false },
        },
    ),
    (
        "SelectPreviousRow",
        KeyStroke {
            key: KeyCode::Up,
            modifiers: Modifiers { ctrl: false, alt: false, shift: false, meta: false },
        },
    ),
    (
        "SetSameFolder",
        KeyStroke {
            key: KeyCode::E,
            modifiers: Modifiers { ctrl: true, alt: false, shift: false, meta: false },
        },
    ),
    (
        "ShowBookmarksQL",
        KeyStroke {
            key: KeyCode::Num4,
            modifiers: Modifiers { ctrl: false, alt: true, shift: false, meta: false },
        },
    ),
    (
        "ShowFilePopupMenu",
        KeyStroke {
            key: KeyCode::Space,
            modifiers: Modifiers { ctrl: true, alt: false, shift: true, meta: false },
        },
    ),
    (
        "ShowFileProperties",
        KeyStroke {
            key: KeyCode::Enter,
            modifiers: Modifiers { ctrl: false, alt: true, shift: false, meta: false },
        },
    ),
    (
        "ShowParentFoldersQL",
        KeyStroke {
            key: KeyCode::Num1,
            modifiers: Modifiers { ctrl: false, alt: true, shift: false, meta: false },
        },
    ),
    (
        "ShowRecentExecutedFilesQL",
        KeyStroke {
            key: KeyCode::Num3,
            modifiers: Modifiers { ctrl: false, alt: true, shift: false, meta: false },
        },
    ),
    (
        "ShowRecentLocationsQL",
        KeyStroke {
            key: KeyCode::Num2,
            modifiers: Modifiers { ctrl: false, alt: true, shift: false, meta: false },
        },
    ),
    (
        "ShowRootFoldersQL",
        KeyStroke {
            key: KeyCode::Num5,
            modifiers: Modifiers { ctrl: false, alt: true, shift: false, meta: false },
        },
    ),
    (
        "ShowServerConnections",
        KeyStroke {
            key: KeyCode::K,
            modifiers: Modifiers { ctrl: true, alt: false, shift: true, meta: false },
        },
    ),
    (
        "ShowTabsQL",
        KeyStroke {
            key: KeyCode::Num6,
            modifiers: Modifiers { ctrl: false, alt: true, shift: false, meta: false },
        },
    ),
    (
        "SortByDate",
        KeyStroke {
            key: KeyCode::F6,
            modifiers: Modifiers { ctrl: true, alt: false, shift: false, meta: false },
        },
    ),
    (
        "SortByExtension",
        KeyStroke {
            key: KeyCode::F3,
            modifiers: Modifiers { ctrl: true, alt: false, shift: false, meta: false },
        },
    ),
    (
        "SortByGroup",
        KeyStroke {
            key: KeyCode::F9,
            modifiers: Modifiers { ctrl: true, alt: false, shift: false, meta: false },
        },
    ),
    (
        "SortByName",
        KeyStroke {
            key: KeyCode::F4,
            modifiers: Modifiers { ctrl: true, alt: false, shift: false, meta: false },
        },
    ),
    (
        "SortByOwner",
        KeyStroke {
            key: KeyCode::F8,
            modifiers: Modifiers { ctrl: true, alt: false, shift: false, meta: false },
        },
    ),
    (
        "SortByPermissions",
        KeyStroke {
            key: KeyCode::F7,
            modifiers: Modifiers { ctrl: true, alt: false, shift: false, meta: false },
        },
    ),
    (
        "SortBySize",
        KeyStroke {
            key: KeyCode::F5,
            modifiers: Modifiers { ctrl: true, alt: false, shift: false, meta: false },
        },
    ),
    (
        "Stop",
        KeyStroke {
            key: KeyCode::Escape,
            modifiers: Modifiers { ctrl: false, alt: false, shift: false, meta: false },
        },
    ),
    (
        "SwapFolders",
        KeyStroke {
            key: KeyCode::U,
            modifiers: Modifiers { ctrl: true, alt: false, shift: false, meta: false },
        },
    ),
    (
        "SwitchActiveTable",
        KeyStroke {
            key: KeyCode::Tab,
            modifiers: Modifiers { ctrl: false, alt: false, shift: false, meta: false },
        },
    ),
    (
        "ToggleHiddenFiles",
        KeyStroke {
            key: KeyCode::H,
            modifiers: Modifiers { ctrl: false, alt: true, shift: true, meta: false },
        },
    ),
    (
        "ToggleTerminal",
        KeyStroke {
            key: KeyCode::F12,
            modifiers: Modifiers { ctrl: false, alt: false, shift: false, meta: false },
        },
    ),
    (
        "ToggleTree",
        KeyStroke {
            key: KeyCode::J,
            modifiers: Modifiers { ctrl: true, alt: false, shift: false, meta: false },
        },
    ),
    (
        "UnmarkAll",
        KeyStroke {
            key: KeyCode::D,
            modifiers: Modifiers { ctrl: true, alt: false, shift: false, meta: false },
        },
    ),
    (
        "UnmarkGroup",
        KeyStroke {
            key: KeyCode::Subtract,
            modifiers: Modifiers { ctrl: false, alt: false, shift: false, meta: false },
        },
    ),
    (
        "Unpack",
        KeyStroke {
            key: KeyCode::P,
            modifiers: Modifiers { ctrl: true, alt: false, shift: false, meta: false },
        },
    ),
    (
        "View",
        KeyStroke {
            key: KeyCode::F3,
            modifiers: Modifiers { ctrl: false, alt: false, shift: false, meta: false },
        },
    ),
];

const GENERIC_ALTERNATE: &[(&str, KeyStroke)] = &[
    (
        "CloseWindow",
        KeyStroke {
            key: KeyCode::W,
            modifiers: Modifiers { ctrl: false, alt: false, shift: false, meta: true },
        },
    ),
    (
        "CopyFilesToClipboard",
        KeyStroke {
            key: KeyCode::C,
            modifiers: Modifiers { ctrl: false, alt: false, shift: false, meta: true },
        },
    ),
    (
        "Delete",
        KeyStroke {
            key: KeyCode::Delete,
            modifiers: Modifiers { ctrl: false, alt: false, shift: false, meta: false },
        },
    ),
    (
        "GoBack",
        KeyStroke {
            key: KeyCode::OpenBracket,
            modifiers: Modifiers { ctrl: true, alt: false, shift: false, meta: false },
        },
    ),
    (
        "GoForward",
        KeyStroke {
            key: KeyCode::CloseBracket,
            modifiers: Modifiers { ctrl: true, alt: false, shift: false, meta: false },
        },
    ),
    (
        "GoToParent",
        KeyStroke {
            key: KeyCode::Left,
            modifiers: Modifiers { ctrl: false, alt: false, shift: false, meta: false },
        },
    ),
    (
        "GoToRoot",
        KeyStroke {
            key: KeyCode::Backslash,
            modifiers: Modifiers { ctrl: true, alt: false, shift: false, meta: false },
        },
    ),
    (
        "InvertSelection",
        KeyStroke {
            key: KeyCode::Num8,
            modifiers: Modifiers { ctrl: true, alt: false, shift: true, meta: false },
        },
    ),
    (
        "MarkExtension",
        KeyStroke {
            key: KeyCode::Equals,
            modifiers: Modifiers { ctrl: true, alt: false, shift: false, meta: false },
        },
    ),
    (
        "MarkGroup",
        KeyStroke {
            key: KeyCode::Equals,
            modifiers: Modifiers { ctrl: true, alt: false, shift: true, meta: false },
        },
    ),
    (
        "MarkSelectedFile",
        KeyStroke {
            key: KeyCode::Space,
            modifiers: Modifiers { ctrl: true, alt: false, shift: false, meta: false },
        },
    ),
    (
        "Mkfile",
        KeyStroke {
            key: KeyCode::F4,
            modifiers: Modifiers { ctrl: false, alt: false, shift: true, meta: false },
        },
    ),
    (
        "NextTab",
        KeyStroke {
            key: KeyCode::CloseBracket,
            modifiers: Modifiers { ctrl: true, alt: false, shift: true, meta: false },
        },
    ),
    (
        "Open",
        KeyStroke {
            key: KeyCode::Right,
            modifiers: Modifiers { ctrl: false, alt: false, shift: false, meta: false },
        },
    ),
    (
        "PasteClipboardFiles",
        KeyStroke {
            key: KeyCode::V,
            modifiers: Modifiers { ctrl: false, alt: false, shift: false, meta: true },
        },
    ),
    (
        "PermanentDelete",
        KeyStroke {
            key: KeyCode::Delete,
            modifiers: Modifiers { ctrl: false, alt: false, shift: true, meta: false },
        },
    ),
    (
        "PreviousTab",
        KeyStroke {
            key: KeyCode::OpenBracket,
            modifiers: Modifiers { ctrl: true, alt: false, shift: true, meta: false },
        },
    ),
    (
        "ShowFilePopupMenu",
        KeyStroke {
            key: KeyCode::ContextMenu,
            modifiers: Modifiers { ctrl: false, alt: false, shift: false, meta: false },
        },
    ),
    (
        "SwitchActiveTable",
        KeyStroke {
            key: KeyCode::Tab,
            modifiers: Modifiers { ctrl: false, alt: false, shift: true, meta: false },
        },
    ),
    (
        "UnmarkGroup",
        KeyStroke {
            key: KeyCode::Minus,
            modifiers: Modifiers { ctrl: true, alt: false, shift: false, meta: false },
        },
    ),
];

const MACOS_PRIMARY_OVERRIDES: &[(&str, KeyStroke)] = &[
    (
        "AddBookmark",
        KeyStroke {
            key: KeyCode::B,
            modifiers: Modifiers { ctrl: false, alt: false, shift: false, meta: true },
        },
    ),
    (
        "ChangeLocation",
        KeyStroke {
            key: KeyCode::G,
            modifiers: Modifiers { ctrl: false, alt: false, shift: false, meta: true },
        },
    ),
    (
        "CloseOtherTabs",
        KeyStroke {
            key: KeyCode::W,
            modifiers: Modifiers { ctrl: false, alt: false, shift: true, meta: true },
        },
    ),
    (
        "CloseTab",
        KeyStroke {
            key: KeyCode::W,
            modifiers: Modifiers { ctrl: false, alt: false, shift: false, meta: true },
        },
    ),
    (
        "CompareFolders",
        KeyStroke {
            key: KeyCode::M,
            modifiers: Modifiers { ctrl: false, alt: false, shift: false, meta: true },
        },
    ),
    (
        "ConnectToServer",
        KeyStroke {
            key: KeyCode::K,
            modifiers: Modifiers { ctrl: false, alt: false, shift: false, meta: true },
        },
    ),
    (
        "CopyFileBaseNames",
        KeyStroke {
            key: KeyCode::C,
            modifiers: Modifiers { ctrl: false, alt: true, shift: false, meta: true },
        },
    ),
    (
        "CopyFileNames",
        KeyStroke {
            key: KeyCode::C,
            modifiers: Modifiers { ctrl: false, alt: false, shift: true, meta: true },
        },
    ),
    (
        "CopyFilesToClipboard",
        KeyStroke {
            key: KeyCode::C,
            modifiers: Modifiers { ctrl: false, alt: false, shift: false, meta: true },
        },
    ),
    (
        "EditCredentials",
        KeyStroke {
            key: KeyCode::K,
            modifiers: Modifiers { ctrl: false, alt: true, shift: false, meta: true },
        },
    ),
    (
        "Email",
        KeyStroke {
            key: KeyCode::S,
            modifiers: Modifiers { ctrl: false, alt: false, shift: false, meta: true },
        },
    ),
    (
        "ExploreBookmarks",
        KeyStroke {
            key: KeyCode::B,
            modifiers: Modifiers { ctrl: false, alt: false, shift: true, meta: true },
        },
    ),
    (
        "Find",
        KeyStroke {
            key: KeyCode::F,
            modifiers: Modifiers { ctrl: false, alt: false, shift: false, meta: true },
        },
    ),
    (
        "GoBack",
        KeyStroke {
            key: KeyCode::OpenBracket,
            modifiers: Modifiers { ctrl: false, alt: false, shift: false, meta: true },
        },
    ),
    (
        "GoForward",
        KeyStroke {
            key: KeyCode::CloseBracket,
            modifiers: Modifiers { ctrl: false, alt: false, shift: false, meta: true },
        },
    ),
    (
        "GoToParentInBothPanels",
        KeyStroke {
            key: KeyCode::Backspace,
            modifiers: Modifiers { ctrl: false, alt: false, shift: true, meta: true },
        },
    ),
    (
        "GoToParentInOtherPanel",
        KeyStroke {
            key: KeyCode::Backspace,
            modifiers: Modifiers { ctrl: false, alt: false, shift: false, meta: true },
        },
    ),
    (
        "MarkAll",
        KeyStroke {
            key: KeyCode::A,
            modifiers: Modifiers { ctrl: false, alt: false, shift: false, meta: true },
        },
    ),
    (
        "MarkNextBlock",
        KeyStroke {
            key: KeyCode::Down,
            modifiers: Modifiers { ctrl: false, alt: false, shift: true, meta: true },
        },
    ),
    (
        "MarkPreviousBlock",
        KeyStroke {
            key: KeyCode::Up,
            modifiers: Modifiers { ctrl: false, alt: false, shift: true, meta: true },
        },
    ),
    (
        "NewTab",
        KeyStroke {
            key: KeyCode::T,
            modifiers: Modifiers { ctrl: false, alt: false, shift: false, meta: true },
        },
    ),
    (
        "NewWindow",
        KeyStroke {
            key: KeyCode::N,
            modifiers: Modifiers { ctrl: false, alt: false, shift: false, meta: true },
        },
    ),
    (
        "NextTab",
        KeyStroke {
            key: KeyCode::CloseBracket,
            modifiers: Modifiers { ctrl: false, alt: false, shift: true, meta: true },
        },
    ),
    (
        "OpenInBothPanels",
        KeyStroke {
            key: KeyCode::O,
            modifiers: Modifiers { ctrl: false, alt: false, shift: true, meta: true },
        },
    ),
    (
        "OpenInNewTab",
        KeyStroke {
            key: KeyCode::Enter,
            modifiers: Modifiers { ctrl: false, alt: false, shift: false, meta: true },
        },
    ),
    (
        "OpenInOtherPanel",
        KeyStroke {
            key: KeyCode::O,
            modifiers: Modifiers { ctrl: false, alt: false, shift: false, meta: true },
        },
    ),
    (
        "Pack",
        KeyStroke {
            key: KeyCode::I,
            modifiers: Modifiers { ctrl: false, alt: false, shift: false, meta: true },
        },
    ),
    (
        "PasteClipboardFiles",
        KeyStroke {
            key: KeyCode::V,
            modifiers: Modifiers { ctrl: false, alt: false, shift: false, meta: true },
        },
    ),
    (
        "PreviousTab",
        KeyStroke {
            key: KeyCode::OpenBracket,
            modifiers: Modifiers { ctrl: false, alt: false, shift: true, meta: true },
        },
    ),
    (
        "QuickFind",
        KeyStroke {
            key: KeyCode::F,
            modifiers: Modifiers { ctrl: false, alt: false, shift: true, meta: true },
        },
    ),
    (
        "Quit",
        KeyStroke {
            key: KeyCode::Q,
            modifiers: Modifiers { ctrl: false, alt: false, shift: false, meta: true },
        },
    ),
    (
        "RecallNextWindow",
        KeyStroke {
            key: KeyCode::Right,
            modifiers: Modifiers { ctrl: false, alt: false, shift: true, meta: true },
        },
    ),
    (
        "RecallPreviousWindow",
        KeyStroke {
            key: KeyCode::Left,
            modifiers: Modifiers { ctrl: false, alt: false, shift: true, meta: true },
        },
    ),
    (
        "RecallWindow1",
        KeyStroke {
            key: KeyCode::Num1,
            modifiers: Modifiers { ctrl: false, alt: false, shift: false, meta: true },
        },
    ),
    (
        "RecallWindow10",
        KeyStroke {
            key: KeyCode::Num0,
            modifiers: Modifiers { ctrl: false, alt: false, shift: false, meta: true },
        },
    ),
    (
        "RecallWindow2",
        KeyStroke {
            key: KeyCode::Num2,
            modifiers: Modifiers { ctrl: false, alt: false, shift: false, meta: true },
        },
    ),
    (
        "RecallWindow3",
        KeyStroke {
            key: KeyCode::Num3,
            modifiers: Modifiers { ctrl: false, alt: false, shift: false, meta: true },
        },
    ),
    (
        "RecallWindow4",
        KeyStroke {
            key: KeyCode::Num4,
            modifiers: Modifiers { ctrl: false, alt: false, shift: false, meta: true },
        },
    ),
    (
        "RecallWindow5",
        KeyStroke {
            key: KeyCode::Num5,
            modifiers: Modifiers { ctrl: false, alt: false, shift: false, meta: true },
        },
    ),
    (
        "RecallWindow6",
        KeyStroke {
            key: KeyCode::Num6,
            modifiers: Modifiers { ctrl: false, alt: false, shift: false, meta: true },
        },
    ),
    (
        "RecallWindow7",
        KeyStroke {
            key: KeyCode::Num7,
            modifiers: Modifiers { ctrl: false, alt: false, shift: false, meta: true },
        },
    ),
    (
        "RecallWindow8",
        KeyStroke {
            key: KeyCode::Num8,
            modifiers: Modifiers { ctrl: false, alt: false, shift: false, meta: true },
        },
    ),
    (
        "RecallWindow9",
        KeyStroke {
            key: KeyCode::Num9,
            modifiers: Modifiers { ctrl: false, alt: false, shift: false, meta: true },
        },
    ),
    (
        "RevealInDesktop",
        KeyStroke {
            key: KeyCode::L,
            modifiers: Modifiers { ctrl: false, alt: false, shift: false, meta: true },
        },
    ),
    (
        "SelectNextBlock",
        KeyStroke {
            key: KeyCode::Down,
            modifiers: Modifiers { ctrl: false, alt: false, shift: false, meta: true },
        },
    ),
    (
        "SelectPreviousBlock",
        KeyStroke {
            key: KeyCode::Up,
            modifiers: Modifiers { ctrl: false, alt: false, shift: false, meta: true },
        },
    ),
    (
        "SetSameFolder",
        KeyStroke {
            key: KeyCode::E,
            modifiers: Modifiers { ctrl: false, alt: false, shift: false, meta: true },
        },
    ),
    (
        "ShowFilePopupMenu",
        KeyStroke {
            key: KeyCode::Space,
            modifiers: Modifiers { ctrl: false, alt: false, shift: false, meta: true },
        },
    ),
    (
        "ShowServerConnections",
        KeyStroke {
            key: KeyCode::K,
            modifiers: Modifiers { ctrl: false, alt: false, shift: true, meta: true },
        },
    ),
    (
        "SortByDate",
        KeyStroke {
            key: KeyCode::F6,
            modifiers: Modifiers { ctrl: false, alt: false, shift: false, meta: true },
        },
    ),
    (
        "SortByExtension",
        KeyStroke {
            key: KeyCode::F3,
            modifiers: Modifiers { ctrl: false, alt: false, shift: false, meta: true },
        },
    ),
    (
        "SortByGroup",
        KeyStroke {
            key: KeyCode::F9,
            modifiers: Modifiers { ctrl: false, alt: false, shift: false, meta: true },
        },
    ),
    (
        "SortByName",
        KeyStroke {
            key: KeyCode::F4,
            modifiers: Modifiers { ctrl: false, alt: false, shift: false, meta: true },
        },
    ),
    (
        "SortByOwner",
        KeyStroke {
            key: KeyCode::F8,
            modifiers: Modifiers { ctrl: false, alt: false, shift: false, meta: true },
        },
    ),
    (
        "SortByPermissions",
        KeyStroke {
            key: KeyCode::F7,
            modifiers: Modifiers { ctrl: false, alt: false, shift: false, meta: true },
        },
    ),
    (
        "SortBySize",
        KeyStroke {
            key: KeyCode::F5,
            modifiers: Modifiers { ctrl: false, alt: false, shift: false, meta: true },
        },
    ),
    (
        "SwapFolders",
        KeyStroke {
            key: KeyCode::U,
            modifiers: Modifiers { ctrl: false, alt: false, shift: false, meta: true },
        },
    ),
    (
        "ToggleTree",
        KeyStroke {
            key: KeyCode::J,
            modifiers: Modifiers { ctrl: false, alt: false, shift: false, meta: true },
        },
    ),
    (
        "UnmarkAll",
        KeyStroke {
            key: KeyCode::D,
            modifiers: Modifiers { ctrl: false, alt: false, shift: false, meta: true },
        },
    ),
    (
        "Unpack",
        KeyStroke {
            key: KeyCode::P,
            modifiers: Modifiers { ctrl: false, alt: false, shift: false, meta: true },
        },
    ),
];

const MACOS_ALTERNATE_OVERRIDES: &[(&str, KeyStroke)] = &[
    (
        "AddBookmark",
        KeyStroke {
            key: KeyCode::B,
            modifiers: Modifiers { ctrl: true, alt: false, shift: false, meta: false },
        },
    ),
    (
        "ChangeLocation",
        KeyStroke {
            key: KeyCode::G,
            modifiers: Modifiers { ctrl: true, alt: false, shift: false, meta: false },
        },
    ),
    (
        "CloseOtherTabs",
        KeyStroke {
            key: KeyCode::W,
            modifiers: Modifiers { ctrl: true, alt: false, shift: true, meta: false },
        },
    ),
    (
        "CloseTab",
        KeyStroke {
            key: KeyCode::W,
            modifiers: Modifiers { ctrl: true, alt: false, shift: false, meta: false },
        },
    ),
    (
        "CompareFolders",
        KeyStroke {
            key: KeyCode::M,
            modifiers: Modifiers { ctrl: true, alt: false, shift: false, meta: false },
        },
    ),
    (
        "ConnectToServer",
        KeyStroke {
            key: KeyCode::K,
            modifiers: Modifiers { ctrl: true, alt: false, shift: false, meta: false },
        },
    ),
    (
        "CopyFileBaseNames",
        KeyStroke {
            key: KeyCode::C,
            modifiers: Modifiers { ctrl: true, alt: true, shift: false, meta: false },
        },
    ),
    (
        "CopyFileNames",
        KeyStroke {
            key: KeyCode::C,
            modifiers: Modifiers { ctrl: true, alt: false, shift: true, meta: false },
        },
    ),
    (
        "CopyFilesToClipboard",
        KeyStroke {
            key: KeyCode::C,
            modifiers: Modifiers { ctrl: true, alt: false, shift: false, meta: false },
        },
    ),
    (
        "EditCredentials",
        KeyStroke {
            key: KeyCode::K,
            modifiers: Modifiers { ctrl: true, alt: true, shift: false, meta: false },
        },
    ),
    (
        "Email",
        KeyStroke {
            key: KeyCode::S,
            modifiers: Modifiers { ctrl: true, alt: false, shift: false, meta: false },
        },
    ),
    (
        "ExploreBookmarks",
        KeyStroke {
            key: KeyCode::B,
            modifiers: Modifiers { ctrl: true, alt: false, shift: true, meta: false },
        },
    ),
    (
        "Find",
        KeyStroke {
            key: KeyCode::F,
            modifiers: Modifiers { ctrl: true, alt: false, shift: false, meta: false },
        },
    ),
    (
        "GoBack",
        KeyStroke {
            key: KeyCode::Left,
            modifiers: Modifiers { ctrl: false, alt: true, shift: false, meta: false },
        },
    ),
    (
        "GoForward",
        KeyStroke {
            key: KeyCode::Right,
            modifiers: Modifiers { ctrl: false, alt: true, shift: false, meta: false },
        },
    ),
    (
        "GoToParentInBothPanels",
        KeyStroke {
            key: KeyCode::Backspace,
            modifiers: Modifiers { ctrl: true, alt: false, shift: true, meta: false },
        },
    ),
    (
        "GoToParentInOtherPanel",
        KeyStroke {
            key: KeyCode::Backspace,
            modifiers: Modifiers { ctrl: true, alt: false, shift: false, meta: false },
        },
    ),
    (
        "MarkAll",
        KeyStroke {
            key: KeyCode::A,
            modifiers: Modifiers { ctrl: true, alt: false, shift: false, meta: false },
        },
    ),
    (
        "MarkNextBlock",
        KeyStroke {
            key: KeyCode::Down,
            modifiers: Modifiers { ctrl: true, alt: false, shift: true, meta: false },
        },
    ),
    (
        "MarkPreviousBlock",
        KeyStroke {
            key: KeyCode::Up,
            modifiers: Modifiers { ctrl: true, alt: false, shift: true, meta: false },
        },
    ),
    (
        "NewTab",
        KeyStroke {
            key: KeyCode::T,
            modifiers: Modifiers { ctrl: true, alt: false, shift: false, meta: false },
        },
    ),
    (
        "NewWindow",
        KeyStroke {
            key: KeyCode::N,
            modifiers: Modifiers { ctrl: true, alt: false, shift: false, meta: false },
        },
    ),
    (
        "NextTab",
        KeyStroke {
            key: KeyCode::PageDown,
            modifiers: Modifiers { ctrl: true, alt: false, shift: false, meta: false },
        },
    ),
    (
        "OpenInBothPanels",
        KeyStroke {
            key: KeyCode::O,
            modifiers: Modifiers { ctrl: true, alt: false, shift: true, meta: false },
        },
    ),
    (
        "OpenInNewTab",
        KeyStroke {
            key: KeyCode::Enter,
            modifiers: Modifiers { ctrl: true, alt: false, shift: false, meta: false },
        },
    ),
    (
        "OpenInOtherPanel",
        KeyStroke {
            key: KeyCode::O,
            modifiers: Modifiers { ctrl: true, alt: false, shift: false, meta: false },
        },
    ),
    (
        "Pack",
        KeyStroke {
            key: KeyCode::I,
            modifiers: Modifiers { ctrl: true, alt: false, shift: false, meta: false },
        },
    ),
    (
        "PasteClipboardFiles",
        KeyStroke {
            key: KeyCode::V,
            modifiers: Modifiers { ctrl: true, alt: false, shift: false, meta: false },
        },
    ),
    (
        "PreviousTab",
        KeyStroke {
            key: KeyCode::PageUp,
            modifiers: Modifiers { ctrl: true, alt: false, shift: false, meta: false },
        },
    ),
    (
        "QuickFind",
        KeyStroke {
            key: KeyCode::F,
            modifiers: Modifiers { ctrl: true, alt: false, shift: true, meta: false },
        },
    ),
    (
        "Quit",
        KeyStroke {
            key: KeyCode::Q,
            modifiers: Modifiers { ctrl: true, alt: false, shift: false, meta: false },
        },
    ),
    (
        "RecallNextWindow",
        KeyStroke {
            key: KeyCode::Right,
            modifiers: Modifiers { ctrl: true, alt: false, shift: true, meta: false },
        },
    ),
    (
        "RecallPreviousWindow",
        KeyStroke {
            key: KeyCode::Left,
            modifiers: Modifiers { ctrl: true, alt: false, shift: true, meta: false },
        },
    ),
    (
        "RecallWindow1",
        KeyStroke {
            key: KeyCode::Num1,
            modifiers: Modifiers { ctrl: true, alt: false, shift: false, meta: false },
        },
    ),
    (
        "RecallWindow10",
        KeyStroke {
            key: KeyCode::Num0,
            modifiers: Modifiers { ctrl: true, alt: false, shift: false, meta: false },
        },
    ),
    (
        "RecallWindow2",
        KeyStroke {
            key: KeyCode::Num2,
            modifiers: Modifiers { ctrl: true, alt: false, shift: false, meta: false },
        },
    ),
    (
        "RecallWindow3",
        KeyStroke {
            key: KeyCode::Num3,
            modifiers: Modifiers { ctrl: true, alt: false, shift: false, meta: false },
        },
    ),
    (
        "RecallWindow4",
        KeyStroke {
            key: KeyCode::Num4,
            modifiers: Modifiers { ctrl: true, alt: false, shift: false, meta: false },
        },
    ),
    (
        "RecallWindow5",
        KeyStroke {
            key: KeyCode::Num5,
            modifiers: Modifiers { ctrl: true, alt: false, shift: false, meta: false },
        },
    ),
    (
        "RecallWindow6",
        KeyStroke {
            key: KeyCode::Num6,
            modifiers: Modifiers { ctrl: true, alt: false, shift: false, meta: false },
        },
    ),
    (
        "RecallWindow7",
        KeyStroke {
            key: KeyCode::Num7,
            modifiers: Modifiers { ctrl: true, alt: false, shift: false, meta: false },
        },
    ),
    (
        "RecallWindow8",
        KeyStroke {
            key: KeyCode::Num8,
            modifiers: Modifiers { ctrl: true, alt: false, shift: false, meta: false },
        },
    ),
    (
        "RecallWindow9",
        KeyStroke {
            key: KeyCode::Num9,
            modifiers: Modifiers { ctrl: true, alt: false, shift: false, meta: false },
        },
    ),
    (
        "RevealInDesktop",
        KeyStroke {
            key: KeyCode::L,
            modifiers: Modifiers { ctrl: true, alt: false, shift: false, meta: false },
        },
    ),
    (
        "SelectNextBlock",
        KeyStroke {
            key: KeyCode::Down,
            modifiers: Modifiers { ctrl: true, alt: false, shift: false, meta: false },
        },
    ),
    (
        "SelectPreviousBlock",
        KeyStroke {
            key: KeyCode::Up,
            modifiers: Modifiers { ctrl: true, alt: false, shift: false, meta: false },
        },
    ),
    (
        "SetSameFolder",
        KeyStroke {
            key: KeyCode::E,
            modifiers: Modifiers { ctrl: true, alt: false, shift: false, meta: false },
        },
    ),
    (
        "ShowFilePopupMenu",
        KeyStroke {
            key: KeyCode::Space,
            modifiers: Modifiers { ctrl: true, alt: false, shift: false, meta: false },
        },
    ),
    (
        "ShowServerConnections",
        KeyStroke {
            key: KeyCode::K,
            modifiers: Modifiers { ctrl: true, alt: false, shift: true, meta: false },
        },
    ),
    (
        "SortByDate",
        KeyStroke {
            key: KeyCode::F6,
            modifiers: Modifiers { ctrl: true, alt: false, shift: false, meta: false },
        },
    ),
    (
        "SortByExtension",
        KeyStroke {
            key: KeyCode::F3,
            modifiers: Modifiers { ctrl: true, alt: false, shift: false, meta: false },
        },
    ),
    (
        "SortByGroup",
        KeyStroke {
            key: KeyCode::F9,
            modifiers: Modifiers { ctrl: true, alt: false, shift: false, meta: false },
        },
    ),
    (
        "SortByName",
        KeyStroke {
            key: KeyCode::F4,
            modifiers: Modifiers { ctrl: true, alt: false, shift: false, meta: false },
        },
    ),
    (
        "SortByOwner",
        KeyStroke {
            key: KeyCode::F8,
            modifiers: Modifiers { ctrl: true, alt: false, shift: false, meta: false },
        },
    ),
    (
        "SortByPermissions",
        KeyStroke {
            key: KeyCode::F7,
            modifiers: Modifiers { ctrl: true, alt: false, shift: false, meta: false },
        },
    ),
    (
        "SortBySize",
        KeyStroke {
            key: KeyCode::F5,
            modifiers: Modifiers { ctrl: true, alt: false, shift: false, meta: false },
        },
    ),
    (
        "SwapFolders",
        KeyStroke {
            key: KeyCode::U,
            modifiers: Modifiers { ctrl: true, alt: false, shift: false, meta: false },
        },
    ),
    (
        "ToggleTree",
        KeyStroke {
            key: KeyCode::J,
            modifiers: Modifiers { ctrl: true, alt: false, shift: false, meta: false },
        },
    ),
    (
        "UnmarkAll",
        KeyStroke {
            key: KeyCode::D,
            modifiers: Modifiers { ctrl: true, alt: false, shift: false, meta: false },
        },
    ),
    (
        "Unpack",
        KeyStroke {
            key: KeyCode::P,
            modifiers: Modifiers { ctrl: true, alt: false, shift: false, meta: false },
        },
    ),
];

#[cfg(test)]
mod tests {
    use super::*;
    use egui::Modifiers as EguiModifiers;

    fn translator_registry() -> ActionRegistry {
        ActionRegistry::new()
    }

    fn all_codes() -> Vec<KeyCode> {
        let mut codes = KeyCode::LETTERS.to_vec();
        codes.extend(KeyCode::DIGITS);
        codes.extend(KeyCode::NAMED);
        codes.sort();
        codes.dedup();
        codes
    }

    fn ctrl(key: KeyCode) -> KeyStroke {
        KeyStroke::new(key, Modifiers { ctrl: true, ..Modifiers::NONE })
    }

    fn plain(key: KeyCode) -> KeyStroke {
        KeyStroke::new(key, Modifiers::NONE)
    }

    fn egui_ctrl() -> EguiModifiers {
        EguiModifiers { ctrl: true, ..EguiModifiers::default() }
    }

    #[test]
    fn modifiers__from_egui_and_any__maps_flags() {
        let modifiers = Modifiers::from_egui(&EguiModifiers {
            ctrl: true,
            alt: true,
            shift: true,
            mac_cmd: true,
            ..EguiModifiers::default()
        });
        assert_eq!(modifiers, Modifiers { ctrl: true, alt: true, shift: true, meta: true });
        assert!(modifiers.any());
        assert!(!Modifiers::NONE.any());
        assert_eq!(Modifiers::from_egui(&EguiModifiers::default()), Modifiers::NONE);
    }

    #[test]
    fn key_code__all_variants__names_roundtrip() {
        let codes = all_codes();
        assert_eq!(codes.len(), 77);
        for code in &codes {
            let name = code.java_name();
            assert_ne!(name, "");
            assert_eq!(KeyCode::from_java_name(name), Some(*code), "{name}");
            assert_eq!(KeyCode::from_java_name(&name.to_ascii_lowercase()), Some(*code));
            assert_ne!(code.display_name(), "");
        }
        // Имена Java-оригинала.
        assert_eq!(KeyCode::from_java_name("BACK_SPACE"), Some(KeyCode::Backspace));
        assert_eq!(KeyCode::from_java_name("PAGE_UP"), Some(KeyCode::PageUp));
        assert_eq!(KeyCode::from_java_name("F5"), Some(KeyCode::F5));
        assert_eq!(KeyCode::from_java_name("A"), Some(KeyCode::A));
        assert_eq!(KeyCode::from_java_name("0"), Some(KeyCode::Num0));
        assert_eq!(KeyCode::from_java_name("NOPE"), None);
        assert_eq!(KeyCode::from_java_name(""), None);
        assert_eq!(KeyCode::from_java_name("AB"), None);
        assert_eq!(KeyCode::from_java_name("!"), None);
        assert_eq!(KeyCode::Backspace.java_name(), "BACK_SPACE");
        assert_eq!(KeyCode::Backspace.display_name(), "Backspace");
        assert_eq!(KeyCode::PageDown.display_name(), "Page Down");
        assert_eq!(KeyCode::Multiply.display_name(), "NumPad *");
        assert_eq!(KeyCode::Quote.display_name(), "Quote");
    }

    #[test]
    fn key_code__egui_roundtrip__mapped_and_missing() {
        for code in all_codes() {
            if let Some(key) = code.to_egui() {
                assert_eq!(KeyCode::from_egui(key), Some(code), "{code:?}");
            }
        }
        for code in [KeyCode::ContextMenu, KeyCode::Multiply, KeyCode::Add, KeyCode::Subtract] {
            assert_eq!(code.to_egui(), None, "{code:?}");
        }
        // Клавиша egui без соответствия в Java-наборе.
        assert_eq!(KeyCode::from_egui(Key::F13), None);
        assert_eq!(KeyCode::from_egui(Key::A), Some(KeyCode::A));
        assert_eq!(KeyCode::from_egui(Key::Num5), Some(KeyCode::Num5));
        assert_eq!(KeyCode::from_egui(Key::ArrowUp), Some(KeyCode::Up));
        assert_eq!(KeyCode::from_egui(Key::Space), Some(KeyCode::Space));
        assert_eq!(KeyCode::from_egui(Key::Backslash), Some(KeyCode::Backslash));
    }

    #[test]
    fn key_stroke__java_string__format_and_parse() {
        assert_eq!(ctrl(KeyCode::C).to_java_string(), "ctrl C");
        assert_eq!(
            KeyStroke::new(KeyCode::H, Modifiers { alt: true, shift: true, ..Modifiers::NONE })
                .to_java_string(),
            "shift alt H"
        );
        assert_eq!(
            KeyStroke::new(
                KeyCode::Backspace,
                Modifiers { ctrl: true, shift: true, ..Modifiers::NONE }
            )
            .to_java_string(),
            "shift ctrl BACK_SPACE"
        );
        assert_eq!(
            KeyStroke::new(KeyCode::Q, Modifiers { meta: true, ..Modifiers::NONE })
                .to_java_string(),
            "meta Q"
        );
        assert_eq!(plain(KeyCode::F5).to_java_string(), "F5");

        assert_eq!(KeyStroke::from_java_string("ctrl C"), Some(ctrl(KeyCode::C)));
        assert_eq!(KeyStroke::from_java_string("control C"), Some(ctrl(KeyCode::C)));
        assert_eq!(
            KeyStroke::from_java_string("alt shift H"),
            Some(KeyStroke::new(
                KeyCode::H,
                Modifiers { alt: true, shift: true, ..Modifiers::NONE }
            ))
        );
        assert_eq!(
            KeyStroke::from_java_string("meta shift W"),
            Some(KeyStroke::new(
                KeyCode::W,
                Modifiers { meta: true, shift: true, ..Modifiers::NONE }
            ))
        );
        assert_eq!(KeyStroke::from_java_string("F5"), Some(plain(KeyCode::F5)));
        assert_eq!(KeyStroke::from_java_string(""), None);
        assert_eq!(KeyStroke::from_java_string("garbage"), None);
        assert_eq!(KeyStroke::from_java_string("ctrl C X"), None);
        assert_eq!(KeyStroke::from_java_string("pressed ctrl C"), None);

        // Round-trip строки Java.
        for code in all_codes() {
            for modifiers in
                [Modifiers::NONE, Modifiers { ctrl: true, alt: true, shift: true, meta: true }]
            {
                let stroke = KeyStroke::new(code, modifiers);
                let text = stroke.to_java_string();
                assert_eq!(KeyStroke::from_java_string(&text), Some(stroke), "{text}");
            }
        }
    }

    #[test]
    fn key_stroke__display__platform_modifier_order() {
        let stroke = KeyStroke::new(
            KeyCode::C,
            Modifiers { ctrl: true, alt: true, shift: true, meta: true },
        );
        assert_eq!(stroke.display_for_platform(false), "Shift+Ctrl+Meta+Alt+C");
        assert_eq!(stroke.display_for_platform(true), "Shift+Ctrl+Alt+Meta+C");
        assert_eq!(stroke.display(), stroke.display_for_platform(cfg!(target_os = "macos")));
        assert_eq!(format!("{stroke}"), stroke.display());
        assert_eq!(plain(KeyCode::F5).display(), "F5");
        assert_eq!(ctrl(KeyCode::C).display(), "Ctrl+C");
    }

    #[test]
    fn key_stroke__from_egui__modifiers_and_missing_key() {
        let stroke = KeyStroke::from_egui(Key::T, &egui_ctrl());
        assert_eq!(stroke, Some(ctrl(KeyCode::T)));
        assert_eq!(KeyStroke::from_egui(Key::F13, &egui_ctrl()), None);
        let meta = EguiModifiers { mac_cmd: true, ..EguiModifiers::default() };
        assert_eq!(
            KeyStroke::from_egui(Key::Q, &meta),
            Some(KeyStroke::new(KeyCode::Q, Modifiers { meta: true, ..Modifiers::NONE }))
        );
    }

    #[test]
    fn default_tables__all_actions_registered__and_platform_differences() {
        let registry = translator_registry();
        for macos in [false, true] {
            let (primary, alternate) = default_tables(macos);
            assert!(!primary.is_empty());
            for id in primary.keys().chain(alternate.keys()) {
                assert!(registry.is_action_exist(id), "{id} не зарегистрировано");
            }
        }
        let (generic, generic_alt) = default_tables(false);
        let (mac, mac_alt) = default_tables(true);
        assert_eq!(generic.get(&ActionId::generic("NewTab")), Some(&ctrl(KeyCode::T)));
        assert_eq!(
            mac.get(&ActionId::generic("NewTab")),
            Some(&KeyStroke::new(KeyCode::T, Modifiers { meta: true, ..Modifiers::NONE }))
        );
        assert_eq!(mac_alt.get(&ActionId::generic("NewTab")), Some(&ctrl(KeyCode::T)));
        assert_eq!(generic_alt.get(&ActionId::generic("GoToParent")), Some(&plain(KeyCode::Left)));
        assert_eq!(
            generic.get(&ActionId::generic("ToggleHiddenFiles")),
            Some(&KeyStroke::new(
                KeyCode::H,
                Modifiers { alt: true, shift: true, ..Modifiers::NONE }
            ))
        );
        // macOS наследует generic-умолчания для действий без переопределения.
        assert_eq!(
            mac.get(&ActionId::generic("ToggleHiddenFiles")),
            generic.get(&ActionId::generic("ToggleHiddenFiles"))
        );
    }

    #[test]
    fn action_keymap__platform_defaults__lookup_and_shortcuts() {
        let keymap = ActionKeymap::with_platform(false);
        let new_tab = ActionId::generic("NewTab");
        assert_eq!(keymap.accelerator(&new_tab), Some(ctrl(KeyCode::T)));
        assert_eq!(keymap.alternate_accelerator(&new_tab), None);
        assert!(keymap.does_action_have_shortcut(&new_tab));
        assert!(keymap.is_keystroke_registered(ctrl(KeyCode::T)));
        assert_eq!(keymap.registered_action_id_for_keystroke(ctrl(KeyCode::T)), Some(new_tab));
        assert_eq!(keymap.registered_action_id_for_keystroke(ctrl(KeyCode::F12)), None);
        assert!(!keymap.is_keystroke_registered(ctrl(KeyCode::F12)));
        let unknown = ActionId::generic("NoSuchAction");
        assert!(!keymap.does_action_have_shortcut(&unknown));
        assert_eq!(keymap.accelerator(&unknown), None);
        assert_eq!(keymap.alternate_accelerator(&unknown), None);
        assert_eq!(keymap.customized_actions(), Vec::new());
        // Альтернативный акселератор GoToParent — стрелка влево.
        let parent = ActionId::generic("GoToParent");
        assert_eq!(keymap.alternate_accelerator(&parent), Some(plain(KeyCode::Left)));
        assert_eq!(keymap.registered_action_id_for_keystroke(plain(KeyCode::Left)), Some(parent));
        assert_eq!(
            keymap.action_for_event(Key::T, &egui_ctrl()),
            Some(ActionId::generic("NewTab"))
        );
        assert_eq!(keymap.action_for_event(Key::F13, &egui_ctrl()), None);
    }

    #[test]
    fn action_keymap__current_platform_default__new_and_default() {
        let keymap = ActionKeymap::new();
        let default = ActionKeymap::default();
        let expected = if cfg!(target_os = "macos") {
            KeyStroke::new(KeyCode::T, Modifiers { meta: true, ..Modifiers::NONE })
        } else {
            ctrl(KeyCode::T)
        };
        assert_eq!(keymap.accelerator(&ActionId::generic("NewTab")), Some(expected));
        assert_eq!(default.accelerator(&ActionId::generic("NewTab")), Some(expected));
    }

    #[test]
    fn action_keymap__change_accelerators__customize_revert_and_noop() {
        let mut keymap = ActionKeymap::with_platform(false);
        let close_tab = ActionId::generic("CloseTab");
        let default_primary = keymap.accelerator(&close_tab);
        // No-op: значения совпадают с текущими.
        keymap.change_action_accelerators(&close_tab, default_primary, None);
        assert_eq!(keymap.customized_actions(), Vec::new());

        // Переназначение основного акселератора.
        keymap.change_action_accelerators(&close_tab, Some(ctrl(KeyCode::F11)), None);
        assert_eq!(keymap.accelerator(&close_tab), Some(ctrl(KeyCode::F11)));
        assert_eq!(keymap.customized_actions(), vec![close_tab.clone()]);
        assert_eq!(
            keymap.registered_action_id_for_keystroke(ctrl(KeyCode::F11)),
            Some(close_tab.clone())
        );

        // Только альтернативный акселератор: основной становится прежним.
        keymap.change_action_accelerators(&close_tab, None, Some(ctrl(KeyCode::F12)));
        assert_eq!(keymap.accelerator(&close_tab), Some(ctrl(KeyCode::F12)));
        assert_eq!(keymap.alternate_accelerator(&close_tab), None);

        // Возврат к умолчанию убирает действие из изменённых.
        keymap.change_action_accelerators(&close_tab, default_primary, None);
        assert_eq!(keymap.customized_actions(), Vec::new());
        assert_eq!(keymap.registered_action_id_for_keystroke(ctrl(KeyCode::F11)), None);
        assert_eq!(keymap.accelerator(&close_tab), default_primary);
    }

    #[test]
    fn action_keymap__conflict__previous_action_loses_primary_and_alternate() {
        let mut keymap = ActionKeymap::with_platform(false);
        let new_tab = ActionId::generic("NewTab");
        let close_tab = ActionId::generic("CloseTab");
        // Ctrl+T (основной акселератор NewTab) назначаем CloseTab.
        keymap.change_action_accelerators(&close_tab, Some(ctrl(KeyCode::T)), None);
        assert_eq!(keymap.accelerator(&close_tab), Some(ctrl(KeyCode::T)));
        assert_eq!(keymap.accelerator(&new_tab), None);
        assert!(keymap.does_action_have_shortcut(&close_tab));
        assert!(!keymap.does_action_have_shortcut(&new_tab));
        assert_eq!(
            keymap.registered_action_id_for_keystroke(ctrl(KeyCode::T)),
            Some(close_tab.clone())
        );
        assert!(keymap.customized_actions().contains(&new_tab));

        // Конфликт с альтернативным акселератором: GoToParent (alt Left).
        let go_to_parent = ActionId::generic("GoToParent");
        let select_next = ActionId::generic("SelectNextRow");
        let current_alt = keymap.alternate_accelerator(&go_to_parent).expect("alt Left");
        keymap.change_action_accelerators(&select_next, Some(current_alt), None);
        assert_eq!(keymap.accelerator(&go_to_parent), Some(plain(KeyCode::Backspace)));
        assert_eq!(keymap.alternate_accelerator(&go_to_parent), None);
        assert_eq!(keymap.accelerator(&select_next), Some(current_alt));
    }

    #[test]
    fn action_keymap__terminal_action__does_not_conflict_with_normal() {
        let mut keymap = ActionKeymap::with_platform(false);
        let new_tab = ActionId::generic("NewTab");
        let terminal = ActionId::terminal("TerminalAction");
        keymap.change_action_accelerators(&terminal, Some(ctrl(KeyCode::T)), None);
        // Терминальное действие не отбирает комбинацию у обычного и не
        // находится поиском по комбинации.
        assert_eq!(keymap.accelerator(&new_tab), Some(ctrl(KeyCode::T)));
        assert_eq!(keymap.registered_action_id_for_keystroke(ctrl(KeyCode::T)), Some(new_tab));
        let mut map = AcceleratorMap::default();
        map.put_accelerator(Some(&ctrl(KeyCode::T)), &terminal);
        assert_eq!(map.action_id(ctrl(KeyCode::T)), None);
        assert_eq!(map.accelerator_type(ctrl(KeyCode::T)), None);
    }

    #[test]
    fn accelerator_map__put_remove__same_type_replaced() {
        let mut map = AcceleratorMap::default();
        let first = ActionId::generic("Copy");
        let second = ActionId::generic("Move");
        map.put_accelerator(None, &first);
        assert!(map.action_id(ctrl(KeyCode::C)).is_none());
        map.put_accelerator(Some(&ctrl(KeyCode::C)), &first);
        assert_eq!(map.action_id(ctrl(KeyCode::C)), Some(first.clone()));
        assert_eq!(map.accelerator_type(ctrl(KeyCode::C)), Some(AcceleratorType::Primary));
        map.put_alternative_accelerator(Some(&ctrl(KeyCode::C)), &second);
        assert_eq!(map.action_id(ctrl(KeyCode::C)), Some(second.clone()));
        assert_eq!(map.accelerator_type(ctrl(KeyCode::C)), Some(AcceleratorType::Alternative));
        // remove убирает все комбинации действий того же типа.
        map.remove(None, &first);
        map.remove(Some(&ctrl(KeyCode::C)), &first);
        assert!(map.action_id(ctrl(KeyCode::C)).is_none());
        assert_eq!(map.accelerator_type(ctrl(KeyCode::C)), None);
    }

    #[test]
    fn action_keymap__xml__serialize_and_parse_roundtrip() {
        let registry = translator_registry();
        let mut keymap = ActionKeymap::with_platform(false);
        // Пустая карта: только корневой элемент.
        let empty = keymap.to_xml();
        assert!(empty.starts_with("<keymap version=\""));
        assert!(empty.contains("</keymap>"));
        let parsed = ActionKeymap::parse_xml(&empty, &registry);
        assert_eq!(parsed.entries, Vec::new());
        assert!(!parsed.modified);

        // Переназначенное действие попадает в файл и восстанавливается.
        let close_tab = ActionId::generic("CloseTab");
        keymap.change_action_accelerators(&close_tab, Some(ctrl(KeyCode::F11)), None);
        let xml = keymap.to_xml();
        assert!(xml.contains("<action id=\"CloseTab\" keystroke=\"ctrl F11\"/>"), "{xml}");
        let parsed = ActionKeymap::parse_xml(&xml, &registry);
        assert!(!parsed.modified);
        assert_eq!(
            parsed.entries,
            vec![KeymapEntry {
                action_id: close_tab.clone(),
                primary: Some(ctrl(KeyCode::F11)),
                alternate: None,
            }]
        );
        let mut restored = ActionKeymap::with_platform(false);
        restored.load_entries(&parsed.entries);
        assert_eq!(restored.accelerator(&close_tab), Some(ctrl(KeyCode::F11)));
        assert_eq!(restored.customized_actions(), vec![close_tab]);

        // Альтернативный акселератор пишется и читается.
        let new_tab = ActionId::generic("NewTab");
        keymap.change_action_accelerators(
            &new_tab,
            Some(ctrl(KeyCode::F11)),
            Some(ctrl(KeyCode::F12)),
        );
        let xml = keymap.to_xml();
        assert!(xml.contains("alt_keystroke=\"ctrl F12\""), "{xml}");
        let parsed = ActionKeymap::parse_xml(&xml, &registry);
        let entry = parsed.entries.iter().find(|entry| entry.action_id == new_tab).expect("NewTab");
        assert_eq!(entry.primary, Some(ctrl(KeyCode::F11)));
        assert_eq!(entry.alternate, Some(ctrl(KeyCode::F12)));
    }

    #[test]
    fn action_keymap__parse_xml__quirks_and_broken_entries() {
        let registry = translator_registry();
        let xml = r#"
            <keymap version="0.0.1">
                <action id="Copy" keystroke="ctrl C" alt_keystroke="meta C"/>
                <action id="Unknown" keystroke="ctrl U"/>
                <action class="com.mucommander.ui.action.impl.OpenAction" keystroke="ENTER"/>
                <action keystroke="ctrl X"/>
                <action id="Move" alt_keystroke="ctrl M"/>
                <action id="Delete" keystroke="not a key"/>
                <action id="Rename"/>
            </keymap>
        "#;
        let parsed = ActionKeymap::parse_xml(xml, &registry);
        assert!(parsed.modified);
        let ids: Vec<String> = parsed.entries.iter().map(|e| e.action_id.id().to_owned()).collect();
        assert_eq!(ids, vec!["Copy", "Open", "Move", "Delete", "Rename"]);
        let copy = &parsed.entries[0];
        assert_eq!(copy.primary, Some(ctrl(KeyCode::C)));
        assert_eq!(
            copy.alternate,
            Some(KeyStroke::new(KeyCode::C, Modifiers { meta: true, ..Modifiers::NONE }))
        );
        // class → id через extrapolateId.
        assert_eq!(parsed.entries[1].primary, Some(plain(KeyCode::Enter)));
        // Альтернативный без основного становится основным.
        assert_eq!(parsed.entries[2].primary, Some(ctrl(KeyCode::M)));
        assert_eq!(parsed.entries[2].alternate, None);
        // Неразбираемый акселератор игнорируется.
        assert_eq!(parsed.entries[3].primary, None);
        assert_eq!(parsed.entries[4].primary, None);
        // Без атрибута id/class запись пропускается; тег без закрытия — стоп.
        let truncated = ActionKeymap::parse_xml("<keymap><action id=\"Copy\"", &registry);
        assert_eq!(truncated.entries, Vec::new());
        assert!(!truncated.modified);
    }

    #[test]
    fn xml_helpers__attribute_scan_and_escape() {
        assert_eq!(
            find_attribute(" id=\"Copy\" keystroke=\"ctrl C\"", "id").as_deref(),
            Some("Copy")
        );
        assert_eq!(
            find_attribute(" id=\"Copy\" keystroke=\"ctrl C\"", "keystroke").as_deref(),
            Some("ctrl C")
        );
        // «keystroke» внутри «alt_keystroke» не принимается за одноимённый атрибут.
        assert_eq!(
            find_attribute(" alt_keystroke=\"ctrl L\" keystroke=\"ctrl K\"", "keystroke")
                .as_deref(),
            Some("ctrl K")
        );
        assert_eq!(find_attribute(" id=\"Copy\"", "missing"), None);
        assert_eq!(find_attribute("", "id"), None);
        assert_eq!(escape_xml("a&b<c>d\"e"), "a&amp;b&lt;c&gt;d&quot;e");
        assert_eq!(escape_xml("plain"), "plain");
    }

    #[test]
    fn same_type__terminal_vs_generic__only_same_kind_conflicts() {
        let generic = ActionId::generic("Copy");
        let command = ActionId::command("OpenWith_x");
        let terminal = ActionId::terminal("TerminalAction");
        assert!(same_type(&generic, &command));
        assert!(same_type(&terminal, &terminal));
        assert!(!same_type(&generic, &terminal));
        assert!(!same_type(&terminal, &generic));
    }
}
