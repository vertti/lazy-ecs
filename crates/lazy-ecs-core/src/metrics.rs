use crate::time::Timestamp;

#[derive(Debug, Clone, PartialEq)]
pub struct MetricPoint {
    pub at: Timestamp,
    pub average: Option<f64>,
    pub maximum: Option<f64>,
    pub minimum: Option<f64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ServiceMetrics {
    pub cpu: Vec<MetricPoint>,
    pub memory: Vec<MetricPoint>,
}
