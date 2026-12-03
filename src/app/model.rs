use lazy_ecs_core::time::TimeZone;

use super::effect::Effect;
use super::screen::Screen;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Context {
    pub(crate) profile_label: String,
    pub(crate) region: String,
    pub(crate) account_id: Option<String>,
    pub(crate) time_zone: TimeZone,
}

pub(crate) struct Model {
    pub(crate) screens: Vec<Box<dyn Screen>>,
    pub(crate) context: Context,
    pub(crate) status: Option<String>,
    pub(crate) tick: u64,
    pub(crate) help: bool,
}

impl Model {
    pub(crate) fn start(context: Context, mut root: Box<dyn Screen>) -> (Self, Vec<Effect>) {
        let effects = root.on_enter(&context);
        let model = Self {
            screens: vec![root],
            context,
            status: None,
            tick: 0,
            help: false,
        };
        (model, effects)
    }

    pub(crate) fn is_busy(&self) -> bool {
        self.screens.iter().any(|screen| screen.is_busy())
    }
}
