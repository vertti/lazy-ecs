use ratatui::Frame;
use ratatui::crossterm::event::KeyEvent;
use ratatui::layout::Rect;
use ratatui::text::Line;
use ratatui::widgets::Paragraph;

use super::scroll::Scroll;

#[derive(Debug, Default)]
pub(crate) struct TextView {
    lines: Vec<Line<'static>>,
    scroll: Scroll,
}

impl TextView {
    pub(crate) fn new(lines: Vec<Line<'static>>) -> Self {
        Self {
            lines,
            scroll: Scroll::default(),
        }
    }

    pub(crate) fn on_key(&mut self, key: KeyEvent) -> bool {
        self.scroll.on_key(key)
    }

    pub(crate) fn draw(&mut self, frame: &mut Frame<'_>, area: Rect) {
        let offset = self.scroll.fit(self.lines.len(), usize::from(area.height));
        let visible: Vec<Line<'static>> = self
            .lines
            .iter()
            .skip(offset)
            .take(usize::from(area.height))
            .cloned()
            .collect();
        frame.render_widget(Paragraph::new(visible), area);
    }
}

#[cfg(test)]
mod tests {
    use ratatui::crossterm::event::KeyCode;

    use super::*;
    use crate::ui::testing::{key, render_frame};

    fn numbered(count: usize) -> TextView {
        TextView::new(
            (1..=count)
                .map(|n| Line::from(format!("line {n}")))
                .collect(),
        )
    }

    fn render(view: &mut TextView, width: u16, height: u16) -> String {
        render_frame(width, height, |frame| view.draw(frame, frame.area()))
    }

    #[test]
    fn down_scrolls_the_window() {
        let mut view = numbered(10);
        render(&mut view, 20, 3);
        view.on_key(key(KeyCode::Down));
        view.on_key(key(KeyCode::Char('j')));
        assert_eq!(render(&mut view, 20, 3), "line 3\nline 4\nline 5");
    }

    #[test]
    fn end_stops_on_the_last_line_and_home_returns() {
        let mut view = numbered(10);
        render(&mut view, 20, 3);
        view.on_key(key(KeyCode::End));
        assert_eq!(render(&mut view, 20, 3), "line 8\nline 9\nline 10");
        view.on_key(key(KeyCode::Home));
        assert_eq!(render(&mut view, 20, 3), "line 1\nline 2\nline 3");
    }

    #[test]
    fn page_keys_move_by_the_window_height() {
        let mut view = numbered(10);
        render(&mut view, 20, 3);
        view.on_key(key(KeyCode::PageDown));
        assert_eq!(render(&mut view, 20, 3), "line 4\nline 5\nline 6");
        view.on_key(key(KeyCode::PageUp));
        assert_eq!(render(&mut view, 20, 3), "line 1\nline 2\nline 3");
    }

    #[test]
    fn unrelated_keys_are_not_consumed() {
        let mut view = numbered(1);
        assert!(!view.on_key(key(KeyCode::Enter)));
    }

    #[test]
    fn renders_at_80x24() {
        insta::assert_snapshot!(render(&mut numbered(30), 80, 24));
    }

    #[test]
    fn renders_at_20x5() {
        insta::assert_snapshot!(render(&mut numbered(30), 20, 5));
    }

    #[test]
    fn renders_without_panicking_in_a_tiny_area() {
        render(&mut numbered(3), 1, 1);
    }
}
