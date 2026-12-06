use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyEventKind};
use ratatui::layout::{Constraint, Rect};
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Clear, Paragraph, Wrap};

use super::theme;
use crate::app::Context;

const MAX_WIDTH: u16 = 60;
const HOW_TO_ANSWER: &str = "Choose with ← →, then press Enter";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Answer {
    Yes,
    No,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Confirm {
    action: String,
    target: String,
    account: String,
    region: String,
    note: Option<String>,
    focus: Answer,
    fits: bool,
}

impl Confirm {
    pub(crate) fn new(action: &str, target: &str, ctx: &Context) -> Self {
        Self {
            action: action.to_owned(),
            target: target.to_owned(),
            account: ctx
                .account_id
                .clone()
                .unwrap_or_else(|| "unknown".to_owned()),
            region: ctx.region.clone(),
            note: None,
            focus: Answer::No,
            fits: false,
        }
    }

    pub(crate) fn with_note(mut self, note: &str) -> Self {
        self.note = Some(note.to_owned());
        self
    }

    const fn affirm(&self) -> Option<Answer> {
        if self.fits { Some(Answer::Yes) } else { None }
    }

    // No letter answers Yes: a paste can arrive as key presses, and printable text holds no arrow key.
    pub(crate) const fn on_key(&mut self, key: KeyEvent) -> Option<Answer> {
        if matches!(key.kind, KeyEventKind::Repeat) {
            return None;
        }
        match key.code {
            KeyCode::Char('n' | 'N') | KeyCode::Esc => Some(Answer::No),
            KeyCode::Enter => match self.focus {
                Answer::Yes => self.affirm(),
                Answer::No => Some(Answer::No),
            },
            KeyCode::Left | KeyCode::Right => {
                self.focus = match self.focus {
                    Answer::Yes => Answer::No,
                    Answer::No => Answer::Yes,
                };
                None
            }
            _ => None,
        }
    }

    fn button(&self, answer: Answer, label: &'static str) -> Span<'static> {
        let style = if self.focus == answer {
            theme::SELECTED
        } else {
            Style::new()
        };
        Span::styled(label, style)
    }

    fn lines(&self) -> Vec<Line<'static>> {
        let mut lines = vec![
            Line::styled(self.action.clone(), theme::HEADER),
            Line::from(format!("Target:  {}", self.target)),
            Line::from(format!("Account: {}", self.account)),
            Line::from(format!("Region:  {}", self.region)),
        ];
        if let Some(note) = &self.note {
            lines.push(Line::default());
            lines.push(Line::from(note.clone()));
        }
        lines.push(Line::default());
        lines.push(Line::from(vec![
            self.button(Answer::Yes, "[ Yes ]"),
            Span::raw("  "),
            self.button(Answer::No, "[ No ]"),
        ]));
        lines.push(Line::styled(HOW_TO_ANSWER, theme::DIM));
        lines
    }

    pub(crate) fn draw(&mut self, frame: &mut Frame<'_>, area: Rect) {
        let paragraph = Paragraph::new(self.lines()).wrap(Wrap { trim: false });
        let inner_width = area.width.min(MAX_WIDTH).saturating_sub(2);
        let rows = paragraph.line_count(inner_width.max(1));
        let height = u16::try_from(rows.saturating_add(2)).unwrap_or(u16::MAX);
        self.fits = inner_width >= 1 && height <= area.height;
        if !self.fits {
            frame.render_widget(Clear, area);
            frame.render_widget(Paragraph::new("Enlarge the terminal to confirm"), area);
            return;
        }
        let popup = area.centered(Constraint::Max(MAX_WIDTH), Constraint::Max(height));
        frame.render_widget(Clear, popup);
        let block = Block::bordered().title(" Confirm ");
        frame.render_widget(paragraph.block(block), popup);
    }
}

#[cfg(test)]
mod tests {
    use ratatui::crossterm::event::KeyModifiers;

    use super::*;
    use crate::ui::testing::{key, render_frame, test_context};

    fn unseen() -> Confirm {
        Confirm::new(
            "Force new deployment",
            "web-api in cluster production",
            &test_context(),
        )
    }

    fn drawn_at(dialog: &mut Confirm, width: u16, height: u16) {
        render_frame(width, height, |frame| dialog.draw(frame, frame.area()));
    }

    fn confirm() -> Confirm {
        let mut dialog = unseen();
        drawn_at(&mut dialog, 80, 24);
        dialog
    }

    fn repeat(code: KeyCode) -> KeyEvent {
        KeyEvent::new_with_kind(code, KeyModifiers::NONE, KeyEventKind::Repeat)
    }

    #[test]
    fn a_repeated_key_neither_answers_nor_moves_the_focus() {
        let mut dialog = confirm();
        for code in [KeyCode::Left, KeyCode::Char('n'), KeyCode::Enter] {
            assert_eq!(dialog.on_key(repeat(code)), None, "{code:?}");
        }
        assert_eq!(dialog.on_key(key(KeyCode::Enter)), Some(Answer::No));
        dialog.on_key(key(KeyCode::Left));
        assert_eq!(dialog.on_key(repeat(KeyCode::Enter)), None);
        assert_eq!(dialog.on_key(key(KeyCode::Enter)), Some(Answer::Yes));
    }

    #[test]
    fn a_dialog_that_was_never_drawn_refuses_yes() {
        let mut dialog = unseen();
        dialog.on_key(key(KeyCode::Left));
        assert_eq!(dialog.on_key(key(KeyCode::Enter)), None);
        assert_eq!(dialog.on_key(key(KeyCode::Char('n'))), Some(Answer::No));
    }

    #[test]
    fn a_clipped_dialog_refuses_yes_but_still_answers_no() {
        let mut dialog = unseen();
        drawn_at(&mut dialog, 20, 5);
        dialog.on_key(key(KeyCode::Left));
        assert_eq!(dialog.on_key(key(KeyCode::Enter)), None);
        assert_eq!(dialog.on_key(key(KeyCode::Char('n'))), Some(Answer::No));
        assert_eq!(dialog.on_key(key(KeyCode::Char('N'))), Some(Answer::No));
        assert_eq!(dialog.on_key(key(KeyCode::Esc)), Some(Answer::No));
    }

    #[test]
    fn shrinking_after_focus_moved_to_yes_refuses_enter() {
        let mut dialog = confirm();
        dialog.on_key(key(KeyCode::Left));
        drawn_at(&mut dialog, 20, 5);
        assert_eq!(dialog.on_key(key(KeyCode::Enter)), None);
        drawn_at(&mut dialog, 80, 24);
        assert_eq!(dialog.on_key(key(KeyCode::Enter)), Some(Answer::Yes));
    }

    #[test]
    fn a_dialog_with_no_visible_inner_width_refuses_yes() {
        for width in [0, 1, 2] {
            let mut dialog = unseen();
            drawn_at(&mut dialog, width, 250);
            dialog.on_key(key(KeyCode::Left));
            assert_eq!(dialog.on_key(key(KeyCode::Enter)), None, "{width}");
        }
    }

    #[test]
    fn a_clipped_dialog_shows_only_the_resize_prompt() {
        let mut dialog = unseen();
        let rendered = render_frame(40, 5, |frame| {
            let screen = Paragraph::new("x".repeat(200)).wrap(Wrap { trim: false });
            frame.render_widget(screen, frame.area());
            dialog.draw(frame, frame.area());
        });
        assert_eq!(rendered.trim_end(), "Enlarge the terminal to confirm");
        let mut tiny = unseen();
        render_frame(0, 0, |frame| tiny.draw(frame, frame.area()));
        render_frame(1, 1, |frame| tiny.draw(frame, frame.area()));
    }

    #[test]
    fn enter_answers_no_by_default() {
        assert_eq!(confirm().on_key(key(KeyCode::Enter)), Some(Answer::No));
    }

    #[test]
    fn n_and_escape_answer_no() {
        for code in [KeyCode::Char('n'), KeyCode::Char('N'), KeyCode::Esc] {
            assert_eq!(confirm().on_key(key(code)), Some(Answer::No), "{code:?}");
        }
    }

    #[test]
    fn an_arrow_key_then_enter_answers_yes_and_a_second_arrow_takes_it_back() {
        for code in [KeyCode::Left, KeyCode::Right] {
            let mut dialog = confirm();
            assert_eq!(dialog.on_key(key(code)), None, "{code:?}");
            assert_eq!(dialog.on_key(key(KeyCode::Enter)), Some(Answer::Yes));
            dialog.on_key(key(code));
            assert_eq!(dialog.on_key(key(KeyCode::Enter)), Some(Answer::No));
        }
    }

    #[test]
    fn a_key_that_text_can_hold_neither_answers_yes_nor_moves_the_focus() {
        for code in [
            KeyCode::Char('y'),
            KeyCode::Char('Y'),
            KeyCode::Char('h'),
            KeyCode::Char('l'),
            KeyCode::Char('x'),
            KeyCode::Tab,
            KeyCode::BackTab,
        ] {
            let mut dialog = confirm();
            assert_eq!(dialog.on_key(key(code)), None, "{code:?}");
            assert_eq!(dialog.on_key(key(KeyCode::Enter)), Some(Answer::No));
        }
    }

    #[test]
    fn enter_after_text_answers_with_the_button_selected_before_the_text() {
        for (selected, answer) in [(false, Answer::No), (true, Answer::Yes)] {
            let mut dialog = confirm();
            if selected {
                dialog.on_key(key(KeyCode::Left));
            }
            for code in [KeyCode::Char('y'), KeyCode::Char('x'), KeyCode::Tab] {
                assert_eq!(dialog.on_key(key(code)), None, "{selected} {code:?}");
            }
            assert_eq!(
                dialog.on_key(key(KeyCode::Enter)),
                Some(answer),
                "{selected}"
            );
        }
    }

    #[test]
    fn the_dialog_says_how_to_answer() {
        let rendered = render(80, 24);
        assert!(rendered.contains("[ Yes ]  [ No ]"), "{rendered}");
        assert!(
            rendered.contains("Choose with ← →, then press Enter"),
            "{rendered}"
        );
    }

    #[test]
    fn an_unknown_account_is_labelled_unknown() {
        let mut ctx = test_context();
        ctx.account_id = None;
        assert_eq!(Confirm::new("Stop", "task", &ctx).account, "unknown");
    }

    fn render(width: u16, height: u16) -> String {
        render_frame(width, height, |frame| {
            confirm().draw(frame, frame.area());
        })
    }

    const NOTE: &str = "ECS will start a replacement task to maintain the service's desired count.";

    #[test]
    fn a_note_is_wrapped_inside_the_popup_with_every_word_visible() {
        let rendered = render_frame(80, 24, |frame| {
            confirm().with_note(NOTE).draw(frame, frame.area());
        });
        let flat: String = rendered
            .lines()
            .map(|line| line.trim_matches(|c: char| c == '│' || c.is_whitespace()))
            .collect::<Vec<_>>()
            .join(" ");
        for word in NOTE.split_whitespace() {
            assert!(flat.contains(word), "{word}: {rendered}");
        }
        insta::assert_snapshot!(rendered);
    }

    #[test]
    fn a_long_target_is_wrapped_and_fully_visible() {
        let words: Vec<String> = (0..16).map(|n| format!("word{n:02}")).collect();
        let target = words.join(" ");
        let rendered = render_frame(80, 24, |frame| {
            Confirm::new("Stop task", &target, &test_context()).draw(frame, frame.area());
        });
        assert!(target.len() >= 80);
        for word in &words {
            assert!(rendered.contains(word.as_str()), "{word}: {rendered}");
        }
    }

    #[test]
    fn a_note_renders_without_panicking_at_20x5_and_tiny() {
        for (width, height) in [(20, 5), (1, 1), (0, 0)] {
            render_frame(width, height, |frame| {
                confirm().with_note(NOTE).draw(frame, frame.area());
            });
        }
    }

    #[test]
    fn renders_at_80x24() {
        insta::assert_snapshot!(render(80, 24));
    }

    #[test]
    fn renders_at_20x5() {
        insta::assert_snapshot!(render(20, 5));
    }

    #[test]
    fn renders_without_panicking_in_a_tiny_area() {
        render(1, 1);
    }
}
