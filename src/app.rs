#![expect(
    clippy::redundant_pub_crate,
    reason = "unreachable_pub rejects plain pub in a binary crate, so pub(crate) is the only visibility"
)]
#![expect(
    dead_code,
    reason = "variants, fields and trait methods are used by screens from wave 1 on"
)]

pub(crate) mod effect;
pub(crate) mod model;
pub(crate) mod msg;
pub(crate) mod request;
pub(crate) mod screen;
pub(crate) mod update;

pub(crate) use effect::Effect;
pub(crate) use model::{Context, Model};
pub(crate) use msg::Msg;
pub(crate) use request::{Request, Response};
pub(crate) use screen::{Hint, Nav, Outcome, Screen, ScreenId};
pub(crate) use update::update;
