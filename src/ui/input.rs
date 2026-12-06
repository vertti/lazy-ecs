use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::text::{Line, Span};

use super::theme;

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(crate) struct Input {
    text: String,
    cursor: usize,
}

impl Input {
    pub(crate) fn text(&self) -> &str {
        &self.text
    }

    pub(crate) const fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    pub(crate) fn clear(&mut self) {
        self.text.clear();
        self.cursor = 0;
    }

    fn char_count(&self) -> usize {
        self.text.chars().count()
    }

    fn byte_index(&self, char_index: usize) -> usize {
        self.text
            .char_indices()
            .nth(char_index)
            .map_or(self.text.len(), |(index, _)| index)
    }

    /// Returns true when the text changed.
    pub(crate) fn on_key(&mut self, key: KeyEvent) -> bool {
        let altgr = KeyModifiers::CONTROL | KeyModifiers::ALT;
        let held = key.modifiers & altgr;
        match key.code {
            // Control and Alt together are AltGr on Windows, which types a character.
            KeyCode::Char(c) if held.is_empty() || held == altgr => {
                self.text.insert(self.byte_index(self.cursor), c);
                self.cursor = self.cursor.saturating_add(1);
                true
            }
            KeyCode::Backspace if self.cursor > 0 => {
                self.cursor = self.cursor.saturating_sub(1);
                self.text.remove(self.byte_index(self.cursor));
                true
            }
            KeyCode::Delete if self.cursor < self.char_count() => {
                self.text.remove(self.byte_index(self.cursor));
                true
            }
            KeyCode::Left => {
                self.cursor = self.cursor.saturating_sub(1);
                false
            }
            KeyCode::Right => {
                self.cursor = self.cursor.saturating_add(1).min(self.char_count());
                false
            }
            KeyCode::Home => {
                self.cursor = 0;
                false
            }
            KeyCode::End => {
                self.cursor = self.char_count();
                false
            }
            _ => false,
        }
    }

    pub(crate) fn line(&self, prompt: &'static str) -> Line<'static> {
        let before: String = self.text.chars().take(self.cursor).collect();
        let at: String = self.text.chars().skip(self.cursor).take(1).collect();
        let after: String = self
            .text
            .chars()
            .skip(self.cursor.saturating_add(1))
            .collect();
        let at = if at.is_empty() { " ".to_owned() } else { at };
        Line::from(vec![
            Span::styled(prompt, theme::KEY_HINT),
            Span::raw(before),
            Span::styled(at, theme::CURSOR),
            Span::raw(after),
        ])
    }
}

#[cfg(test)]
mod tests {
    use ratatui::layout::Rect;

    use super::*;
    use crate::ui::testing::{key, render_frame};

    fn typed(text: &str) -> Input {
        let mut input = Input::default();
        for c in text.chars() {
            input.on_key(key(KeyCode::Char(c)));
        }
        input
    }

    #[test]
    fn typing_inserts_at_the_cursor() {
        let mut input = typed("ac");
        input.on_key(key(KeyCode::Left));
        assert!(input.on_key(key(KeyCode::Char('b'))));
        assert_eq!(input.text(), "abc");
    }

    #[test]
    fn backspace_and_delete_remove_around_the_cursor() {
        let mut input = typed("mnop");
        input.on_key(key(KeyCode::Left));
        assert!(input.on_key(key(KeyCode::Backspace)));
        assert_eq!(input.text(), "mnp");
        assert!(input.on_key(key(KeyCode::Delete)));
        assert_eq!(input.text(), "mn");
        assert!(!input.on_key(key(KeyCode::Delete)));
    }

    #[test]
    fn backspace_at_the_start_changes_nothing() {
        let mut input = typed("a");
        input.on_key(key(KeyCode::Home));
        assert!(!input.on_key(key(KeyCode::Backspace)));
        assert_eq!(input.text(), "a");
    }

    #[test]
    fn cursor_keys_stay_inside_the_text() {
        let mut input = typed("ab");
        input.on_key(key(KeyCode::Right));
        input.on_key(key(KeyCode::Char('c')));
        assert_eq!(input.text(), "abc");
        for _ in 0..5 {
            input.on_key(key(KeyCode::Left));
        }
        input.on_key(key(KeyCode::Char('x')));
        assert_eq!(input.text(), "xabc");
        input.on_key(key(KeyCode::End));
        input.on_key(key(KeyCode::Char('y')));
        assert_eq!(input.text(), "xabcy");
    }

    #[test]
    fn multi_byte_characters_are_edited_whole() {
        let mut input = typed("aéb");
        input.on_key(key(KeyCode::Left));
        input.on_key(key(KeyCode::Backspace));
        assert_eq!(input.text(), "ab");
        let mut input = typed("日本");
        input.on_key(key(KeyCode::Home));
        input.on_key(key(KeyCode::Delete));
        assert_eq!(input.text(), "本");
    }

    #[test]
    fn a_character_typed_with_altgr_is_inserted() {
        let mut input = Input::default();
        let altgr = KeyModifiers::CONTROL | KeyModifiers::ALT;
        assert!(input.on_key(KeyEvent::new(KeyCode::Char('@'), altgr)));
        assert!(!input.on_key(KeyEvent::new(KeyCode::Char('a'), KeyModifiers::ALT)));
        assert_eq!(input.text(), "@");
    }

    #[test]
    fn control_characters_are_not_inserted() {
        let mut input = Input::default();
        let ctrl_a = KeyEvent::new(KeyCode::Char('a'), KeyModifiers::CONTROL);
        assert!(!input.on_key(ctrl_a));
        assert!(input.is_empty());
    }

    #[test]
    fn clear_empties_the_text() {
        let mut input = typed("abc");
        input.clear();
        assert!(input.is_empty());
        input.on_key(key(KeyCode::Char('z')));
        assert_eq!(input.text(), "z");
    }

    #[test]
    fn renders_the_prompt_and_text() {
        let input = typed("web");
        for (width, height) in [(80, 24), (20, 5)] {
            let rendered = render_frame(width, height, |frame| {
                frame.render_widget(input.line("/ "), Rect::new(0, 0, width, 1));
            });
            insta::assert_snapshot!(format!("input_{width}x{height}"), rendered);
        }
    }
}
