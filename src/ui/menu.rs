use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent};
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::text::{Line, Span};
use ratatui::widgets::{List, ListItem, ListState, Paragraph};

use super::chrome::hint;
use super::input::Input;
use super::theme;
use crate::app::Hint;

pub(crate) const FILTER_HINTS: [Hint; 2] = [hint("enter", "apply"), hint("esc", "clear")];

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Item<V> {
    pub(crate) label: Line<'static>,
    pub(crate) value: V,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Action<V> {
    pub(crate) key: char,
    pub(crate) label: &'static str,
    pub(crate) value: V,
}

#[derive(Debug, Clone, Copy)]
pub(crate) enum Heading<'a> {
    Counted(&'a str),
    Plain(&'a str),
}

#[derive(Debug)]
pub(crate) struct Menu<V> {
    heading: String,
    counted: bool,
    empty_text: String,
    items: Vec<Item<V>>,
    actions: Vec<Action<V>>,
    filter: Input,
    filtering: bool,
    selected: usize,
    page: usize,
    offset: usize,
}

impl<V: Clone + PartialEq> Menu<V> {
    pub(crate) fn new(heading: Heading<'_>, empty_text: &str, actions: Vec<Action<V>>) -> Self {
        Self {
            heading: match heading {
                Heading::Counted(text) | Heading::Plain(text) => text.to_owned(),
            },
            counted: matches!(heading, Heading::Counted(_)),
            empty_text: empty_text.to_owned(),
            items: Vec::new(),
            actions,
            filter: Input::default(),
            filtering: false,
            selected: 0,
            page: 1,
            offset: 0,
        }
    }

    pub(crate) const fn is_filtering(&self) -> bool {
        self.filtering
    }

    #[cfg(test)]
    pub(crate) const fn item_count(&self) -> usize {
        self.items.len()
    }

    /// Replaces the items and keeps the selection on the same value when it is still there.
    pub(crate) fn set_items(&mut self, items: Vec<Item<V>>) {
        let previous = if self.items.is_empty() {
            None
        } else {
            self.selected_value().cloned()
        };
        self.items = items;
        self.selected = previous
            .and_then(|value| self.position_of(&value))
            .unwrap_or(self.selected)
            .min(self.last_row());
    }

    fn visible_items(&self) -> Vec<&Item<V>> {
        let needle = self.filter.text().to_lowercase();
        self.items
            .iter()
            .filter(|item| item.label.to_string().to_lowercase().contains(&needle))
            .collect()
    }

    fn last_row(&self) -> usize {
        self.visible_items()
            .len()
            .saturating_add(self.actions.len())
            .saturating_sub(1)
    }

    pub(crate) fn selected_value(&self) -> Option<&V> {
        let items = self.visible_items();
        items.get(self.selected).map_or_else(
            || {
                self.actions
                    .get(self.selected.saturating_sub(items.len()))
                    .map(|action| &action.value)
            },
            |item| Some(&item.value),
        )
    }

    fn position_of(&self, value: &V) -> Option<usize> {
        let items = self.visible_items();
        let in_items = items.iter().position(|item| item.value == *value);
        in_items.or_else(|| {
            let action = self.actions.iter().position(|a| a.value == *value)?;
            Some(items.len().saturating_add(action))
        })
    }

    /// Returns the value the user chose, if this key chose one.
    pub(crate) fn on_key(&mut self, key: KeyEvent) -> Option<V> {
        if self.filtering {
            self.on_filter_key(key);
            return None;
        }
        match key.code {
            KeyCode::Char('/') => self.filtering = true,
            KeyCode::Char(c) if self.actions.iter().any(|action| action.key == c) => {
                return self
                    .actions
                    .iter()
                    .find(|action| action.key == c)
                    .map(|action| action.value.clone());
            }
            KeyCode::Enter => return self.selected_value().cloned(),
            KeyCode::Char('k') => self.move_up(1),
            KeyCode::Char('j') => self.move_down(1),
            code => self.jump(code),
        }
        None
    }

    fn on_filter_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Enter => self.filtering = false,
            KeyCode::Esc => {
                self.filtering = false;
                self.filter.clear();
                self.selected = 0;
            }
            KeyCode::Up | KeyCode::Down | KeyCode::PageUp | KeyCode::PageDown => {
                self.jump(key.code);
            }
            _ => {
                if self.filter.on_key(key) {
                    self.selected = 0;
                }
            }
        }
    }

    fn jump(&mut self, code: KeyCode) {
        match code {
            KeyCode::Up => self.move_up(1),
            KeyCode::Down => self.move_down(1),
            KeyCode::PageUp => self.move_up(self.page),
            KeyCode::PageDown => self.move_down(self.page),
            KeyCode::Home => self.selected = 0,
            KeyCode::End => self.selected = self.last_row(),
            _ => {}
        }
    }

    const fn move_up(&mut self, rows: usize) {
        self.selected = self.selected.saturating_sub(rows);
    }

    fn move_down(&mut self, rows: usize) {
        self.selected = self.selected.saturating_add(rows).min(self.last_row());
    }

    fn notice(&self) -> Option<&str> {
        if self.items.is_empty() {
            Some(&self.empty_text)
        } else if self.visible_items().is_empty() {
            Some("No matches")
        } else {
            None
        }
    }

    fn heading_line(&self, visible: usize) -> Line<'static> {
        if !self.counted {
            return Line::styled(format!("  {}", self.heading), theme::HEADER);
        }
        let total = self.items.len();
        let count = if visible == total {
            total.to_string()
        } else {
            format!("{visible} of {total}")
        };
        Line::styled(format!("  {} ({count})", self.heading), theme::HEADER)
    }

    fn filter_line(&self) -> Line<'static> {
        if self.filtering {
            return self.filter.line("/ ");
        }
        Line::from(vec![
            Span::styled("/ ", theme::KEY_HINT),
            Span::raw(self.filter.text().to_owned()),
        ])
    }

    pub(crate) fn draw(&mut self, frame: &mut Frame<'_>, area: Rect) {
        let item_count = self.visible_items().len();
        let notice = self.notice().map(|text| format!("  {text}"));
        let show_filter = self.filtering || !self.filter.is_empty();
        let selectable = item_count > 0 || !self.actions.is_empty();
        let [filter_height, notice_height, heading_height] = fit_fixed_rows_by_priority(
            area.height.saturating_sub(u16::from(selectable)),
            [show_filter, notice.is_some(), true],
        );
        let [filter_area, heading_area, notice_area, list_area] = Layout::vertical([
            Constraint::Length(filter_height),
            Constraint::Length(heading_height),
            Constraint::Length(notice_height),
            Constraint::Min(0),
        ])
        .areas(area);
        self.page = usize::from(list_area.height).max(1);

        if show_filter {
            frame.render_widget(Paragraph::new(self.filter_line()), filter_area);
        }
        frame.render_widget(Paragraph::new(self.heading_line(item_count)), heading_area);
        if let Some(text) = notice {
            frame.render_widget(Paragraph::new(Line::styled(text, theme::DIM)), notice_area);
        }

        let mut rows: Vec<ListItem<'static>> = self
            .visible_items()
            .iter()
            .map(|item| ListItem::new(item.label.clone()))
            .collect();
        let section_rows = if self.actions.is_empty() { 0 } else { 2 };
        if section_rows > 0 {
            rows.push(ListItem::new(Line::raw("")));
            rows.push(ListItem::new(Line::styled("Actions", theme::HEADER)));
        }
        rows.extend(self.actions.iter().map(|action| {
            ListItem::new(Line::from(vec![
                Span::styled(format!("[{}]", action.key), theme::KEY_HINT),
                Span::raw(format!(" {}", action.label)),
            ]))
        }));
        let row = if self.selected >= item_count {
            self.selected.saturating_add(section_rows)
        } else {
            self.selected
        };
        let list = List::new(rows)
            .highlight_style(theme::SELECTED)
            .highlight_symbol("> ");
        let mut state = ListState::default()
            .with_offset(self.offset)
            .with_selected(selectable.then_some(row));
        frame.render_stateful_widget(list, list_area, &mut state);
        self.offset = state.offset();
    }
}

fn fit_fixed_rows_by_priority(room: u16, wanted: [bool; 3]) -> [u16; 3] {
    let mut left = room;
    wanted.map(|wants| {
        let taken = u16::from(wants).min(left);
        left = left.saturating_sub(taken);
        taken
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::testing::{key, render_frame};

    fn item(name: &str) -> Item<String> {
        Item {
            label: Line::from(name.to_owned()),
            value: name.to_owned(),
        }
    }

    fn menu(names: &[&str]) -> Menu<String> {
        let mut menu = Menu::new(
            Heading::Counted("Things"),
            "Nothing here",
            vec![Action {
                key: 'o',
                label: "Open in AWS console",
                value: "open".to_owned(),
            }],
        );
        menu.set_items(names.iter().map(|name| item(name)).collect());
        menu
    }

    fn press(menu: &mut Menu<String>, code: KeyCode) -> Option<String> {
        menu.on_key(key(code))
    }

    fn type_text(menu: &mut Menu<String>, text: &str) {
        for c in text.chars() {
            press(menu, KeyCode::Char(c));
        }
    }

    fn render(menu: &mut Menu<String>, width: u16, height: u16) -> String {
        render_frame(width, height, |frame| menu.draw(frame, frame.area()))
    }

    #[test]
    fn enter_chooses_the_selected_item() {
        let mut menu = menu(&["alpha", "beta"]);
        press(&mut menu, KeyCode::Down);
        assert_eq!(press(&mut menu, KeyCode::Enter), Some("beta".to_owned()));
    }

    #[test]
    fn arrows_and_vim_keys_move_and_stop_at_the_ends() {
        let mut menu = menu(&["alpha", "beta"]);
        press(&mut menu, KeyCode::Up);
        press(&mut menu, KeyCode::Char('k'));
        assert_eq!(press(&mut menu, KeyCode::Enter), Some("alpha".to_owned()));
        for code in [KeyCode::Down, KeyCode::Char('j'), KeyCode::Char('j')] {
            press(&mut menu, code);
        }
        assert_eq!(press(&mut menu, KeyCode::Enter), Some("open".to_owned()));
    }

    #[test]
    fn home_end_and_page_keys_jump() {
        let names: Vec<String> = (0..30).map(|n| format!("item-{n:02}")).collect();
        let refs: Vec<&str> = names.iter().map(String::as_str).collect();
        let mut menu = menu(&refs);
        render(&mut menu, 30, 10);
        press(&mut menu, KeyCode::End);
        assert_eq!(press(&mut menu, KeyCode::Enter), Some("open".to_owned()));
        press(&mut menu, KeyCode::Home);
        assert_eq!(press(&mut menu, KeyCode::Enter), Some("item-00".to_owned()));
        press(&mut menu, KeyCode::PageDown);
        assert_eq!(press(&mut menu, KeyCode::Enter), Some("item-09".to_owned()));
        press(&mut menu, KeyCode::PageUp);
        assert_eq!(press(&mut menu, KeyCode::Enter), Some("item-00".to_owned()));
    }

    #[test]
    fn an_action_key_chooses_the_action_without_moving() {
        let mut menu = menu(&["alpha"]);
        assert_eq!(
            press(&mut menu, KeyCode::Char('o')),
            Some("open".to_owned())
        );
        assert_eq!(press(&mut menu, KeyCode::Enter), Some("alpha".to_owned()));
    }

    #[test]
    fn enter_on_the_action_row_chooses_the_action() {
        let mut menu = menu(&["alpha"]);
        press(&mut menu, KeyCode::Down);
        assert_eq!(press(&mut menu, KeyCode::Enter), Some("open".to_owned()));
    }

    #[test]
    fn an_empty_menu_still_offers_its_actions() {
        let mut menu = menu(&[]);
        assert_eq!(press(&mut menu, KeyCode::Enter), Some("open".to_owned()));
    }

    #[test]
    fn a_menu_without_rows_chooses_nothing() {
        let mut menu: Menu<String> = Menu::new(Heading::Counted("Things"), "none", Vec::new());
        assert_eq!(press(&mut menu, KeyCode::Enter), None);
        assert_eq!(press(&mut menu, KeyCode::Char('x')), None);
    }

    #[test]
    fn slash_filters_by_case_insensitive_substring() {
        let mut menu = menu(&["Web-API", "worker", "database"]);
        press(&mut menu, KeyCode::Char('/'));
        assert!(menu.is_filtering());
        type_text(&mut menu, "WE");
        assert_eq!(press(&mut menu, KeyCode::Enter), None);
        assert!(!menu.is_filtering());
        assert_eq!(press(&mut menu, KeyCode::Enter), Some("Web-API".to_owned()));
        press(&mut menu, KeyCode::Down);
        assert_eq!(
            press(&mut menu, KeyCode::Enter),
            Some("open".to_owned()),
            "only one item matches, so the next row is the action"
        );
    }

    #[test]
    fn keys_go_to_the_filter_while_it_is_focused() {
        let mut menu = menu(&["jobs", "ok"]);
        press(&mut menu, KeyCode::Char('/'));
        assert_eq!(press(&mut menu, KeyCode::Char('o')), None);
        assert_eq!(press(&mut menu, KeyCode::Char('j')), None);
        assert!(menu.is_filtering());
        assert_eq!(press(&mut menu, KeyCode::Char('/')), None);
        press(&mut menu, KeyCode::Enter);
        press(&mut menu, KeyCode::Home);
        assert_eq!(press(&mut menu, KeyCode::Enter), Some("open".to_owned()));
    }

    #[test]
    fn arrows_move_while_the_filter_is_focused() {
        let mut menu = menu(&["alpha", "beta"]);
        press(&mut menu, KeyCode::Char('/'));
        press(&mut menu, KeyCode::Down);
        press(&mut menu, KeyCode::Enter);
        assert_eq!(press(&mut menu, KeyCode::Enter), Some("beta".to_owned()));
    }

    #[test]
    fn esc_clears_the_filter_and_unfocuses_it() {
        let mut menu = menu(&["alpha", "beta"]);
        press(&mut menu, KeyCode::Char('/'));
        type_text(&mut menu, "beta");
        press(&mut menu, KeyCode::Esc);
        assert!(!menu.is_filtering());
        assert_eq!(press(&mut menu, KeyCode::Enter), Some("alpha".to_owned()));
        press(&mut menu, KeyCode::Down);
        assert_eq!(press(&mut menu, KeyCode::Enter), Some("beta".to_owned()));
    }

    #[test]
    fn actions_stay_selectable_when_nothing_matches() {
        let mut menu = menu(&["alpha"]);
        press(&mut menu, KeyCode::Char('/'));
        type_text(&mut menu, "zzz");
        press(&mut menu, KeyCode::Enter);
        assert_eq!(press(&mut menu, KeyCode::Enter), Some("open".to_owned()));
    }

    #[test]
    fn the_selection_survives_a_reload_when_the_row_still_exists() {
        let mut menu = menu(&["alpha", "beta", "gamma"]);
        press(&mut menu, KeyCode::Char('j'));
        press(&mut menu, KeyCode::Char('j'));
        menu.set_items(vec![item("gamma"), item("alpha")]);
        assert_eq!(press(&mut menu, KeyCode::Enter), Some("gamma".to_owned()));
    }

    #[test]
    fn a_selected_action_survives_a_reload() {
        let mut menu = menu(&["alpha"]);
        press(&mut menu, KeyCode::End);
        menu.set_items(vec![item("alpha"), item("beta")]);
        assert_eq!(press(&mut menu, KeyCode::Enter), Some("open".to_owned()));
    }

    #[test]
    fn a_vanished_selection_is_clamped_into_range() {
        let mut menu = menu(&["alpha", "beta", "gamma"]);
        press(&mut menu, KeyCode::Char('j'));
        press(&mut menu, KeyCode::Char('j'));
        menu.set_items(vec![item("alpha")]);
        assert_eq!(press(&mut menu, KeyCode::Enter), Some("open".to_owned()));
    }

    #[test]
    fn the_first_load_selects_the_first_item_not_the_action() {
        let mut menu: Menu<String> = Menu::new(
            Heading::Counted("Things"),
            "none",
            vec![Action {
                key: 'o',
                label: "Open",
                value: "open".to_owned(),
            }],
        );
        menu.set_items(vec![item("alpha")]);
        assert_eq!(press(&mut menu, KeyCode::Enter), Some("alpha".to_owned()));
    }

    #[test]
    fn renders_items_and_actions_at_80x24() {
        insta::assert_snapshot!(render(&mut menu(&["alpha", "beta", "gamma"]), 80, 24));
    }

    #[test]
    fn renders_at_20x5() {
        insta::assert_snapshot!(render(&mut menu(&["alpha", "beta", "gamma"]), 20, 5));
    }

    #[test]
    fn renders_the_filter_and_its_matches() {
        let mut menu = menu(&["alpha", "beta", "gamma"]);
        press(&mut menu, KeyCode::Char('/'));
        type_text(&mut menu, "AL");
        insta::assert_snapshot!("focused_filter", render(&mut menu, 40, 6));
        press(&mut menu, KeyCode::Enter);
        insta::assert_snapshot!("applied_filter", render(&mut menu, 40, 6));
    }

    #[test]
    fn renders_the_empty_and_no_match_notices() {
        insta::assert_snapshot!("empty", render(&mut menu(&[]), 40, 4));
        let mut menu = menu(&["alpha"]);
        press(&mut menu, KeyCode::Char('/'));
        type_text(&mut menu, "zzz");
        insta::assert_snapshot!("no_match", render(&mut menu, 40, 4));
    }

    #[test]
    fn moving_up_moves_the_cursor_without_scrolling_the_window() {
        let names: Vec<String> = (0..30).map(|n| format!("item-{n:02}")).collect();
        let refs: Vec<&str> = names.iter().map(String::as_str).collect();
        let mut menu = menu(&refs);
        render(&mut menu, 30, 10);
        for _ in 0..15 {
            press(&mut menu, KeyCode::Down);
        }
        let before = render(&mut menu, 30, 10);
        for _ in 0..3 {
            press(&mut menu, KeyCode::Up);
        }
        let after = render(&mut menu, 30, 10);
        let first = |text: &str| text.lines().next().unwrap_or_default().to_owned();
        let cursor_row = |text: &str| text.lines().position(|line| line.starts_with('>'));
        assert_eq!(first(&before), first(&after), "{before}\n--\n{after}");
        assert_eq!(
            cursor_row(&before).map(|row| row - 3),
            cursor_row(&after),
            "{before}\n--\n{after}"
        );
    }

    #[test]
    fn scrolls_to_keep_the_selection_visible() {
        let names: Vec<String> = (0..30).map(|n| format!("item-{n:02}")).collect();
        let refs: Vec<&str> = names.iter().map(String::as_str).collect();
        let mut menu = menu(&refs);
        render(&mut menu, 30, 5);
        press(&mut menu, KeyCode::End);
        insta::assert_snapshot!(render(&mut menu, 30, 5));
    }

    fn lines(text: &str) -> Vec<&str> {
        text.lines().map(str::trim_end).collect()
    }

    #[test]
    fn headings_show_the_noun_the_count_and_the_actions_section() {
        let shown = render(&mut menu(&["alpha", "beta"]), 40, 8);
        assert_eq!(
            lines(&shown)[..6],
            [
                "  Things (2)",
                "> alpha",
                "  beta",
                "",
                "  Actions",
                "  [o] Open in AWS console"
            ]
        );
    }

    #[test]
    fn a_filter_shows_the_visible_of_the_total_count() {
        let mut menu = menu(&["alpha", "beta", "gamma"]);
        press(&mut menu, KeyCode::Char('/'));
        type_text(&mut menu, "al");
        press(&mut menu, KeyCode::Enter);
        let shown = render(&mut menu, 40, 8);
        assert!(shown.contains("Things (1 of 3)"), "{shown}");
    }

    #[test]
    fn a_menu_without_actions_has_no_actions_heading() {
        let mut menu: Menu<String> = Menu::new(Heading::Counted("Things"), "none", Vec::new());
        menu.set_items(vec![item("alpha")]);
        let shown = render(&mut menu, 40, 6);
        assert!(!shown.contains("Actions"), "{shown}");
        assert_eq!(lines(&shown)[..2], ["  Things (1)", "> alpha"]);
    }

    #[test]
    fn an_empty_list_shows_its_text_under_the_heading() {
        let shown = render(&mut menu(&[]), 40, 8);
        assert_eq!(lines(&shown)[..2], ["  Things (0)", "  Nothing here"]);
    }

    #[test]
    fn an_empty_list_without_actions_selects_nothing() {
        let mut menu: Menu<String> = Menu::new(Heading::Counted("Things"), "none", Vec::new());
        let shown = render(&mut menu, 40, 4);
        assert!(!shown.contains('>'), "{shown}");
    }

    #[test]
    fn the_selection_skips_the_headings_and_the_blank_row() {
        let mut menu = menu(&["alpha"]);
        press(&mut menu, KeyCode::Down);
        let shown = render(&mut menu, 40, 8);
        let selected: Vec<&str> = lines(&shown)
            .into_iter()
            .filter(|line| line.starts_with('>'))
            .collect();
        assert_eq!(selected, ["> [o] Open in AWS console"]);
    }

    fn selected_line(shown: &str) -> Option<&str> {
        shown.lines().find(|line| line.starts_with('>'))
    }

    fn highlighted_value(shown: &str) -> Option<String> {
        let label = selected_line(shown)?.trim_start_matches("> ").trim_end();
        Some(if label.starts_with("[o]") {
            "open".to_owned()
        } else {
            label.to_owned()
        })
    }

    fn assert_highlight_is_what_enter_chooses(menu: &mut Menu<String>, height: u16) {
        let shown = render(menu, 40, height);
        assert_eq!(
            highlighted_value(&shown),
            press(menu, KeyCode::Enter),
            "{shown}"
        );
    }

    #[test]
    fn a_no_match_notice_and_the_selected_action_fit_in_four_rows() {
        let mut menu = menu(&["alpha"]);
        press(&mut menu, KeyCode::Char('/'));
        type_text(&mut menu, "zzz");
        let shown = render(&mut menu, 40, 4);
        assert!(shown.contains("No matches"), "{shown}");
        assert_eq!(
            selected_line(&shown).map(str::trim_end),
            Some("> [o] Open in AWS console")
        );
    }

    #[test]
    fn a_menu_with_nothing_to_select_gives_its_rows_to_the_notice() {
        let mut filtered: Menu<String> = Menu::new(Heading::Counted("Things"), "none", Vec::new());
        filtered.set_items(vec![item("alpha")]);
        press(&mut filtered, KeyCode::Char('/'));
        type_text(&mut filtered, "zzz");
        let shown = render(&mut filtered, 40, 2);
        assert_eq!(lines(&shown), ["/ zzz", "  No matches"]);
        let mut empty: Menu<String> = Menu::new(Heading::Counted("Things"), "none", Vec::new());
        assert_eq!(lines(&render(&mut empty, 40, 1)), ["  none"]);
    }

    #[test]
    fn the_empty_notice_and_the_selected_action_fit_in_three_rows() {
        let shown = render(&mut menu(&[]), 40, 3);
        assert!(shown.contains("Nothing here"), "{shown}");
        assert_eq!(
            selected_line(&shown).map(str::trim_end),
            Some("> [o] Open in AWS console")
        );
    }

    #[test]
    fn a_selected_row_is_visible_at_every_small_height() {
        let names: Vec<String> = (0..10).map(|n| format!("item-{n}")).collect();
        let refs: Vec<&str> = names.iter().map(String::as_str).collect();
        for height in 1..=5 {
            let mut empty = menu(&[]);
            let mut no_match = menu(&["alpha"]);
            press(&mut no_match, KeyCode::Char('/'));
            type_text(&mut no_match, "zzz");
            let mut full = menu(&refs);
            for code in [KeyCode::Home, KeyCode::Down, KeyCode::End] {
                press(&mut full, code);
                let shown = render(&mut full, 20, height);
                assert!(selected_line(&shown).is_some(), "{height} rows:\n{shown}");
            }
            for menu in [&mut empty, &mut no_match] {
                let shown = render(menu, 20, height);
                assert!(selected_line(&shown).is_some(), "{height} rows:\n{shown}");
            }
        }
    }

    #[test]
    fn the_highlighted_row_is_the_value_enter_chooses() {
        let mut menu = menu(&["alpha", "beta", "gamma"]);
        press(&mut menu, KeyCode::Char('/'));
        type_text(&mut menu, "a");
        press(&mut menu, KeyCode::Enter);
        press(&mut menu, KeyCode::End);
        assert_highlight_is_what_enter_chooses(&mut menu, 8);
        press(&mut menu, KeyCode::Home);
        assert_highlight_is_what_enter_chooses(&mut menu, 8);
    }

    #[test]
    fn the_highlighted_row_follows_a_kept_selection_after_a_reorder() {
        let mut menu = menu(&["alpha", "beta", "gamma"]);
        press(&mut menu, KeyCode::Char('j'));
        press(&mut menu, KeyCode::Char('j'));
        menu.set_items(vec![item("gamma"), item("beta"), item("alpha")]);
        assert_highlight_is_what_enter_chooses(&mut menu, 8);
    }

    #[test]
    fn the_heading_stays_on_the_first_row_while_the_list_scrolls() {
        let names: Vec<String> = (0..30).map(|n| format!("item-{n:02}")).collect();
        let refs: Vec<&str> = names.iter().map(String::as_str).collect();
        let mut menu = menu(&refs);
        render(&mut menu, 30, 5);
        press(&mut menu, KeyCode::End);
        let shown = render(&mut menu, 30, 5);
        assert_eq!(lines(&shown)[0], "  Things (30)", "{shown}");
        assert!(selected_line(&shown).is_some(), "{shown}");
    }

    #[test]
    fn a_plain_heading_has_no_count() {
        let mut menu: Menu<String> = Menu::new(Heading::Plain("Pick one"), "none", Vec::new());
        menu.set_items(vec![item("alpha")]);
        let shown = render(&mut menu, 30, 3);
        assert_eq!(lines(&shown)[..2], ["  Pick one", "> alpha"]);
    }

    #[test]
    fn renders_without_panicking_in_a_tiny_area() {
        let mut menu = menu(&["alpha"]);
        press(&mut menu, KeyCode::Char('/'));
        for (width, height) in [(1, 1), (2, 1), (1, 3), (20, 1)] {
            render(&mut menu, width, height);
        }
    }
}
