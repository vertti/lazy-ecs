use lazy_ecs_core::service::{
    EventCategory, Service, ServiceEvent, categorize_event, sort_events_newest_first,
};
use lazy_ecs_core::time::{TimeZone, format_short};
use ratatui::style::Style;
use ratatui::text::{Line, Span};

use super::text::{Lines, TextScreen};
use crate::app::{Request, Response, ScreenId};
use crate::ui::theme;

const SHOWN: usize = 20;
const TIME_WIDTH: usize = 11;
const TYPE_WIDTH: usize = 12;
const SERVICE_WIDTH: usize = 20;
const NAME_MAX: usize = 18;
const NAME_TAIL: usize = 15;

pub(crate) fn screen(id: ScreenId, cluster: String, service: String) -> TextScreen {
    let request = Request::Service {
        cluster,
        service: service.clone(),
    };
    TextScreen::loaded_by(
        id,
        "Events".to_owned(),
        request,
        move |response, ctx| match response {
            Response::Service(Ok(found)) => Some(Ok(event_lines(found, &service, &ctx.time_zone))),
            Response::Service(Err(err)) => Some(Err(err.message)),
            _ => None,
        },
    )
}

fn event_lines(found: Option<Service>, service: &str, time_zone: &TimeZone) -> Lines {
    let mut events = found.map_or_else(Vec::new, |s| s.events);
    if events.is_empty() {
        return vec![Line::styled(
            format!("No events found for service '{service}'"),
            theme::INFO,
        )];
    }
    sort_events_newest_first(&mut events);
    let rows = events
        .iter()
        .take(SHOWN)
        .map(|event| event_line(event, time_zone));
    std::iter::once(header_line()).chain(rows).collect()
}

fn columns(time: &str, kind: &str, service: &str) -> [String; 3] {
    [
        format!("{time:<TIME_WIDTH$}  "),
        format!("{kind:<TYPE_WIDTH$}  "),
        format!("{service:<SERVICE_WIDTH$}  "),
    ]
}

fn header_line() -> Line<'static> {
    let [time, kind, service] = columns("Time", "Type", "Service");
    Line::styled(format!("{time}{kind}{service}Message"), theme::HEADER)
}

fn split_service(message: &str) -> (&str, &str) {
    message
        .strip_prefix("(service ")
        .and_then(|rest| rest.split_once(") "))
        .unwrap_or(("", message))
}

fn shorten_name(name: &str) -> String {
    let count = name.chars().count();
    if count <= NAME_MAX {
        return name.to_owned();
    }
    let tail: String = name.chars().skip(count.saturating_sub(NAME_TAIL)).collect();
    format!("...{tail}")
}

const fn category_label(category: EventCategory) -> &'static str {
    match category {
        EventCategory::Deployment => "Deployment",
        EventCategory::Scaling => "Scaling",
        EventCategory::Failure => "Failure",
        EventCategory::Other => "Other",
    }
}

const fn category_style(category: EventCategory) -> Style {
    match category {
        EventCategory::Deployment => theme::INFO,
        EventCategory::Scaling => theme::Tone::Warning.style(),
        EventCategory::Failure => theme::ERROR,
        EventCategory::Other => Style::new(),
    }
}

fn event_line(event: &ServiceEvent, time_zone: &TimeZone) -> Line<'static> {
    let time = event
        .created_at
        .map_or_else(|| "Unknown".to_owned(), |at| format_short(at, time_zone));
    let category = categorize_event(&event.message);
    let (name, message) = split_service(&event.message);
    let [time, kind, service] = columns(&time, category_label(category), &shorten_name(name));
    Line::from(vec![
        Span::raw(time),
        Span::styled(kind, category_style(category)),
        Span::raw(service),
        Span::raw(message.to_owned()),
    ])
}

#[cfg(test)]
mod tests {
    use lazy_ecs_core::error::{AwsError, AwsErrorKind};
    use lazy_ecs_core::time::Timestamp;

    use super::*;
    use crate::app::{Context, Effect, Screen as _};
    use crate::ui::testing::{render, test_context};

    fn event(id: &str, second: Option<i64>, message: &str) -> ServiceEvent {
        ServiceEvent {
            id: id.to_owned(),
            created_at: second.and_then(|s| Timestamp::from_second(s).ok()),
            message: message.to_owned(),
        }
    }

    fn service(events: Vec<ServiceEvent>) -> Service {
        Service {
            name: "web-api".to_owned(),
            running: 2,
            desired: 2,
            pending: 0,
            task_definition_arn: None,
            events,
        }
    }

    fn sample() -> Vec<ServiceEvent> {
        vec![
            event(
                "1",
                Some(1_705_314_645),
                "(service web-api) has started a deployment",
            ),
            event(
                "2",
                Some(1_705_314_330),
                "(service web-api) scaling completed successfully",
            ),
            event(
                "3",
                Some(1_705_314_000),
                "(service web-api) task failed to start",
            ),
            event(
                "4",
                Some(1_705_313_000),
                "(service web-api) ELB health check configuration has been changed",
            ),
            event("5", None, "unprefixed message"),
        ]
    }

    fn fresh() -> TextScreen {
        screen(
            ScreenId::next(),
            "production".to_owned(),
            "web-api".to_owned(),
        )
    }

    fn answered(response: Response) -> TextScreen {
        let mut screen = fresh();
        screen.on_enter(&test_context());
        screen.on_response(response, &test_context());
        screen
    }

    fn loaded(events: Vec<ServiceEvent>) -> TextScreen {
        answered(Response::Service(Ok(Some(service(events)))))
    }

    #[test]
    fn times_use_the_context_zone_and_the_type_comes_from_the_whole_message() {
        let message = "(service failed-service-with-important-suffix-v2) has started a deployment";
        let ctx = Context {
            time_zone: TimeZone::get("America/New_York").expect("zone"),
            ..test_context()
        };
        let mut screen = fresh();
        screen.on_enter(&ctx);
        let events = vec![
            event("a", Some(1_710_053_999), message),
            event("b", Some(1_710_054_000), message),
        ];
        screen.on_response(Response::Service(Ok(Some(service(events)))), &ctx);
        let text = render(&mut screen, 120, 4);
        let rows: Vec<&str> = text.lines().collect();
        assert_eq!(
            rows[1..],
            [
                "03/10 03:00  Failure       ...rtant-suffix-v2    has started a deployment",
                "03/10 01:59  Failure       ...rtant-suffix-v2    has started a deployment",
            ]
        );
    }

    #[test]
    fn entering_requests_the_service() {
        let mut screen = fresh();
        assert_eq!(
            screen.on_enter(&test_context()),
            vec![Effect::Aws {
                origin: screen.id(),
                request: Request::Service {
                    cluster: "production".to_owned(),
                    service: "web-api".to_owned()
                }
            }]
        );
        assert_eq!(screen.title(), "Events");
    }

    #[test]
    fn a_header_precedes_the_events_newest_first() {
        let mut screen = loaded(vec![
            event("old", Some(1_705_314_000), "older"),
            event("new", Some(1_705_314_645), "newer"),
        ]);
        let text = render(&mut screen, 100, 4);
        let rows: Vec<&str> = text.lines().collect();
        assert!(rows[0].starts_with("Time         Type          Service               Message"));
        assert!(rows[1].ends_with("newer"));
        assert!(rows[2].ends_with("older"));
    }

    #[test]
    fn only_the_newest_twenty_are_shown() {
        let events = (0..25)
            .map(|n| {
                event(
                    &n.to_string(),
                    Some(1_705_314_000 + n),
                    &format!("message {n}"),
                )
            })
            .collect();
        let mut screen = loaded(events);
        let text = render(&mut screen, 100, 40);
        assert!(text.contains("message 24"));
        assert!(text.contains("message 5"));
        assert!(!text.contains("message 4"));
    }

    #[test]
    fn no_events_and_no_service_show_the_empty_text() {
        for mut screen in [loaded(Vec::new()), answered(Response::Service(Ok(None)))] {
            assert_eq!(
                render(&mut screen, 80, 3).trim_end(),
                "No events found for service 'web-api'"
            );
        }
    }

    #[test]
    fn an_error_response_shows_the_aws_message() {
        let err = AwsError::new(
            "DescribeServices",
            AwsErrorKind::NotFound,
            "ClusterNotFoundException: Cluster not found.",
        );
        let mut screen = answered(Response::Service(Err(err)));
        assert!(
            render(&mut screen, 80, 3).starts_with("ClusterNotFoundException: Cluster not found.")
        );
    }

    #[test]
    fn responses_for_other_requests_are_ignored() {
        let screen = answered(Response::Clusters(Ok(Vec::new())));
        assert!(screen.is_busy());
    }

    #[test]
    fn empty_snapshot() {
        insta::assert_snapshot!("empty_80x24", render(&mut loaded(Vec::new()), 80, 24));
    }

    #[test]
    fn ready_snapshots() {
        insta::assert_snapshot!("ready_80x24", render(&mut loaded(sample()), 80, 24));
        insta::assert_snapshot!("ready_20x5", render(&mut loaded(sample()), 20, 5));
    }

    #[test]
    fn the_service_prefix_is_split_from_the_message() {
        let cases = [
            (
                "(service web-api) has started a deployment",
                ("web-api", "has started a deployment"),
            ),
            (
                "(service web-api) scaling completed successfully",
                ("web-api", "scaling completed successfully"),
            ),
            ("(service ) x", ("", "x")),
            ("(service web-api)", ("", "(service web-api)")),
            ("no prefix", ("", "no prefix")),
            ("(servic web) x", ("", "(servic web) x")),
        ];
        for (message, expected) in cases {
            assert_eq!(split_service(message), expected, "{message}");
        }
    }

    #[test]
    fn long_service_names_show_the_end() {
        let cases = [
            ("web-api", "web-api"),
            ("exactly-18-chars-ab", "...tly-18-chars-ab"),
            ("exactly-18-chars-a", "exactly-18-chars-a"),
            (
                "very-long-service-name-with-important-suffix-v2",
                "...rtant-suffix-v2",
            ),
            ("", ""),
        ];
        for (name, expected) in cases {
            assert_eq!(shorten_name(name), expected, "{name}");
        }
    }

    #[test]
    fn names_are_cut_on_characters_not_bytes() {
        let name = "日本語".repeat(7);
        assert_eq!(shorten_name(&name), format!("...{}", "日本語".repeat(5)));
    }

    #[test]
    fn a_line_has_time_type_service_and_message_in_that_order() {
        let line = event_line(&sample()[0], &TimeZone::UTC);
        let cells: Vec<String> = line.spans.iter().map(ToString::to_string).collect();
        assert_eq!(
            cells,
            [
                "01/15 10:30  ",
                "Deployment    ",
                "web-api               ",
                "has started a deployment"
            ]
        );
    }

    #[test]
    fn types_are_title_cased_and_styled_per_category() {
        let cases = [
            ("has started a deployment", "Deployment", theme::INFO),
            (
                "service is scaling up",
                "Scaling",
                theme::Tone::Warning.style(),
            ),
            ("task failed to start", "Failure", theme::ERROR),
            (
                "service discovery configuration changed",
                "Other",
                Style::new(),
            ),
        ];
        for (message, label, style) in cases {
            let line = event_line(&event("x", Some(0), message), &TimeZone::UTC);
            let kind = line.spans.get(1).expect("type span");
            assert_eq!(kind.content.trim_end(), label, "{message}");
            assert_eq!(kind.style, style, "{message}");
        }
    }

    #[test]
    fn a_missing_time_is_unknown() {
        let line = event_line(&event("x", None, "m"), &TimeZone::UTC);
        assert_eq!(
            line.spans.first().map(ToString::to_string).as_deref(),
            Some("Unknown      ")
        );
    }
}
