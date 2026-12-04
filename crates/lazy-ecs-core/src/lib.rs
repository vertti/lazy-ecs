pub mod arn;
pub mod console_url;
pub mod container;
pub mod error;
pub mod logs;
pub mod metrics;
pub mod service;
pub mod task;
pub mod taskdef;
pub mod time;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthOptions {
    pub profile: Option<String>,
    pub region: Option<String>,
}
