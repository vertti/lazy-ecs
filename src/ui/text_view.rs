use std::collections::VecDeque;

use ratatui::Frame;
use ratatui::crossterm::event::KeyEvent;
use ratatui::layout::Rect;
use ratatui::text::Line;
use ratatui::widgets::{Paragraph, Wrap};

use super::scroll::Scroll;

#[derive(Debug)]
pub(crate) struct TextView {
    lines: VecDeque<Line<'static>>,
    cap: usize,
    scroll: Scroll,
    following: bool,
    max_offset: usize,
}

fn rows(line: &Line<'static>, width: u16) -> usize {
    let paragraph = Paragraph::new(line.clone()).wrap(Wrap { trim: false });
    paragraph.line_count(width).max(1)
}

impl TextView {
    pub(crate) fn new(lines: Vec<Line<'static>>) -> Self {
        Self {
            lines: lines.into(),
            cap: usize::MAX,
            scroll: Scroll::default(),
            following: false,
            max_offset: 0,
        }
    }

    pub(crate) fn tail(cap: usize) -> Self {
        Self {
            lines: VecDeque::new(),
            cap,
            scroll: Scroll::default(),
            following: true,
            max_offset: 0,
        }
    }

    pub(crate) fn push(&mut self, line: Line<'static>) {
        self.lines.push_back(line);
        if self.lines.len() > self.cap {
            self.lines.pop_front();
            if !self.following {
                self.scroll.shift_back();
            }
        }
    }

    pub(crate) fn clear(&mut self) {
        self.lines.clear();
        self.scroll = Scroll::default();
        self.following = true;
        self.max_offset = 0;
    }

    pub(crate) const fn is_following(&self) -> bool {
        self.following
    }

    pub(crate) fn on_key(&mut self, key: KeyEvent) -> bool {
        let consumed = self.scroll.on_key(key);
        if consumed {
            self.following = self.scroll.offset() >= self.max_offset;
        }
        consumed
    }

    /// Top line and hidden rows of that line when the last row sits on the bottom row.
    fn lowest(&self, width: u16, height: usize) -> (usize, usize) {
        let mut used = 0;
        let mut top = self.lines.len();
        for line in self.lines.iter().rev() {
            if used >= height {
                break;
            }
            top = top.saturating_sub(1);
            used = used.saturating_add(rows(line, width));
        }
        (top, used.saturating_sub(height))
    }

    pub(crate) fn draw(&mut self, frame: &mut Frame<'_>, area: Rect) {
        if area.is_empty() {
            return;
        }
        let height = usize::from(area.height);
        let (lowest_top, lowest_skip) = self.lowest(area.width, height);
        if self.following {
            self.scroll.jump_to_end();
        }
        self.max_offset = lowest_top;
        let top = self.scroll.fit_to(lowest_top, 1);
        let skip = if top == lowest_top { lowest_skip } else { 0 };
        let wanted = height.saturating_add(skip);
        let mut used = 0;
        let mut visible = Vec::new();
        for line in self.lines.iter().skip(top) {
            if used >= wanted {
                break;
            }
            used = used.saturating_add(rows(line, area.width));
            visible.push(line.clone());
        }
        self.scroll.fit_to(lowest_top, visible.len().max(1));
        let paragraph = Paragraph::new(visible)
            .wrap(Wrap { trim: false })
            .scroll((u16::try_from(skip).unwrap_or(u16::MAX), 0));
        frame.render_widget(paragraph, area);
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

    fn long_lines() -> TextView {
        TextView::new(
            ["a", "b", "c"]
                .iter()
                .map(|letter| Line::from(letter.repeat(100)))
                .collect(),
        )
    }

    fn press(view: &mut TextView, code: KeyCode) {
        view.on_key(key(code));
    }

    fn pushed(view: &mut TextView, from: usize, to: usize) {
        for n in from..=to {
            view.push(Line::from(format!("line {n}")));
        }
    }

    fn last_row(rendered: &str) -> &str {
        rendered.lines().last().unwrap_or_default()
    }

    fn first_row(rendered: &str) -> &str {
        rendered.lines().next().unwrap_or_default()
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
    fn a_long_line_wraps_and_shows_every_character() {
        let text = "0123456789".repeat(20);
        let mut view = TextView::new(vec![Line::from(text.clone())]);
        let rendered = render(&mut view, 40, 5);
        assert_eq!(rendered.lines().count(), 5);
        assert_eq!(rendered.lines().collect::<String>(), text);
    }

    #[test]
    fn end_and_home_put_the_last_and_first_rows_at_the_edges() {
        let mut view = long_lines();
        render(&mut view, 40, 4);
        press(&mut view, KeyCode::End);
        let rendered = render(&mut view, 40, 4);
        assert_eq!(
            rendered,
            format!(
                "{}\n{}\n{}\n{}",
                "b".repeat(20),
                "c".repeat(40),
                "c".repeat(40),
                "c".repeat(20)
            )
        );
        press(&mut view, KeyCode::Home);
        assert_eq!(first_row(&render(&mut view, 40, 4)), "a".repeat(40));
    }

    #[test]
    fn one_down_moves_by_one_input_line() {
        let mut view = long_lines();
        render(&mut view, 40, 3);
        press(&mut view, KeyCode::Down);
        assert_eq!(first_row(&render(&mut view, 40, 3)), "b".repeat(40));
        press(&mut view, KeyCode::Down);
        press(&mut view, KeyCode::Down);
        assert_eq!(last_row(&render(&mut view, 40, 3)), "c".repeat(20));
    }

    #[test]
    fn a_tail_stays_on_the_newest_line() {
        let mut view = TextView::tail(10_000);
        assert!(view.is_following());
        pushed(&mut view, 1, 30);
        let rendered = render(&mut view, 20, 10);
        assert_eq!(last_row(&rendered), "line 30");
        assert_eq!(first_row(&rendered), "line 21");
    }

    #[test]
    fn a_push_while_scrolled_up_does_not_move_the_lines() {
        let mut view = TextView::tail(10_000);
        pushed(&mut view, 1, 30);
        render(&mut view, 20, 10);
        press(&mut view, KeyCode::Up);
        assert!(!view.is_following());
        let before = render(&mut view, 20, 10);
        pushed(&mut view, 31, 31);
        assert_eq!(render(&mut view, 20, 10), before);
        press(&mut view, KeyCode::End);
        assert!(view.is_following());
        assert_eq!(last_row(&render(&mut view, 20, 10)), "line 31");
    }

    #[test]
    fn scrolling_down_to_the_lowest_position_follows_again() {
        let mut view = TextView::tail(10_000);
        pushed(&mut view, 1, 30);
        render(&mut view, 20, 10);
        press(&mut view, KeyCode::Up);
        press(&mut view, KeyCode::Down);
        assert!(view.is_following());
    }

    #[test]
    fn a_tail_keeps_only_the_newest_lines() {
        let mut view = TextView::tail(5);
        pushed(&mut view, 1, 8);
        assert_eq!(
            render(&mut view, 20, 5),
            "line 4\nline 5\nline 6\nline 7\nline 8"
        );
    }

    #[test]
    fn a_cap_drop_while_scrolled_up_keeps_the_same_top_line() {
        let mut view = TextView::tail(20);
        pushed(&mut view, 1, 20);
        render(&mut view, 20, 5);
        press(&mut view, KeyCode::Up);
        press(&mut view, KeyCode::Up);
        assert_eq!(first_row(&render(&mut view, 20, 5)), "line 14");
        pushed(&mut view, 21, 21);
        assert_eq!(first_row(&render(&mut view, 20, 5)), "line 14");
    }

    #[test]
    fn clear_empties_the_view_and_follows_again() {
        let mut view = TextView::tail(10);
        pushed(&mut view, 1, 20);
        render(&mut view, 20, 3);
        press(&mut view, KeyCode::Up);
        view.clear();
        assert!(view.is_following());
        assert_eq!(render(&mut view, 20, 3), "\n\n");
        pushed(&mut view, 1, 1);
        assert_eq!(first_row(&render(&mut view, 20, 3)), "line 1");
    }

    #[test]
    fn wide_characters_wrap_and_show_every_character() {
        let text = "日本語のテキスト".repeat(3);
        let mut view = TextView::new(vec![Line::from(text.clone())]);
        let rendered = render(&mut view, 10, 6);
        let shown: String = rendered.chars().filter(|c| !c.is_whitespace()).collect();
        assert_eq!(shown, text);
    }

    #[test]
    fn renders_in_tiny_and_empty_areas() {
        for (width, height) in [(20, 5), (1, 1), (0, 0), (5, 0), (0, 5)] {
            render(&mut TextView::new(Vec::new()), width, height);
            render(&mut TextView::tail(3), width, height);
            render(&mut long_lines(), width, height);
            let mut tail = TextView::tail(3);
            pushed(&mut tail, 1, 6);
            render(&mut tail, width, height);
            tail.on_key(key(KeyCode::Up));
            render(&mut tail, width, height);
        }
    }

    #[test]
    fn renders_at_80x24() {
        insta::assert_snapshot!(render(&mut numbered(30), 80, 24));
    }

    #[test]
    fn renders_at_20x5() {
        insta::assert_snapshot!(render(&mut numbered(30), 20, 5));
    }
}
