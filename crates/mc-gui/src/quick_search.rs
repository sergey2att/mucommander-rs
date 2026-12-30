//! Быстрый поиск по именам файлов в файловой таблице.
//!
//! Порт `ui/quicksearch/QuickSearch.java` и внутреннего
//! `FileTableQuickSearch` из `FileTable.java` (Java-оригинал, коммит
//! `cb3d4df`):
//!
//! - поиск начинается с любого допустимого печатного символа без Ctrl/⌘;
//! - Backspace удаляет последний символ (по пустой строке завершает поиск),
//!   Esc завершает сразу, Up/Down переходят к предыдущему/следующему
//!   совпадению;
//! - совпадения ранжируются: начало строки с тем же регистром, начало без
//!   учёта регистра, вхождение с тем же регистром, вхождение без учёта
//!   регистра (`getBestMatch`);
//! - таймаут бездействия (умолчание `file_table.quick_search_timeout` = 2 с)
//!   завершает поиск. В порте нет фонового потока: таймаут проверяется по
//!   `Instant` на кадре (`tick`) — R2.

use std::time::{Duration, Instant};

use egui::Modifiers;

/// Умолчание таймаута быстрого поиска (`defaults::QUICK_SEARCH_TIMEOUT`, 2 с).
pub const DEFAULT_QUICK_SEARCH_TIMEOUT: Duration = Duration::from_secs(2);

/// Действие, которое нужно выполнить после обработки клавиши быстрого поиска.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuickSearchAction {
    /// Клавиша не изменила состояние поиска.
    None,
    /// Строка поиска изменилась — искать лучшее совпадение с начала таблицы.
    BestMatch,
    /// Перейти к следующему совпадению (вниз).
    NextMatch,
    /// Перейти к предыдущему совпадению (вверх).
    PreviousMatch,
    /// Поиск завершён (Esc или Backspace по пустой строке).
    Stopped,
}

/// Состояние быстрого поиска одной панели.
#[derive(Debug, Clone)]
pub struct QuickSearch {
    search_string: String,
    active: bool,
    last_change: Option<Instant>,
    timeout: Duration,
}

impl QuickSearch {
    /// Создать поиск с заданным таймаутом бездействия.
    #[must_use]
    pub const fn new(timeout: Duration) -> Self {
        Self { search_string: String::new(), active: false, last_change: None, timeout }
    }

    /// Таймаут бездействия.
    #[must_use]
    pub const fn timeout(&self) -> Duration {
        self.timeout
    }

    /// Текущая строка поиска.
    #[must_use]
    pub fn search_string(&self) -> &str {
        &self.search_string
    }

    /// Активен ли быстрый поиск.
    #[must_use]
    pub const fn is_active(&self) -> bool {
        self.active
    }

    /// Время последнего изменения строки поиска (для проверок и тестов).
    #[must_use]
    pub const fn last_change(&self) -> Option<Instant> {
        self.last_change
    }

    /// Начать поиск: сбросить строку и запомнить момент старта
    /// (`QuickSearch.start`).
    pub fn start(&mut self, now: Instant) {
        if !self.active {
            self.search_string.clear();
            self.active = true;
            self.last_change = Some(now);
        }
    }

    /// Остановить поиск (`QuickSearch.stop`); строка сохраняется до
    /// следующего [`Self::start`], как в Java.
    pub const fn stop(&mut self) {
        self.active = false;
    }

    /// Совпадает ли `candidate` с текущей строкой поиска
    /// (`QuickSearch.matches`): подстрока без учёта регистра.
    #[must_use]
    pub fn matches(&self, candidate: &str) -> bool {
        self.active && candidate.to_lowercase().contains(&self.search_string.to_lowercase())
    }

    /// Допустим ли символ для быстрого поиска (`isValidQuickSearchInput`):
    /// без Ctrl/⌘, Alt — только с буквой, печатный символ.
    #[must_use]
    pub fn is_valid_character(ch: char, modifiers: &Modifiers) -> bool {
        if modifiers.ctrl || modifiers.mac_cmd || modifiers.command {
            return false;
        }
        if modifiers.alt && !ch.is_alphabetic() {
            return false;
        }
        let code = u32::from(ch);
        code >= 32 && code != 127
    }

    /// Добавить символ в строку поиска, при необходимости начав поиск.
    pub fn append_char(&mut self, ch: char, now: Instant) {
        self.start(now);
        self.search_string.push(ch);
        self.last_change = Some(now);
    }

    /// Удалить последний символ (`removeLastCharacterFromSearchString`); по
    /// пустой строке завершает поиск (как `keyReleased` в Java).
    pub fn backspace(&mut self, now: Instant) -> QuickSearchAction {
        if !self.active {
            return QuickSearchAction::None;
        }
        if self.search_string.is_empty() {
            self.stop();
            return QuickSearchAction::Stopped;
        }
        self.search_string.pop();
        self.last_change = Some(now);
        QuickSearchAction::BestMatch
    }

    /// Отменить поиск по Esc.
    pub const fn escape(&mut self) -> QuickSearchAction {
        if !self.active {
            return QuickSearchAction::None;
        }
        self.stop();
        QuickSearchAction::Stopped
    }

    /// Перейти к следующему/предыдущему совпадению (Up/Down).
    pub const fn move_match(&mut self, descending: bool, now: Instant) -> QuickSearchAction {
        if !self.active {
            return QuickSearchAction::None;
        }
        self.last_change = Some(now);
        if descending { QuickSearchAction::NextMatch } else { QuickSearchAction::PreviousMatch }
    }

    /// Проверить таймаут бездействия; `true`, если поиск был остановлен.
    pub fn tick(&mut self, now: Instant) -> bool {
        if !self.active || self.timeout.is_zero() {
            return false;
        }
        let expired = self
            .last_change
            .is_some_and(|changed| now.saturating_duration_since(changed) >= self.timeout);
        if expired {
            self.stop();
        }
        expired
    }

    /// Найти лучшее (или первое в направлении) совпадение строки поиска.
    ///
    /// `start_row` — индекс строки, с которой начинается просмотр,
    /// `descending` — идти в сторону увеличения индекса (вниз), `find_best_match`
    /// — просматривать все строки ради лучшего совпадения. Возвращает `None`,
    /// если поиск не активен, строка пуста или совпадений нет.
    #[must_use]
    pub fn find_match<'a>(
        &self,
        start_row: isize,
        descending: bool,
        find_best_match: bool,
        count: usize,
        item: impl Fn(usize) -> &'a str,
    ) -> Option<usize> {
        if !self.active || self.search_string.is_empty() {
            return None;
        }
        let search = self.search_string.as_str();
        let search_lower = search.to_lowercase();
        let search_len = search.chars().count();
        let mut starts_with_case = None;
        let mut starts_with_no_case = None;
        let mut contains_case = None;
        let mut contains_no_case = None;

        let step = if descending { 1 } else { -1 };
        let mut index = start_row;
        while index >= 0 && index.cast_unsigned() < count {
            if !find_best_match
                && (starts_with_case.is_some()
                    || starts_with_no_case.is_some()
                    || contains_case.is_some()
                    || contains_no_case.is_some())
            {
                break;
            }
            let row = index.cast_unsigned();
            let candidate = item(row);
            let candidate_len = candidate.chars().count();
            'checks: {
                if candidate_len < search_len {
                    break 'checks;
                }
                if candidate.starts_with(search) {
                    starts_with_case = Some(row);
                    break 'checks;
                }
                if starts_with_no_case.is_some() {
                    break 'checks;
                }
                let candidate_lower = candidate.to_lowercase();
                if candidate_lower.starts_with(&search_lower) {
                    starts_with_no_case = Some(row);
                }
                if candidate_len == search_len || contains_case.is_some() {
                    break 'checks;
                }
                if candidate.contains(search) {
                    contains_case = Some(row);
                    break 'checks;
                }
                if contains_no_case.is_some() {
                    break 'checks;
                }
                if candidate_lower.contains(&search_lower) {
                    contains_no_case = Some(row);
                }
            }
            if starts_with_case.is_some() {
                break;
            }
            index += step;
        }

        starts_with_case.or(starts_with_no_case).or(contains_case).or(contains_no_case)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn search(text: &str) -> QuickSearch {
        let mut quick = QuickSearch::new(DEFAULT_QUICK_SEARCH_TIMEOUT);
        let now = Instant::now();
        for ch in text.chars() {
            quick.append_char(ch, now);
        }
        quick
    }

    #[test]
    fn new__initial_state__inactive_empty() {
        let quick = QuickSearch::new(Duration::from_secs(2));
        assert!(!quick.is_active());
        assert_eq!(quick.search_string(), "");
        assert_eq!(quick.timeout(), Duration::from_secs(2));
        assert!(quick.last_change().is_none());
    }

    #[test]
    fn start_stop__state_transitions__match_java() {
        let mut quick = QuickSearch::new(DEFAULT_QUICK_SEARCH_TIMEOUT);
        let t0 = Instant::now();
        quick.append_char('a', t0);
        assert!(quick.is_active());
        assert_eq!(quick.last_change(), Some(t0));
        quick.stop();
        assert!(!quick.is_active());
        assert_eq!(quick.search_string(), "a");
        quick.start(t0);
        assert_eq!(quick.search_string(), "");
        assert_eq!(quick.last_change(), Some(t0));
    }

    #[test]
    fn matches__active_and_inactive__case_insensitive_contains() {
        let mut quick = QuickSearch::new(DEFAULT_QUICK_SEARCH_TIMEOUT);
        let now = Instant::now();
        quick.append_char('T', now);
        quick.append_char('X', now);
        assert!(quick.matches("notes.TXT"));
        assert!(!quick.matches("readme.md"));
        quick.stop();
        assert!(!quick.matches("notes.TXT"));
    }

    #[test]
    fn is_valid_character__modifiers_and_controls__java_rules() {
        assert!(QuickSearch::is_valid_character('a', &Modifiers::NONE));
        assert!(QuickSearch::is_valid_character(' ', &Modifiers::NONE));
        assert!(!QuickSearch::is_valid_character('\u{7f}', &Modifiers::NONE));
        assert!(!QuickSearch::is_valid_character('\u{1}', &Modifiers::NONE));
        assert!(!QuickSearch::is_valid_character(
            'a',
            &Modifiers { ctrl: true, ..Modifiers::NONE }
        ));
        assert!(!QuickSearch::is_valid_character(
            'a',
            &Modifiers { command: true, ..Modifiers::NONE }
        ));
        assert!(!QuickSearch::is_valid_character(
            'a',
            &Modifiers { mac_cmd: true, ..Modifiers::NONE }
        ));
        assert!(QuickSearch::is_valid_character('ą', &Modifiers { alt: true, ..Modifiers::NONE }));
        assert!(!QuickSearch::is_valid_character('1', &Modifiers { alt: true, ..Modifiers::NONE }));
    }

    #[test]
    fn backspace__empty_and_non_empty__removes_or_stops() {
        let mut quick = QuickSearch::new(DEFAULT_QUICK_SEARCH_TIMEOUT);
        let now = Instant::now();
        assert_eq!(quick.backspace(now), QuickSearchAction::None);
        quick.append_char('a', now);
        quick.append_char('b', now);
        let later = now + Duration::from_millis(1);
        assert_eq!(quick.backspace(later), QuickSearchAction::BestMatch);
        assert_eq!(quick.search_string(), "a");
        assert_eq!(quick.last_change(), Some(later));
        assert_eq!(quick.backspace(later), QuickSearchAction::BestMatch);
        assert_eq!(quick.search_string(), "");
        assert_eq!(quick.backspace(later), QuickSearchAction::Stopped);
        assert!(!quick.is_active());
    }

    #[test]
    fn escape_move_match__inactive__none() {
        let mut quick = QuickSearch::new(DEFAULT_QUICK_SEARCH_TIMEOUT);
        let now = Instant::now();
        assert_eq!(quick.escape(), QuickSearchAction::None);
        assert_eq!(quick.move_match(true, now), QuickSearchAction::None);
        assert_eq!(quick.move_match(false, now), QuickSearchAction::None);
    }

    #[test]
    fn escape_and_move_match__active__stop_and_direction() {
        let mut quick = search("ab");
        let now = Instant::now();
        assert_eq!(quick.move_match(true, now), QuickSearchAction::NextMatch);
        assert_eq!(quick.move_match(false, now), QuickSearchAction::PreviousMatch);
        assert_eq!(quick.escape(), QuickSearchAction::Stopped);
        assert!(!quick.is_active());
    }

    #[test]
    fn tick__elapsed_and_zero_timeout__stops_only_when_due() {
        let now = Instant::now();
        let mut quick = QuickSearch::new(Duration::from_millis(10));
        quick.append_char('a', now);
        assert!(!quick.tick(now + Duration::from_millis(9)));
        assert!(quick.is_active());
        assert!(quick.tick(now + Duration::from_millis(10)));
        assert!(!quick.is_active());
        assert!(!quick.tick(now + Duration::from_millis(100)));

        let mut no_timeout = QuickSearch::new(Duration::ZERO);
        no_timeout.append_char('a', now);
        assert!(!no_timeout.tick(now + Duration::from_secs(100)));
        assert!(no_timeout.is_active());
    }

    #[test]
    fn find_match__empty_or_inactive__none() {
        let now = Instant::now();
        let mut quick = QuickSearch::new(DEFAULT_QUICK_SEARCH_TIMEOUT);
        let names = ["alpha", "beta"];
        let lookup = |index: usize| names[index];
        assert_eq!(lookup(0), "alpha");
        assert_eq!(quick.find_match(0, true, true, 2, lookup), None);
        quick.append_char('a', now);
        quick.stop();
        assert_eq!(quick.find_match(0, true, true, 2, lookup), None);
    }

    #[test]
    fn find_match__priority_order__matches_java() {
        let names = ["beta", "Alpha", "xalpha", "XAlpha"];
        let lookup = |index: usize| names[index];
        let quick = search("al");
        // Начало с тем же регистром отсутствует, начало без регистра — Alpha.
        assert_eq!(quick.find_match(0, true, true, 4, lookup), Some(1));
        let quick = search("Alpha");
        // Точное начало с тем же регистром.
        assert_eq!(quick.find_match(0, true, true, 4, lookup), Some(1));
        let quick = search("lph");
        // Вхождение с тем же регистром — "Alpha" (индекс 1) раньше XAlpha?
        // "XAlpha" содержит "Alpha" с тем же регистром, но "Alpha" не начинает с "lph".
        assert_eq!(quick.find_match(0, true, true, 4, lookup), Some(1));
        let quick = search("ALPHA");
        assert_eq!(quick.find_match(0, true, true, 4, lookup), Some(1));
    }

    #[test]
    fn find_match__contains_without_case_and_short_items__best_effort() {
        let names = ["ab", "xxZZ", "ZZab"];
        let lookup = |index: usize| names[index];
        let quick = search("zz");
        // "xxZZ" — вхождение без учёта регистра, "ZZab" начинает без регистра.
        assert_eq!(quick.find_match(0, true, true, 3, lookup), Some(2));
        // Строки короче строки поиска пропускаются.
        assert_eq!(quick.find_match(0, true, true, 3, |i| ["a", "b", "c"][i]), None);
        // Точное совпадение длины без вхождения.
        let quick = search("abcd");
        assert_eq!(quick.find_match(0, true, true, 2, |i| ["abcd", "abce"][i]), Some(0));
    }

    #[test]
    fn find_match__direction_and_first_only() {
        let names = ["Alpha", "beta", "xxxx", "alpha2"];
        let lookup = |index: usize| names[index];
        let quick = search("a");
        // С начала вниз первое совпадение без лучшего — Alpha? Есть лучшее Gamma? нет.
        assert_eq!(quick.find_match(0, true, false, 4, lookup), Some(0));
        // С индекса 2 вниз без лучшего — ближайшее совпадение "alpha2".
        assert_eq!(quick.find_match(2, true, false, 4, lookup), Some(3));
        // Вверх с индекса 2 находит "beta" (содержит 'a' без учёта регистра).
        assert_eq!(quick.find_match(2, false, false, 4, lookup), Some(1));
        // Выход за границы.
        assert_eq!(quick.find_match(4, true, true, 4, lookup), None);
        assert_eq!(quick.find_match(-1, false, true, 4, lookup), None);
    }
}
