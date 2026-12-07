use lazy_ecs_core::console_url;
use lazy_ecs_core::service::{Service, service_label};
use ratatui::Frame;
use ratatui::crossterm::event::KeyEvent;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};

use super::service::ServiceScreen;
use crate::app::{Context, Effect, Hint, Outcome, Request, Response, Screen, ScreenId};
use crate::ui::chrome::hint;
use crate::ui::list_page::{ListPage, PageEvent};
use crate::ui::menu::{Action, FILTER_HINTS, Heading, Item, Menu};
use crate::ui::theme;

#[derive(Debug, Clone, PartialEq, Eq)]
enum Choice {
    Service(String),
    OpenConsole,
}

pub(crate) struct ClusterScreen {
    id: ScreenId,
    cluster: String,
    page: ListPage<Choice>,
}

impl ClusterScreen {
    pub(crate) fn new(id: ScreenId, cluster: String) -> Self {
        let empty = format!("No services found in cluster '{cluster}'");
        let console = Action {
            key: 'o',
            label: "Open in AWS console",
            value: Choice::OpenConsole,
        };
        Self {
            id,
            cluster,
            page: ListPage::new(Menu::new(
                Heading::Counted("Services"),
                &empty,
                vec![console],
            )),
        }
    }

    fn request(&mut self) -> Vec<Effect> {
        self.page.start_loading();
        vec![Effect::Aws {
            origin: self.id,
            request: Request::Services {
                cluster: self.cluster.clone(),
            },
        }]
    }

    fn choose(&self, choice: Choice, ctx: &Context) -> Outcome {
        match choice {
            Choice::Service(service) => Outcome::push(Box::new(ServiceScreen::new(
                ScreenId::next(),
                self.cluster.clone(),
                service,
            ))),
            Choice::OpenConsole => Outcome::effects(vec![Effect::OpenUrl(
                console_url::build_cluster_url(&ctx.region, &self.cluster),
            )]),
        }
    }
}

fn service_item(service: &Service) -> Item<Choice> {
    let label = service_label(service);
    let text = format!(" {} ({}/{})", label.name, label.running, label.desired);
    Item {
        label: Line::from(vec![
            theme::health_tone(label.health).span(),
            Span::raw(text),
        ]),
        value: Choice::Service(service.name.clone()),
    }
}

impl Screen for ClusterScreen {
    fn id(&self) -> ScreenId {
        self.id
    }

    fn title(&self) -> String {
        self.cluster.clone()
    }

    fn hints(&self) -> Vec<Hint> {
        if self.wants_text_input() {
            return FILTER_HINTS.to_vec();
        }
        vec![
            hint("enter", "open"),
            hint("/", "filter"),
            hint("o", "console"),
            hint("r", "reload"),
        ]
    }

    fn is_busy(&self) -> bool {
        self.page.is_busy()
    }

    fn wants_text_input(&self) -> bool {
        self.page.wants_text_input()
    }

    fn on_enter(&mut self, _ctx: &Context) -> Vec<Effect> {
        self.request()
    }

    fn on_key(&mut self, key: KeyEvent, ctx: &Context) -> Outcome {
        match self.page.on_key(key) {
            Some(PageEvent::Chosen(choice)) => self.choose(choice, ctx),
            Some(PageEvent::Reload) => Outcome::effects(self.request()),
            None => Outcome::default(),
        }
    }

    fn on_response(&mut self, response: Response, _ctx: &Context) -> Outcome {
        match response {
            Response::Services(Ok(services)) => {
                self.page.ready(services.iter().map(service_item).collect());
            }
            Response::Services(Err(err)) => self.page.failed(err.message),
            _ => {}
        }
        Outcome::default()
    }

    fn draw(&mut self, frame: &mut Frame<'_>, area: Rect, _ctx: &Context) {
        self.page.draw(frame, area);
    }
}

#[cfg(test)]
mod tests {
    use lazy_ecs_core::error::{AwsError, AwsErrorKind};

    use super::*;
    use crate::app::screen::Nav;
    use ratatui::crossterm::event::KeyCode;

    use crate::ui::load::Load;
    use crate::ui::testing::{key, render, test_context};

    fn service(name: &str, running: i32, desired: i32, pending: i32) -> Service {
        Service {
            name: name.to_owned(),
            running,
            desired,
            pending,
            task_definition_arn: None,
            events: Vec::new(),
        }
    }

    fn mixed() -> Vec<Service> {
        vec![
            service("web-api", 3, 3, 0),
            service("worker", 1, 2, 1),
            service("cron", 5, 3, 0),
            service("batch", 2, 2, 1),
        ]
    }

    fn fresh() -> ClusterScreen {
        ClusterScreen::new(ScreenId::next(), "production".to_owned())
    }

    fn loaded(services: Vec<Service>) -> ClusterScreen {
        let mut screen = fresh();
        screen.on_enter(&test_context());
        screen.on_response(Response::Services(Ok(services)), &test_context());
        screen
    }

    fn failed() -> ClusterScreen {
        let mut screen = fresh();
        let err = AwsError::new(
            "DescribeServices",
            AwsErrorKind::NotFound,
            "ClusterNotFoundException: Cluster not found.",
        );
        screen.on_response(Response::Services(Err(err)), &test_context());
        screen
    }

    fn press(screen: &mut ClusterScreen, code: KeyCode) -> Outcome {
        screen.on_key(key(code), &test_context())
    }

    fn pushed_title(outcome: Outcome) -> Option<String> {
        match outcome.nav {
            Nav::Push(screen) => Some(screen.title()),
            Nav::Stay => None,
        }
    }

    #[test]
    fn entering_requests_the_services_of_the_cluster() {
        let mut screen = fresh();
        let effects = screen.on_enter(&test_context());
        assert_eq!(
            effects,
            vec![Effect::Aws {
                origin: screen.id(),
                request: Request::Services {
                    cluster: "production".to_owned()
                }
            }]
        );
        assert!(screen.is_busy());
        assert_eq!(screen.title(), "production");
    }

    #[test]
    fn service_labels_show_health_symbol_name_and_counts() {
        let cases = [
            (
                service("web-api", 3, 3, 0),
                "✓ web-api (3/3)",
                theme::Tone::Healthy,
            ),
            (
                service("worker", 1, 2, 1),
                "▲ worker (1/2)",
                theme::Tone::Warning,
            ),
            (
                service("cron", 5, 3, 0),
                "✗ cron (5/3)",
                theme::Tone::Failure,
            ),
            (
                service("batch", 2, 2, 1),
                "● batch (2/2)",
                theme::Tone::Pending,
            ),
        ];
        for (svc, text, tone) in cases {
            let item = service_item(&svc);
            assert_eq!(item.label.to_string(), text);
            let symbol = item.label.spans.first().expect("symbol span");
            assert_eq!(symbol.style, tone.style(), "{text}");
        }
    }

    #[test]
    fn enter_on_a_service_pushes_the_service_screen() {
        let mut screen = loaded(mixed());
        press(&mut screen, KeyCode::Down);
        let outcome = press(&mut screen, KeyCode::Enter);
        assert_eq!(pushed_title(outcome), Some("worker".to_owned()));
    }

    #[test]
    fn services_keep_the_order_aws_returns() {
        let mut screen = loaded(vec![service("zeta", 1, 1, 0), service("alpha", 1, 1, 0)]);
        assert_eq!(
            pushed_title(press(&mut screen, KeyCode::Enter)),
            Some("zeta".to_owned())
        );
    }

    #[test]
    fn o_opens_the_cluster_in_the_console_without_moving() {
        let mut screen = loaded(mixed());
        let outcome = press(&mut screen, KeyCode::Char('o'));
        assert_eq!(
            outcome.effects,
            vec![Effect::OpenUrl(
                "https://eu-west-1.console.aws.amazon.com/ecs/v2/clusters/production".to_owned()
            )]
        );
        assert!(matches!(outcome.nav, Nav::Stay));
    }

    #[test]
    fn enter_on_the_console_row_opens_the_console() {
        let mut screen = loaded(mixed());
        press(&mut screen, KeyCode::End);
        let outcome = press(&mut screen, KeyCode::Enter);
        assert!(matches!(&outcome.effects[..], [Effect::OpenUrl(_)]));
    }

    #[test]
    fn the_console_is_available_when_there_are_no_services() {
        let mut screen = loaded(Vec::new());
        let outcome = press(&mut screen, KeyCode::Enter);
        assert!(matches!(&outcome.effects[..], [Effect::OpenUrl(_)]));
    }

    #[test]
    fn the_console_stays_available_while_a_filter_matches_nothing() {
        let mut screen = loaded(mixed());
        press(&mut screen, KeyCode::Char('/'));
        press(&mut screen, KeyCode::Char('z'));
        press(&mut screen, KeyCode::Char('z'));
        press(&mut screen, KeyCode::Enter);
        let outcome = press(&mut screen, KeyCode::Char('o'));
        assert!(matches!(&outcome.effects[..], [Effect::OpenUrl(_)]));
    }

    #[test]
    fn r_reloads_from_ready_and_from_failed() {
        for mut screen in [loaded(mixed()), failed()] {
            let outcome = press(&mut screen, KeyCode::Char('r'));
            assert!(matches!(
                &outcome.effects[..],
                [Effect::Aws {
                    request: Request::Services { .. },
                    ..
                }]
            ));
            assert!(screen.is_busy());
        }
    }

    #[test]
    fn keys_do_nothing_while_loading() {
        let mut screen = fresh();
        for code in [KeyCode::Char('r'), KeyCode::Char('o'), KeyCode::Enter] {
            let outcome = press(&mut screen, code);
            assert!(outcome.effects.is_empty(), "{code:?}");
            assert!(matches!(outcome.nav, Nav::Stay), "{code:?}");
        }
    }

    #[test]
    fn only_r_acts_in_the_failed_state() {
        let mut screen = failed();
        for code in [KeyCode::Char('o'), KeyCode::Enter] {
            let outcome = press(&mut screen, code);
            assert!(outcome.effects.is_empty(), "{code:?}");
        }
    }

    #[test]
    fn an_error_response_shows_the_aws_message() {
        assert_eq!(
            failed().page.load(),
            &Load::Failed("ClusterNotFoundException: Cluster not found.".to_owned())
        );
    }

    #[test]
    fn responses_for_other_requests_are_ignored() {
        let mut screen = fresh();
        let outcome = screen.on_response(Response::Clusters(Ok(Vec::new())), &test_context());
        assert!(matches!(outcome.nav, Nav::Stay));
        assert_eq!(screen.page.load(), &Load::Loading);
    }

    #[test]
    fn the_hints_are_the_filter_keys_while_the_filter_has_focus() {
        let mut screen = loaded(mixed());
        press(&mut screen, KeyCode::Char('/'));
        assert_eq!(screen.hints(), FILTER_HINTS);
        press(&mut screen, KeyCode::Enter);
        assert_ne!(screen.hints(), FILTER_HINTS);
    }

    #[test]
    fn slash_focuses_the_filter_and_o_is_typed_into_it() {
        let mut screen = loaded(mixed());
        press(&mut screen, KeyCode::Char('/'));
        assert!(screen.wants_text_input());
        let outcome = press(&mut screen, KeyCode::Char('o'));
        assert_eq!(outcome.effects, Vec::new());
        press(&mut screen, KeyCode::Esc);
        assert!(!screen.wants_text_input());
    }

    #[test]
    fn a_reload_keeps_the_selected_service() {
        let mut screen = loaded(mixed());
        press(&mut screen, KeyCode::Down);
        press(&mut screen, KeyCode::Char('r'));
        let mut reordered = mixed();
        reordered.reverse();
        screen.on_response(Response::Services(Ok(reordered)), &test_context());
        assert_eq!(
            pushed_title(press(&mut screen, KeyCode::Enter)),
            Some("worker".to_owned())
        );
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
        let mut screen = loaded(mixed());
        insta::assert_snapshot!("ready_80x24", render(&mut screen, 80, 24));
        insta::assert_snapshot!("ready_20x5", render(&mut screen, 20, 5));
    }

    #[test]
    fn filtered_snapshot() {
        let mut screen = loaded(mixed());
        press(&mut screen, KeyCode::Char('/'));
        press(&mut screen, KeyCode::Char('W'));
        press(&mut screen, KeyCode::Char('o'));
        insta::assert_snapshot!(render(&mut screen, 80, 10));
    }
}
