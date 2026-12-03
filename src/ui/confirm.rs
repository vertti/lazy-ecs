use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent};
use ratatui::layout::{Constraint, Rect};
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Clear, Paragraph};

use super::theme;
use crate::app::Context;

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
    focus: Answer,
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
            focus: Answer::No,
        }
    }

    pub(crate) const fn on_key(&mut self, key: KeyEvent) -> Option<Answer> {
        match key.code {
            KeyCode::Char('y' | 'Y') => Some(Answer::Yes),
            KeyCode::Char('n' | 'N') | KeyCode::Esc => Some(Answer::No),
            KeyCode::Enter => Some(self.focus),
            KeyCode::Left | KeyCode::Right | KeyCode::Tab | KeyCode::Char('h' | 'l') => {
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

    pub(crate) fn draw(&self, frame: &mut Frame<'_>, area: Rect) {
        let popup = area.centered(Constraint::Max(60), Constraint::Max(8));
        let lines = vec![
            Line::styled(self.action.clone(), theme::HEADER),
            Line::from(format!("Target:  {}", self.target)),
            Line::from(format!("Account: {}", self.account)),
            Line::from(format!("Region:  {}", self.region)),
            Line::default(),
            Line::from(vec![
                self.button(Answer::Yes, "[ Yes (y) ]"),
                Span::raw("  "),
                self.button(Answer::No, "[ No (n) ]"),
            ]),
        ];
        frame.render_widget(Clear, popup);
        let block = Block::bordered().title(" Confirm ");
        frame.render_widget(Paragraph::new(lines).block(block), popup);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::testing::{key, render_frame, test_context};

    fn confirm() -> Confirm {
        Confirm::new(
            "Force new deployment",
            "web-api in cluster production",
            &test_context(),
        )
    }

    #[test]
    fn enter_answers_no_by_default() {
        assert_eq!(confirm().on_key(key(KeyCode::Enter)), Some(Answer::No));
    }

    #[test]
    fn answer_keys() {
        let cases = [
            (KeyCode::Char('y'), Answer::Yes),
            (KeyCode::Char('Y'), Answer::Yes),
            (KeyCode::Char('n'), Answer::No),
            (KeyCode::Char('N'), Answer::No),
            (KeyCode::Esc, Answer::No),
        ];
        for (code, answer) in cases {
            assert_eq!(confirm().on_key(key(code)), Some(answer), "{code:?}");
        }
    }

    #[test]
    fn moving_focus_changes_what_enter_answers() {
        for code in [KeyCode::Left, KeyCode::Right, KeyCode::Tab] {
            let mut dialog = confirm();
            assert_eq!(dialog.on_key(key(code)), None, "{code:?}");
            assert_eq!(dialog.on_key(key(KeyCode::Enter)), Some(Answer::Yes));
            dialog.on_key(key(code));
            assert_eq!(dialog.on_key(key(KeyCode::Enter)), Some(Answer::No));
        }
    }

    #[test]
    fn other_keys_are_ignored() {
        assert_eq!(confirm().on_key(key(KeyCode::Char('x'))), None);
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
