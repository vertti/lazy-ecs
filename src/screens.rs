#![expect(
    dead_code,
    reason = "the stub screens are constructed by the wave 2 screens"
)]

macro_rules! stub_screen {
    ($name:ident, $label:literal, ($($arg:ident: $ty:ty),*), $title:expr) => {
        pub(crate) struct $name {
            id: $crate::app::ScreenId,
            title: String,
        }

        impl $name {
            pub(crate) fn new(id: $crate::app::ScreenId, $($arg: $ty),*) -> Self {
                Self { id, title: $title }
            }
        }

        impl $crate::app::Screen for $name {
            fn id(&self) -> $crate::app::ScreenId {
                self.id
            }

            fn title(&self) -> String {
                self.title.clone()
            }

            fn hints(&self) -> Vec<$crate::app::Hint> {
                Vec::new()
            }

            fn is_busy(&self) -> bool {
                false
            }

            fn on_enter(&mut self, _ctx: &$crate::app::Context) -> Vec<$crate::app::Effect> {
                Vec::new()
            }

            fn on_key(
                &mut self,
                _key: ratatui::crossterm::event::KeyEvent,
                _ctx: &$crate::app::Context,
            ) -> $crate::app::Outcome {
                $crate::app::Outcome::default()
            }

            fn on_response(
                &mut self,
                _response: $crate::app::Response,
                _ctx: &$crate::app::Context,
            ) -> $crate::app::Outcome {
                $crate::app::Outcome::default()
            }

            fn draw(
                &mut self,
                frame: &mut ratatui::Frame<'_>,
                area: ratatui::layout::Rect,
                _ctx: &$crate::app::Context,
            ) {
                let text = concat!($label, ": not implemented yet");
                frame.render_widget(ratatui::widgets::Paragraph::new(text), area);
            }
        }
    };
}

pub(crate) mod cluster;
pub(crate) mod clusters;
pub(crate) mod compare;
pub(crate) mod env;
pub(crate) mod events;
pub(crate) mod history;
pub(crate) mod logs;
pub(crate) mod metrics;
pub(crate) mod ports;
pub(crate) mod secrets;
pub(crate) mod service;
pub(crate) mod task;
pub(crate) mod text;
pub(crate) mod volumes;
