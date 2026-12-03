use ratatui::Frame;
use ratatui::crossterm::event::KeyEvent;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::widgets::{Row, Table};

use super::scroll::Scroll;
use super::theme;

#[derive(Debug)]
pub(crate) struct TableView {
    header: Row<'static>,
    widths: Vec<Constraint>,
    rows: Vec<Row<'static>>,
    scroll: Scroll,
}

impl TableView {
    pub(crate) fn new(
        header: Vec<&'static str>,
        widths: Vec<Constraint>,
        rows: Vec<Row<'static>>,
    ) -> Self {
        Self {
            header: Row::new(header).style(theme::HEADER),
            widths,
            rows,
            scroll: Scroll::default(),
        }
    }

    pub(crate) fn on_key(&mut self, key: KeyEvent) -> bool {
        self.scroll.on_key(key)
    }

    pub(crate) fn draw(&mut self, frame: &mut Frame<'_>, area: Rect) {
        let [header_area, rows_area] =
            Layout::vertical([Constraint::Length(1), Constraint::Min(0)]).areas(area);
        let offset = self
            .scroll
            .fit(self.rows.len(), usize::from(rows_area.height));
        let visible: Vec<Row<'static>> = self.rows.iter().skip(offset).cloned().collect();
        let header = Table::new([self.header.clone()], self.widths.clone());
        frame.render_widget(header, header_area);
        frame.render_widget(Table::new(visible, self.widths.clone()), rows_area);
    }
}

#[cfg(test)]
mod tests {
    use ratatui::crossterm::event::KeyCode;

    use super::*;
    use crate::ui::testing::{key, render_frame};

    fn table(count: usize) -> TableView {
        let rows = (1..=count)
            .map(|n| Row::new([format!("name-{n}"), format!("value-{n}")]))
            .collect();
        TableView::new(
            vec!["Name", "Value"],
            vec![Constraint::Length(8), Constraint::Min(0)],
            rows,
        )
    }

    fn render(view: &mut TableView, width: u16, height: u16) -> String {
        render_frame(width, height, |frame| view.draw(frame, frame.area()))
    }

    #[test]
    fn the_header_stays_while_rows_scroll() {
        let mut view = table(10);
        render(&mut view, 30, 4);
        view.on_key(key(KeyCode::Down));
        view.on_key(key(KeyCode::Char('j')));
        assert_eq!(
            render(&mut view, 30, 4),
            "Name     Value\nname-3   value-3\nname-4   value-4\nname-5   value-5"
        );
    }

    #[test]
    fn end_and_home_jump() {
        let mut view = table(10);
        render(&mut view, 30, 4);
        view.on_key(key(KeyCode::End));
        assert!(render(&mut view, 30, 4).ends_with("name-10  value-10"));
        view.on_key(key(KeyCode::Home));
        assert!(render(&mut view, 30, 4).contains("name-1 "));
    }

    #[test]
    fn page_keys_move_by_the_visible_rows() {
        let mut view = table(10);
        render(&mut view, 30, 4);
        view.on_key(key(KeyCode::PageDown));
        assert!(render(&mut view, 30, 4).contains("name-4 "));
        view.on_key(key(KeyCode::PageUp));
        assert!(render(&mut view, 30, 4).contains("name-1 "));
    }

    #[test]
    fn unrelated_keys_are_not_consumed() {
        assert!(!table(1).on_key(key(KeyCode::Enter)));
    }

    #[test]
    fn renders_at_80x24() {
        insta::assert_snapshot!(render(&mut table(30), 80, 24));
    }

    #[test]
    fn renders_at_20x5() {
        insta::assert_snapshot!(render(&mut table(30), 20, 5));
    }

    #[test]
    fn renders_without_panicking_in_a_tiny_area() {
        render(&mut table(3), 1, 1);
    }
}
