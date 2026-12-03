use lazy_ecs_core::time::TimeZone;
use ratatui::Frame;
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::buffer::Cell;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::app::{Context, Screen};

pub(crate) fn test_context() -> Context {
    Context {
        profile_label: "dev".to_owned(),
        region: "eu-west-1".to_owned(),
        account_id: Some("123456789012".to_owned()),
        time_zone: TimeZone::UTC,
    }
}

pub(crate) fn key(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::NONE)
}

pub(crate) fn render_frame(width: u16, height: u16, draw: impl FnOnce(&mut Frame<'_>)) -> String {
    let mut terminal = Terminal::new(TestBackend::new(width, height)).expect("test backend");
    terminal.draw(draw).expect("draw");
    let cells = terminal.backend().buffer().content();
    cells
        .chunks(usize::from(width.max(1)))
        .map(|row| row.iter().map(Cell::symbol).collect::<String>())
        .map(|line| {
            line.replace(env!("CARGO_PKG_VERSION"), "VERSION")
                .trim_end()
                .to_owned()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

pub(crate) fn render(screen: &mut dyn Screen, width: u16, height: u16) -> String {
    let ctx = test_context();
    render_frame(width, height, |frame| {
        screen.draw(frame, frame.area(), &ctx);
    })
}
