use ratatui::crossterm::event::KeyEvent;

use super::request::Response;
use super::screen::ScreenId;

#[derive(Debug, Clone, PartialEq)]
#[expect(
    clippy::large_enum_variant,
    reason = "Msg::Aws carries a Response by value as the contract says; messages are not stored in bulk"
)]
pub(crate) enum Msg {
    Key(KeyEvent),
    Paste(String),
    Tick,
    Status(String),
    Aws {
        origin: ScreenId,
        response: Response,
    },
}
