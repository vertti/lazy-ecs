#![expect(
    clippy::redundant_pub_crate,
    reason = "unreachable_pub rejects plain pub in a binary crate, so pub(crate) is the only visibility"
)]

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout};
use ratatui::style::Stylize as _;
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use crate::app::{Hint, Model};

pub(crate) fn draw(frame: &mut Frame<'_>, model: &mut Model) {
    let [header, body, footer] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Min(0),
        Constraint::Length(1),
    ])
    .areas(frame.area());

    frame.render_widget(Paragraph::new(header_line(model)), header);
    if let Some(screen) = model.screens.last_mut() {
        screen.draw(frame, body, &model.context);
    }
    let hints = model.screens.last().map(|screen| screen.hints());
    frame.render_widget(
        Paragraph::new(footer_line(&hints.unwrap_or_default())),
        footer,
    );
}

fn header_line(model: &Model) -> Line<'static> {
    let breadcrumb: Vec<String> = model.screens.iter().map(|screen| screen.title()).collect();
    let context = &model.context;
    Line::from(format!(
        "{}  {} {}",
        breadcrumb.join(" > "),
        context.profile_label,
        context.region
    ))
    .bold()
}

fn footer_line(hints: &[Hint]) -> Line<'static> {
    let mut spans = Vec::new();
    for hint in hints {
        spans.push(Span::from(hint.key).bold());
        spans.push(Span::from(format!(" {}  ", hint.label)));
    }
    Line::from(spans)
}

#[cfg(test)]
mod tests {
    use lazy_ecs_core::time::TimeZone;
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use ratatui::buffer::Cell;

    use super::*;
    use crate::app::{Context, ScreenId};
    use crate::screens::placeholder::PlaceholderScreen;

    fn render(width: u16, height: u16) -> String {
        let context = Context {
            profile_label: "dev".to_owned(),
            region: "eu-west-1".to_owned(),
            account_id: None,
            time_zone: TimeZone::UTC,
        };
        let root = Box::new(PlaceholderScreen::new(ScreenId::next()));
        let (mut model, _) = Model::start(context, root);
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        terminal.draw(|frame| draw(frame, &mut model)).unwrap();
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

    #[test]
    fn renders_without_panicking_in_tiny_areas() {
        for (width, height) in [(1, 1), (2, 1), (1, 2), (20, 1), (3, 3)] {
            render(width, height);
        }
    }
}
