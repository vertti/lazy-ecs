use lazy_ecs_core::container::LogTarget;

use super::request::Request;
use super::screen::ScreenId;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Effect {
    Aws {
        origin: ScreenId,
        request: Request,
    },
    StartTail {
        origin: ScreenId,
        generation: u64,
        target: LogTarget,
        filter: Option<String>,
    },
    StopTail {
        origin: ScreenId,
    },
    OpenUrl(String),
    Quit,
}
