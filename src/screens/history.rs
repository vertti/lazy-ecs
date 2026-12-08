use lazy_ecs_core::task::{
    self, FailureView, HistoryRow, HistorySummary, Task, failure_view, history_row,
    history_summary, recent_history,
};
use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent};
use ratatui::layout::{Constraint, Flex, Layout, Rect};
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use super::task::TaskScreen;
use super::text::TextScreen;
use crate::app::{Context, Effect, Hint, Outcome, Request, Response, Screen, ScreenId};
use crate::ui::chrome::hint;
use crate::ui::list_page::{ListPage, PageEvent};
use crate::ui::menu::{FILTER_HINTS, Heading, Item, Menu};
use crate::ui::tabs::expand_tabs;
use crate::ui::theme;

const STOPPED_LIMIT: usize = 50;
const RUNNING: &str = "RUNNING";
const STOPPED: &str = "STOPPED";

struct Overview {
    cap: Line<'static>,
    summary: Line<'static>,
}

pub(crate) struct HistoryScreen {
    id: ScreenId,
    cluster: String,
    service: String,
    page: ListPage<String>,
    recent: Vec<Task>,
    overview: Option<Overview>,
}

impl HistoryScreen {
    pub(crate) fn new(id: ScreenId, cluster: String, service: String) -> Self {
        Self {
            id,
            cluster,
            service,
            page: ListPage::new(Menu::new(
                Heading::Plain(&history_header()),
                "No task history found for this service",
                Vec::new(),
            )),
            recent: Vec::new(),
            overview: None,
        }
    }

    fn request(&mut self) -> Vec<Effect> {
        self.page.start_loading();
        self.overview = None;
        vec![Effect::Aws {
            origin: self.id,
            request: Request::TaskHistory {
                cluster: self.cluster.clone(),
                service: self.service.clone(),
                stopped_limit: STOPPED_LIMIT,
            },
        }]
    }

    fn loaded(&mut self, fetched: &[Task], ctx: &Context) {
        self.recent = recent_history(fetched).into_iter().cloned().collect();
        let refs: Vec<&Task> = self.recent.iter().collect();
        let items = self
            .recent
            .iter()
            .map(|task| history_item(task, &history_row(task, &ctx.time_zone)))
            .collect();
        self.overview = (!self.recent.is_empty()).then(|| Overview {
            cap: cap_line(),
            summary: summary_line(&history_summary(&refs)),
        });
        self.page.ready(items);
    }

    fn open_task(&self) -> Outcome {
        self.page.selected().map_or_else(Outcome::default, |arn| {
            Outcome::push(Box::new(TaskScreen::new(
                ScreenId::next(),
                self.cluster.clone(),
                self.service.clone(),
                arn.clone(),
            )))
        })
    }

    fn open(&self, arn: &str, ctx: &Context) -> Outcome {
        let Some(task) = self.recent.iter().find(|task| task.arn == arn) else {
            return Outcome::default();
        };
        let view = failure_view(task, &ctx.time_zone);
        Outcome::push(Box::new(TextScreen::fixed(
            ScreenId::next(),
            view.task_id.clone(),
            failure_lines(&view),
        )))
    }
}

fn history_header() -> String {
    format!(
        "  {}Status Details",
        columns("Status", "Task ID", "Revision", "Created")
    )
}

fn columns(status: &str, task_id: &str, revision: &str, created: &str) -> String {
    format!("{status:<14} {task_id:<12} {revision:<8} {created:<11} ")
}

const fn theme_tone(tone: task::Tone) -> theme::Tone {
    match tone {
        task::Tone::Success => theme::Tone::Healthy,
        task::Tone::Warning => theme::Tone::Warning,
        task::Tone::Failure => theme::Tone::Failure,
    }
}

fn history_item(task: &Task, row: &HistoryRow) -> Item<String> {
    let symbol = match row.last_status.as_str() {
        RUNNING => theme::Tone::Healthy,
        STOPPED => theme::Tone::Failure,
        _ => theme::Tone::Warning,
    };
    let revision = format!("v{}", row.revision);
    let created = row.created.as_deref().unwrap_or("Unknown");
    let details = row
        .analysis
        .text()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    Item {
        label: Line::from(vec![
            symbol.span(),
            Span::raw(format!(
                " {}",
                columns(&row.last_status, &row.task_id, &revision, created)
            )),
            Span::styled(details, theme_tone(row.analysis.tone()).style()),
        ]),
        value: task.arn.clone(),
    }
}

fn cap_line() -> Line<'static> {
    Line::styled(
        format!("Stopped task history fetch is capped at {STOPPED_LIMIT} tasks."),
        theme::DIM,
    )
}

fn summary_line(summary: &HistorySummary) -> Line<'static> {
    let transition = if summary.in_transition > 0 {
        format!(", {} in transition", summary.in_transition)
    } else {
        String::new()
    };
    Line::styled(
        format!(
            "Summary: {} running{transition}, {} stopped/failed",
            summary.running, summary.stopped
        ),
        theme::DIM,
    )
}

fn text_lines(text: &str, style: Style) -> Vec<Line<'static>> {
    text.lines()
        .map(|line| Line::styled(expand_tabs(line), style))
        .collect()
}

fn failure_lines(view: &FailureView) -> Vec<Line<'static>> {
    let mut lines = vec![
        Line::styled("Failure Analysis", theme::ERROR),
        Line::raw(format!("Task: {} (v{})", view.task_id, view.revision)),
    ];
    if let Some(created) = &view.created {
        lines.push(Line::raw(format!("Created: {created}")));
    }
    if let Some(stopped) = &view.stopped {
        lines.push(Line::raw(format!("Stopped: {stopped}")));
    }
    lines.push(Line::raw(""));
    lines.extend(text_lines(&view.analysis.text(), Style::new()));
    if let Some(code) = &view.stop_code {
        lines.extend(text_lines(&format!("Stop code: {code}"), Style::new()));
    }
    if let Some(reason) = &view.stopped_reason {
        lines.extend(text_lines(&format!("Stop reason: {reason}"), Style::new()));
    }
    if !view.failed_containers.is_empty() {
        lines.push(Line::raw(""));
        lines.push(Line::styled("Container Details:", theme::STATUS));
    }
    for container in &view.failed_containers {
        lines.push(Line::raw(format!(
            "  • {}: exit code {}",
            container.name, container.exit_code
        )));
        if let Some(reason) = &container.reason {
            lines.extend(text_lines(&format!("    Reason: {reason}"), theme::DIM));
        }
    }
    lines
}

impl Screen for HistoryScreen {
    fn id(&self) -> ScreenId {
        self.id
    }

    fn title(&self) -> String {
        "History".to_owned()
    }

    fn hints(&self) -> Vec<Hint> {
        if self.wants_text_input() {
            return FILTER_HINTS.to_vec();
        }
        vec![
            hint("enter", "failure details"),
            hint("t", "task"),
            hint("/", "filter"),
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
        if key.code == KeyCode::Char('t') && !self.page.wants_text_input() {
            return self.open_task();
        }
        match self.page.on_key(key) {
            Some(PageEvent::Chosen(arn)) => self.open(&arn, ctx),
            Some(PageEvent::Reload) => Outcome::effects(self.request()),
            None => Outcome::default(),
        }
    }

    fn on_response(&mut self, response: Response, ctx: &Context) -> Outcome {
        if let Response::TaskHistory(result) = response {
            self.overview = None;
            match result {
                Ok(tasks) => self.loaded(&tasks, ctx),
                Err(err) => self.page.failed(err.message),
            }
        }
        Outcome::default()
    }

    fn draw(&mut self, frame: &mut Frame<'_>, area: Rect, _ctx: &Context) {
        let Some(overview) = &self.overview else {
            self.page.draw(frame, area);
            return;
        };
        let rows = u16::try_from(self.recent.len().saturating_add(2)).unwrap_or(u16::MAX);
        let [top, list, bottom] = Layout::vertical([
            Constraint::Length(1),
            Constraint::Max(rows),
            Constraint::Length(1),
        ])
        .flex(Flex::Start)
        .areas(area);
        frame.render_widget(Paragraph::new(overview.cap.clone()), top);
        self.page.draw(frame, list);
        frame.render_widget(Paragraph::new(overview.summary.clone()), bottom);
    }
}

#[cfg(test)]
mod tests {
    use lazy_ecs_core::error::{AwsError, AwsErrorKind};
    use lazy_ecs_core::task::TaskContainer;
    use lazy_ecs_core::time::TimeZone;
    use ratatui::crossterm::event::KeyCode;

    use super::*;
    use crate::app::screen::Nav;
    use crate::ui::load::Load;
    use crate::ui::testing::{key, render, test_context};

    const OOM: &str = "OutOfMemoryError: Container killed due to memory usage";

    fn container(exit_code: Option<i32>, reason: Option<&str>) -> TaskContainer {
        TaskContainer {
            name: "web-api".to_owned(),
            image: None,
            exit_code,
            reason: reason.map(str::to_owned),
            health_status: None,
            last_status: None,
        }
    }

    fn task(name: &str, status: &str, created: Option<&str>) -> Task {
        Task {
            arn: format!("arn:aws:ecs:us-east-1:123456789012:task/cluster/{name}"),
            task_definition_arn: "arn:aws:ecs:us-east-1:123456789012:task-definition/web-api:5"
                .to_owned(),
            last_status: status.to_owned(),
            desired_status: status.to_owned(),
            stop_code: None,
            stopped_reason: None,
            created_at: created.map(|text| text.parse().expect("timestamp")),
            started_at: None,
            stopped_at: None,
            containers: Vec::new(),
        }
    }

    fn running() -> Task {
        let mut task = task("running-task", "RUNNING", Some("2024-01-15T12:00:00Z"));
        task.task_definition_arn = task.task_definition_arn.replace(":5", ":6");
        task.containers = vec![container(None, None)];
        task
    }

    fn failed() -> Task {
        let mut task = task("failed-task", "STOPPED", Some("2024-01-15T11:30:00Z"));
        task.stop_code = Some("TaskFailedToStart".to_owned());
        task.stopped_reason = Some("Essential container in task exited".to_owned());
        task.stopped_at = Some("2024-01-15T11:35:00Z".parse().expect("timestamp"));
        task.containers = vec![container(Some(137), Some(OOM))];
        task
    }

    fn scheduler() -> Task {
        let mut task = task("scheduler-task", "STOPPED", Some("2024-01-15T10:00:00Z"));
        task.stop_code = Some("ServiceSchedulerInitiated".to_owned());
        task
    }

    fn pending() -> Task {
        task("pending-task", "PENDING", Some("2024-01-15T11:45:00Z"))
    }

    fn undated() -> Task {
        let mut task = task("undated-task", "STOPPED", None);
        task.stop_code = Some("UserInitiated".to_owned());
        task
    }

    fn fresh() -> HistoryScreen {
        HistoryScreen::new(
            ScreenId::next(),
            "test-cluster".to_owned(),
            "web-service".to_owned(),
        )
    }

    fn loaded(tasks: Vec<Task>) -> HistoryScreen {
        let mut screen = fresh();
        screen.on_enter(&test_context());
        screen.on_response(Response::TaskHistory(Ok(tasks)), &test_context());
        screen
    }

    fn sample() -> Vec<Task> {
        vec![failed(), running(), scheduler(), undated()]
    }

    fn errored() -> HistoryScreen {
        let mut screen = fresh();
        let err = AwsError::new(
            "ListTasks",
            AwsErrorKind::NotFound,
            "ServiceNotFoundException: Service not found.",
        );
        screen.on_response(Response::TaskHistory(Err(err)), &test_context());
        screen
    }

    fn press(screen: &mut dyn Screen, code: KeyCode) -> Outcome {
        screen.on_key(key(code), &test_context())
    }

    fn pushed_title(outcome: Outcome) -> Option<String> {
        match outcome.nav {
            Nav::Push(screen) => Some(screen.title()),
            Nav::Stay => None,
        }
    }

    fn texts(lines: &[Line<'static>]) -> Vec<String> {
        lines.iter().map(ToString::to_string).collect()
    }

    fn view_of(task: &Task) -> FailureView {
        failure_view(task, &test_context().time_zone)
    }

    #[test]
    fn entering_requests_the_history_with_the_python_limit() {
        let mut screen = fresh();
        let effects = screen.on_enter(&test_context());
        assert_eq!(
            effects,
            vec![Effect::Aws {
                origin: screen.id(),
                request: Request::TaskHistory {
                    cluster: "test-cluster".to_owned(),
                    service: "web-service".to_owned(),
                    stopped_limit: 50,
                }
            }]
        );
        assert!(screen.is_busy());
        assert_eq!(screen.title(), "History");
    }

    #[test]
    fn tasks_are_listed_newest_first_and_enter_opens_the_selected_one() {
        let mut screen = loaded(sample());
        let first = press(&mut screen, KeyCode::Enter);
        assert_eq!(pushed_title(first), Some("running-task".to_owned()));
        press(&mut screen, KeyCode::Down);
        let second = press(&mut screen, KeyCode::Enter);
        assert_eq!(pushed_title(second), Some("failed-task".to_owned()));
        press(&mut screen, KeyCode::End);
        let last = press(&mut screen, KeyCode::Enter);
        assert_eq!(pushed_title(last), Some("undated-task".to_owned()));
    }

    #[test]
    fn every_fetched_task_is_shown() {
        let many: Vec<Task> = (0..12)
            .map(|n| {
                task(
                    &format!("task-{n:02}"),
                    "STOPPED",
                    Some(&format!("2024-01-15T10:{n:02}:00Z")),
                )
            })
            .collect();
        let mut screen = loaded(many);
        assert_eq!(screen.recent.len(), 12);
        press(&mut screen, KeyCode::End);
        assert_eq!(
            pushed_title(press(&mut screen, KeyCode::Enter)),
            Some("task-00".to_owned())
        );
    }

    #[test]
    fn enter_sends_no_request() {
        let mut screen = loaded(sample());
        assert_eq!(press(&mut screen, KeyCode::Enter).effects, Vec::new());
    }

    #[test]
    fn an_error_response_shows_the_aws_message() {
        assert_eq!(
            errored().page.load(),
            &Load::Failed("ServiceNotFoundException: Service not found.".to_owned())
        );
        assert!(errored().overview.is_none());
    }

    #[test]
    fn an_empty_history_is_ready_and_opens_nothing() {
        let mut screen = loaded(Vec::new());
        assert!(!screen.is_busy());
        assert!(screen.overview.is_none());
        let outcome = press(&mut screen, KeyCode::Enter);
        assert!(matches!(outcome.nav, Nav::Stay));
        assert_eq!(outcome.effects, Vec::new());
    }

    #[test]
    fn responses_for_other_requests_are_ignored() {
        let mut screen = fresh();
        let outcome = screen.on_response(Response::Tasks(Ok(sample())), &test_context());
        assert!(matches!(outcome.nav, Nav::Stay));
        assert_eq!(screen.page.load(), &Load::Loading);
    }

    #[test]
    fn r_reloads_from_ready_and_from_failed() {
        for mut screen in [loaded(sample()), errored()] {
            let outcome = press(&mut screen, KeyCode::Char('r'));
            assert!(matches!(
                &outcome.effects[..],
                [Effect::Aws {
                    request: Request::TaskHistory { .. },
                    ..
                }]
            ));
            assert!(screen.is_busy());
            assert!(screen.overview.is_none());
        }
    }

    #[test]
    fn keys_do_nothing_while_loading_or_failed() {
        for mut screen in [fresh(), errored()] {
            for code in [KeyCode::Enter, KeyCode::Char('/')] {
                let outcome = press(&mut screen, code);
                assert!(outcome.effects.is_empty(), "{code:?}");
                assert!(matches!(outcome.nav, Nav::Stay), "{code:?}");
            }
            assert!(!screen.wants_text_input());
        }
    }

    #[test]
    fn t_opens_the_task_of_the_selected_row() {
        let mut screen = loaded(sample());
        let first = press(&mut screen, KeyCode::Char('t'));
        assert_eq!(pushed_title(first), Some("running-".to_owned()));
        press(&mut screen, KeyCode::Down);
        let second = press(&mut screen, KeyCode::Char('t'));
        assert_eq!(pushed_title(second), Some("failed-t".to_owned()));
    }

    #[test]
    fn the_task_screen_opened_by_t_loads_that_task() {
        let mut screen = loaded(sample());
        let Nav::Push(mut task) = press(&mut screen, KeyCode::Char('t')).nav else {
            panic!("expected a pushed screen");
        };
        let effects = task.on_enter(&test_context());
        assert!(effects.iter().any(|effect| matches!(
            effect,
            Effect::Aws {
                request: Request::TaskWithDefinition { cluster, task_arn },
                ..
            } if cluster == "test-cluster" && task_arn.ends_with("/running-task")
        )));
    }

    #[test]
    fn t_is_typed_into_a_focused_filter() {
        let mut screen = loaded(sample());
        press(&mut screen, KeyCode::Char('/'));
        let outcome = press(&mut screen, KeyCode::Char('t'));
        assert!(matches!(outcome.nav, Nav::Stay));
        assert!(screen.wants_text_input());
    }

    #[test]
    fn t_does_nothing_while_loading_failed_or_empty() {
        for mut screen in [fresh(), errored(), loaded(Vec::new())] {
            let outcome = press(&mut screen, KeyCode::Char('t'));
            assert!(matches!(outcome.nav, Nav::Stay));
            assert_eq!(outcome.effects, Vec::new());
        }
    }

    #[test]
    fn the_hints_list_t_while_browsing() {
        let screen = loaded(sample());
        assert!(screen.hints().contains(&hint("t", "task")));
        let mut filtering = loaded(sample());
        press(&mut filtering, KeyCode::Char('/'));
        assert!(!filtering.hints().contains(&hint("t", "task")));
    }

    #[test]
    fn the_hints_are_the_filter_keys_while_the_filter_has_focus() {
        let mut screen = loaded(sample());
        press(&mut screen, KeyCode::Char('/'));
        assert_eq!(screen.hints(), FILTER_HINTS);
        press(&mut screen, KeyCode::Enter);
        assert_ne!(screen.hints(), FILTER_HINTS);
    }

    #[test]
    fn slash_focuses_the_filter_and_r_is_typed_into_it() {
        let mut screen = loaded(sample());
        press(&mut screen, KeyCode::Char('/'));
        assert!(screen.wants_text_input());
        let outcome = press(&mut screen, KeyCode::Char('r'));
        assert_eq!(outcome.effects, Vec::new());
        press(&mut screen, KeyCode::Esc);
        assert!(!screen.wants_text_input());
    }

    #[test]
    fn a_reload_keeps_the_selected_task() {
        let mut screen = loaded(sample());
        press(&mut screen, KeyCode::Down);
        press(&mut screen, KeyCode::Char('r'));
        screen.on_response(Response::TaskHistory(Ok(sample())), &test_context());
        assert_eq!(
            pushed_title(press(&mut screen, KeyCode::Enter)),
            Some("failed-task".to_owned())
        );
    }

    #[test]
    fn the_columns_are_padded_to_fixed_widths() {
        assert_eq!(
            columns("RUNNING", "running-task", "v6", "01/15 12:00"),
            "RUNNING        running-task v6       01/15 12:00 "
        );
        assert_eq!(
            columns("Status", "Task ID", "Revision", "Created"),
            "Status         Task ID      Revision Created     "
        );
    }

    #[test]
    fn the_longest_task_status_keeps_the_columns_aligned() {
        let long = columns("DEPROVISIONING", "id", "v1", "Unknown");
        assert_eq!(long.len(), columns("RUNNING", "id", "v1", "Unknown").len());
    }

    #[test]
    fn rows_show_status_id_revision_created_and_analysis() {
        let tz = test_context().time_zone;
        let cases = [
            (
                running(),
                "✓ RUNNING        running-task v6       01/15 12:00 Task is currently running",
            ),
            (
                failed(),
                "✗ STOPPED        failed-task  v5       01/15 11:30 Container 'web-api' killed due to out of memory (OOM)",
            ),
            (
                undated(),
                "✗ STOPPED        undated-task v5       Unknown     Task manually stopped by user",
            ),
            (
                pending(),
                "▲ PENDING        pending-task v5       01/15 11:45 Task is PENDING",
            ),
        ];
        for (task, expected) in cases {
            let item = history_item(&task, &history_row(&task, &tz));
            assert_eq!(item.label.to_string(), expected);
            assert_eq!(item.value, task.arn);
        }
    }

    #[test]
    fn the_symbol_follows_the_status_and_the_details_follow_the_analysis() {
        let tz = test_context().time_zone;
        let cases = [
            (running(), theme::Tone::Healthy, theme::Tone::Healthy),
            (failed(), theme::Tone::Failure, theme::Tone::Failure),
            (scheduler(), theme::Tone::Failure, theme::Tone::Warning),
            (pending(), theme::Tone::Warning, theme::Tone::Warning),
        ];
        for (task, symbol, details) in cases {
            let item = history_item(&task, &history_row(&task, &tz));
            assert_eq!(item.label.spans[0].style, symbol.style(), "{}", task.arn);
            assert_eq!(item.label.spans[2].style, details.style(), "{}", task.arn);
        }
    }

    #[test]
    fn newlines_in_a_stop_reason_stay_on_the_row() {
        let tz = test_context().time_zone;
        let mut task = task("odd-task", "STOPPED", None);
        task.stop_code = Some("EssentialContainerExited".to_owned());
        task.stopped_reason = Some("line one\n\tline two".to_owned());
        let item = history_item(&task, &history_row(&task, &tz));
        assert!(
            item.label
                .to_string()
                .ends_with("Task stopped (EssentialContainerExited) - line one line two")
        );
    }

    #[test]
    fn the_overview_lines_say_the_fetch_cap_and_the_counts() {
        assert_eq!(
            cap_line().to_string(),
            "Stopped task history fetch is capped at 50 tasks."
        );
        let summary = HistorySummary {
            running: 2,
            stopped: 7,
            in_transition: 0,
        };
        assert_eq!(
            summary_line(&summary).to_string(),
            "Summary: 2 running, 7 stopped/failed"
        );
        let with_transition = HistorySummary {
            in_transition: 1,
            ..summary
        };
        assert_eq!(
            summary_line(&with_transition).to_string(),
            "Summary: 2 running, 1 in transition, 7 stopped/failed"
        );
    }

    #[test]
    fn the_overview_counts_every_task() {
        let mut tasks = sample();
        tasks.push(pending());
        let overview = loaded(tasks).overview.expect("overview");
        assert_eq!(
            overview.summary.to_string(),
            "Summary: 1 running, 1 in transition, 3 stopped/failed"
        );
    }

    #[test]
    fn failure_lines_follow_display_failure_analysis() {
        assert_eq!(
            texts(&failure_lines(&view_of(&failed()))),
            [
                "Failure Analysis",
                "Task: failed-task (v5)",
                "Created: 2024-01-15 11:30:00 +00:00",
                "Stopped: 2024-01-15 11:35:00 +00:00",
                "",
                "Container 'web-api' killed due to out of memory (OOM)",
                "Stop code: TaskFailedToStart",
                "Stop reason: Essential container in task exited",
                "",
                "Container Details:",
                "  • web-api: exit code 137",
                "    Reason: OutOfMemoryError: Container killed due to memory usage",
            ]
        );
    }

    #[test]
    fn failure_lines_omit_missing_times_and_container_details() {
        assert_eq!(
            texts(&failure_lines(&view_of(&undated()))),
            [
                "Failure Analysis",
                "Task: undated-task (v5)",
                "",
                "Task manually stopped by user",
                "Stop code: UserInitiated",
            ]
        );
    }

    #[test]
    fn failure_lines_name_the_health_check_beside_the_container_exit() {
        let mut task = scheduler();
        task.stopped_reason =
            Some("Task failed ELB health checks in (target-group arn:aws:tg/web)".to_owned());
        task.containers = vec![container(Some(143), None)];
        let lines = texts(&failure_lines(&view_of(&task)));
        assert_eq!(
            lines[4..],
            [
                "Task failed ELB health checks in (target-group arn:aws:tg/web)",
                "Stop code: ServiceSchedulerInitiated",
                "Stop reason: Task failed ELB health checks in (target-group arn:aws:tg/web)",
                "",
                "Container Details:",
                "  • web-api: exit code 143",
            ]
        );
    }

    #[test]
    fn a_pending_task_detail_says_the_status_and_has_no_stop_lines() {
        let lines = texts(&failure_lines(&view_of(&pending())));
        assert_eq!(lines[lines.len() - 1], "Task is PENDING");
        assert!(lines.iter().all(|line| !line.starts_with("Stop ")));
    }

    #[test]
    fn a_long_multi_line_stop_reason_stays_readable() {
        let mut task = scheduler();
        task.stopped_reason = Some(format!("{}\n\tsecond line", "word ".repeat(30)));
        let lines = texts(&failure_lines(&view_of(&task)));
        assert!(lines.iter().any(|line| line == "        second line"));
        let detail = pushed_detail(task);
        assert!(detail.contains("Stop reason: word word"), "{detail}");
        assert!(detail.contains("        second line"), "{detail}");
    }

    #[test]
    fn a_failed_container_without_a_reason_has_no_reason_line() {
        let mut task = failed();
        task.containers = vec![container(Some(2), Some(""))];
        let lines = texts(&failure_lines(&view_of(&task)));
        assert_eq!(
            lines.last().map(String::as_str),
            Some("  • web-api: exit code 2")
        );
        assert_eq!(lines[5], "Container 'web-api' failed with exit code 2");
    }

    #[test]
    fn a_continuation_row_has_no_label_and_tabs_stop_at_eight_columns() {
        let mut task = failed();
        task.containers = vec![container(Some(2), Some("first\n\tsecond"))];
        let lines = texts(&failure_lines(&view_of(&task)));
        assert_eq!(
            lines[lines.len() - 2..],
            ["    Reason: first", "        second"]
        );
    }

    fn pushed_detail(task: Task) -> String {
        let mut screen = loaded(vec![task]);
        let Nav::Push(mut detail) = press(&mut screen, KeyCode::Enter).nav else {
            panic!("expected a pushed screen");
        };
        render(detail.as_mut(), 80, 24)
    }

    #[test]
    fn reasons_print_tabs_at_stops_counted_from_the_label_and_the_label_once() {
        let mut task = failed();
        task.containers = vec![container(Some(2), Some("column1\tcolumn2"))];
        assert!(
            pushed_detail(task.clone()).contains("\n    Reason: column1     column2"),
            "tab after the label"
        );
        task.containers = vec![container(Some(2), Some("first\n\tsecond"))];
        assert!(
            pushed_detail(task).contains("\n    Reason: first\n        second"),
            "continuation row"
        );
    }

    #[test]
    fn rows_summary_and_detail_use_the_context_zone() {
        let ctx = Context {
            time_zone: TimeZone::get("America/New_York").expect("zone"),
            ..test_context()
        };
        let mut tasks: Vec<Task> = (0..10)
            .map(|n| {
                task(
                    &format!("run-{n}"),
                    "RUNNING",
                    Some(&format!("2024-01-15T10:0{n}:00Z")),
                )
            })
            .collect();
        tasks.push(task(
            "pending-task",
            "PENDING",
            Some("2024-01-15T11:30:00Z"),
        ));
        let mut stopped = task("stopped-task", "STOPPED", Some("2024-01-15T12:00:00Z"));
        stopped.stopped_at = Some("2024-01-15T12:05:00Z".parse().expect("timestamp"));
        stopped.containers = vec![
            TaskContainer {
                name: "alpha".to_owned(),
                ..container(Some(2), Some("[bold]x[/bold]"))
            },
            TaskContainer {
                name: "beta".to_owned(),
                ..container(Some(3), Some("boom"))
            },
        ];
        tasks.push(stopped);
        let mut screen = fresh();
        screen.on_enter(&ctx);
        screen.on_response(Response::TaskHistory(Ok(tasks)), &ctx);

        let list = render(&mut screen, 100, 24);
        assert!(
            list.contains("Summary: 10 running, 1 in transition, 1 stopped/failed"),
            "{list}"
        );
        let pending = list
            .lines()
            .find(|line| line.contains("PENDING"))
            .expect("row");
        assert!(pending.contains("▲ PENDING"), "{pending}");
        assert!(pending.contains("01/15 06:30"), "{pending}");

        let Nav::Push(mut detail) = screen.on_key(key(KeyCode::Enter), &ctx).nav else {
            panic!("expected a pushed screen");
        };
        let detail = render(detail.as_mut(), 100, 24);
        for expected in [
            "Created: 2024-01-15 07:00:00 -05:00",
            "Stopped: 2024-01-15 07:05:00 -05:00",
            "  • alpha: exit code 2",
            "    Reason: [bold]x[/bold]",
            "  • beta: exit code 3",
            "    Reason: boom",
        ] {
            assert!(detail.contains(expected), "{expected}\n{detail}");
        }
    }

    #[test]
    fn enter_pushes_the_failure_detail_titled_with_the_task_id() {
        let mut screen = loaded(sample());
        press(&mut screen, KeyCode::Down);
        let Nav::Push(mut detail) = press(&mut screen, KeyCode::Enter).nav else {
            panic!("expected a pushed screen");
        };
        assert_eq!(detail.title(), "failed-task");
        insta::assert_snapshot!("detail_80x24", render(detail.as_mut(), 80, 24));
        insta::assert_snapshot!("detail_20x5", render(detail.as_mut(), 20, 5));
    }

    #[test]
    fn loading_snapshots() {
        let mut screen = fresh();
        insta::assert_snapshot!("loading_80x24", render(&mut screen, 80, 24));
        insta::assert_snapshot!("loading_20x5", render(&mut screen, 20, 5));
    }

    #[test]
    fn failed_snapshots() {
        let mut screen = errored();
        insta::assert_snapshot!("failed_80x24", render(&mut screen, 80, 24));
        insta::assert_snapshot!("failed_20x5", render(&mut screen, 20, 5));
    }

    #[test]
    fn empty_snapshots() {
        let mut screen = loaded(Vec::new());
        insta::assert_snapshot!("empty_80x24", render(&mut screen, 80, 24));
        insta::assert_snapshot!("empty_40x5", render(&mut screen, 40, 5));
        let tiny = render(&mut screen, 20, 5);
        assert!(tiny.contains("No task history"), "{tiny}");
        assert!(!tiny.contains('>'), "{tiny}");
    }

    fn column_of(shown: &str, word: &str) -> Option<usize> {
        let line = shown.lines().find(|line| line.contains(word))?;
        line.split(word).next().map(|before| before.chars().count())
    }

    #[test]
    fn the_column_header_lines_up_with_the_rows_and_stays_put_without_rows() {
        let with_rows = render(&mut loaded(sample()), 80, 24);
        let without_rows = render(&mut loaded(Vec::new()), 80, 24);
        let header = column_of(&with_rows, "Status  ");
        assert!(header.is_some(), "{with_rows}");
        assert_eq!(header, column_of(&with_rows, "RUNNING"), "{with_rows}");
        assert_eq!(
            header,
            column_of(&without_rows, "Status  "),
            "{without_rows}"
        );
    }

    #[test]
    fn ready_snapshots() {
        let mut screen = loaded(sample());
        insta::assert_snapshot!("ready_80x24", render(&mut screen, 80, 24));
        let mut stopped_first = loaded(vec![failed(), scheduler()]);
        insta::assert_snapshot!("ready_20x5", render(&mut stopped_first, 20, 5));
    }
}
