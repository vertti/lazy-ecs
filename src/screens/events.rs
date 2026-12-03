use lazy_ecs_core::service::{
    EventCategory, Service, ServiceEvent, categorize_event, sort_events_newest_first,
};
use lazy_ecs_core::time::{TimeZone, format_short};
use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent};
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Wrap};

use crate::app::{Context, Effect, Hint, Outcome, Request, Response, Screen, ScreenId};
use crate::ui::chrome::hint;
use crate::ui::load::{self, Load};
use crate::ui::text_view::TextView;
use crate::ui::theme;

const SHOWN: usize = 20;
const TIME_WIDTH: usize = 11;
const TYPE_WIDTH: usize = 12;
const SERVICE_WIDTH: usize = 20;
const NAME_MAX: usize = 18;
const NAME_TAIL: usize = 15;

pub(crate) struct EventsScreen {
    id: ScreenId,
    cluster: String,
    service: String,
    load: Load<Option<TextView>>,
}

impl EventsScreen {
    pub(crate) const fn new(id: ScreenId, cluster: String, service: String) -> Self {
        Self {
            id,
            cluster,
            service,
            load: Load::Loading,
        }
    }

    fn request(&mut self) -> Vec<Effect> {
        self.load = Load::Loading;
        vec![Effect::Aws {
            origin: self.id,
            request: Request::Service {
                cluster: self.cluster.clone(),
                service: self.service.clone(),
            },
        }]
    }

    fn ready(&mut self, service: Option<Service>, ctx: &Context) {
        let mut events = service.map_or_else(Vec::new, |s| s.events);
        sort_events_newest_first(&mut events);
        let lines: Vec<Line<'static>> = events
            .iter()
            .take(SHOWN)
            .map(|event| event_line(event, &ctx.time_zone))
            .collect();
        self.load = Load::Ready((!lines.is_empty()).then(|| TextView::new(lines)));
    }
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

impl Screen for EventsScreen {
    fn id(&self) -> ScreenId {
        self.id
    }

    fn title(&self) -> String {
        "Events".to_owned()
    }

    fn hints(&self) -> Vec<Hint> {
        vec![hint("j/k", "scroll"), hint("r", "reload")]
    }

    fn is_busy(&self) -> bool {
        self.load.is_loading()
    }

    fn on_enter(&mut self, _ctx: &Context) -> Vec<Effect> {
        self.request()
    }

    fn on_key(&mut self, key: KeyEvent, _ctx: &Context) -> Outcome {
        if self.load.is_loading() {
            return Outcome::default();
        }
        if key.code == KeyCode::Char('r') {
            return Outcome::effects(self.request());
        }
        if let Load::Ready(Some(view)) = &mut self.load {
            view.on_key(key);
        }
        Outcome::default()
    }

    fn on_response(&mut self, response: Response, ctx: &Context) -> Outcome {
        match response {
            Response::Service(Ok(service)) => self.ready(service, ctx),
            Response::Service(Err(err)) => self.load = Load::Failed(err.message),
            _ => {}
        }
        Outcome::default()
    }

    fn draw(&mut self, frame: &mut Frame<'_>, area: Rect, _ctx: &Context) {
        match &mut self.load {
            Load::Ready(Some(view)) => {
                let [header, body] =
                    Layout::vertical([Constraint::Length(1), Constraint::Min(0)]).areas(area);
                frame.render_widget(Paragraph::new(header_line()), header);
                view.draw(frame, body);
            }
            Load::Ready(None) => {
                let text = format!("No events found for service '{}'", self.service);
                frame.render_widget(
                    Paragraph::new(Line::styled(text, theme::INFO)).wrap(Wrap { trim: false }),
                    area,
                );
            }
            pending => load::draw_pending(frame, area, pending),
        }
    }
}

#[cfg(test)]
mod tests {
    use lazy_ecs_core::error::{AwsError, AwsErrorKind};
    use lazy_ecs_core::time::Timestamp;

    use super::*;
    use crate::app::screen::Nav;
    use crate::ui::testing::{key, render, test_context};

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

    fn fresh() -> EventsScreen {
        EventsScreen::new(
            ScreenId::next(),
            "production".to_owned(),
            "web-api".to_owned(),
        )
    }

    fn loaded(events: Vec<ServiceEvent>) -> EventsScreen {
        let mut screen = fresh();
        screen.on_enter(&test_context());
        screen.on_response(
            Response::Service(Ok(Some(service(events)))),
            &test_context(),
        );
        screen
    }

    fn failed() -> EventsScreen {
        let mut screen = fresh();
        let err = AwsError::new(
            "DescribeServices",
            AwsErrorKind::NotFound,
            "ClusterNotFoundException: Cluster not found.",
        );
        screen.on_response(Response::Service(Err(err)), &test_context());
        screen
    }

    fn press(screen: &mut EventsScreen, code: KeyCode) -> Outcome {
        screen.on_key(key(code), &test_context())
    }

    fn first_data_row(screen: &mut EventsScreen) -> String {
        render(screen, 80, 24)
            .lines()
            .nth(1)
            .unwrap_or_default()
            .to_owned()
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
        assert!(screen.is_busy());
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

    #[test]
    fn events_are_shown_newest_first() {
        let mut screen = loaded(vec![
            event("old", Some(1_705_314_000), "older"),
            event("new", Some(1_705_314_645), "newer"),
        ]);
        assert!(first_data_row(&mut screen).ends_with("newer"));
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
    fn a_service_without_events_or_no_service_is_empty() {
        let mut none = fresh();
        none.on_response(Response::Service(Ok(None)), &test_context());
        for mut screen in [loaded(Vec::new()), none] {
            assert!(!screen.is_busy());
            assert_eq!(
                render(&mut screen, 80, 3).trim_end(),
                "No events found for service 'web-api'"
            );
        }
    }

    #[test]
    fn an_error_response_shows_the_aws_message() {
        let mut screen = failed();
        assert!(
            render(&mut screen, 80, 3).starts_with("ClusterNotFoundException: Cluster not found.")
        );
    }

    #[test]
    fn r_reloads_from_ready_empty_and_failed() {
        for mut screen in [loaded(sample()), loaded(Vec::new()), failed()] {
            let outcome = press(&mut screen, KeyCode::Char('r'));
            assert!(matches!(
                &outcome.effects[..],
                [Effect::Aws {
                    request: Request::Service { .. },
                    ..
                }]
            ));
            assert!(screen.is_busy());
        }
    }

    #[test]
    fn keys_do_nothing_while_loading() {
        let mut screen = fresh();
        for code in [KeyCode::Char('r'), KeyCode::Down, KeyCode::Enter] {
            let outcome = press(&mut screen, code);
            assert!(outcome.effects.is_empty(), "{code:?}");
            assert!(matches!(outcome.nav, Nav::Stay), "{code:?}");
        }
    }

    #[test]
    fn scroll_keys_move_the_view_and_send_nothing() {
        let events = (0..20)
            .map(|n| {
                event(
                    &n.to_string(),
                    Some(1_705_314_000 + n),
                    &format!("message {n}"),
                )
            })
            .collect();
        let mut screen = loaded(events);
        let before = render(&mut screen, 80, 6);
        let outcome = press(&mut screen, KeyCode::Down);
        assert_eq!(outcome.effects, Vec::new());
        assert_ne!(render(&mut screen, 80, 6), before);
    }

    #[test]
    fn responses_for_other_requests_are_ignored() {
        let mut screen = fresh();
        screen.on_response(Response::Clusters(Ok(Vec::new())), &test_context());
        assert!(screen.is_busy());
    }

    #[test]
    fn loading_snapshots() {
        let mut screen = fresh();
        insta::assert_snapshot!("loading_80x24", render(&mut screen, 80, 24));
        insta::assert_snapshot!("loading_20x5", render(&mut screen, 20, 5));
    }

    #[test]
    fn failed_snapshots() {
        let mut screen = failed();
        insta::assert_snapshot!("failed_80x24", render(&mut screen, 80, 24));
        insta::assert_snapshot!("failed_20x5", render(&mut screen, 20, 5));
    }

    #[test]
    fn empty_snapshots() {
        let mut screen = loaded(Vec::new());
        insta::assert_snapshot!("empty_80x24", render(&mut screen, 80, 24));
        insta::assert_snapshot!("empty_20x5", render(&mut screen, 20, 5));
    }

    #[test]
    fn ready_snapshots() {
        let mut screen = loaded(sample());
        insta::assert_snapshot!("ready_80x24", render(&mut screen, 80, 24));
        insta::assert_snapshot!("ready_20x5", render(&mut loaded(sample()), 20, 5));
    }
}
