use std::collections::{HashSet, VecDeque};

use lazy_ecs_core::container::{LogTarget, log_target};
use lazy_ecs_core::logs::{LogEvent, LogEventKey, rank_log_groups};
use lazy_ecs_core::taskdef::ContainerDefinition;
use lazy_ecs_core::time::TimeZone;
use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent};
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Wrap};

use crate::app::screen::Nav;
use crate::app::{Context, Effect, Hint, Outcome, Request, Response, Screen, ScreenId};
use crate::ui::chrome::hint;
use crate::ui::input::Input;
use crate::ui::load::{Load, draw_pending};
use crate::ui::tabs::expand_tabs;
use crate::ui::text_view::TextView;
use crate::ui::theme;

const RECENT_LIMIT: usize = 50;
const VIEW_CAP: usize = 10_000;
const FILTER_EXAMPLES: [&str; 4] = [
    "  ERROR               - Include only ERROR messages",
    "  -healthcheck        - Exclude healthcheck messages",
    "  -session -determine - Exclude both session and determine",
    "  ERROR -healthcheck  - Include ERROR, exclude healthcheck",
];

pub(crate) struct LogsScreen {
    id: ScreenId,
    cluster: String,
    task_arn: String,
    container: ContainerDefinition,
    target: Option<LogTarget>,
    groups: Option<Load<Vec<String>>>,
    discovery: TextView,
    recent: Load<usize>,
    filter: Option<String>,
    input: Option<Input>,
    generation: u64,
    tailing: bool,
    ended_with: Option<String>,
    seen: HashSet<LogEventKey>,
    seen_order: VecDeque<LogEventKey>,
    buffered: Vec<LogEvent>,
    view: TextView,
}

impl LogsScreen {
    pub(crate) fn new(
        id: ScreenId,
        cluster: String,
        task_arn: String,
        container: ContainerDefinition,
    ) -> Self {
        Self {
            id,
            cluster,
            task_arn,
            container,
            target: None,
            groups: None,
            discovery: TextView::new(Vec::new()),
            recent: Load::Loading,
            filter: None,
            input: None,
            generation: 0,
            tailing: false,
            ended_with: None,
            seen: HashSet::new(),
            seen_order: VecDeque::new(),
            buffered: Vec::new(),
            view: TextView::tail(VIEW_CAP),
        }
    }

    const fn aws(&self, request: Request) -> Effect {
        Effect::Aws {
            origin: self.id,
            request,
        }
    }

    fn restart(&mut self, ctx: &Context) -> Vec<Effect> {
        self.generation = self.generation.saturating_add(1);
        self.view.clear();
        self.seen.clear();
        self.seen_order.clear();
        self.buffered.clear();
        self.ended_with = None;
        self.groups = None;
        self.recent = Load::Loading;
        self.target = log_target(&self.container, &self.task_arn, &ctx.region);
        let Some(target) = self.target.clone() else {
            self.tailing = false;
            self.groups = Some(Load::Loading);
            return vec![self.aws(Request::LogGroups {
                prefix: "/ecs".to_owned(),
            })];
        };
        self.tailing = true;
        vec![
            self.aws(Request::RecentLogs {
                target: target.clone(),
                filter: self.filter.clone(),
                limit: RECENT_LIMIT,
            }),
            Effect::StartTail {
                origin: self.id,
                generation: self.generation,
                target,
                filter: self.filter.clone(),
            },
        ]
    }

    fn change_filter(&mut self, filter: Option<String>, ctx: &Context) -> Outcome {
        self.filter = filter;
        let mut effects = vec![Effect::StopTail { origin: self.id }];
        effects.extend(self.restart(ctx));
        Outcome::effects(effects)
    }

    const fn can_filter(&self) -> bool {
        self.target.is_some() && !self.recent.is_loading()
    }

    const fn failed(&self) -> bool {
        matches!(self.recent, Load::Failed(_)) || matches!(self.groups, Some(Load::Failed(_)))
    }

    fn remember(&mut self, key: LogEventKey) -> bool {
        if !self.seen.insert(key.clone()) {
            return false;
        }
        self.seen_order.push_back(key);
        if self.seen_order.len() > VIEW_CAP
            && let Some(oldest) = self.seen_order.pop_front()
        {
            self.seen.remove(&oldest);
        }
        true
    }

    fn show_new(&mut self, event: &LogEvent, tz: &TimeZone) {
        let (key, lines) = entry(event, tz);
        if self.remember(key) {
            for line in lines {
                self.view.push(line);
            }
        }
    }

    fn on_recent(&mut self, events: &[LogEvent], tz: &TimeZone) {
        for event in events {
            let (key, lines) = entry(event, tz);
            self.remember(key);
            for line in lines {
                self.view.push(line);
            }
        }
        self.recent = Load::Ready(events.len());
        for event in std::mem::take(&mut self.buffered) {
            self.show_new(&event, tz);
        }
    }

    fn on_input_key(&mut self, key: KeyEvent, ctx: &Context) -> Outcome {
        let Some(input) = self.input.as_mut() else {
            return Outcome::default();
        };
        match key.code {
            KeyCode::Esc => {
                self.input = None;
                Outcome::default()
            }
            KeyCode::Enter => {
                let text = input.text().trim().to_owned();
                self.input = None;
                if text.is_empty() {
                    Outcome::default()
                } else {
                    self.change_filter(Some(text), ctx)
                }
            }
            _ => {
                input.on_key(key);
                Outcome::default()
            }
        }
    }

    fn header(&self) -> Vec<Line<'static>> {
        let Some(target) = &self.target else {
            return Vec::new();
        };
        let count = match self.recent {
            Load::Ready(count) => count,
            _ => 0,
        };
        let status = match (self.tailing, self.view.is_following()) {
            (true, true) => "Tailing logs (following)",
            (true, false) => "Tailing logs (paused)",
            (false, _) => "Tail ended",
        };
        let mut lines = vec![Line::styled(status, theme::KEY_HINT)];
        if let Some(error) = &self.ended_with {
            lines.push(Line::styled(error.clone(), theme::ERROR));
        }
        lines.extend([
            Line::styled(
                format!(
                    "Last {count} log entries for container '{}':",
                    self.container.name
                ),
                theme::HEADER,
            ),
            Line::styled(format!("Log group: {}", target.group), theme::DIM),
            Line::styled(format!("Log stream: {}", target.stream), theme::DIM),
        ]);
        if let Some(filter) = &self.filter {
            lines.push(Line::styled(
                format!("Active filter: {filter}"),
                theme::STATUS,
            ));
        }
        lines
    }

    fn missing_config_line(&self) -> Line<'static> {
        Line::styled(
            format!(
                "Could not find log configuration for container '{}'",
                self.container.name
            ),
            theme::ERROR,
        )
    }

    fn discovery_lines(&self, names: &[String]) -> Vec<Line<'static>> {
        let mut lines = vec![
            self.missing_config_line(),
            Line::styled("Available log groups:", theme::DIM),
        ];
        lines.extend(
            names
                .iter()
                .map(|name| Line::styled(format!("  • {name}"), theme::KEY_HINT)),
        );
        lines
    }

    fn draw_groups(&mut self, frame: &mut Frame<'_>, area: Rect) {
        let lines = match &self.groups {
            Some(Load::Loading) => vec![
                self.missing_config_line(),
                Line::styled("Loading...", theme::DIM),
            ],
            Some(Load::Failed(message)) => vec![
                self.missing_config_line(),
                Line::styled(message.clone(), theme::ERROR),
                Line::styled("Press r to retry", theme::DIM),
            ],
            _ => return self.discovery.draw(frame, area),
        };
        frame.render_widget(Paragraph::new(lines).wrap(Wrap { trim: false }), area);
    }

    fn draw_tail(&mut self, frame: &mut Frame<'_>, area: Rect) {
        let paragraph = Paragraph::new(self.header()).wrap(Wrap { trim: false });
        let wanted = u16::try_from(paragraph.line_count(area.width)).unwrap_or(u16::MAX);
        let room = area.height.saturating_sub(3).max(1);
        let [top, bottom] =
            Layout::vertical([Constraint::Length(wanted.min(room)), Constraint::Min(0)])
                .areas(area);
        self.view.draw(frame, bottom);
        frame.render_widget(
            Paragraph::new(self.header()).wrap(Wrap { trim: false }),
            top,
        );
    }
}

fn is_python_space(c: char) -> bool {
    c.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&c)
}

#[derive(Debug, Clone, Copy)]
enum State {
    Text,
    Escape,
    EscapeIntermediate,
    Csi,
    Str,
    StrEscape,
}

fn step(state: State, c: char) -> (State, Option<char>) {
    const ESC: char = '\u{1b}';
    if matches!(state, State::Text) {
        return if c == ESC {
            (State::Escape, None)
        } else {
            (State::Text, Some(c))
        };
    }
    if c == '\u{18}' || c == '\u{1a}' {
        return (State::Text, None);
    }
    match (state, c) {
        (State::Str, ESC) => (State::StrEscape, None),
        (State::Escape, '[') => (State::Csi, None),
        (State::Escape, ']' | 'P' | 'X' | '^' | '_') => (State::Str, None),
        (State::Str, '\u{7}')
        | (State::StrEscape, '\\')
        | (State::Csi, '\u{40}'..='\u{7e}')
        | (State::Escape | State::EscapeIntermediate, '\u{30}'..='\u{7e}') => (State::Text, None),
        (State::StrEscape, _) => step(State::Escape, c),
        (State::Str, _) => (State::Str, None),
        (_, ESC) => (State::Escape, None),
        (State::Escape | State::EscapeIntermediate, '\u{20}'..='\u{2f}') => {
            (State::EscapeIntermediate, None)
        }
        (State::Csi, '\u{20}'..='\u{3f}') => (State::Csi, None),
        _ => (State::Text, Some(c)),
    }
}

fn strip_escapes(text: &str) -> String {
    let mut state = State::Text;
    text.chars()
        .filter_map(|c| {
            let (next, kept) = step(state, c);
            state = next;
            kept
        })
        .collect()
}

fn entry(event: &LogEvent, tz: &TimeZone) -> (LogEventKey, Vec<Line<'static>>) {
    let trimmed = LogEvent {
        message: event.message.trim_end_matches(is_python_space).to_owned(),
        ..event.clone()
    };
    let key = trimmed.key();
    let cleaned = LogEvent {
        message: strip_escapes(&trimmed.message)
            .trim_end_matches(is_python_space)
            .to_owned(),
        ..trimmed
    };
    let lines = cleaned
        .format(tz)
        .split('\n')
        .map(|line| Line::from(expand_tabs(line.trim_end_matches('\r'))))
        .collect();
    (key, lines)
}

impl Screen for LogsScreen {
    fn id(&self) -> ScreenId {
        self.id
    }

    fn title(&self) -> String {
        self.container.name.clone()
    }

    fn hints(&self) -> Vec<Hint> {
        if self.input.is_some() {
            return vec![hint("enter", "apply"), hint("esc", "cancel")];
        }
        vec![
            hint("f", "filter"),
            hint("c", "clear filter"),
            hint("s", "stop"),
            hint("↑/↓", "scroll"),
        ]
    }

    fn is_busy(&self) -> bool {
        self.tailing || matches!(self.groups, Some(Load::Loading))
    }

    fn wants_text_input(&self) -> bool {
        self.input.is_some()
    }

    fn on_enter(&mut self, ctx: &Context) -> Vec<Effect> {
        self.restart(ctx)
    }

    fn on_key(&mut self, key: KeyEvent, ctx: &Context) -> Outcome {
        if self.input.is_some() {
            return self.on_input_key(key, ctx);
        }
        match key.code {
            KeyCode::Char('s') => Outcome {
                nav: Nav::Pop,
                ..Outcome::default()
            },
            KeyCode::Char('f') if self.can_filter() => {
                self.input = Some(Input::default());
                Outcome::default()
            }
            KeyCode::Char('c') if self.can_filter() => self.change_filter(None, ctx),
            KeyCode::Char('r') if self.failed() => Outcome::effects(self.restart(ctx)),
            _ => {
                if self.groups.is_some() {
                    self.discovery.on_key(key);
                } else {
                    self.view.on_key(key);
                }
                Outcome::default()
            }
        }
    }

    fn on_response(&mut self, response: Response, ctx: &Context) -> Outcome {
        match response {
            Response::LogGroups(result) if self.groups.is_some() => {
                self.groups = Some(match result {
                    Ok(names) => {
                        let ranked = rank_log_groups(
                            &names,
                            &self.cluster,
                            &self.container.name,
                            None,
                            None,
                        );
                        self.discovery = TextView::new(self.discovery_lines(&ranked));
                        Load::Ready(ranked)
                    }
                    Err(err) => Load::Failed(err.message),
                });
            }
            Response::RecentLogs(result) if self.target.is_some() && self.recent.is_loading() => {
                match result {
                    Ok(events) => self.on_recent(&events, &ctx.time_zone),
                    Err(err) => {
                        self.recent = Load::Failed(err.message);
                        self.tailing = false;
                        return Outcome::effects(vec![Effect::StopTail { origin: self.id }]);
                    }
                }
            }
            Response::LogTail { generation, events } if generation == self.generation => {
                match self.recent {
                    Load::Loading => self.buffered.extend(events),
                    Load::Ready(_) => events
                        .iter()
                        .for_each(|event| self.show_new(event, &ctx.time_zone)),
                    Load::Failed(_) => {}
                }
            }
            Response::LogTailEnded { generation, error } if generation == self.generation => {
                self.tailing = false;
                self.ended_with = error;
            }
            _ => {}
        }
        Outcome::default()
    }

    fn draw(&mut self, frame: &mut Frame<'_>, area: Rect, _ctx: &Context) {
        if let Some(input) = &self.input {
            let mut lines = vec![
                Line::styled(
                    "FILTER MODE - Enter CloudWatch filter pattern",
                    theme::HEADER,
                ),
                input.line("Filter pattern → "),
                Line::styled("Examples:", theme::DIM),
            ];
            lines.extend(
                FILTER_EXAMPLES
                    .iter()
                    .map(|example| Line::from(Span::styled(*example, theme::DIM))),
            );
            frame.render_widget(Paragraph::new(lines).wrap(Wrap { trim: false }), area);
        } else if self.groups.is_some() {
            self.draw_groups(frame, area);
        } else if matches!(self.recent, Load::Ready(_)) {
            self.draw_tail(frame, area);
        } else {
            draw_pending(frame, area, &self.recent);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use lazy_ecs_core::error::{AwsError, AwsErrorKind};

    use super::*;
    use crate::ui::testing::{key, render, test_context};

    const TASK_ARN: &str = "arn:aws:ecs:eu-west-1:123456789012:task/production/abc123";
    const AT: i64 = 1_710_074_096_789;

    fn container(options: &[(&str, &str)]) -> ContainerDefinition {
        ContainerDefinition {
            name: "web".to_owned(),
            image: "nginx:1".to_owned(),
            cpu: None,
            memory: None,
            memory_reservation: None,
            environment: BTreeMap::new(),
            secrets: BTreeMap::new(),
            port_mappings: Vec::new(),
            mount_points: Vec::new(),
            command: None,
            entry_point: None,
            log_driver: Some("awslogs".to_owned()),
            log_options: options
                .iter()
                .map(|&(k, v)| (k.to_owned(), v.to_owned()))
                .collect(),
        }
    }

    fn screen_with(container: ContainerDefinition) -> LogsScreen {
        LogsScreen::new(
            ScreenId::next(),
            "production".to_owned(),
            TASK_ARN.to_owned(),
            container,
        )
    }

    fn screen() -> LogsScreen {
        screen_with(container(&[("awslogs-group", "/ecs/web")]))
    }

    fn event(ts: i64, message: &str, id: Option<&str>) -> LogEvent {
        LogEvent {
            timestamp_ms: Some(ts),
            message: message.to_owned(),
            event_id: id.map(str::to_owned),
        }
    }

    fn error(message: &str) -> AwsError {
        AwsError::new("FilterLogEvents", AwsErrorKind::Service, message)
    }

    fn entered() -> LogsScreen {
        let mut screen = screen();
        screen.on_enter(&test_context());
        screen
    }

    fn ready() -> LogsScreen {
        let mut screen = entered();
        let recent = vec![
            event(AT, "Server starting\n", Some("e1")),
            event(
                AT + 1000,
                "\u{1b}[32mListening\u{1b}[0m on 8080",
                Some("e2"),
            ),
            event(AT + 2000, "GET /health\t200", Some("e3")),
        ];
        screen.on_response(Response::RecentLogs(Ok(recent)), &test_context());
        screen
    }

    fn rendered_lines(screen: &mut LogsScreen) -> String {
        render(screen, 80, 24)
    }

    fn type_text(screen: &mut LogsScreen, text: &str) {
        for c in text.chars() {
            screen.on_key(key(KeyCode::Char(c)), &test_context());
        }
    }

    fn target() -> LogTarget {
        log_target(&screen().container, TASK_ARN, "eu-west-1").expect("target")
    }

    #[test]
    fn on_enter_fetches_recent_logs_and_starts_the_tail() {
        let mut screen = screen();
        let effects = screen.on_enter(&test_context());
        assert_eq!(
            effects,
            vec![
                Effect::Aws {
                    origin: screen.id,
                    request: Request::RecentLogs {
                        target: target(),
                        filter: None,
                        limit: 50,
                    },
                },
                Effect::StartTail {
                    origin: screen.id,
                    generation: 1,
                    target: target(),
                    filter: None,
                },
            ]
        );
        assert!(screen.is_busy());
    }

    #[test]
    fn without_log_configuration_it_lists_log_groups_and_starts_no_tail() {
        let mut screen = screen_with(container(&[]));
        let effects = screen.on_enter(&test_context());
        assert_eq!(
            effects,
            vec![Effect::Aws {
                origin: screen.id,
                request: Request::LogGroups {
                    prefix: "/ecs".to_owned()
                },
            }]
        );
        assert!(screen.is_busy());
        let groups = ["/ecs/other", "/ecs/web", "/aws/lambda/x"].map(str::to_owned);
        screen.on_response(Response::LogGroups(Ok(groups.to_vec())), &test_context());
        assert_eq!(
            screen.groups,
            Some(Load::Ready(vec![
                "/ecs/web".to_owned(),
                "/ecs/other".to_owned()
            ]))
        );
        assert!(!screen.is_busy());
    }

    #[test]
    fn log_group_failure_is_shown_and_retried_with_r() {
        let mut screen = screen_with(container(&[]));
        screen.on_enter(&test_context());
        screen.on_response(Response::LogGroups(Err(error("denied"))), &test_context());
        assert_eq!(screen.groups, Some(Load::Failed("denied".to_owned())));
        let outcome = screen.on_key(key(KeyCode::Char('r')), &test_context());
        assert_eq!(outcome.effects.len(), 1);
        assert_eq!(screen.groups, Some(Load::Loading));
    }

    #[test]
    fn recent_logs_are_shown_and_counted() {
        let screen = ready();
        assert_eq!(screen.recent, Load::Ready(3));
        assert_eq!(screen.seen.len(), 3);
    }

    #[test]
    fn recent_logs_failure_stops_the_tail() {
        let mut screen = entered();
        let outcome =
            screen.on_response(Response::RecentLogs(Err(error("denied"))), &test_context());
        assert_eq!(screen.recent, Load::Failed("denied".to_owned()));
        assert_eq!(
            outcome.effects,
            vec![Effect::StopTail { origin: screen.id }]
        );
        assert!(!screen.is_busy());
    }

    #[test]
    fn retry_after_failure_starts_a_new_generation() {
        let mut screen = entered();
        screen.on_response(Response::RecentLogs(Err(error("denied"))), &test_context());
        let outcome = screen.on_key(key(KeyCode::Char('r')), &test_context());
        assert!(matches!(
            outcome.effects.get(1),
            Some(Effect::StartTail { generation: 2, .. })
        ));
        assert_eq!(screen.recent, Load::Loading);
    }

    #[test]
    fn tail_events_that_were_already_shown_are_skipped() {
        let mut screen = ready();
        let events = vec![
            event(AT, "Server starting", Some("e1")),
            event(AT + 3000, "new", Some("e4")),
            event(AT + 3000, "new", Some("e4")),
        ];
        screen.on_response(
            Response::LogTail {
                generation: 1,
                events,
            },
            &test_context(),
        );
        assert_eq!(screen.seen.len(), 4);
    }

    #[test]
    fn seen_keys_are_bounded_and_recent_duplicates_still_drop() {
        let mut screen = ready();
        let ctx = test_context();
        let events: Vec<LogEvent> = (0..VIEW_CAP + 5)
            .map(|n| event(AT, "m", Some(&format!("n{n}"))))
            .collect();
        screen.on_response(
            Response::LogTail {
                generation: 1,
                events,
            },
            &ctx,
        );
        assert_eq!(screen.seen.len(), VIEW_CAP);
        assert_eq!(screen.seen_order.len(), VIEW_CAP);
        let last = format!("n{}", VIEW_CAP + 4);
        let duplicate = vec![event(AT, "m", Some(&last))];
        screen.on_response(
            Response::LogTail {
                generation: 1,
                events: duplicate,
            },
            &ctx,
        );
        assert_eq!(screen.seen.len(), VIEW_CAP);
    }

    #[test]
    fn tail_events_without_ids_dedupe_on_time_and_message() {
        let mut screen = ready();
        let events = vec![event(AT + 5, "x", None), event(AT + 5, "x", None)];
        screen.on_response(
            Response::LogTail {
                generation: 1,
                events,
            },
            &test_context(),
        );
        assert_eq!(screen.seen.len(), 4);
    }

    #[test]
    fn tail_events_before_the_recent_logs_wait_for_them() {
        let mut screen = entered();
        let ctx = test_context();
        let tail = vec![event(AT, "a", Some("e1")), event(AT + 9, "b", Some("e9"))];
        screen.on_response(
            Response::LogTail {
                generation: 1,
                events: tail,
            },
            &ctx,
        );
        assert!(screen.seen.is_empty());
        screen.on_response(
            Response::RecentLogs(Ok(vec![event(AT, "a", Some("e1"))])),
            &ctx,
        );
        assert_eq!(screen.seen.len(), 2);
        assert_eq!(screen.buffered, Vec::new());
    }

    #[test]
    fn old_generations_are_ignored() {
        let mut screen = ready();
        let ctx = test_context();
        screen.on_key(key(KeyCode::Char('c')), &ctx);
        screen.on_response(Response::RecentLogs(Ok(Vec::new())), &ctx);
        assert_eq!(screen.generation, 2);
        let stale = vec![event(AT, "old", Some("old"))];
        screen.on_response(
            Response::LogTail {
                generation: 1,
                events: stale,
            },
            &ctx,
        );
        assert!(screen.seen.is_empty());
        screen.on_response(
            Response::LogTailEnded {
                generation: 1,
                error: Some("old".to_owned()),
            },
            &ctx,
        );
        assert!(screen.tailing);
        assert_eq!(screen.ended_with, None);
    }

    #[test]
    fn tail_ended_with_an_error_shows_it_and_stops_being_busy() {
        let mut screen = ready();
        screen.on_response(
            Response::LogTailEnded {
                generation: 1,
                error: Some("StartLiveTail: AccessDenied: no".to_owned()),
            },
            &test_context(),
        );
        assert!(!screen.is_busy());
        assert!(rendered_lines(&mut screen).contains("StartLiveTail: AccessDenied: no"));
    }

    #[test]
    fn tail_ended_without_an_error_stops_being_busy() {
        let mut screen = ready();
        screen.on_response(
            Response::LogTailEnded {
                generation: 1,
                error: None,
            },
            &test_context(),
        );
        assert!(!screen.is_busy());
        assert!(rendered_lines(&mut screen).contains("Tail ended"));
    }

    #[test]
    fn unrelated_responses_are_ignored() {
        let mut screen = ready();
        screen.on_response(
            Response::LogGroups(Ok(vec!["/ecs/web".to_owned()])),
            &test_context(),
        );
        screen.on_response(Response::RecentLogs(Ok(Vec::new())), &test_context());
        screen.on_response(Response::Clusters(Ok(Vec::new())), &test_context());
        assert_eq!(screen.groups, None);
        assert_eq!(screen.recent, Load::Ready(3));
    }

    #[test]
    fn f_opens_the_filter_input_and_enter_applies_it() {
        let mut screen = ready();
        let ctx = test_context();
        screen.on_key(key(KeyCode::Char('f')), &ctx);
        assert!(screen.wants_text_input());
        type_text(&mut screen, "ERROR -health");
        let outcome = screen.on_key(key(KeyCode::Enter), &ctx);
        let filter = Some("ERROR -health".to_owned());
        assert_eq!(
            outcome.effects,
            vec![
                Effect::StopTail { origin: screen.id },
                Effect::Aws {
                    origin: screen.id,
                    request: Request::RecentLogs {
                        target: target(),
                        filter: filter.clone(),
                        limit: 50,
                    },
                },
                Effect::StartTail {
                    origin: screen.id,
                    generation: 2,
                    target: target(),
                    filter,
                },
            ]
        );
        assert!(!screen.wants_text_input());
        assert!(screen.seen.is_empty());
        assert_eq!(screen.recent, Load::Loading);
    }

    #[test]
    fn enter_with_no_text_keeps_the_filter_and_sends_nothing() {
        let mut screen = ready();
        let ctx = test_context();
        screen.filter = Some("ERROR".to_owned());
        screen.on_key(key(KeyCode::Char('f')), &ctx);
        type_text(&mut screen, "   ");
        let outcome = screen.on_key(key(KeyCode::Enter), &ctx);
        assert_eq!(outcome.effects, Vec::<Effect>::new());
        assert_eq!(screen.filter.as_deref(), Some("ERROR"));
        assert!(!screen.wants_text_input());
        assert_eq!(screen.recent, Load::Ready(3));
    }

    #[test]
    fn escape_closes_the_input_without_a_request() {
        let mut screen = ready();
        let ctx = test_context();
        screen.on_key(key(KeyCode::Char('f')), &ctx);
        type_text(&mut screen, "x");
        let outcome = screen.on_key(key(KeyCode::Esc), &ctx);
        assert_eq!(outcome.effects, Vec::<Effect>::new());
        assert!(!screen.wants_text_input());
        assert_eq!(screen.filter, None);
    }

    #[test]
    fn typed_s_while_the_input_is_open_is_text_not_stop() {
        let mut screen = ready();
        screen.on_key(key(KeyCode::Char('f')), &test_context());
        let outcome = screen.on_key(key(KeyCode::Char('s')), &test_context());
        assert!(matches!(outcome.nav, Nav::Stay));
    }

    #[test]
    fn c_clears_the_filter_and_restarts() {
        let mut screen = ready();
        screen.filter = Some("ERROR".to_owned());
        let outcome = screen.on_key(key(KeyCode::Char('c')), &test_context());
        assert_eq!(screen.filter, None);
        assert_eq!(outcome.effects.len(), 3);
        assert!(matches!(
            outcome.effects.first(),
            Some(Effect::StopTail { .. })
        ));
    }

    #[test]
    fn f_and_c_are_ignored_while_loading_and_without_a_log_configuration() {
        let ctx = test_context();
        let mut loading = entered();
        let mut none = screen_with(container(&[]));
        none.on_enter(&ctx);
        for screen in [&mut loading, &mut none] {
            for c in ['f', 'c'] {
                let outcome = screen.on_key(key(KeyCode::Char(c)), &ctx);
                assert_eq!(outcome.effects, Vec::<Effect>::new(), "{c}");
                assert!(!screen.wants_text_input(), "{c}");
            }
        }
    }

    #[test]
    fn s_goes_back() {
        let outcome = ready().on_key(key(KeyCode::Char('s')), &test_context());
        assert!(matches!(outcome.nav, Nav::Pop));
        assert_eq!(outcome.effects, Vec::<Effect>::new());
    }

    #[test]
    fn scrolling_up_pauses_and_end_follows_again() {
        let mut screen = ready();
        let ctx = test_context();
        let many = (0..100)
            .map(|n| event(AT + n, &format!("line {n}"), Some(&format!("id{n}"))))
            .collect();
        screen.on_response(
            Response::LogTail {
                generation: 1,
                events: many,
            },
            &ctx,
        );
        assert!(rendered_lines(&mut screen).contains("(following)"));
        screen.on_key(key(KeyCode::PageUp), &ctx);
        assert!(rendered_lines(&mut screen).contains("(paused)"));
        screen.on_key(key(KeyCode::End), &ctx);
        assert!(rendered_lines(&mut screen).contains("(following)"));
    }

    #[test]
    fn up_on_a_following_view_shows_paused_in_the_same_render() {
        let mut screen = ready();
        let many = (0..100)
            .map(|n| event(AT + n, &format!("line {n}"), Some(&format!("id{n}"))))
            .collect();
        screen.on_response(
            Response::LogTail {
                generation: 1,
                events: many,
            },
            &test_context(),
        );
        rendered_lines(&mut screen);
        screen.on_key(key(KeyCode::Up), &test_context());
        assert!(rendered_lines(&mut screen).contains("(paused)"));
    }

    #[test]
    fn strips_colour_and_other_csi_sequences() {
        let cases = [
            ("\u{1b}[31mERROR\u{1b}[0m failed", "ERROR failed"),
            ("\u{1b}[1;38;5;196mx\u{1b}[K", "x"),
            ("a [bold] b", "a [bold] b"),
            ("\u{1b}[31", ""),
            ("\u{1b}(BERROR\u{1b}[0m", "ERROR"),
            ("\u{1b}7hello\u{1b}8", "hello"),
            ("\u{1b}=\u{1b}cx", "x"),
            ("\u{1b}Pq1;2\u{1b}\\after", "after"),
            ("\u{1b}_app\u{7}after", "after"),
            ("tail\u{1b}", "tail"),
            ("tail\u{1b}(", "tail"),
            ("a\u{1b}\u{1}b", "a\u{1}b"),
        ];
        for (input, expected) in cases {
            assert_eq!(strip_escapes(input), expected, "{input:?}");
        }
    }

    #[test]
    fn cancelled_and_restarted_sequences() {
        let cases = [
            ("before\u{1b}P$qm\u{18}VISIBLE", "beforeVISIBLE"),
            ("before\u{1b}P$qm\u{1a}VISIBLE", "beforeVISIBLE"),
            ("a\u{1b}[3\u{18}b", "ab"),
            ("a\u{1b}]0;title\u{1b}[31mred\u{1b}[0m", "ared"),
            ("a\u{1b}[12\nb", "a\nb"),
            ("a\u{1b}\u{1b}[1mb", "ab"),
            ("a\u{1b}(\u{18}b", "ab"),
            ("a\u{1b}]x\u{1b}", "a"),
        ];
        for (input, expected) in cases {
            assert_eq!(strip_escapes(input), expected, "{input:?}");
        }
    }

    #[test]
    fn a_cancelled_string_keeps_the_text_after_it_through_entry() {
        let cancelled = event(AT, "before\u{1b}P$qm\u{18}VISIBLE", None);
        assert_eq!(texts(&cancelled), ["[12:34:56] beforeVISIBLE"]);
    }

    #[test]
    fn strips_osc_sequences_ended_by_bel_or_st() {
        let cases = [
            ("\u{1b}]0;title\u{7}text", "text"),
            ("\u{1b}]8;;http://x\u{1b}\\link\u{1b}]8;;\u{1b}\\", "link"),
        ];
        for (input, expected) in cases {
            assert_eq!(strip_escapes(input), expected, "{input:?}");
        }
    }

    fn texts(event: &LogEvent) -> Vec<String> {
        entry(event, &TimeZone::UTC)
            .1
            .iter()
            .map(|line| line.spans.iter().map(|s| s.content.as_ref()).collect())
            .collect()
    }

    #[test]
    fn an_entry_is_cleaned_and_split_on_line_breaks() {
        let coloured = event(AT, "\u{1b}[31mERROR\u{1b}[0m boom\r\n  at x\n", None);
        assert_eq!(texts(&coloured), ["[12:34:56] ERROR boom", "  at x"]);
        let tabbed = event(AT, "a\tb", None);
        assert_eq!(texts(&tabbed), ["[12:34:56] a    b"]);
    }

    #[test]
    fn tab_stops_after_the_timestamp_prefix_count_display_columns() {
        assert_eq!(texts(&event(AT, "界\tX", None)), ["[12:34:56] 界   X"]);
        assert_eq!(
            texts(&event(AT, "e\u{301}\tX", None)),
            ["[12:34:56] e\u{301}    X"]
        );
    }

    #[test]
    fn the_status_and_the_error_stay_in_a_short_frame() {
        let mut screen = ready();
        screen.target = screen.target.take().map(|t| LogTarget {
            group: format!("/ecs/{}", "long-group-".repeat(8)),
            stream: format!("ecs/{}", "long-stream-".repeat(8)),
            ..t
        });
        screen.on_response(
            Response::LogTailEnded {
                generation: 1,
                error: Some("StartLiveTail: AccessDenied: no".to_owned()),
            },
            &test_context(),
        );
        let frame = render(&mut screen, 80, 8);
        assert!(frame.contains("Tail ended"), "{frame}");
        assert!(frame.contains("AccessDenied"), "{frame}");
        insta::assert_snapshot!("ended_long_names_80x8", frame);
    }

    #[test]
    fn the_status_and_the_error_are_in_an_80x8_frame() {
        let mut screen = ready();
        screen.on_response(
            Response::LogTailEnded {
                generation: 1,
                error: Some("StartLiveTail: AccessDenied: no".to_owned()),
            },
            &test_context(),
        );
        let frame = render(&mut screen, 80, 8);
        assert!(frame.contains("Tail ended"), "{frame}");
        assert!(frame.contains("AccessDenied"), "{frame}");
        insta::assert_snapshot!("ended_80x8", frame);
    }

    #[test]
    fn discovered_log_groups_scroll_at_20x5() {
        let mut screen = screen_with(container(&[]));
        let ctx = test_context();
        screen.on_enter(&ctx);
        let groups = ["/ecs/web-a", "/ecs/web-b", "/ecs/web-c"].map(str::to_owned);
        screen.on_response(Response::LogGroups(Ok(groups.to_vec())), &ctx);
        assert!(!render(&mut screen, 20, 5).contains("web-c"));
        screen.on_key(key(KeyCode::End), &ctx);
        let frame = render(&mut screen, 20, 5);
        assert!(frame.contains("web-c"), "{frame}");
    }

    #[test]
    fn a_message_that_is_only_an_escape_sequence_is_an_empty_entry() {
        let escape = event(AT, "\u{1b}[0m", None);
        assert_eq!(texts(&escape), ["[12:34:56] "]);
        let bare = LogEvent {
            timestamp_ms: None,
            message: "\u{1b}[0m".to_owned(),
            event_id: None,
        };
        assert_eq!(texts(&bare), [""]);
    }

    #[test]
    fn the_dedupe_key_uses_the_message_as_python_strips_it() {
        let (key, _) = entry(&event(AT, "x \n", None), &TimeZone::UTC);
        assert_eq!(key, LogEventKey::Content(Some(AT), "x".to_owned()));
    }

    #[test]
    fn loading_snapshots() {
        let mut screen = entered();
        insta::assert_snapshot!("loading_80x24", render(&mut screen, 80, 24));
        insta::assert_snapshot!("loading_20x5", render(&mut screen, 20, 5));
    }

    #[test]
    fn failed_snapshots() {
        let mut screen = entered();
        let denied = error("FilterLogEvents: AccessDenied: not allowed");
        screen.on_response(Response::RecentLogs(Err(denied)), &test_context());
        insta::assert_snapshot!("failed_80x24", render(&mut screen, 80, 24));
        insta::assert_snapshot!("failed_20x5", render(&mut screen, 20, 5));
    }

    #[test]
    fn empty_snapshots() {
        let mut screen = entered();
        screen.on_response(Response::RecentLogs(Ok(Vec::new())), &test_context());
        insta::assert_snapshot!("empty_80x24", render(&mut screen, 80, 24));
        insta::assert_snapshot!("empty_20x5", render(&mut screen, 20, 5));
    }

    #[test]
    fn ready_snapshots() {
        let mut screen = ready();
        screen.filter = Some("-healthcheck".to_owned());
        insta::assert_snapshot!("ready_80x24", render(&mut screen, 80, 24));
        insta::assert_snapshot!("ready_20x5", render(&mut screen, 20, 5));
    }

    #[test]
    fn no_configuration_snapshots() {
        let mut screen = screen_with(container(&[]));
        screen.on_enter(&test_context());
        insta::assert_snapshot!("no_config_loading_80x24", render(&mut screen, 80, 24));
        let groups = ["/ecs/other", "/ecs/web", "/aws/lambda/x"].map(str::to_owned);
        screen.on_response(Response::LogGroups(Ok(groups.to_vec())), &test_context());
        insta::assert_snapshot!("no_config_80x24", render(&mut screen, 80, 24));
        insta::assert_snapshot!("no_config_20x5", render(&mut screen, 20, 5));
    }

    #[test]
    fn filter_input_snapshots() {
        let mut screen = ready();
        screen.on_key(key(KeyCode::Char('f')), &test_context());
        type_text(&mut screen, "ERROR");
        insta::assert_snapshot!("input_80x24", render(&mut screen, 80, 24));
        insta::assert_snapshot!("input_20x5", render(&mut screen, 20, 5));
    }

    #[test]
    fn long_messages_wrap_in_the_view() {
        let mut screen = ready();
        let long = "word ".repeat(30);
        screen.on_response(
            Response::LogTail {
                generation: 1,
                events: vec![event(AT + 9000, &long, Some("long"))],
            },
            &test_context(),
        );
        insta::assert_snapshot!("wrapped_80x24", render(&mut screen, 80, 24));
    }
}
