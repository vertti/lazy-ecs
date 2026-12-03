use std::collections::BTreeSet;

use crate::time::{TimeZone, Timestamp, format_clock};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogEvent {
    pub timestamp_ms: Option<i64>,
    pub message: String,
    pub event_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum LogEventKey {
    Id(String),
    Content(Option<i64>, String),
}

impl LogEvent {
    #[must_use]
    pub fn key(&self) -> LogEventKey {
        match self.event_id.as_deref() {
            Some(id) if !id.is_empty() => LogEventKey::Id(id.to_owned()),
            _ => LogEventKey::Content(self.timestamp_ms, self.message.clone()),
        }
    }

    #[must_use]
    pub fn format(&self, time_zone: &TimeZone) -> String {
        let clock = self
            .timestamp_ms
            .filter(|&ms| ms != 0)
            .and_then(|ms| Timestamp::from_millisecond(ms).ok())
            .map(|at| format_clock(at, time_zone));
        clock.map_or_else(
            || self.message.clone(),
            |clock| format!("[{clock}] {}", self.message),
        )
    }
}

const MAX_LOG_GROUPS: usize = 10;

struct Weights {
    exact: u32,
    contains: u32,
    term: u32,
}

const CLUSTER_AND_CONTAINER: Weights = Weights {
    exact: 120,
    contains: 80,
    term: 20,
};
const SERVICE: Weights = Weights {
    exact: 90,
    contains: 60,
    term: 15,
};
const TASK_FAMILY: Weights = Weights {
    exact: 70,
    contains: 50,
    term: 10,
};
const ECS_PREFIX_BONUS: u32 = 10;

#[must_use]
pub fn tokenize_match_terms(value: &str) -> BTreeSet<String> {
    value
        .to_lowercase()
        .split(|c: char| !(c.is_ascii_lowercase() || c.is_ascii_digit()))
        .filter(|term| !term.is_empty())
        .map(str::to_owned)
        .collect()
}

fn python_strip(text: &str) -> &str {
    text.trim_matches(|c: char| c.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&c))
}

fn score_target(
    name_lower: &str,
    name_terms: &BTreeSet<String>,
    target: &str,
    weights: &Weights,
) -> u32 {
    let normalized = python_strip(target).to_lowercase();
    if normalized.is_empty() {
        return 0;
    }
    let mut score = 0_u32;
    if name_lower == normalized || name_lower.ends_with(&format!("/{normalized}")) {
        score = score.saturating_add(weights.exact);
    }
    if name_lower.contains(&normalized) {
        score = score.saturating_add(weights.contains);
    }
    let shared = tokenize_match_terms(&normalized)
        .intersection(name_terms)
        .count();
    let shared = u32::try_from(shared).unwrap_or(u32::MAX);
    score.saturating_add(weights.term.saturating_mul(shared))
}

#[must_use]
pub fn score_log_group_name(
    name: &str,
    cluster_name: &str,
    container_name: &str,
    service_name: Option<&str>,
    task_family: Option<&str>,
) -> u32 {
    let name_lower = name.to_lowercase();
    let name_terms = tokenize_match_terms(&name_lower);
    let score_of =
        |target: &str, weights: &Weights| score_target(&name_lower, &name_terms, target, weights);

    let mut score = score_of(cluster_name, &CLUSTER_AND_CONTAINER)
        .saturating_add(score_of(container_name, &CLUSTER_AND_CONTAINER));
    if let Some(service) = service_name {
        score = score.saturating_add(score_of(service, &SERVICE));
    }
    if let Some(family) = task_family {
        score = score.saturating_add(score_of(family, &TASK_FAMILY));
    }
    if name_lower.starts_with("/ecs") || name_lower.contains("/ecs/") {
        score = score.saturating_add(ECS_PREFIX_BONUS);
    }
    score
}

#[must_use]
pub fn rank_log_groups(
    names: &[String],
    cluster_name: &str,
    container_name: &str,
    service_name: Option<&str>,
    task_family: Option<&str>,
) -> Vec<String> {
    let mut scored: Vec<(u32, &String)> = names
        .iter()
        .map(|name| {
            let score = score_log_group_name(
                name,
                cluster_name,
                container_name,
                service_name,
                task_family,
            );
            (score, name)
        })
        .filter(|&(score, _)| score > 0)
        .collect();
    scored.sort_by(|(a_score, a_name), (b_score, b_name)| {
        b_score.cmp(a_score).then_with(|| a_name.cmp(b_name))
    });
    scored
        .into_iter()
        .take(MAX_LOG_GROUPS)
        .map(|(_, name)| name.clone())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(timestamp_ms: Option<i64>, message: &str, event_id: Option<&str>) -> LogEvent {
        LogEvent {
            timestamp_ms,
            message: message.to_owned(),
            event_id: event_id.map(str::to_owned),
        }
    }

    fn names(items: &[&str]) -> Vec<String> {
        items.iter().map(|&s| (*s).to_owned()).collect()
    }

    #[test]
    fn key_prefers_the_event_id() {
        let key = event(Some(5), "m", Some("id-1")).key();
        assert_eq!(key, LogEventKey::Id("id-1".to_owned()));
    }

    #[test]
    fn key_falls_back_to_timestamp_and_message() {
        let expected = LogEventKey::Content(Some(5), "m".to_owned());
        assert_eq!(event(Some(5), "m", None).key(), expected);
        assert_eq!(event(Some(5), "m", Some("")).key(), expected);
    }

    #[test]
    fn format_uses_the_given_zone() {
        let at = 1_710_074_096_789;
        let cases = [
            (TimeZone::UTC, "[12:34:56] hello"),
            (TimeZone::fixed(jiff::tz::offset(5)), "[17:34:56] hello"),
            (TimeZone::fixed(jiff::tz::offset(-8)), "[04:34:56] hello"),
        ];
        for (zone, expected) in cases {
            assert_eq!(event(Some(at), "hello", None).format(&zone), expected);
        }
    }

    #[test]
    fn format_without_a_usable_timestamp_is_the_message() {
        for ms in [None, Some(0), Some(i64::MAX)] {
            assert_eq!(
                event(ms, "hello", None).format(&TimeZone::UTC),
                "hello",
                "{ms:?}"
            );
        }
    }

    #[test]
    fn tokenize_splits_on_everything_but_ascii_alphanumerics() {
        let terms = tokenize_match_terms("/ECS/Prod_web-1/ファ");
        let expected: BTreeSet<String> = ["ecs", "prod", "web", "1"].map(str::to_owned).into();
        assert_eq!(terms, expected);
    }

    #[test]
    fn lookup_terms_are_stripped_like_python() {
        let groups = names(&["/ecs/a-production", "/ecs/z/production"]);
        let ranked = rank_log_groups(&groups, "\u{1c}production\u{1f}", "", None, None);
        assert_eq!(ranked, ["/ecs/z/production", "/ecs/a-production"]);
        assert_eq!(
            score_log_group_name("/ecs/production", "\u{1c}production\u{1c}", "", None, None),
            230
        );
    }

    #[test]
    fn production_web_group_ranks_first() {
        let groups = names(&[
            "/ecs/staging-api",
            "/aws/lambda/function",
            "/ecs/production-worker",
            "/ecs/production-web",
        ]);
        let ranked = rank_log_groups(&groups, "production", "web", None, None);
        assert_eq!(
            ranked.first().map(String::as_str),
            Some("/ecs/production-web")
        );
        assert!(ranked.contains(&"/ecs/production-worker".to_owned()));
        assert!(ranked.contains(&"/ecs/staging-api".to_owned()));
        assert!(!ranked.contains(&"/aws/lambda/function".to_owned()));
    }

    #[test]
    fn service_and_task_family_signals_rank() {
        let groups = names(&[
            "/ecs/production-web",
            "/ecs/production-api",
            "/ecs/generic",
            "/ecs/payments-worker",
        ]);
        let ranked = rank_log_groups(
            &groups,
            "production",
            "worker",
            Some("api"),
            Some("payments"),
        );
        assert_eq!(
            ranked.first().map(String::as_str),
            Some("/ecs/production-api")
        );
        let position = |name: &str| ranked.iter().position(|n| n == name);
        assert!(position("/ecs/payments-worker") < position("/ecs/production-web"));
    }

    #[test]
    fn empty_lookup_values_keep_only_the_ecs_bonus() {
        let groups = names(&["/ecs/default", "/aws/lambda/function"]);
        assert_eq!(
            rank_log_groups(&groups, "", "", None, None),
            ["/ecs/default"]
        );
    }

    #[test]
    fn exact_suffix_match_outranks_a_longer_name() {
        let groups = names(&["/ecs/production-web-backup", "/ecs/production-web"]);
        let ranked = rank_log_groups(&groups, "production-web", "container", None, None);
        assert_eq!(
            ranked.first().map(String::as_str),
            Some("/ecs/production-web")
        );
    }

    #[test]
    fn ranking_keeps_the_ten_best() {
        let groups = names(&[
            "/ecs/production-web-1",
            "/ecs/production-web-2",
            "/ecs/production-web-3",
            "/ecs/production-web-4",
            "/ecs/production-web-5",
            "/ecs/production-api-1",
            "/ecs/production-api-2",
            "/ecs/production-api-3",
            "/ecs/production-api-4",
            "/ecs/generic-1",
            "/ecs/generic-2",
            "/ecs/generic-3",
        ]);
        let ranked = rank_log_groups(&groups, "production", "web", None, None);
        assert_eq!(ranked, groups.get(..10).unwrap_or_default());
    }
}
