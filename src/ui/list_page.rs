use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent};
use ratatui::layout::Rect;

use super::load::{self, Load};
use super::menu::{Item, Menu};

#[derive(Debug)]
pub(crate) struct ListPage<V> {
    load: Load<()>,
    menu: Menu<V>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum PageEvent<V> {
    Chosen(V),
    Reload,
}

impl<V: Clone + PartialEq> ListPage<V> {
    pub(crate) const fn new(menu: Menu<V>) -> Self {
        Self {
            load: Load::Loading,
            menu,
        }
    }

    #[cfg(test)]
    pub(crate) const fn load(&self) -> &Load<()> {
        &self.load
    }

    pub(crate) const fn is_busy(&self) -> bool {
        self.load.is_loading()
    }

    pub(crate) const fn wants_text_input(&self) -> bool {
        matches!(self.load, Load::Ready(())) && self.menu.is_filtering()
    }

    pub(crate) fn selected(&self) -> Option<&V> {
        match self.load {
            Load::Ready(()) => self.menu.selected_value(),
            _ => None,
        }
    }

    pub(crate) fn start_loading(&mut self) {
        self.load = Load::Loading;
    }

    pub(crate) fn ready(&mut self, items: Vec<Item<V>>) {
        self.menu.set_items(items);
        self.load = Load::Ready(());
    }

    pub(crate) fn failed(&mut self, message: String) {
        self.load = Load::Failed(message);
    }

    /// `r` reloads unless the filter has focus; other keys reach the menu only when ready.
    pub(crate) fn on_key(&mut self, key: KeyEvent) -> Option<PageEvent<V>> {
        if self.load.is_loading() {
            return None;
        }
        if key.code == KeyCode::Char('r') && !self.wants_text_input() {
            return Some(PageEvent::Reload);
        }
        match self.load {
            Load::Ready(()) => self.menu.on_key(key).map(PageEvent::Chosen),
            _ => None,
        }
    }

    pub(crate) fn draw(&mut self, frame: &mut Frame<'_>, area: Rect) {
        match &self.load {
            Load::Ready(()) => self.menu.draw(frame, area),
            pending => load::draw_pending(frame, area, pending),
        }
    }
}

#[cfg(test)]
mod tests {
    use ratatui::text::Line;

    use super::*;
    use crate::ui::menu::{Action, Heading};
    use crate::ui::testing::{key, render_frame};

    fn item(name: &str) -> Item<String> {
        Item {
            label: Line::from(name.to_owned()),
            value: name.to_owned(),
        }
    }

    fn page() -> ListPage<String> {
        let open = Action {
            key: 'o',
            label: "Open",
            value: "open".to_owned(),
        };
        ListPage::new(Menu::new(Heading::Counted("Things"), "Nothing", vec![open]))
    }

    fn ready() -> ListPage<String> {
        let mut page = page();
        page.ready(vec![item("alpha"), item("beta")]);
        page
    }

    fn press(page: &mut ListPage<String>, code: KeyCode) -> Option<PageEvent<String>> {
        page.on_key(key(code))
    }

    #[test]
    fn a_new_page_is_loading_and_ignores_keys() {
        let mut page = page();
        assert!(page.is_busy());
        for code in [KeyCode::Char('r'), KeyCode::Char('o'), KeyCode::Enter] {
            assert_eq!(press(&mut page, code), None, "{code:?}");
        }
    }

    #[test]
    fn a_focused_filter_takes_no_text_while_the_menu_is_hidden() {
        let mut page = ready();
        press(&mut page, KeyCode::Char('/'));
        assert!(page.wants_text_input());
        page.start_loading();
        assert!(!page.wants_text_input());
        page.failed("boom".to_owned());
        assert!(!page.wants_text_input());
        assert_eq!(
            press(&mut page, KeyCode::Char('r')),
            Some(PageEvent::Reload)
        );
        page.ready(vec![item("alpha")]);
        assert!(page.wants_text_input());
    }

    #[test]
    fn ready_and_failed_are_not_busy() {
        let mut page = ready();
        assert!(!page.is_busy());
        page.failed("boom".to_owned());
        assert!(!page.is_busy());
        assert_eq!(page.load(), &Load::Failed("boom".to_owned()));
    }

    #[test]
    fn a_ready_page_reports_the_chosen_value() {
        let mut page = ready();
        press(&mut page, KeyCode::Down);
        assert_eq!(
            press(&mut page, KeyCode::Enter),
            Some(PageEvent::Chosen("beta".to_owned()))
        );
        assert_eq!(
            press(&mut page, KeyCode::Char('o')),
            Some(PageEvent::Chosen("open".to_owned()))
        );
    }

    #[test]
    fn r_asks_for_a_reload_when_ready_or_failed() {
        let mut page = ready();
        assert_eq!(
            press(&mut page, KeyCode::Char('r')),
            Some(PageEvent::Reload)
        );
        page.failed("boom".to_owned());
        assert_eq!(
            press(&mut page, KeyCode::Char('r')),
            Some(PageEvent::Reload)
        );
    }

    #[test]
    fn a_failed_page_ignores_everything_but_r() {
        let mut page = page();
        page.failed("boom".to_owned());
        for code in [KeyCode::Enter, KeyCode::Char('o'), KeyCode::Down] {
            assert_eq!(press(&mut page, code), None, "{code:?}");
        }
    }

    #[test]
    fn r_is_typed_into_a_focused_filter() {
        let mut page = ready();
        press(&mut page, KeyCode::Char('/'));
        assert!(page.wants_text_input());
        assert_eq!(press(&mut page, KeyCode::Char('r')), None);
        press(&mut page, KeyCode::Esc);
        assert!(!page.wants_text_input());
    }

    #[test]
    fn start_loading_makes_it_busy_again_and_keeps_the_selection() {
        let mut page = ready();
        press(&mut page, KeyCode::Down);
        page.start_loading();
        assert!(page.is_busy());
        page.ready(vec![item("beta"), item("alpha")]);
        assert_eq!(
            press(&mut page, KeyCode::Enter),
            Some(PageEvent::Chosen("beta".to_owned()))
        );
    }

    #[test]
    fn draws_loading_failed_and_ready() {
        let mut page = page();
        let draw = |page: &mut ListPage<String>| {
            render_frame(30, 4, |frame| page.draw(frame, frame.area()))
        };
        assert_eq!(draw(&mut page), "Loading...\n\n\n");
        page.failed("boom".to_owned());
        assert_eq!(draw(&mut page), "boom\nPress r to retry\n\n");
        page.ready(vec![item("alpha")]);
        assert_eq!(draw(&mut page), "  Things (1)\n> alpha\n\n  Actions");
    }
}
