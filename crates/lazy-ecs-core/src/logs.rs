#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogEvent {
    pub timestamp_ms: Option<i64>,
    pub message: String,
    pub event_id: Option<String>,
}
