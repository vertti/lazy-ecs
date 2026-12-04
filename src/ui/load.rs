use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::Line;
use ratatui::widgets::{Paragraph, Wrap};

use super::theme;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Load<T> {
    Loading,
    Failed(String),
    Ready(T),
}

impl<T> Load<T> {
    pub(crate) const fn is_loading(&self) -> bool {
        matches!(self, Self::Loading)
    }
}

/// Draws the loading and failed states; draws nothing when the data is ready.
pub(crate) fn draw_pending<T>(frame: &mut Frame<'_>, area: Rect, load: &Load<T>) {
    let lines = match load {
        Load::Loading => vec![Line::styled("Loading...", theme::DIM)],
        Load::Failed(message) => vec![
            Line::styled(message.clone(), theme::ERROR),
            Line::styled("Press r to retry", theme::DIM),
        ],
        Load::Ready(_) => return,
    };
    frame.render_widget(Paragraph::new(lines).wrap(Wrap { trim: false }), area);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::testing::render_frame;

    fn render(load: &Load<()>, width: u16, height: u16) -> String {
        render_frame(width, height, |frame| {
            draw_pending(frame, frame.area(), load);
        })
    }

    #[test]
    fn only_loading_is_loading() {
        assert!(Load::<()>::Loading.is_loading());
        assert!(!Load::<()>::Failed(String::new()).is_loading());
        assert!(!Load::Ready(()).is_loading());
    }

    #[test]
    fn loading_snapshots() {
        insta::assert_snapshot!("loading_80x24", render(&Load::Loading, 80, 24));
        insta::assert_snapshot!("loading_20x5", render(&Load::Loading, 20, 5));
    }

    #[test]
    fn failed_snapshots() {
        let load = Load::Failed("ListClusters: AccessDenied: not allowed".to_owned());
        insta::assert_snapshot!("failed_80x24", render(&load, 80, 24));
        insta::assert_snapshot!("failed_20x5", render(&load, 20, 5));
    }

    #[test]
    fn ready_draws_nothing() {
        assert_eq!(render(&Load::Ready(()), 20, 2), "\n");
    }
}
