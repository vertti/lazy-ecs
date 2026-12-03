use ratatui::crossterm::event::{KeyCode, KeyEvent};

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Scroll {
    offset: usize,
    page: usize,
}

impl Scroll {
    pub(crate) fn on_key(&mut self, key: KeyEvent) -> bool {
        let page = self.page.max(1);
        self.offset = match key.code {
            KeyCode::Up | KeyCode::Char('k') => self.offset.saturating_sub(1),
            KeyCode::Down | KeyCode::Char('j') => self.offset.saturating_add(1),
            KeyCode::PageUp => self.offset.saturating_sub(page),
            KeyCode::PageDown => self.offset.saturating_add(page),
            KeyCode::Home => 0,
            KeyCode::End => usize::MAX,
            _ => return false,
        };
        true
    }

    /// Clamps the offset to the content and remembers the viewport height as the page size.
    pub(crate) fn fit(&mut self, len: usize, height: usize) -> usize {
        self.fit_to(len.saturating_sub(height), height)
    }

    pub(crate) fn fit_to(&mut self, max_offset: usize, page: usize) -> usize {
        self.page = page;
        self.offset = self.offset.min(max_offset);
        self.offset
    }

    pub(crate) const fn offset(&self) -> usize {
        self.offset
    }

    pub(crate) const fn jump_to_end(&mut self) {
        self.offset = usize::MAX;
    }

    pub(crate) const fn shift_back(&mut self) {
        self.offset = self.offset.saturating_sub(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::testing::key;

    fn fitted() -> Scroll {
        let mut scroll = Scroll::default();
        scroll.fit(100, 10);
        scroll
    }

    #[test]
    fn line_keys_move_by_one_and_stop_at_the_start() {
        let mut scroll = fitted();
        scroll.on_key(key(KeyCode::Up));
        assert_eq!(scroll.fit(100, 10), 0);
        scroll.on_key(key(KeyCode::Char('j')));
        scroll.on_key(key(KeyCode::Down));
        assert_eq!(scroll.fit(100, 10), 2);
        scroll.on_key(key(KeyCode::Char('k')));
        assert_eq!(scroll.fit(100, 10), 1);
    }

    #[test]
    fn page_keys_move_by_the_viewport_height() {
        let mut scroll = fitted();
        scroll.on_key(key(KeyCode::PageDown));
        assert_eq!(scroll.fit(100, 10), 10);
        scroll.on_key(key(KeyCode::PageUp));
        assert_eq!(scroll.fit(100, 10), 0);
    }

    #[test]
    fn home_and_end_jump_to_the_ends() {
        let mut scroll = fitted();
        scroll.on_key(key(KeyCode::End));
        assert_eq!(scroll.fit(100, 10), 90);
        scroll.on_key(key(KeyCode::Home));
        assert_eq!(scroll.fit(100, 10), 0);
    }

    #[test]
    fn short_content_never_scrolls() {
        let mut scroll = fitted();
        scroll.on_key(key(KeyCode::End));
        assert_eq!(scroll.fit(3, 10), 0);
    }

    #[test]
    fn fit_to_clamps_to_the_given_maximum_and_sets_the_page() {
        let mut scroll = Scroll::default();
        scroll.jump_to_end();
        assert_eq!(scroll.fit_to(7, 3), 7);
        scroll.on_key(key(KeyCode::PageUp));
        assert_eq!(scroll.offset(), 4);
        scroll.shift_back();
        assert_eq!(scroll.offset(), 3);
        scroll.on_key(key(KeyCode::Home));
        scroll.shift_back();
        assert_eq!(scroll.offset(), 0);
    }

    #[test]
    fn only_scroll_keys_are_consumed() {
        let mut scroll = fitted();
        assert!(!scroll.on_key(key(KeyCode::Char('x'))));
        assert!(scroll.on_key(key(KeyCode::Down)));
    }
}
