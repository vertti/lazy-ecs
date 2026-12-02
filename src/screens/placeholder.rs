use ratatui::Frame;
use ratatui::crossterm::event::KeyEvent;
use ratatui::layout::Rect;
use ratatui::style::Stylize as _;
use ratatui::text::Line;
use ratatui::widgets::Paragraph;

use crate::app::{Context, Effect, Hint, Nav, Outcome, Response, Screen, ScreenId};

pub(crate) struct PlaceholderScreen {
    id: ScreenId,
}

impl PlaceholderScreen {
    pub(crate) const fn new(id: ScreenId) -> Self {
        Self { id }
    }
}

impl Screen for PlaceholderScreen {
    fn id(&self) -> ScreenId {
        self.id
    }

    fn title(&self) -> String {
        "lazy-ecs".to_owned()
    }

    fn hints(&self) -> Vec<Hint> {
        vec![Hint {
            key: "q",
            label: "quit",
        }]
    }

    fn is_busy(&self) -> bool {
        false
    }

    fn on_enter(&mut self, _ctx: &Context) -> Vec<Effect> {
        Vec::new()
    }

    fn on_key(&mut self, _key: KeyEvent, _ctx: &Context) -> Outcome {
        Outcome {
            nav: Nav::Stay,
            effects: Vec::new(),
        }
    }

    fn on_response(&mut self, _response: Response, _ctx: &Context) -> Outcome {
        Outcome::default()
    }

    fn draw(&mut self, frame: &mut Frame<'_>, area: Rect, ctx: &Context) {
        let lines = vec![
            Line::from(format!("lazy-ecs {}", env!("CARGO_PKG_VERSION"))).bold(),
            Line::from(format!("profile: {}", ctx.profile_label)),
            Line::from(format!("region: {}", ctx.region)),
        ];
        frame.render_widget(Paragraph::new(lines), area);
    }
}

#[cfg(test)]
mod tests {
    use lazy_ecs_core::time::TimeZone;
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use ratatui::buffer::Cell;

    use super::*;

    fn render(width: u16, height: u16) -> String {
        let context = Context {
            profile_label: "dev".to_owned(),
            region: "eu-west-1".to_owned(),
            account_id: None,
            time_zone: TimeZone::UTC,
        };
        let mut screen = PlaceholderScreen::new(ScreenId::next());
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        terminal
            .draw(|frame| screen.draw(frame, frame.area(), &context))
            .unwrap();
        let width = usize::from(width);
        let cells = terminal.backend().buffer().content();
        cells
            .chunks(width)
            .map(|row| row.iter().map(Cell::symbol).collect::<String>())
            .map(|line| {
                line.replace(env!("CARGO_PKG_VERSION"), "VERSION")
                    .trim_end()
                    .to_owned()
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn renders_at_80x24() {
        insta::assert_snapshot!(render(80, 24));
    }

    #[test]
    fn renders_at_20x5() {
        insta::assert_snapshot!(render(20, 5));
    }
}
