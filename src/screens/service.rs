use lazy_ecs_core::console_url;
use lazy_ecs_core::task::{Task, TaskListEntry, task_list_entry};
use ratatui::Frame;
use ratatui::crossterm::event::KeyEvent;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};

use super::history::HistoryScreen;
use super::task::TaskScreen;
use super::{events, metrics};
use crate::app::{Context, Effect, Hint, Outcome, Request, Response, Screen, ScreenId};
use crate::ui::chrome::hint;
use crate::ui::confirm::{Answer, Confirm};
use crate::ui::list_page::{ListPage, PageEvent};
use crate::ui::menu::{Action, FILTER_HINTS, Heading, Item, Menu};
use crate::ui::theme::Tone;

#[derive(Debug, Clone, PartialEq, Eq)]
enum Choice {
    Task(String),
    Events,
    Metrics,
    History,
    OpenConsole,
    ForceDeployment,
}

pub(crate) struct ServiceScreen {
    id: ScreenId,
    cluster: String,
    service: String,
    page: ListPage<Choice>,
    tasks: Option<Result<Vec<Task>, String>>,
    desired: Option<Result<Option<String>, String>>,
    confirm: Option<Confirm>,
    reload_owed: bool,
}

impl ServiceScreen {
    pub(crate) fn new(id: ScreenId, cluster: String, service: String) -> Self {
        let empty = format!("No tasks found for service '{service}' in cluster '{cluster}'");
        let action = |key, label, value| Action { key, label, value };
        let actions = vec![
            action('e', "Show service events", Choice::Events),
            action('m', "Show metrics", Choice::Metrics),
            action('h', "Show task history and failures", Choice::History),
            action('o', "Open in AWS console", Choice::OpenConsole),
            action('f', "Force new deployment", Choice::ForceDeployment),
        ];
        Self {
            id,
            cluster,
            service,
            page: ListPage::new(Menu::new(Heading::Counted("Tasks"), &empty, actions)),
            tasks: None,
            desired: None,
            confirm: None,
            reload_owed: false,
        }
    }

    fn request(&mut self) -> Vec<Effect> {
        self.page.start_loading();
        self.tasks = None;
        self.desired = None;
        vec![
            self.aws(Request::Tasks {
                cluster: self.cluster.clone(),
                service: self.service.clone(),
            }),
            self.aws(Request::Service {
                cluster: self.cluster.clone(),
                service: self.service.clone(),
            }),
        ]
    }

    const fn aws(&self, request: Request) -> Effect {
        Effect::Aws {
            origin: self.id,
            request,
        }
    }

    fn settle(&mut self, ctx: &Context) -> Outcome {
        let (Some(tasks), Some(desired)) = (&self.tasks, &self.desired) else {
            return Outcome::default();
        };
        if std::mem::take(&mut self.reload_owed) {
            return Outcome::effects(self.request());
        }
        match (tasks, desired) {
            (Ok(tasks), Ok(desired)) => {
                let items = tasks
                    .iter()
                    .map(|task| {
                        task_item(task_list_entry(task, desired.as_deref(), &ctx.time_zone))
                    })
                    .collect();
                self.page.ready(items);
            }
            (Err(message), _) | (_, Err(message)) => self.page.failed(message.clone()),
        }
        Outcome::default()
    }

    fn choose(&mut self, choice: Choice, ctx: &Context) -> Outcome {
        match choice {
            Choice::Task(arn) => Outcome::push(Box::new(TaskScreen::new(
                ScreenId::next(),
                self.cluster.clone(),
                self.service.clone(),
                arn,
            ))),
            Choice::Events => Outcome::push(Box::new(events::screen(
                ScreenId::next(),
                self.cluster.clone(),
                self.service.clone(),
            ))),
            Choice::Metrics => Outcome::push(Box::new(metrics::screen(
                ScreenId::next(),
                self.cluster.clone(),
                self.service.clone(),
            ))),
            Choice::History => Outcome::push(Box::new(HistoryScreen::new(
                ScreenId::next(),
                self.cluster.clone(),
                self.service.clone(),
            ))),
            Choice::OpenConsole => Outcome::effects(vec![Effect::OpenUrl(
                console_url::build_service_url(&ctx.region, &self.cluster, &self.service),
            )]),
            Choice::ForceDeployment => {
                let target = format!("{} in cluster {}", self.service, self.cluster);
                self.confirm = Some(Confirm::new("Force new deployment", &target, ctx));
                Outcome::default()
            }
        }
    }

    fn reload_after_write(&mut self) -> Vec<Effect> {
        if self.page.is_busy() {
            self.reload_owed = true;
            return Vec::new();
        }
        self.request()
    }

    fn answer(&mut self, answer: Answer) -> Outcome {
        self.confirm = None;
        match answer {
            Answer::Yes => Outcome::effects(vec![self.aws(Request::ForceNewDeployment {
                cluster: self.cluster.clone(),
                service: self.service.clone(),
            })]),
            Answer::No => Outcome::default(),
        }
    }
}

fn task_item(entry: TaskListEntry) -> Item<Choice> {
    let tone = if entry.is_desired {
        Tone::Healthy
    } else {
        Tone::Failure
    };
    let images = if entry.images.is_empty() {
        "unknown".to_owned()
    } else {
        entry.images.join(", ")
    };
    let created = entry.created.as_deref().unwrap_or("unknown");
    let mut text = format!(
        " v{} {} ({}) - {images} - {created}",
        entry.revision, entry.family, entry.short_id
    );
    if !entry.status.is_empty() && entry.status != "RUNNING" {
        text.push_str(" - ");
        text.push_str(&entry.status);
    }
    if let Some(reason) = &entry.failure_reason {
        text.push_str(" - ");
        text.push_str(reason);
    }
    Item {
        label: Line::from(vec![tone.span(), Span::raw(text)]),
        value: Choice::Task(entry.arn),
    }
}

impl Screen for ServiceScreen {
    fn id(&self) -> ScreenId {
        self.id
    }

    fn title(&self) -> String {
        self.service.clone()
    }

    fn hints(&self) -> Vec<Hint> {
        if self.confirm.is_some() {
            return Vec::new();
        }
        if self.wants_text_input() {
            return FILTER_HINTS.to_vec();
        }
        vec![
            hint("enter", "open"),
            hint("/", "filter"),
            hint("r", "reload"),
            hint("e", "events"),
            hint("m", "metrics"),
            hint("h", "history"),
            hint("o", "console"),
            hint("f", "deploy"),
        ]
    }

    fn is_busy(&self) -> bool {
        self.page.is_busy()
    }

    fn wants_text_input(&self) -> bool {
        self.confirm.is_some() || self.page.wants_text_input()
    }

    fn has_dialog(&self) -> bool {
        self.confirm.is_some()
    }

    fn on_enter(&mut self, _ctx: &Context) -> Vec<Effect> {
        self.request()
    }

    fn on_key(&mut self, key: KeyEvent, ctx: &Context) -> Outcome {
        if let Some(confirm) = &mut self.confirm {
            return confirm
                .on_key(key)
                .map_or_else(Outcome::default, |answer| self.answer(answer));
        }
        match self.page.on_key(key) {
            Some(PageEvent::Chosen(choice)) => self.choose(choice, ctx),
            Some(PageEvent::Reload) => Outcome::effects(self.request()),
            None => Outcome::default(),
        }
    }

    fn on_response(&mut self, response: Response, ctx: &Context) -> Outcome {
        let status = response.write_status();
        match response {
            Response::Tasks(result) => {
                self.tasks = Some(result.map_err(|err| err.message));
                self.settle(ctx)
            }
            Response::Service(result) => {
                self.desired = Some(
                    result
                        .map(|service| service.and_then(|service| service.task_definition_arn))
                        .map_err(|err| err.message),
                );
                self.settle(ctx)
            }
            Response::ForceNewDeployment { result, .. } => {
                let effects = match result {
                    Ok(()) => self.reload_after_write(),
                    Err(_) => Vec::new(),
                };
                Outcome {
                    effects,
                    status,
                    ..Outcome::default()
                }
            }
            _ => Outcome::default(),
        }
    }

    fn draw(&mut self, frame: &mut Frame<'_>, area: Rect, _ctx: &Context) {
        self.page.draw(frame, area);
        if let Some(confirm) = &mut self.confirm {
            confirm.draw(frame, area);
        }
    }
}

#[cfg(test)]
mod tests {
    use lazy_ecs_core::error::{AwsError, AwsErrorKind};
    use lazy_ecs_core::service::Service;
    use lazy_ecs_core::task::TaskContainer;
    use lazy_ecs_core::time::Timestamp;
    use ratatui::crossterm::event::KeyCode;

    use super::*;
    use crate::app::screen::Nav;
    use crate::ui::load::Load;
    use crate::ui::testing::{key, render, test_context};

    const CURRENT: &str = "arn:aws:ecs:eu-west-1:123456789012:task-definition/web-api:7";
    const OLD: &str = "arn:aws:ecs:eu-west-1:123456789012:task-definition/web-api:6";

    fn task(id: &str, definition: &str, image: Option<&str>) -> Task {
        Task {
            arn: format!("arn:aws:ecs:eu-west-1:123456789012:task/production/{id}"),
            task_definition_arn: definition.to_owned(),
            last_status: "RUNNING".to_owned(),
            desired_status: "RUNNING".to_owned(),
            stop_code: None,
            stopped_reason: None,
            created_at: Some(
                "2024-12-31T22:05:09Z"
                    .parse::<Timestamp>()
                    .expect("timestamp"),
            ),
            started_at: None,
            stopped_at: None,
            containers: image
                .map(|image| TaskContainer {
                    name: "app".to_owned(),
                    image: Some(image.to_owned()),
                    exit_code: None,
                    reason: None,
                    health_status: None,
                    last_status: None,
                })
                .into_iter()
                .collect(),
        }
    }

    fn tasks() -> Vec<Task> {
        vec![
            task(
                "abc123def4567890",
                CURRENT,
                Some("123.dkr.ecr.eu-west-1.amazonaws.com/web-api:v1.4"),
            ),
            task("fed987cba6543210", OLD, None),
        ]
    }

    fn service() -> Service {
        Service {
            name: "web-api".to_owned(),
            running: 2,
            desired: 2,
            pending: 0,
            task_definition_arn: Some(CURRENT.to_owned()),
            events: Vec::new(),
        }
    }

    fn fresh() -> ServiceScreen {
        ServiceScreen::new(
            ScreenId::next(),
            "production".to_owned(),
            "web-api".to_owned(),
        )
    }

    fn loaded(tasks: Vec<Task>) -> ServiceScreen {
        let mut screen = fresh();
        screen.on_enter(&test_context());
        screen.on_response(Response::Tasks(Ok(tasks)), &test_context());
        screen.on_response(Response::Service(Ok(Some(service()))), &test_context());
        screen
    }

    fn deployed(result: Result<(), AwsError>) -> Response {
        Response::ForceNewDeployment {
            cluster: "production".to_owned(),
            service: "web-api".to_owned(),
            result,
        }
    }

    fn error() -> AwsError {
        AwsError::new(
            "DescribeServices",
            AwsErrorKind::NotFound,
            "ServiceNotFoundException: Service not found.",
        )
    }

    fn failed() -> ServiceScreen {
        let mut screen = fresh();
        screen.on_response(Response::Tasks(Err(error())), &test_context());
        screen.on_response(Response::Service(Ok(Some(service()))), &test_context());
        screen
    }

    fn press(screen: &mut ServiceScreen, code: KeyCode) -> Outcome {
        screen.on_key(key(code), &test_context())
    }

    fn pushed_title(outcome: Outcome) -> Option<String> {
        match outcome.nav {
            Nav::Push(screen) => Some(screen.title()),
            Nav::Stay => None,
        }
    }

    fn confirming() -> ServiceScreen {
        let mut screen = loaded(tasks());
        press(&mut screen, KeyCode::Char('f'));
        render(&mut screen, 80, 24);
        screen
    }

    fn deploy_request(screen: &ServiceScreen) -> Effect {
        screen.aws(Request::ForceNewDeployment {
            cluster: "production".to_owned(),
            service: "web-api".to_owned(),
        })
    }

    #[test]
    fn entering_requests_the_tasks_and_the_service() {
        let mut screen = fresh();
        let effects = screen.on_enter(&test_context());
        assert_eq!(
            effects,
            vec![
                screen.aws(Request::Tasks {
                    cluster: "production".to_owned(),
                    service: "web-api".to_owned()
                }),
                screen.aws(Request::Service {
                    cluster: "production".to_owned(),
                    service: "web-api".to_owned()
                }),
            ]
        );
        assert!(screen.is_busy());
        assert_eq!(screen.title(), "web-api");
    }

    #[test]
    fn task_labels_follow_the_python_name() {
        let zone = test_context().time_zone;
        let [first, second] = tasks().try_into().expect("two tasks");
        let current = task_item(task_list_entry(&first, Some(CURRENT), &zone));
        let old = task_item(task_list_entry(&second, Some(CURRENT), &zone));
        assert_eq!(
            current.label.to_string(),
            "✓ v7 web-api (abc123de) - v1.4 - 22:05:09"
        );
        assert_eq!(current.label.spans[0].style, Tone::Healthy.style());
        assert_eq!(
            old.label.to_string(),
            "✗ v6 web-api (fed987cb) - unknown - 22:05:09"
        );
        assert_eq!(old.label.spans[0].style, Tone::Failure.style());
    }

    #[test]
    fn a_stopped_task_label_ends_with_the_failure_reason() {
        let mut stopped = task("abc123def4567890", CURRENT, Some("app:v1"));
        stopped.last_status = "STOPPED".to_owned();
        stopped.stop_code = Some("EssentialContainerExited".to_owned());
        stopped.containers[0].exit_code = Some(137);
        let item = task_item(task_list_entry(
            &stopped,
            Some(CURRENT),
            &test_context().time_zone,
        ));
        assert_eq!(
            item.label.to_string(),
            "✓ v7 web-api (abc123de) - v1 - 22:05:09 - STOPPED - SIGKILL"
        );
    }

    #[test]
    fn a_pending_task_label_names_its_status_before_any_failure_reason() {
        let zone = test_context().time_zone;
        let mut pending = task("abc123def4567890", CURRENT, Some("app:v1"));
        pending.last_status = "PENDING".to_owned();
        let item = task_item(task_list_entry(&pending, Some(CURRENT), &zone));
        assert_eq!(
            item.label.to_string(),
            "✓ v7 web-api (abc123de) - v1 - 22:05:09 - PENDING"
        );
        let mut stopped = pending;
        stopped.last_status = "STOPPED".to_owned();
        stopped.stop_code = Some("ServiceSchedulerInitiated".to_owned());
        let item = task_item(task_list_entry(&stopped, Some(CURRENT), &zone));
        assert_eq!(
            item.label.to_string(),
            "✓ v7 web-api (abc123de) - v1 - 22:05:09 - STOPPED - scheduler stopped"
        );
    }

    #[test]
    fn a_task_without_a_creation_time_shows_unknown() {
        let mut undated = task("abc123def4567890", CURRENT, None);
        undated.created_at = None;
        let item = task_item(task_list_entry(&undated, None, &test_context().time_zone));
        assert_eq!(
            item.label.to_string(),
            "✗ v7 web-api (abc123de) - unknown - unknown"
        );
    }

    #[test]
    fn the_list_waits_for_both_responses() {
        let mut screen = fresh();
        screen.on_response(Response::Tasks(Ok(tasks())), &test_context());
        assert_eq!(screen.page.load(), &Load::Loading);
        screen.on_response(Response::Service(Ok(Some(service()))), &test_context());
        assert_eq!(screen.page.load(), &Load::Ready(()));

        let mut other_order = fresh();
        other_order.on_response(Response::Service(Ok(Some(service()))), &test_context());
        assert!(other_order.is_busy());
        other_order.on_response(Response::Tasks(Ok(tasks())), &test_context());
        assert!(!other_order.is_busy());
    }

    #[test]
    fn a_missing_service_leaves_every_task_outdated() {
        let mut screen = fresh();
        screen.on_response(Response::Tasks(Ok(tasks())), &test_context());
        screen.on_response(Response::Service(Ok(None)), &test_context());
        let text = render(&mut screen, 80, 24);
        assert_eq!(text.matches('✗').count(), 2);
    }

    #[test]
    fn an_error_waits_for_the_sibling_answer_and_blocks_retry_meanwhile() {
        let firsts = [
            (
                Response::Tasks(Err(error())),
                Response::Service(Ok(Some(service()))),
            ),
            (
                Response::Service(Err(error())),
                Response::Tasks(Ok(tasks())),
            ),
        ];
        for (first, second) in firsts {
            let mut screen = fresh();
            screen.on_response(first, &test_context());
            assert!(screen.is_busy());
            assert_eq!(press(&mut screen, KeyCode::Char('r')).effects, Vec::new());
            assert_eq!(screen.page.load(), &Load::Loading);
            screen.on_response(second, &test_context());
            assert_eq!(
                screen.page.load(),
                &Load::Failed("ServiceNotFoundException: Service not found.".to_owned())
            );
        }
    }

    #[test]
    fn the_tasks_error_wins_when_both_fail() {
        let other = AwsError::new("DescribeServices", AwsErrorKind::NotFound, "second");
        let mut screen = fresh();
        screen.on_response(Response::Service(Err(other)), &test_context());
        screen.on_response(Response::Tasks(Err(error())), &test_context());
        assert_eq!(
            screen.page.load(),
            &Load::Failed("ServiceNotFoundException: Service not found.".to_owned())
        );
    }

    #[test]
    fn a_retry_after_a_failed_attempt_shows_only_the_new_answers() {
        let mut screen = failed();
        let effects = press(&mut screen, KeyCode::Char('r')).effects;
        assert_eq!(effects.len(), 2);
        assert_eq!(screen.tasks, None);
        assert_eq!(screen.desired, None);
        let mut retried = service();
        retried.task_definition_arn = Some(OLD.to_owned());
        screen.on_response(Response::Tasks(Ok(tasks())), &test_context());
        assert!(screen.is_busy());
        screen.on_response(Response::Service(Ok(Some(retried))), &test_context());
        assert_eq!(screen.page.load(), &Load::Ready(()));
        assert_eq!(screen.desired, Some(Ok(Some(OLD.to_owned()))));
        let text = render(&mut screen, 80, 24);
        assert!(text.contains("✗ v7") && text.contains("✓ v6"), "{text}");
    }

    #[test]
    fn enter_on_a_task_pushes_the_task_screen() {
        let mut screen = loaded(tasks());
        press(&mut screen, KeyCode::Down);
        let outcome = press(&mut screen, KeyCode::Enter);
        assert_eq!(pushed_title(outcome), Some("fed987cb".to_owned()));
    }

    #[test]
    fn e_and_m_push_events_and_metrics() {
        let mut screen = loaded(tasks());
        assert_eq!(
            pushed_title(press(&mut screen, KeyCode::Char('e'))),
            Some("Events".to_owned())
        );
        assert_eq!(
            pushed_title(press(&mut screen, KeyCode::Char('m'))),
            Some("Metrics".to_owned())
        );
    }

    #[test]
    fn h_pushes_the_history_screen_with_or_without_tasks() {
        for tasks in [tasks(), Vec::new()] {
            let mut screen = loaded(tasks);
            let outcome = press(&mut screen, KeyCode::Char('h'));
            assert_eq!(pushed_title(outcome), Some("History".to_owned()));
        }
    }

    #[test]
    fn o_opens_the_service_in_the_console() {
        let mut screen = loaded(tasks());
        let outcome = press(&mut screen, KeyCode::Char('o'));
        assert_eq!(
            outcome.effects,
            vec![Effect::OpenUrl(
                "https://eu-west-1.console.aws.amazon.com/ecs/v2/clusters/production/services/web-api"
                    .to_owned()
            )]
        );
        assert!(matches!(outcome.nav, Nav::Stay));
    }

    #[test]
    fn the_actions_stay_available_without_tasks() {
        let mut screen = loaded(Vec::new());
        let outcome = press(&mut screen, KeyCode::Enter);
        assert_eq!(pushed_title(outcome), Some("Events".to_owned()));
        assert!(matches!(
            &press(&mut screen, KeyCode::Char('o')).effects[..],
            [Effect::OpenUrl(_)]
        ));
    }

    #[test]
    fn f_opens_a_confirm_and_sends_nothing() {
        let mut screen = loaded(tasks());
        let outcome = press(&mut screen, KeyCode::Char('f'));
        assert_eq!(outcome.effects, Vec::new());
        assert!(matches!(outcome.nav, Nav::Stay));
        assert!(screen.wants_text_input());
    }

    #[test]
    fn the_confirm_defaults_to_no() {
        let mut screen = confirming();
        let outcome = press(&mut screen, KeyCode::Enter);
        assert_eq!(outcome.effects, Vec::new());
        assert!(!screen.wants_text_input());
    }

    #[test]
    fn declining_sends_nothing() {
        for code in [KeyCode::Char('n'), KeyCode::Esc] {
            let mut screen = confirming();
            let outcome = press(&mut screen, code);
            assert_eq!(outcome.effects, Vec::new(), "{code:?}");
            assert!(!screen.wants_text_input(), "{code:?}");
        }
    }

    #[test]
    fn choosing_yes_sends_the_force_deployment_request() {
        let mut screen = confirming();
        assert_eq!(press(&mut screen, KeyCode::Left).effects, Vec::new());
        let outcome = press(&mut screen, KeyCode::Enter);
        assert_eq!(outcome.effects, vec![deploy_request(&screen)]);
        assert!(!screen.wants_text_input());
    }

    #[test]
    fn text_arriving_as_key_presses_never_deploys() {
        let mut screen = confirming();
        for code in [
            KeyCode::Char('y'),
            KeyCode::Tab,
            KeyCode::Char('l'),
            KeyCode::Char('h'),
            KeyCode::Enter,
        ] {
            assert_eq!(press(&mut screen, code).effects, Vec::new(), "{code:?}");
        }
        assert!(!screen.wants_text_input());
    }

    #[test]
    fn keys_for_the_list_are_ignored_while_the_confirm_is_open() {
        let mut screen = confirming();
        for code in [
            KeyCode::Char('o'),
            KeyCode::Char('e'),
            KeyCode::Char('r'),
            KeyCode::Char('f'),
            KeyCode::Down,
        ] {
            let outcome = press(&mut screen, code);
            assert_eq!(outcome.effects, Vec::new(), "{code:?}");
            assert!(matches!(outcome.nav, Nav::Stay), "{code:?}");
            assert!(screen.wants_text_input(), "{code:?}");
        }
    }

    #[test]
    fn yes_is_refused_until_the_dialog_has_been_drawn_to_fit() {
        let mut screen = loaded(tasks());
        press(&mut screen, KeyCode::Char('f'));
        press(&mut screen, KeyCode::Left);
        let outcome = press(&mut screen, KeyCode::Enter);
        assert_eq!(outcome.effects, Vec::new());
    }

    #[test]
    fn deployment_responses_become_a_status_line() {
        let mut screen = loaded(tasks());
        let ok = screen.on_response(deployed(Ok(())), &test_context());
        assert_eq!(
            ok.status.as_deref(),
            Some("Triggered a new deployment of web-api in cluster production")
        );
        let denied = AwsError::new(
            "UpdateService",
            AwsErrorKind::NotFound,
            "AccessDeniedException: denied",
        );
        let err = screen.on_response(deployed(Err(denied)), &test_context());
        assert_eq!(
            err.status.as_deref(),
            Some(
                "Failed to trigger a deployment of web-api in cluster production: \
                 AccessDeniedException: denied"
            )
        );
        assert!(matches!(err.nav, Nav::Stay));
    }

    #[test]
    fn the_hints_are_the_filter_keys_while_the_filter_has_focus() {
        let mut screen = loaded(tasks());
        press(&mut screen, KeyCode::Char('/'));
        assert_eq!(screen.hints(), FILTER_HINTS);
        press(&mut screen, KeyCode::Enter);
        assert_ne!(screen.hints(), FILTER_HINTS);
    }

    #[test]
    fn the_hints_are_empty_while_the_confirm_is_open() {
        assert_eq!(confirming().hints(), Vec::<Hint>::new());
    }

    #[test]
    fn the_confirm_is_a_dialog_and_the_filter_is_not() {
        let mut screen = loaded(tasks());
        assert!(!screen.has_dialog());
        press(&mut screen, KeyCode::Char('/'));
        assert!(screen.wants_text_input());
        assert!(!screen.has_dialog());
        assert!(confirming().has_dialog());
    }

    #[test]
    fn a_successful_deployment_reloads_the_tasks() {
        let mut screen = loaded(tasks());
        let outcome = screen.on_response(deployed(Ok(())), &test_context());
        assert_eq!(outcome.effects.len(), 2);
        assert!(screen.is_busy());
        assert!(outcome.status.is_some());
    }

    #[test]
    fn a_failed_deployment_reloads_nothing() {
        let mut screen = loaded(tasks());
        let outcome = screen.on_response(deployed(Err(error())), &test_context());
        assert_eq!(outcome.effects, Vec::new());
        assert!(!screen.is_busy());
    }

    #[test]
    fn a_deployment_answer_during_a_reload_reloads_once_that_load_settles() {
        let ctx = test_context();
        let mut screen = loaded(tasks());
        press(&mut screen, KeyCode::Char('r'));
        let outcome = screen.on_response(deployed(Ok(())), &ctx);
        assert_eq!(outcome.effects, Vec::new());
        assert!(outcome.status.is_some());
        let first = screen.on_response(Response::Tasks(Ok(tasks())), &ctx);
        assert_eq!(first.effects, Vec::new());
        let settled = screen.on_response(Response::Service(Ok(Some(service()))), &ctx);
        assert_eq!(settled.effects.len(), 2);
        assert!(screen.is_busy());
        screen.on_response(Response::Tasks(Ok(tasks())), &ctx);
        let again = screen.on_response(Response::Service(Ok(Some(service()))), &ctx);
        assert_eq!(again.effects, Vec::new());
        assert!(!screen.is_busy());
    }

    #[test]
    fn r_reloads_from_ready_and_from_failed() {
        for mut screen in [loaded(tasks()), failed()] {
            let outcome = press(&mut screen, KeyCode::Char('r'));
            assert_eq!(outcome.effects.len(), 2);
            assert!(screen.is_busy());
            assert_eq!(screen.tasks, None);
        }
    }

    #[test]
    fn keys_do_nothing_while_loading() {
        let mut screen = fresh();
        for code in [
            KeyCode::Char('r'),
            KeyCode::Char('f'),
            KeyCode::Char('o'),
            KeyCode::Enter,
        ] {
            let outcome = press(&mut screen, code);
            assert_eq!(outcome.effects, Vec::new(), "{code:?}");
            assert!(matches!(outcome.nav, Nav::Stay), "{code:?}");
        }
        assert!(!screen.wants_text_input());
    }

    #[test]
    fn only_r_acts_in_the_failed_state() {
        let mut screen = failed();
        for code in [KeyCode::Char('f'), KeyCode::Char('o'), KeyCode::Enter] {
            let outcome = press(&mut screen, code);
            assert_eq!(outcome.effects, Vec::new(), "{code:?}");
        }
        assert!(!screen.wants_text_input());
    }

    #[test]
    fn responses_for_other_requests_are_ignored() {
        let mut screen = fresh();
        let outcome = screen.on_response(Response::Clusters(Ok(Vec::new())), &test_context());
        assert!(matches!(outcome.nav, Nav::Stay));
        assert!(outcome.status.is_none());
        assert_eq!(screen.page.load(), &Load::Loading);
    }

    #[test]
    fn slash_focuses_the_filter_and_f_is_typed_into_it() {
        let mut screen = loaded(tasks());
        press(&mut screen, KeyCode::Char('/'));
        assert!(screen.wants_text_input());
        let outcome = press(&mut screen, KeyCode::Char('f'));
        assert_eq!(outcome.effects, Vec::new());
        assert!(screen.confirm.is_none());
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
    fn reload_stays_in_an_80_column_footer() {
        let hints = crate::ui::chrome::footer_hints(loaded(Vec::new()).hints(), 80);
        assert!(hints.contains(&hint("r", "reload")), "{hints:?}");
    }

    #[test]
    fn ready_snapshots() {
        let mut screen = loaded(tasks());
        insta::assert_snapshot!("ready_80x24", render(&mut screen, 80, 24));
        insta::assert_snapshot!("ready_20x5", render(&mut screen, 20, 5));
    }

    #[test]
    fn a_pending_task_row_names_its_status() {
        let mut pending = task("0011223344556677", CURRENT, Some("app:v1"));
        pending.last_status = "PENDING".to_owned();
        let mut all = tasks();
        all.push(pending);
        let text = render(&mut loaded(all), 80, 24);
        let row = text.lines().find(|line| line.contains("(00112233)"));
        assert!(
            row.is_some_and(|row| row.trim_end().ends_with("- PENDING")),
            "{text}"
        );
    }

    #[test]
    fn confirm_snapshots() {
        let mut screen = loaded(tasks());
        press(&mut screen, KeyCode::Char('f'));
        insta::assert_snapshot!("confirm_80x24", render(&mut screen, 80, 24));
        insta::assert_snapshot!("confirm_20x5", render(&mut screen, 20, 5));
    }
}
