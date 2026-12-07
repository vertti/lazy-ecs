use lazy_ecs_core::arn::short_task_id;
use lazy_ecs_core::console_url;
use lazy_ecs_core::task::{DetailContainer, Task, TaskDetails, task_details};
use lazy_ecs_core::taskdef::{ContainerDefinition, TaskDefinition};
use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent};
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Wrap};

use super::compare::CompareScreen;
use super::container::{self, ContainerView};
use super::history::HistoryScreen;
use super::logs::LogsScreen;
use super::text::TextScreen;
use crate::app::{Context, Effect, Hint, Outcome, Request, Response, Screen, ScreenId};
use crate::ui::chrome::hint;
use crate::ui::confirm::{Answer, Confirm};
use crate::ui::load::{Load, draw_pending};
use crate::ui::menu::{Action, FILTER_HINTS, Heading, Item, Menu};
use crate::ui::theme::{self, Tone};

const MIN_MENU_ROWS: u16 = 5;
const STOP_NOTE: &str =
    "ECS will start a replacement task to maintain the service's desired count.";
const STOP_REASON: &str = "Stopped via lazy-ecs";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ContainerAction {
    Logs,
    View(ContainerView),
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Choice {
    Details,
    History,
    Compare,
    OpenConsole,
    Stop,
    Container(String, ContainerAction),
}

#[derive(Debug, Clone, PartialEq)]
struct Loaded {
    definition: TaskDefinition,
    lines: Vec<Line<'static>>,
}

pub(crate) struct TaskScreen {
    id: ScreenId,
    cluster: String,
    service: String,
    task_arn: String,
    load: Load<Loaded>,
    task: Option<Result<(Task, TaskDefinition), String>>,
    desired: Option<Result<Option<String>, String>>,
    menu: Menu<Choice>,
    confirm: Option<Confirm>,
    stopping: bool,
    reload_owed: bool,
}

impl TaskScreen {
    pub(crate) fn new(id: ScreenId, cluster: String, service: String, task_arn: String) -> Self {
        let action = |key, label, value| Action { key, label, value };
        let actions = vec![
            action('d', "Show task details", Choice::Details),
            action('h', "Show task history and failures", Choice::History),
            action('c', "Compare task definitions", Choice::Compare),
            action('o', "Open in AWS console", Choice::OpenConsole),
            action('s', "Stop task", Choice::Stop),
        ];
        Self {
            id,
            cluster,
            service,
            task_arn,
            load: Load::Loading,
            task: None,
            desired: None,
            menu: Menu::new(
                Heading::Plain("Inspect containers"),
                "No containers found",
                actions,
            ),
            confirm: None,
            stopping: false,
            reload_owed: false,
        }
    }

    fn request(&mut self) -> Vec<Effect> {
        self.load = Load::Loading;
        self.task = None;
        self.desired = None;
        vec![
            Effect::Aws {
                origin: self.id,
                request: Request::TaskWithDefinition {
                    cluster: self.cluster.clone(),
                    task_arn: self.task_arn.clone(),
                },
            },
            Effect::Aws {
                origin: self.id,
                request: Request::Service {
                    cluster: self.cluster.clone(),
                    service: self.service.clone(),
                },
            },
        ]
    }

    fn finish_loading(&mut self, ctx: &Context) -> Vec<Effect> {
        let (Some(task), Some(service)) = (&self.task, &self.desired) else {
            return Vec::new();
        };
        if std::mem::take(&mut self.reload_owed) {
            return self.request();
        }
        self.load = match (task, service) {
            (Ok((task, definition)), Ok(desired)) => {
                let details = task_details(task, definition, desired.as_deref(), &ctx.time_zone);
                self.menu.set_items(container_items(&definition.containers));
                Load::Ready(Loaded {
                    definition: definition.clone(),
                    lines: detail_lines(&details),
                })
            }
            (Err(message), _) | (_, Err(message)) => Load::Failed(message.clone()),
        };
        Vec::new()
    }

    fn on_loaded_response(&mut self, response: Response) {
        match response {
            Response::TaskWithDefinition(Ok(Some(pair))) => self.task = Some(Ok(pair)),
            Response::TaskWithDefinition(Ok(None)) => {
                self.task = Some(Err(format!(
                    "Could not fetch task details for {}",
                    self.task_arn
                )));
            }
            Response::TaskWithDefinition(Err(err)) => self.task = Some(Err(err.message)),
            Response::Service(Ok(service)) => {
                self.desired = Some(Ok(service.and_then(|service| service.task_definition_arn)));
            }
            Response::Service(Err(err)) => self.desired = Some(Err(err.message)),
            _ => {}
        }
    }

    fn reload_after_write(&mut self) -> Vec<Effect> {
        if self.load.is_loading() {
            self.reload_owed = true;
            return Vec::new();
        }
        self.request()
    }

    fn on_confirm_key(&mut self, key: KeyEvent) -> Outcome {
        let answer = self
            .confirm
            .as_mut()
            .and_then(|confirm| confirm.on_key(key));
        match answer {
            Some(Answer::Yes) => {
                self.confirm = None;
                self.stopping = true;
                Outcome::effects(vec![Effect::Aws {
                    origin: self.id,
                    request: Request::StopTask {
                        cluster: self.cluster.clone(),
                        task_arn: self.task_arn.clone(),
                        reason: STOP_REASON.to_owned(),
                    },
                }])
            }
            Some(Answer::No) => {
                self.confirm = None;
                Outcome::default()
            }
            None => Outcome::default(),
        }
    }

    fn choose(&mut self, choice: Choice, loaded: &Loaded, ctx: &Context) -> Outcome {
        let definition = &loaded.definition;
        match choice {
            Choice::Details => Outcome::push(Box::new(TextScreen::fixed(
                ScreenId::next(),
                format!("{} details", short_task_id(&self.task_arn)),
                loaded.lines.clone(),
            ))),
            Choice::History => Outcome::push(Box::new(HistoryScreen::new(
                ScreenId::next(),
                self.cluster.clone(),
                self.service.clone(),
            ))),
            Choice::Compare => Outcome::push(Box::new(CompareScreen::new(
                ScreenId::next(),
                definition.clone(),
            ))),
            Choice::OpenConsole => Outcome::effects(vec![Effect::OpenUrl(
                console_url::build_task_url(&ctx.region, &self.cluster, &self.task_arn),
            )]),
            Choice::Stop if self.stopping => Outcome::default(),
            Choice::Stop => {
                let target = format!(
                    "{} in service {}",
                    short_task_id(&self.task_arn),
                    self.service
                );
                self.confirm = Some(Confirm::new("Stop task", &target, ctx).with_note(STOP_NOTE));
                Outcome::default()
            }
            Choice::Container(name, action) => definition
                .containers
                .iter()
                .find(|container| container.name == name)
                .map_or_else(Outcome::default, |container| {
                    self.container_screen(action, container, definition)
                }),
        }
    }

    fn container_screen(
        &self,
        action: ContainerAction,
        container: &ContainerDefinition,
        definition: &TaskDefinition,
    ) -> Outcome {
        let id = ScreenId::next();
        let screen: Box<dyn Screen> = match action {
            ContainerAction::Logs => Box::new(LogsScreen::new(
                id,
                self.cluster.clone(),
                self.task_arn.clone(),
                container.clone(),
            )),
            ContainerAction::View(view) => {
                Box::new(container::screen(id, view, container, definition))
            }
        };
        Outcome::push(screen)
    }
}

fn container_items(containers: &[ContainerDefinition]) -> Vec<Item<Choice>> {
    let mut items = Vec::new();
    for container in containers {
        let name = &container.name;
        let entries = [
            (
                ContainerAction::Logs,
                format!("Show logs (tail) for container '{name}'"),
            ),
            (
                ContainerAction::View(ContainerView::Environment),
                format!("Show environment variables for '{name}'"),
            ),
            (
                ContainerAction::View(ContainerView::Secrets),
                format!("Show secrets for '{name}'"),
            ),
            (
                ContainerAction::View(ContainerView::Ports),
                format!("Show port mappings for '{name}'"),
            ),
            (
                ContainerAction::View(ContainerView::Volumes),
                format!("Show volume mounts for '{name}'"),
            ),
        ];
        items.extend(entries.into_iter().map(|(action, label)| Item {
            label: Line::from(label),
            value: Choice::Container(name.clone(), action),
        }));
    }
    items
}

fn memory_text(container: &DetailContainer) -> String {
    match (container.memory, container.memory_reservation) {
        (Some(memory), _) => memory.to_string(),
        (None, Some(reservation)) if reservation != 0 => format!("{reservation} (soft)"),
        _ => "N/A".to_owned(),
    }
}

fn container_line(container: &DetailContainer) -> Line<'static> {
    let cpu = container
        .cpu
        .map_or_else(|| "N/A".to_owned(), |cpu| cpu.to_string());
    Line::from(format!(
        "{}  CPU {cpu}  Memory {}  {}",
        container.name,
        memory_text(container),
        container.image
    ))
}

fn detail_lines(details: &TaskDetails) -> Vec<Line<'static>> {
    let (tone, version) = if details.is_desired_version {
        (Tone::Healthy, "Desired version")
    } else {
        (Tone::Failure, "Outdated version")
    };
    let mut lines = vec![
        Line::from(format!("Task ARN: {}", details.arn)),
        Line::from(format!(
            "Task Definition: {}:{}",
            details.family, details.revision
        )),
        Line::from(format!("Status: {}", details.status)),
        Line::from(vec![
            Span::raw("Version: "),
            tone.span(),
            Span::styled(format!(" {version}"), tone.style()),
        ]),
    ];
    for (label, time) in [("Created", &details.created), ("Started", &details.started)] {
        if let Some(time) = time {
            lines.push(Line::from(format!("{label}: {time}")));
        }
    }
    if !details.containers.is_empty() {
        lines.push(Line::styled(
            format!("Containers ({}):", details.containers.len()),
            theme::HEADER,
        ));
        lines.extend(details.containers.iter().map(container_line));
    }
    lines
}

impl Screen for TaskScreen {
    fn id(&self) -> ScreenId {
        self.id
    }

    fn title(&self) -> String {
        short_task_id(&self.task_arn)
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
            hint("r", "reload"),
            hint("d", "details"),
            hint("h", "history"),
            hint("c", "compare"),
            hint("o", "console"),
            hint("s", "stop"),
        ]
    }

    fn is_busy(&self) -> bool {
        self.load.is_loading() || self.stopping
    }

    fn wants_text_input(&self) -> bool {
        self.confirm.is_some() || (matches!(self.load, Load::Ready(_)) && self.menu.is_filtering())
    }

    fn has_dialog(&self) -> bool {
        self.confirm.is_some()
    }

    fn on_enter(&mut self, _ctx: &Context) -> Vec<Effect> {
        self.request()
    }

    fn on_key(&mut self, key: KeyEvent, ctx: &Context) -> Outcome {
        if self.confirm.is_some() {
            return self.on_confirm_key(key);
        }
        let reload = key.code == KeyCode::Char('r');
        let loaded = match &self.load {
            Load::Failed(_) if reload => return Outcome::effects(self.request()),
            Load::Loading | Load::Failed(_) => return Outcome::default(),
            Load::Ready(_) if reload && !self.menu.is_filtering() => {
                return Outcome::effects(self.request());
            }
            Load::Ready(loaded) => loaded.clone(),
        };
        let Some(choice) = self.menu.on_key(key) else {
            return Outcome::default();
        };
        self.choose(choice, &loaded, ctx)
    }

    fn on_response(&mut self, response: Response, ctx: &Context) -> Outcome {
        let status = response.write_status();
        if let Response::StopTask { result, .. } = response {
            if !std::mem::take(&mut self.stopping) {
                return Outcome::default();
            }
            let effects = match result {
                Ok(()) => self.reload_after_write(),
                Err(_) => Vec::new(),
            };
            return Outcome {
                effects,
                status,
                ..Outcome::default()
            };
        }
        if self.load.is_loading() {
            self.on_loaded_response(response);
            return Outcome::effects(self.finish_loading(ctx));
        }
        Outcome::default()
    }

    fn draw(&mut self, frame: &mut Frame<'_>, area: Rect, _ctx: &Context) {
        let Load::Ready(loaded) = &self.load else {
            draw_pending(frame, area, &self.load);
            return;
        };
        let panel = Paragraph::new(loaded.lines.clone()).wrap(Wrap { trim: false });
        let rows = u16::try_from(panel.line_count(area.width.max(1))).unwrap_or(u16::MAX);
        let room = (area.height / 2).min(area.height.saturating_sub(MIN_MENU_ROWS));
        let [panel_area, menu_area] =
            Layout::vertical([Constraint::Length(rows.min(room)), Constraint::Min(0)]).areas(area);
        frame.render_widget(panel, panel_area);
        self.menu.draw(frame, menu_area);
        if let Some(confirm) = &mut self.confirm {
            confirm.draw(frame, area);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use lazy_ecs_core::error::{AwsError, AwsErrorKind};
    use lazy_ecs_core::service::Service;
    use ratatui::crossterm::event::KeyCode;

    use super::*;
    use crate::app::screen::Nav;
    use crate::ui::testing::{key, render, test_context};

    const TASK_ARN: &str = "arn:aws:ecs:eu-west-1:123456789012:task/production/abc123def456789";
    const DEFINITION_ARN: &str = "arn:aws:ecs:eu-west-1:123456789012:task-definition/web-api:5";

    fn container(
        name: &str,
        cpu: Option<i32>,
        memory: Option<i32>,
        soft: Option<i32>,
    ) -> ContainerDefinition {
        ContainerDefinition {
            name: name.to_owned(),
            image: format!("registry.example.com/team/{name}:1.2.3"),
            cpu,
            memory,
            memory_reservation: soft,
            environment: BTreeMap::new(),
            secrets: BTreeMap::new(),
            port_mappings: Vec::new(),
            mount_points: Vec::new(),
            command: None,
            entry_point: None,
            log_driver: None,
            log_options: BTreeMap::new(),
        }
    }

    fn definition(containers: Vec<ContainerDefinition>) -> TaskDefinition {
        TaskDefinition {
            arn: DEFINITION_ARN.to_owned(),
            family: "web-api".to_owned(),
            revision: 5,
            cpu: None,
            memory: None,
            containers,
            volumes: Vec::new(),
        }
    }

    fn task() -> Task {
        Task {
            arn: TASK_ARN.to_owned(),
            task_definition_arn: DEFINITION_ARN.to_owned(),
            last_status: "RUNNING".to_owned(),
            desired_status: "RUNNING".to_owned(),
            stop_code: None,
            stopped_reason: None,
            created_at: Some("2024-03-10T12:34:56Z".parse().expect("timestamp")),
            started_at: Some("2024-03-10T12:35:00Z".parse().expect("timestamp")),
            stopped_at: None,
            containers: Vec::new(),
        }
    }

    fn service(desired: &str) -> Service {
        Service {
            name: "web".to_owned(),
            running: 1,
            desired: 1,
            pending: 0,
            task_definition_arn: Some(desired.to_owned()),
            events: Vec::new(),
        }
    }

    fn two_containers() -> TaskDefinition {
        definition(vec![
            container("app", Some(256), Some(512), None),
            container("sidecar", None, None, Some(128)),
        ])
    }

    fn fresh() -> TaskScreen {
        TaskScreen::new(
            ScreenId::next(),
            "production".to_owned(),
            "web".to_owned(),
            TASK_ARN.to_owned(),
        )
    }

    fn loaded_with(definition: TaskDefinition, desired: &str) -> TaskScreen {
        let mut screen = fresh();
        let ctx = test_context();
        screen.on_enter(&ctx);
        screen.on_response(
            Response::TaskWithDefinition(Ok(Some((task(), definition)))),
            &ctx,
        );
        screen.on_response(Response::Service(Ok(Some(service(desired)))), &ctx);
        screen
    }

    fn loaded() -> TaskScreen {
        loaded_with(two_containers(), DEFINITION_ARN)
    }

    fn failed() -> TaskScreen {
        let mut screen = fresh();
        let err = AwsError::new(
            "DescribeTasks",
            AwsErrorKind::AccessDenied,
            "AccessDenied: no",
        );
        screen.on_response(Response::TaskWithDefinition(Err(err)), &test_context());
        screen.on_response(
            Response::Service(Ok(Some(service(DEFINITION_ARN)))),
            &test_context(),
        );
        screen
    }

    fn press(screen: &mut TaskScreen, code: KeyCode) -> Outcome {
        screen.on_key(key(code), &test_context())
    }

    fn stopped(result: Result<(), AwsError>) -> Response {
        Response::StopTask {
            task_arn: TASK_ARN.to_owned(),
            result,
        }
    }

    fn aws_error(message: &str) -> AwsError {
        AwsError::new("StopTask", AwsErrorKind::AccessDenied, message)
    }

    fn texts(lines: &[Line<'_>]) -> Vec<String> {
        lines.iter().map(ToString::to_string).collect()
    }

    fn details(containers: Vec<ContainerDefinition>, desired: Option<&str>) -> TaskDetails {
        let ctx = test_context();
        task_details(&task(), &definition(containers), desired, &ctx.time_zone)
    }

    #[test]
    fn detail_lines_list_the_task_then_one_line_per_container() {
        let lines = detail_lines(&details(two_containers().containers, Some(DEFINITION_ARN)));
        assert_eq!(
            texts(&lines),
            [
                format!("Task ARN: {TASK_ARN}"),
                "Task Definition: web-api:5".to_owned(),
                "Status: RUNNING".to_owned(),
                "Version: ✓ Desired version".to_owned(),
                "Created: 2024-03-10 12:34:56 +00:00".to_owned(),
                "Started: 2024-03-10 12:35:00 +00:00".to_owned(),
                "Containers (2):".to_owned(),
                "app  CPU 256  Memory 512  registry.example.com/team/app:1.2.3".to_owned(),
                "sidecar  CPU N/A  Memory 128 (soft)  registry.example.com/team/sidecar:1.2.3"
                    .to_owned(),
            ]
        );
    }

    #[test]
    fn an_outdated_task_is_marked_with_the_failure_tone() {
        let lines = detail_lines(&details(Vec::new(), Some("arn:other:2")));
        let version = lines.get(3).expect("version line");
        assert_eq!(version.to_string(), "Version: ✗ Outdated version");
        assert_eq!(
            version.spans.get(1).expect("symbol").style,
            Tone::Failure.style()
        );
    }

    #[test]
    fn a_missing_service_definition_reads_as_outdated() {
        let lines = detail_lines(&details(Vec::new(), None));
        assert_eq!(
            lines.get(3).expect("version line").to_string(),
            "Version: ✗ Outdated version"
        );
    }

    #[test]
    fn absent_times_and_containers_are_left_out() {
        let mut bare = details(Vec::new(), Some(DEFINITION_ARN));
        bare.created = None;
        bare.started = None;
        assert_eq!(detail_lines(&bare).len(), 4);
    }

    #[test]
    fn memory_text_prefers_the_hard_limit_then_the_soft_one() {
        let cases = [
            ((Some(512), Some(128)), "512"),
            ((None, Some(128)), "128 (soft)"),
            ((None, Some(0)), "N/A"),
            ((None, None), "N/A"),
        ];
        for ((memory, soft), expected) in cases {
            let c = DetailContainer {
                name: "a".to_owned(),
                image: "i".to_owned(),
                cpu: None,
                memory,
                memory_reservation: soft,
            };
            assert_eq!(memory_text(&c), expected, "{memory:?} {soft:?}");
        }
    }

    #[test]
    fn entering_requests_the_task_and_the_service() {
        let mut screen = fresh();
        let effects = screen.on_enter(&test_context());
        assert_eq!(
            effects,
            vec![
                Effect::Aws {
                    origin: screen.id(),
                    request: Request::TaskWithDefinition {
                        cluster: "production".to_owned(),
                        task_arn: TASK_ARN.to_owned()
                    }
                },
                Effect::Aws {
                    origin: screen.id(),
                    request: Request::Service {
                        cluster: "production".to_owned(),
                        service: "web".to_owned()
                    }
                },
            ]
        );
        assert!(screen.is_busy());
        assert_eq!(screen.title(), "abc123de");
    }

    #[test]
    fn the_screen_is_ready_only_after_both_responses() {
        let mut screen = fresh();
        let ctx = test_context();
        screen.on_response(
            Response::TaskWithDefinition(Ok(Some((task(), two_containers())))),
            &ctx,
        );
        assert!(screen.is_busy());
        screen.on_response(Response::Service(Ok(Some(service(DEFINITION_ARN)))), &ctx);
        assert!(!screen.is_busy());
        assert!(matches!(screen.load, Load::Ready(_)));
    }

    #[test]
    fn the_service_may_answer_first() {
        let mut screen = fresh();
        let ctx = test_context();
        screen.on_response(Response::Service(Ok(Some(service(DEFINITION_ARN)))), &ctx);
        assert!(screen.is_busy());
        screen.on_response(
            Response::TaskWithDefinition(Ok(Some((task(), two_containers())))),
            &ctx,
        );
        assert!(matches!(screen.load, Load::Ready(_)));
    }

    #[test]
    fn a_missing_task_fails_with_the_python_message() {
        let mut screen = fresh();
        screen.on_response(Response::TaskWithDefinition(Ok(None)), &test_context());
        screen.on_response(Response::Service(Ok(None)), &test_context());
        assert_eq!(
            screen.load,
            Load::Failed(format!("Could not fetch task details for {TASK_ARN}"))
        );
    }

    fn task_error() -> Response {
        Response::TaskWithDefinition(Err(AwsError::new(
            "DescribeTasks",
            AwsErrorKind::AccessDenied,
            "AccessDenied: no",
        )))
    }

    fn service_ok() -> Response {
        Response::Service(Ok(Some(service(DEFINITION_ARN))))
    }

    fn task_ok() -> Response {
        Response::TaskWithDefinition(Ok(Some((task(), two_containers()))))
    }

    #[test]
    fn a_failed_task_request_waits_for_the_service() {
        let mut screen = fresh();
        let ctx = test_context();
        screen.on_response(task_error(), &ctx);
        assert!(screen.is_busy());
        assert_eq!(press(&mut screen, KeyCode::Char('r')).effects, Vec::new());
        screen.on_response(service_ok(), &ctx);
        assert!(!screen.is_busy());
        assert_eq!(screen.load, Load::Failed("AccessDenied: no".to_owned()));
    }

    #[test]
    fn a_failed_service_request_waits_for_the_task() {
        let mut screen = fresh();
        let ctx = test_context();
        screen.on_response(Response::Service(Err(aws_error("denied"))), &ctx);
        assert!(screen.is_busy());
        assert_eq!(press(&mut screen, KeyCode::Char('r')).effects, Vec::new());
        screen.on_response(task_ok(), &ctx);
        assert_eq!(screen.load, Load::Failed("denied".to_owned()));
    }

    #[test]
    fn the_task_error_wins_when_both_fail() {
        let mut screen = fresh();
        let ctx = test_context();
        screen.on_response(Response::Service(Err(aws_error("denied"))), &ctx);
        screen.on_response(task_error(), &ctx);
        assert_eq!(screen.load, Load::Failed("AccessDenied: no".to_owned()));
    }

    #[test]
    fn a_retry_after_a_failed_attempt_takes_the_next_two_answers() {
        let mut screen = failed();
        let ctx = test_context();
        assert_eq!(press(&mut screen, KeyCode::Char('r')).effects.len(), 2);
        screen.on_response(service_ok(), &ctx);
        assert!(screen.is_busy());
        screen.on_response(task_ok(), &ctx);
        assert!(matches!(screen.load, Load::Ready(_)));
    }

    #[test]
    fn a_missing_service_still_shows_the_task_as_outdated() {
        let mut screen = fresh();
        let ctx = test_context();
        screen.on_response(Response::Service(Ok(None)), &ctx);
        screen.on_response(
            Response::TaskWithDefinition(Ok(Some((task(), two_containers())))),
            &ctx,
        );
        let Load::Ready(loaded) = &screen.load else {
            panic!("not ready: {:?}", screen.load);
        };
        assert_eq!(
            loaded.lines.get(3).map(ToString::to_string).as_deref(),
            Some("Version: ✗ Outdated version")
        );
    }

    #[test]
    fn responses_for_other_requests_are_ignored() {
        let mut screen = fresh();
        let outcome = screen.on_response(Response::Clusters(Ok(Vec::new())), &test_context());
        assert!(matches!(outcome.nav, Nav::Stay));
        assert_eq!(screen.load, Load::Loading);
    }

    #[test]
    fn a_stop_response_without_a_stop_request_is_ignored() {
        let mut screen = loaded();
        let outcome = screen.on_response(stopped(Ok(())), &test_context());
        assert_eq!(outcome.status, None);
    }

    #[test]
    fn container_entries_come_five_per_container_with_python_labels() {
        let items = container_items(&two_containers().containers);
        assert_eq!(items.len(), 10);
        let labels: Vec<String> = items
            .iter()
            .take(5)
            .map(|item| item.label.to_string())
            .collect();
        assert_eq!(
            labels,
            [
                "Show logs (tail) for container 'app'",
                "Show environment variables for 'app'",
                "Show secrets for 'app'",
                "Show port mappings for 'app'",
                "Show volume mounts for 'app'",
            ]
        );
    }

    fn pushes(outcome: &Outcome) -> bool {
        matches!(outcome.nav, Nav::Push(_)) && outcome.effects.is_empty()
    }

    #[test]
    fn every_container_row_opens_its_screen() {
        let titles = [
            "app",
            "app environment",
            "app secrets",
            "app ports",
            "app volumes",
            "sidecar",
            "sidecar environment",
            "sidecar secrets",
            "sidecar ports",
            "sidecar volumes",
        ];
        for (rows, title) in titles.into_iter().enumerate() {
            let mut screen = loaded();
            for _ in 0..rows {
                press(&mut screen, KeyCode::Down);
            }
            let outcome = press(&mut screen, KeyCode::Enter);
            assert!(outcome.effects.is_empty(), "row {rows}");
            let Nav::Push(pushed) = outcome.nav else {
                panic!("row {rows} pushed nothing");
            };
            assert_eq!(pushed.title(), title, "row {rows}");
        }
    }

    #[test]
    fn h_and_c_push_a_screen() {
        let mut screen = loaded();
        assert!(pushes(&press(&mut screen, KeyCode::Char('h'))));
        assert!(pushes(&press(&mut screen, KeyCode::Char('c'))));
    }

    #[test]
    fn o_opens_the_task_in_the_console() {
        let mut screen = loaded();
        let outcome = press(&mut screen, KeyCode::Char('o'));
        assert_eq!(
            outcome.effects,
            vec![Effect::OpenUrl(console_url::build_task_url(
                "eu-west-1",
                "production",
                TASK_ARN
            ))]
        );
        assert!(matches!(outcome.nav, Nav::Stay));
    }

    fn eight_containers() -> TaskDefinition {
        definition(
            (1..=8)
                .map(|n| container(&format!("c{n}"), Some(256), Some(512), None))
                .collect(),
        )
    }

    fn open_details(screen: &mut TaskScreen, enter_on_row: bool) -> Box<dyn Screen> {
        let outcome = if enter_on_row {
            let rows = screen.menu.item_count();
            for _ in 0..rows {
                press(screen, KeyCode::Down);
            }
            press(screen, KeyCode::Enter)
        } else {
            press(screen, KeyCode::Char('d'))
        };
        let Nav::Push(pushed) = outcome.nav else {
            panic!("details pushed nothing");
        };
        pushed
    }

    #[test]
    fn d_and_enter_on_the_entry_open_the_details_screen() {
        for enter_on_row in [false, true] {
            let mut screen = loaded();
            let pushed = open_details(&mut screen, enter_on_row);
            assert_eq!(pushed.title(), "abc123de details", "{enter_on_row}");
        }
    }

    #[test]
    fn the_details_screen_reaches_the_last_container_image() {
        for (definition, last) in [
            (two_containers(), "sidecar:1.2.3"),
            (eight_containers(), "team/c8:1.2.3"),
        ] {
            let mut screen = loaded_with(definition, DEFINITION_ARN);
            let mut pushed = open_details(&mut screen, false);
            pushed.on_key(key(KeyCode::End), &test_context());
            let rendered = render(pushed.as_mut(), 40, 10);
            assert!(rendered.contains(last), "{last}: {rendered}");
        }
    }

    #[test]
    fn a_second_stop_is_ignored_while_the_first_is_pending() {
        let (mut screen, _) = stop_confirmed();
        assert!(screen.is_busy());
        assert_eq!(press(&mut screen, KeyCode::Char('s')).effects, Vec::new());
        assert!(!screen.wants_text_input());
        let rows = screen.menu.item_count();
        for _ in 0..rows.saturating_add(4) {
            press(&mut screen, KeyCode::Down);
        }
        let outcome = press(&mut screen, KeyCode::Enter);
        assert_eq!(outcome.effects, Vec::new());
        assert!(!screen.wants_text_input());
    }

    #[test]
    fn stop_works_again_after_a_failed_stop() {
        let (mut screen, _) = stop_confirmed();
        let failed = stopped(Err(aws_error("AccessDenied: no")));
        let outcome = screen.on_response(failed, &test_context());
        assert_eq!(outcome.effects, Vec::new());
        assert!(!screen.is_busy());
        press(&mut screen, KeyCode::Char('s'));
        assert!(screen.has_dialog());
    }

    #[test]
    fn a_successful_stop_reloads_the_task() {
        let (mut screen, _) = stop_confirmed();
        let outcome = screen.on_response(stopped(Ok(())), &test_context());
        assert_eq!(
            outcome.status.as_deref(),
            Some("Stop requested for task abc123de")
        );
        assert_eq!(outcome.effects.len(), 2);
        assert_eq!(screen.load, Load::Loading);
    }

    #[test]
    fn a_stop_answer_during_a_reload_reloads_once_that_load_settles() {
        let ctx = test_context();
        let (mut screen, _) = stop_confirmed();
        assert_eq!(press(&mut screen, KeyCode::Char('r')).effects.len(), 2);
        let pair = || Response::TaskWithDefinition(Ok(Some((task(), two_containers()))));
        let desired = || Response::Service(Ok(Some(service(DEFINITION_ARN))));
        assert_eq!(screen.on_response(pair(), &ctx).effects, Vec::new());
        let outcome = screen.on_response(stopped(Ok(())), &ctx);
        assert_eq!(outcome.effects, Vec::new());
        assert!(outcome.status.is_some());
        assert_eq!(screen.on_response(desired(), &ctx).effects.len(), 2);
        assert_eq!(screen.load, Load::Loading);
        screen.on_response(pair(), &ctx);
        assert_eq!(screen.on_response(desired(), &ctx).effects, Vec::new());
        assert!(matches!(screen.load, Load::Ready(_)));
    }

    #[test]
    fn a_focused_filter_takes_no_text_while_the_task_reloads() {
        let (mut screen, _) = stop_confirmed();
        press(&mut screen, KeyCode::Char('/'));
        assert!(screen.wants_text_input());
        screen.on_response(stopped(Ok(())), &test_context());
        assert!(!screen.wants_text_input());
    }

    #[test]
    fn the_hints_are_the_filter_keys_while_the_filter_has_focus() {
        let mut screen = loaded();
        press(&mut screen, KeyCode::Char('/'));
        assert_eq!(screen.hints(), FILTER_HINTS);
        press(&mut screen, KeyCode::Enter);
        assert_ne!(screen.hints(), FILTER_HINTS);
    }

    #[test]
    fn the_hints_are_empty_while_the_confirm_is_open() {
        let mut screen = loaded();
        press(&mut screen, KeyCode::Char('s'));
        assert!(screen.has_dialog());
        assert_eq!(screen.hints(), Vec::<Hint>::new());
    }

    #[test]
    fn the_confirm_is_a_dialog_and_the_filter_is_not() {
        let mut screen = loaded();
        assert!(!screen.has_dialog());
        press(&mut screen, KeyCode::Char('/'));
        assert!(screen.wants_text_input());
        assert!(!screen.has_dialog());
        press(&mut screen, KeyCode::Esc);
        press(&mut screen, KeyCode::Char('s'));
        assert!(screen.has_dialog());
        press(&mut screen, KeyCode::Char('n'));
        assert!(!screen.has_dialog());
    }

    #[test]
    fn other_actions_work_while_a_stop_is_pending() {
        let (mut screen, _) = stop_confirmed();
        assert!(pushes(&press(&mut screen, KeyCode::Char('h'))));
    }

    #[test]
    fn s_opens_the_confirm_without_sending_anything() {
        let mut screen = loaded();
        let outcome = press(&mut screen, KeyCode::Char('s'));
        assert_eq!(outcome.effects, Vec::new());
        assert!(screen.wants_text_input());
        assert!(!screen.is_busy());
    }

    fn stop_dialog() -> TaskScreen {
        let mut screen = loaded();
        press(&mut screen, KeyCode::Char('s'));
        render(&mut screen, 80, 24);
        screen
    }

    fn confirm_then(code: KeyCode) -> (TaskScreen, Outcome) {
        let mut screen = stop_dialog();
        let outcome = press(&mut screen, code);
        (screen, outcome)
    }

    fn stop_confirmed() -> (TaskScreen, Outcome) {
        let mut screen = stop_dialog();
        press(&mut screen, KeyCode::Left);
        let outcome = press(&mut screen, KeyCode::Enter);
        (screen, outcome)
    }

    #[test]
    fn text_arriving_as_key_presses_never_stops_the_task() {
        let mut screen = stop_dialog();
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
        assert!(!screen.is_busy());
    }

    #[test]
    fn choosing_yes_sends_stop_task_with_the_reason() {
        let (screen, outcome) = stop_confirmed();
        assert_eq!(
            outcome.effects,
            vec![Effect::Aws {
                origin: screen.id(),
                request: Request::StopTask {
                    cluster: "production".to_owned(),
                    task_arn: TASK_ARN.to_owned(),
                    reason: "Stopped via lazy-ecs".to_owned()
                }
            }]
        );
        assert!(screen.is_busy());
        assert!(!screen.wants_text_input());
    }

    #[test]
    fn declining_sends_nothing() {
        for code in [KeyCode::Char('n'), KeyCode::Esc, KeyCode::Enter] {
            let (screen, outcome) = confirm_then(code);
            assert_eq!(outcome.effects, Vec::new(), "{code:?}");
            assert!(!screen.wants_text_input(), "{code:?}");
            assert!(!screen.is_busy(), "{code:?}");
        }
    }

    #[test]
    fn yes_is_refused_while_the_dialog_does_not_fit() {
        let mut screen = loaded();
        press(&mut screen, KeyCode::Char('s'));
        render(&mut screen, 20, 5);
        press(&mut screen, KeyCode::Left);
        let outcome = press(&mut screen, KeyCode::Enter);
        assert_eq!(outcome.effects, Vec::new());
        assert!(screen.wants_text_input());
    }

    #[test]
    fn other_keys_are_swallowed_by_the_dialog() {
        let mut screen = loaded();
        press(&mut screen, KeyCode::Char('s'));
        let outcome = press(&mut screen, KeyCode::Char('o'));
        assert_eq!(outcome.effects, Vec::new());
        assert!(screen.wants_text_input());
    }

    #[test]
    fn the_stop_result_is_reported_in_the_status_line() {
        let (mut screen, _) = stop_confirmed();
        let ok = screen.on_response(stopped(Ok(())), &test_context());
        assert_eq!(
            ok.status.as_deref(),
            Some("Stop requested for task abc123de")
        );
        assert!(!screen.stopping);

        let (mut screen, _) = stop_confirmed();
        let err = screen.on_response(stopped(Err(aws_error("Access denied"))), &test_context());
        assert_eq!(
            err.status.as_deref(),
            Some("Failed to stop task abc123de: Access denied")
        );
        assert!(!screen.is_busy());
    }

    #[test]
    fn r_reloads_from_ready_and_from_failed() {
        for mut screen in [loaded(), failed()] {
            let outcome = press(&mut screen, KeyCode::Char('r'));
            assert_eq!(outcome.effects.len(), 2);
            assert!(screen.is_busy());
        }
    }

    #[test]
    fn keys_do_nothing_while_loading() {
        let mut screen = fresh();
        for code in [
            KeyCode::Char('r'),
            KeyCode::Char('o'),
            KeyCode::Char('s'),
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
        for code in [
            KeyCode::Char('o'),
            KeyCode::Char('s'),
            KeyCode::Char('h'),
            KeyCode::Enter,
        ] {
            let outcome = press(&mut screen, code);
            assert_eq!(outcome.effects, Vec::new(), "{code:?}");
            assert!(matches!(outcome.nav, Nav::Stay), "{code:?}");
        }
        assert!(!screen.wants_text_input());
    }

    #[test]
    fn r_is_typed_into_a_focused_filter() {
        let mut screen = loaded();
        press(&mut screen, KeyCode::Char('/'));
        assert!(screen.wants_text_input());
        let outcome = press(&mut screen, KeyCode::Char('r'));
        assert_eq!(outcome.effects, Vec::new());
    }

    #[test]
    fn a_task_definition_without_containers_still_offers_the_actions() {
        let mut screen = loaded_with(definition(Vec::new()), DEFINITION_ARN);
        assert!(pushes(&press(&mut screen, KeyCode::Char('h'))));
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
        let mut screen = loaded_with(definition(Vec::new()), "arn:other:2");
        insta::assert_snapshot!("empty_80x24", render(&mut screen, 80, 24));
        insta::assert_snapshot!("empty_20x5", render(&mut screen, 20, 5));
    }

    #[test]
    fn reload_stays_in_an_80_column_footer() {
        let hints = crate::ui::chrome::footer_hints(loaded().hints(), 80);
        assert!(hints.contains(&hint("r", "reload")), "{hints:?}");
    }

    #[test]
    fn ready_snapshots() {
        let mut screen = loaded();
        insta::assert_snapshot!("ready_80x24", render(&mut screen, 80, 24));
        insta::assert_snapshot!("ready_20x5", render(&mut screen, 20, 5));
    }

    #[test]
    fn narrow_snapshot_wraps_the_image() {
        let mut screen = loaded();
        insta::assert_snapshot!(render(&mut screen, 40, 24));
    }

    #[test]
    fn confirm_snapshot() {
        let mut screen = loaded();
        press(&mut screen, KeyCode::Char('s'));
        insta::assert_snapshot!(render(&mut screen, 80, 24));
    }
}
