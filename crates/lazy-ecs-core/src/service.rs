use std::cmp::Reverse;

use crate::time::Timestamp;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Service {
    pub name: String,
    pub running: i32,
    pub desired: i32,
    pub pending: i32,
    pub task_definition_arn: Option<String>,
    pub events: Vec<ServiceEvent>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServiceEvent {
    pub id: String,
    pub created_at: Option<Timestamp>,
    pub message: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServiceHealth {
    Healthy,
    Scaling,
    OverScaled,
    Pending,
}

impl ServiceHealth {
    #[must_use]
    pub const fn from_counts(running: i32, desired: i32, pending: i32) -> Self {
        if running == desired && pending == 0 {
            Self::Healthy
        } else if running < desired {
            Self::Scaling
        } else if running > desired {
            Self::OverScaled
        } else {
            Self::Pending
        }
    }

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Healthy => "HEALTHY",
            Self::Scaling => "SCALING",
            Self::OverScaled => "OVER_SCALED",
            Self::Pending => "PENDING",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ServiceLabel<'a> {
    pub name: &'a str,
    pub health: ServiceHealth,
    pub running: i32,
    pub desired: i32,
    pub pending: i32,
}

#[must_use]
pub fn service_label(service: &Service) -> ServiceLabel<'_> {
    ServiceLabel {
        name: &service.name,
        health: ServiceHealth::from_counts(service.running, service.desired, service.pending),
        running: service.running,
        desired: service.desired,
        pending: service.pending,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EventCategory {
    Failure,
    Deployment,
    Scaling,
    Other,
}

const FAILURE_KEYWORDS: &[&str] = &["failed", "error", "unhealthy", "unable"];
const DEPLOYMENT_KEYWORDS: &[&str] = &[
    "deployment",
    "deploy",
    "started",
    "stopped",
    "updated",
    "registered",
    "deregistered",
    "targets",
];
const SCALING_KEYWORDS: &[&str] = &[
    "scaling",
    "scale",
    "capacity",
    "desired count",
    "steady state",
    "running tasks",
];

#[must_use]
pub fn categorize_event(message: &str) -> EventCategory {
    let lower = message.to_lowercase();
    let groups = [
        (FAILURE_KEYWORDS, EventCategory::Failure),
        (DEPLOYMENT_KEYWORDS, EventCategory::Deployment),
        (SCALING_KEYWORDS, EventCategory::Scaling),
    ];
    groups
        .into_iter()
        .find(|(keywords, _)| keywords.iter().any(|keyword| lower.contains(keyword)))
        .map_or(EventCategory::Other, |(_, category)| category)
}

pub fn sort_events_newest_first(events: &mut [ServiceEvent]) {
    events.sort_by_key(|event| Reverse(event.created_at));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn service(running: i32, desired: i32, pending: i32) -> Service {
        Service {
            name: "web-api".to_owned(),
            running,
            desired,
            pending,
            task_definition_arn: None,
            events: Vec::new(),
        }
    }

    fn event(id: &str, seconds: Option<i64>) -> ServiceEvent {
        ServiceEvent {
            id: id.to_owned(),
            created_at: seconds.and_then(|s| Timestamp::from_second(s).ok()),
            message: String::new(),
        }
    }

    fn ids(events: &[ServiceEvent]) -> Vec<&str> {
        events.iter().map(|e| e.id.as_str()).collect()
    }

    #[test]
    fn test_determine_service_status() {
        let cases = [
            ((3, 3, 0), ServiceHealth::Healthy, "HEALTHY"),
            ((1, 3, 2), ServiceHealth::Scaling, "SCALING"),
            ((5, 3, 0), ServiceHealth::OverScaled, "OVER_SCALED"),
            ((3, 3, 1), ServiceHealth::Pending, "PENDING"),
            ((0, 0, 0), ServiceHealth::Healthy, "HEALTHY"),
        ];
        for ((running, desired, pending), health, text) in cases {
            let actual = ServiceHealth::from_counts(running, desired, pending);
            assert_eq!(actual, health, "{running}/{desired}/{pending}");
            assert_eq!(actual.as_str(), text, "{running}/{desired}/{pending}");
        }
    }

    #[test]
    fn test_service_label_parts() {
        let svc = service(2, 3, 1);
        let label = service_label(&svc);
        assert_eq!(label.name, "web-api");
        assert_eq!(label.health, ServiceHealth::Scaling);
        assert_eq!((label.running, label.desired, label.pending), (2, 3, 1));
    }

    #[test]
    fn test_categorize_event() {
        use EventCategory::{Deployment, Failure, Other, Scaling};
        let cases = [
            ("has started a deployment", Deployment),
            ("registered 1 targets in target-group", Deployment),
            ("has reached a steady state with 3 running tasks", Scaling),
            ("desired count changed from 2 to 4", Scaling),
            ("task failed to start", Failure),
            ("unable to place task", Failure),
            ("deployment failed due to error", Failure),
            ("task stopped unexpectedly with error", Failure),
            ("ELB health check configuration has been changed", Other),
            ("random message that doesn't fit categories", Other),
            ("", Other),
            ("service is SCALING up", Scaling),
            ("started scaling", Deployment),
        ];
        for (message, category) in cases {
            assert_eq!(categorize_event(message), category, "{message}");
        }
    }

    #[test]
    fn test_service_events_sorted_by_time() {
        let mut events = vec![
            event("older", Some(10)),
            event("newer", Some(12)),
            event("middle", Some(11)),
        ];
        sort_events_newest_first(&mut events);
        assert_eq!(ids(&events), ["newer", "middle", "older"]);
    }

    #[test]
    fn events_without_time_come_last_and_ties_keep_order() {
        let mut events = vec![
            event("none-1", None),
            event("tie-1", Some(5)),
            event("tie-2", Some(5)),
            event("none-2", None),
            event("newest", Some(9)),
        ];
        sort_events_newest_first(&mut events);
        assert_eq!(
            ids(&events),
            ["newest", "tie-1", "tie-2", "none-1", "none-2"]
        );
    }
}
