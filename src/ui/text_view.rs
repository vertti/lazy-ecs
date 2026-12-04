use std::collections::VecDeque;

use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent};
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Wrap};
use unicode_segmentation::UnicodeSegmentation as _;

const MAX_LINE_GRAPHEMES: usize = 2048;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Move {
    Up,
    Down,
    PageUp,
    PageDown,
    Home,
    End,
}

/// The position is an anchor: the index of the top line and the rows of that line scrolled off
/// the top. Keys are queued and applied by `draw`, the only place that knows the width.
#[derive(Debug)]
pub(crate) struct TextView {
    lines: VecDeque<Line<'static>>,
    cap: usize,
    top: usize,
    skip: usize,
    moves: Vec<Move>,
    tails: bool,
    following: bool,
}

fn rows(line: &Line<'static>, width: u16) -> usize {
    let paragraph = Paragraph::new(line.clone()).wrap(Wrap { trim: false });
    paragraph.line_count(width).max(1)
}

/// Splits a line longer than `MAX_LINE_GRAPHEMES` into consecutive lines on grapheme boundaries, keeping each span's style.
fn split_line(line: Line<'static>) -> Vec<Line<'static>> {
    let total = line.spans.iter().fold(0_usize, |sum, span| {
        sum.saturating_add(span.content.graphemes(true).count())
    });
    if total <= MAX_LINE_GRAPHEMES {
        return vec![line];
    }
    let mut pieces = Vec::new();
    let mut current: Vec<Span<'static>> = Vec::new();
    let mut room = MAX_LINE_GRAPHEMES;
    let flush = |current: &mut Vec<Span<'static>>, pieces: &mut Vec<Line<'static>>| {
        let mut piece = Line::from(std::mem::take(current)).style(line.style);
        piece.alignment = line.alignment;
        pieces.push(piece);
    };
    for span in line.spans.iter().filter(|span| !span.content.is_empty()) {
        let mut rest: &str = span.content.as_ref();
        loop {
            if room == 0 {
                flush(&mut current, &mut pieces);
                room = MAX_LINE_GRAPHEMES;
            }
            let Some((cut, _)) = rest.grapheme_indices(true).nth(room) else {
                current.push(Span::styled(rest.to_owned(), span.style));
                room = room.saturating_sub(rest.graphemes(true).count());
                break;
            };
            let Some((head, tail)) = rest.split_at_checked(cut) else {
                break;
            };
            current.push(Span::styled(head.to_owned(), span.style));
            room = 0;
            rest = tail;
        }
    }
    if !current.is_empty() {
        flush(&mut current, &mut pieces);
    }
    pieces
}

impl TextView {
    pub(crate) fn new(lines: Vec<Line<'static>>) -> Self {
        Self {
            lines: lines.into_iter().flat_map(split_line).collect(),
            cap: usize::MAX,
            top: 0,
            skip: 0,
            moves: Vec::new(),
            tails: false,
            following: false,
        }
    }

    pub(crate) fn tail(cap: usize) -> Self {
        Self {
            tails: true,
            following: true,
            cap,
            ..Self::new(Vec::new())
        }
    }

    pub(crate) fn push(&mut self, line: Line<'static>) {
        for stored in split_line(line) {
            self.lines.push_back(stored);
            if self.lines.len() > self.cap {
                self.drop_oldest();
            }
        }
    }

    fn drop_oldest(&mut self) {
        self.lines.pop_front();
        if !self.following {
            if self.top == 0 {
                self.skip = 0;
            }
            self.top = self.top.saturating_sub(1);
        }
    }

    pub(crate) fn clear(&mut self) {
        self.lines.clear();
        self.top = 0;
        self.skip = 0;
        self.moves.clear();
        self.following = self.tails;
    }

    pub(crate) const fn is_following(&self) -> bool {
        self.following
    }

    pub(crate) fn on_key(&mut self, key: KeyEvent) -> bool {
        let movement = match key.code {
            KeyCode::Up | KeyCode::Char('k') => Move::Up,
            KeyCode::Down | KeyCode::Char('j') => Move::Down,
            KeyCode::PageUp => Move::PageUp,
            KeyCode::PageDown => Move::PageDown,
            KeyCode::Home => Move::Home,
            KeyCode::End => Move::End,
            _ => return false,
        };
        if matches!(movement, Move::Up | Move::PageUp | Move::Home) {
            if self.following {
                self.moves.push(Move::End);
            }
            self.following = false;
        }
        self.moves.push(movement);
        true
    }

    fn row_count(&self, index: usize, width: u16) -> usize {
        self.lines.get(index).map_or(1, |line| rows(line, width))
    }

    /// Anchor at which the last row of the last line is on the bottom row.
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

    fn step_up(&mut self, width: u16) {
        if self.skip > 0 {
            self.skip = self.skip.saturating_sub(1);
        } else if self.top > 0 {
            self.top = self.top.saturating_sub(1);
            self.skip = self.row_count(self.top, width).saturating_sub(1);
        }
    }

    fn step_down(&mut self, width: u16) {
        if self.skip.saturating_add(1) < self.row_count(self.top, width) {
            self.skip = self.skip.saturating_add(1);
        } else if self.top.saturating_add(1) < self.lines.len() {
            self.top = self.top.saturating_add(1);
            self.skip = 0;
        }
    }

    fn clamp(&mut self, width: u16, lowest: (usize, usize)) {
        let last_row = self.row_count(self.top, width).saturating_sub(1);
        self.skip = self.skip.min(last_row);
        if (self.top, self.skip) > lowest {
            (self.top, self.skip) = lowest;
        }
    }

    fn apply(&mut self, movement: Move, width: u16, height: usize, lowest: (usize, usize)) {
        match movement {
            Move::Home => (self.top, self.skip) = (0, 0),
            Move::End => (self.top, self.skip) = lowest,
            Move::Up => self.step_up(width),
            Move::Down => self.step_down(width),
            Move::PageUp => (0..height).for_each(|_| self.step_up(width)),
            Move::PageDown => {
                for _ in 0..height {
                    self.step_down(width);
                    self.clamp(width, lowest);
                }
            }
        }
        self.clamp(width, lowest);
    }

    pub(crate) fn draw(&mut self, frame: &mut Frame<'_>, area: Rect) {
        if area.is_empty() {
            return;
        }
        let height = usize::from(area.height);
        let lowest = self.lowest(area.width, height);
        if self.following {
            (self.top, self.skip) = lowest;
        }
        for movement in std::mem::take(&mut self.moves) {
            self.apply(movement, area.width, height, lowest);
        }
        self.clamp(area.width, lowest);
        self.following = self.tails && (self.top, self.skip) == lowest;

        let wanted = height.saturating_add(self.skip);
        let mut used = 0;
        let mut visible = Vec::new();
        for line in self.lines.iter().skip(self.top) {
            if used >= wanted {
                break;
            }
            used = used.saturating_add(rows(line, area.width));
            visible.push(line.clone());
        }
        let skip = u16::try_from(self.skip).unwrap_or(u16::MAX);
        let paragraph = Paragraph::new(visible)
            .wrap(Wrap { trim: false })
            .scroll((skip, 0));
        frame.render_widget(paragraph, area);
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use ratatui::crossterm::event::KeyCode;

    use super::*;
    use crate::ui::testing::{key, render_frame};
    use crate::ui::theme;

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

    /// Lines whose wrapped rows at `width` are all distinct; returns the view and every row.
    fn distinct_rows(row_counts: &[usize], width: usize) -> (TextView, BTreeSet<String>) {
        let letters: Vec<char> = ('a'..='z').collect();
        let mut next = 0;
        let mut expected = BTreeSet::new();
        let mut lines = Vec::new();
        for &count in row_counts {
            let mut text = String::new();
            for row in 0..count {
                let letter = letters.get(next).copied().unwrap_or('z');
                next = next.saturating_add(1);
                let len = if row.saturating_add(1) == count {
                    width.saturating_sub(2)
                } else {
                    width
                };
                let chunk = letter.to_string().repeat(len);
                text.push_str(&chunk);
                expected.insert(chunk);
            }
            lines.push(Line::from(text));
        }
        (TextView::new(lines), expected)
    }

    fn screen_rows(rendered: &str) -> Vec<String> {
        rendered
            .lines()
            .map(|line| line.trim_end().to_owned())
            .collect()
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
    fn page_down_stops_at_the_lowest_position() {
        let mut view = numbered(10);
        render(&mut view, 20, 3);
        for _ in 0..5 {
            press(&mut view, KeyCode::PageDown);
        }
        assert_eq!(render(&mut view, 20, 3), "line 8\nline 9\nline 10");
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
        let expected = format!(
            "{}\n{}\n{}\n{}",
            "b".repeat(20),
            "c".repeat(40),
            "c".repeat(40),
            "c".repeat(20)
        );
        assert_eq!(render(&mut view, 40, 4), expected);
        press(&mut view, KeyCode::Home);
        assert_eq!(first_row(&render(&mut view, 40, 4)), "a".repeat(40));
    }

    #[test]
    fn a_line_taller_than_the_area_scrolls_one_row_at_a_time() {
        let (mut view, _) = distinct_rows(&[5], 10);
        render(&mut view, 10, 3);
        press(&mut view, KeyCode::Home);
        let screens: Vec<String> = (0..4)
            .map(|step| {
                if step > 0 {
                    press(&mut view, KeyCode::Down);
                }
                render(&mut view, 10, 3)
            })
            .collect();
        let tops: Vec<char> = screens
            .iter()
            .map(|screen| first_row(screen).chars().next().unwrap_or(' '))
            .collect();
        assert_eq!(tops, ['a', 'b', 'c', 'c']);
        assert_eq!(last_row(&screens[2]), "e".repeat(8));
        press(&mut view, KeyCode::Home);
        assert_eq!(first_row(&render(&mut view, 10, 3)), "a".repeat(10));
        press(&mut view, KeyCode::End);
        assert_eq!(last_row(&render(&mut view, 10, 3)), "e".repeat(8));
    }

    fn every_row_appears(counts: &[usize], width: u16, height: u16) {
        let (mut view, expected) = distinct_rows(counts, usize::from(width));
        let mut seen = BTreeSet::new();
        render(&mut view, width, height);
        press(&mut view, KeyCode::Home);
        let mut screen = render(&mut view, width, height);
        let mut previous = String::new();
        let mut guard = 0_u32;
        while screen != previous && guard < 200 {
            seen.extend(screen_rows(&screen));
            previous = screen;
            press(&mut view, KeyCode::Down);
            screen = render(&mut view, width, height);
            guard = guard.saturating_add(1);
        }
        let missing: Vec<_> = expected.difference(&seen).collect();
        assert!(missing.is_empty(), "{counts:?} missing {missing:?}");
    }

    #[test]
    fn every_wrapped_row_is_reachable() {
        every_row_appears(&[6, 6, 6, 3], 10, 10);
        every_row_appears(&[1, 7, 2], 8, 4);
        every_row_appears(&[12], 6, 5);
    }

    #[test]
    fn up_then_down_returns_to_the_same_screen() {
        let (mut view, _) = distinct_rows(&[6, 6, 6, 3], 10);
        render(&mut view, 10, 10);
        press(&mut view, KeyCode::Home);
        for steps in [3, 6, 7, 12] {
            press(&mut view, KeyCode::Home);
            for _ in 0..steps {
                press(&mut view, KeyCode::Down);
            }
            let before = render(&mut view, 10, 10);
            press(&mut view, KeyCode::Up);
            render(&mut view, 10, 10);
            press(&mut view, KeyCode::Down);
            assert_eq!(render(&mut view, 10, 10), before, "{steps}");
        }
    }

    #[test]
    fn two_downs_without_a_draw_move_two_rows() {
        let (mut view, _) = distinct_rows(&[8], 10);
        render(&mut view, 10, 3);
        press(&mut view, KeyCode::Home);
        render(&mut view, 10, 3);
        press(&mut view, KeyCode::Down);
        press(&mut view, KeyCode::Down);
        assert_eq!(first_row(&render(&mut view, 10, 3)), "c".repeat(10));
    }

    #[test]
    fn narrowing_the_area_after_scrolling_keeps_a_valid_window() {
        let mut view = TextView::new(vec![Line::from("0123456789".repeat(20))]);
        render(&mut view, 40, 5);
        press(&mut view, KeyCode::Down);
        press(&mut view, KeyCode::Down);
        press(&mut view, KeyCode::Down);
        render(&mut view, 40, 5);
        let narrow = render(&mut view, 7, 3);
        assert_eq!(narrow.lines().count(), 3);
        assert_ne!(first_row(&narrow), "");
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
        render(&mut view, 20, 10);
        assert!(view.is_following());
        assert_eq!(last_row(&render(&mut view, 20, 10)), "line 31");
    }

    #[test]
    fn scrolling_down_to_the_lowest_position_follows_again() {
        let mut view = TextView::tail(10_000);
        pushed(&mut view, 1, 30);
        render(&mut view, 20, 10);
        press(&mut view, KeyCode::Up);
        render(&mut view, 20, 10);
        assert!(!view.is_following());
        press(&mut view, KeyCode::Down);
        render(&mut view, 20, 10);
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
    fn clearing_a_fixed_view_does_not_make_it_follow() {
        let mut view = numbered(20);
        render(&mut view, 20, 3);
        press(&mut view, KeyCode::Down);
        view.clear();
        assert!(!view.is_following());
        pushed(&mut view, 1, 20);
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

    fn stored_text(view: &TextView) -> Vec<String> {
        view.lines.iter().map(ToString::to_string).collect()
    }

    #[test]
    fn a_huge_line_is_bounded_and_the_tail_after_it_is_reachable() {
        let mut view = TextView::tail(10_000);
        pushed(&mut view, 1, 9_999);
        view.push(Line::from("a".repeat(700_000)));
        view.push(Line::from("TAIL"));
        assert!(
            view.lines
                .iter()
                .all(|line| line.width() <= MAX_LINE_GRAPHEMES)
        );
        let rendered = render(&mut view, 10, 3);
        assert_eq!(last_row(&rendered), "TAIL");
        assert!(view.is_following());
        press(&mut view, KeyCode::Home);
        let rendered = render(&mut view, 10, 3);
        assert_eq!(first_row(&rendered), "line 343");
        assert!(!view.is_following());
    }

    #[test]
    fn the_start_of_a_huge_line_is_reachable_after_home() {
        let mut view = TextView::new(vec![Line::from(format!("START{}END", "a".repeat(700_000)))]);
        render(&mut view, 10, 3);
        press(&mut view, KeyCode::End);
        assert_eq!(last_row(&render(&mut view, 10, 3)), "aaaaaaaEND");
        press(&mut view, KeyCode::Home);
        assert_eq!(first_row(&render(&mut view, 10, 3)), "STARTaaaaa");
    }

    #[test]
    fn a_styled_line_keeps_both_styles_and_every_character_in_order() {
        let first = Span::styled("x".repeat(2_500), theme::ERROR);
        let second = Span::styled("y".repeat(2_500), theme::INFO);
        let view = TextView::new(vec![Line::from(vec![first, second])]);
        assert_eq!(view.lines.len(), 3);
        let spans: Vec<&Span<'static>> = view.lines.iter().flat_map(|line| &line.spans).collect();
        let text: String = spans.iter().map(|span| span.content.as_ref()).collect();
        assert_eq!(text, format!("{}{}", "x".repeat(2_500), "y".repeat(2_500)));
        for span in spans {
            let expected = if span.content.starts_with('x') {
                theme::ERROR
            } else {
                theme::INFO
            };
            assert_eq!(span.style, expected);
        }
    }

    #[test]
    fn an_empty_span_after_a_piece_boundary_adds_no_blank_line() {
        let text = "a".repeat(4_096);
        let line = Line::from(vec![Span::raw(text.clone()), Span::raw("")]);
        let view = TextView::new(vec![line]);
        assert_eq!(view.lines.len(), 2);
        assert_eq!(stored_text(&view).concat(), text);
    }

    #[test]
    fn a_combining_mark_stays_with_its_base_at_the_split_point() {
        let text = format!("{}e\u{301}TAIL", "a".repeat(2_047));
        let mut view = TextView::new(vec![Line::from(text)]);
        let rendered = render(&mut view, 80, 40);
        let flat: String = rendered.lines().collect();
        assert!(flat.contains("e\u{301}TAIL"), "{flat}");
    }

    #[test]
    fn a_zwj_sequence_across_the_limit_stays_in_one_stored_line() {
        let emoji = "\u{1F469}\u{200D}\u{1F4BB}";
        for padding in [2_045, 2_046, 2_047, 2_048] {
            let text = format!("{}{emoji}tail", "a".repeat(padding));
            let view = TextView::new(vec![Line::from(text.clone())]);
            let stored = stored_text(&view);
            assert_eq!(stored.concat(), text, "{padding}");
            for piece in &stored {
                assert!(!piece.starts_with('\u{200D}'), "{padding}");
                assert!(!piece.ends_with('\u{200D}'), "{padding}");
                assert!(
                    piece.contains(emoji) || !piece.contains('\u{200D}'),
                    "{padding}"
                );
            }
        }
    }

    #[test]
    fn a_line_of_exactly_the_limit_is_stored_unchanged() {
        let line = Line::from(vec![
            Span::raw("a".repeat(1_000)),
            Span::raw("b".repeat(1_048)),
        ]);
        let view = TextView::new(vec![line.clone()]);
        assert_eq!(view.lines, VecDeque::from(vec![line]));
        let over = TextView::new(vec![Line::from("a".repeat(2_049))]);
        assert_eq!(over.lines.len(), 2);
    }

    #[test]
    fn splitting_never_breaks_multi_byte_or_wide_characters() {
        for unit in ["é", "日", "a日é"] {
            let text = unit.repeat(3_000);
            let mut tail = TextView::tail(100);
            tail.push(Line::from(text.clone()));
            let view = TextView::new(vec![Line::from(text.clone())]);
            for stored in [&tail, &view] {
                assert_eq!(stored_text(stored).concat(), text, "{unit}");
            }
        }
    }

    #[test]
    fn one_pushed_line_counts_once_per_stored_line_against_the_cap() {
        let mut view = TextView::tail(10);
        pushed(&mut view, 1, 9);
        view.push(Line::from("z".repeat(5_000)));
        assert_eq!(view.lines.len(), 10);
        assert_eq!(
            view.lines.front().map(ToString::to_string),
            Some("line 3".to_owned())
        );
    }

    #[test]
    fn a_fixed_view_that_fits_stays_at_the_top_when_the_area_shrinks() {
        let mut view = numbered(8);
        render(&mut view, 20, 10);
        assert!(!view.is_following());
        let shrunk = render(&mut view, 20, 3);
        assert_eq!(shrunk.lines().next(), Some("line 1"));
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
