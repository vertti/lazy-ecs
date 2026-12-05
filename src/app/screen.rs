use std::sync::atomic::{AtomicU64, Ordering};

use ratatui::Frame;
use ratatui::crossterm::event::KeyEvent;
use ratatui::layout::Rect;

use super::effect::Effect;
use super::model::Context;
use super::request::Response;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct ScreenId(u64);

impl ScreenId {
    pub(crate) fn next() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        Self(NEXT.fetch_add(1, Ordering::Relaxed))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Hint {
    pub(crate) key: &'static str,
    pub(crate) label: &'static str,
}

pub(crate) trait Screen {
    fn id(&self) -> ScreenId;
    fn title(&self) -> String;
    fn hints(&self) -> Vec<Hint>;
    fn is_busy(&self) -> bool;
    fn wants_text_input(&self) -> bool {
        false
    }
    fn has_dialog(&self) -> bool {
        false
    }
    fn on_enter(&mut self, ctx: &Context) -> Vec<Effect>;
    fn on_key(&mut self, key: KeyEvent, ctx: &Context) -> Outcome;
    fn on_response(&mut self, response: Response, ctx: &Context) -> Outcome;
    fn draw(&mut self, frame: &mut Frame<'_>, area: Rect, ctx: &Context);
}

#[derive(Default)]
pub(crate) struct Outcome {
    pub(crate) nav: Nav,
    pub(crate) effects: Vec<Effect>,
    pub(crate) status: Option<String>,
}

impl Outcome {
    pub(crate) fn push(screen: Box<dyn Screen>) -> Self {
        Self {
            nav: Nav::Push(screen),
            ..Self::default()
        }
    }

    pub(crate) fn effects(effects: Vec<Effect>) -> Self {
        Self {
            effects,
            ..Self::default()
        }
    }

    pub(crate) fn status(text: String) -> Self {
        Self {
            status: Some(text),
            ..Self::default()
        }
    }
}

#[derive(Default)]
pub(crate) enum Nav {
    #[default]
    Stay,
    Push(Box<dyn Screen>),
}
