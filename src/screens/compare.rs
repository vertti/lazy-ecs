use std::fmt::Display;

use lazy_ecs_core::arn::extract_task_def_revision;
use lazy_ecs_core::taskdef::{
    KeyChange, MountPoint, PortMapping, TaskDefChange, TaskDefinition, compare_task_definitions,
};
use ratatui::Frame;
use ratatui::crossterm::event::KeyEvent;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::Line;

use super::text::TextScreen;
use crate::app::{Context, Effect, Hint, Outcome, Request, Response, Screen, ScreenId};
use crate::ui::chrome::hint;
use crate::ui::list_page::{ListPage, PageEvent};
use crate::ui::menu::{FILTER_HINTS, Heading, Item, Menu};
use crate::ui::theme::{self, Tone};

const REVISION_LIMIT: usize = 10;
const NOT_ENOUGH: &str = "Not enough revisions to compare. Need at least 2 revisions.";

pub(crate) struct CompareScreen {
    id: ScreenId,
    current: TaskDefinition,
    page: ListPage<String>,
}

impl CompareScreen {
    pub(crate) fn new(id: ScreenId, current: TaskDefinition) -> Self {
        Self {
            id,
            current,
            page: ListPage::new(Menu::new(
                Heading::Counted("Revisions"),
                NOT_ENOUGH,
                Vec::new(),
            )),
        }
    }

    fn request(&mut self) -> Vec<Effect> {
        self.page.start_loading();
        vec![Effect::Aws {
            origin: self.id,
            request: Request::TaskDefinitionRevisions {
                family: self.current.family.clone(),
                limit: REVISION_LIMIT,
            },
        }]
    }

    fn diff_screen(&self, arn: String) -> TextScreen {
        let current = self.current.clone();
        let title = format!(
            "v{} → v{}",
            current.revision,
            extract_task_def_revision(&arn)
        );
        TextScreen::loaded_by(
            ScreenId::next(),
            title,
            Request::TaskDefinition { arn },
            move |response, _ctx| match response {
                Response::TaskDefinition(Ok(chosen)) => {
                    let changes = compare_task_definitions(&current, &chosen);
                    Some(Ok(diff_lines(&current, &chosen, &changes)))
                }
                Response::TaskDefinition(Err(err)) => Some(Err(err.message)),
                _ => None,
            },
        )
    }

    fn show_revisions(&mut self, arns: &[String]) {
        let items = if arns.len() < 2 {
            Vec::new()
        } else {
            arns.iter()
                .map(|arn| revision_item(arn, self.current.revision))
                .collect()
        };
        self.page.ready(items);
    }
}

fn revision_item(arn: &str, current: i32) -> Item<String> {
    let revision = extract_task_def_revision(arn);
    let marker = if revision.parse() == Ok(current) {
        " (current)"
    } else {
        ""
    };
    Item {
        label: Line::from(format!("Revision {revision}{marker}")),
        value: arn.to_owned(),
    }
}

impl Screen for CompareScreen {
    fn id(&self) -> ScreenId {
        self.id
    }

    fn title(&self) -> String {
        format!("Compare {}:{}", self.current.family, self.current.revision)
    }

    fn hints(&self) -> Vec<Hint> {
        if self.wants_text_input() {
            return FILTER_HINTS.to_vec();
        }
        vec![
            hint("enter", "compare"),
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

    fn on_key(&mut self, key: KeyEvent, _ctx: &Context) -> Outcome {
        match self.page.on_key(key) {
            Some(PageEvent::Chosen(arn)) => Outcome::push(Box::new(self.diff_screen(arn))),
            Some(PageEvent::Reload) => Outcome::effects(self.request()),
            None => Outcome::default(),
        }
    }

    fn on_response(&mut self, response: Response, _ctx: &Context) -> Outcome {
        match response {
            Response::TaskDefinitionRevisions(Ok(arns)) => self.show_revisions(&arns),
            Response::TaskDefinitionRevisions(Err(err)) => self.page.failed(err.message),
            _ => {}
        }
        Outcome::default()
    }

    fn draw(&mut self, frame: &mut Frame<'_>, area: Rect, _ctx: &Context) {
        self.page.draw(frame, area);
    }
}

fn diff_lines(
    source: &TaskDefinition,
    target: &TaskDefinition,
    changes: &[TaskDefChange],
) -> Vec<Line<'static>> {
    let heading = format!(
        "Comparing: {}:v{} → v{}",
        source.family, source.revision, target.revision
    );
    let mut lines = vec![Line::styled(escape_control(&heading), theme::HEADER)];
    if changes.is_empty() {
        lines.push(Line::styled(
            "No changes detected between these versions",
            Tone::Healthy.style(),
        ));
        return lines;
    }
    lines.push(Line::styled(
        format!("Found {} changes:", changes.len()),
        theme::STATUS,
    ));
    lines.push(Line::default());
    lines.extend(changes.iter().flat_map(change_lines));
    lines
}

fn control_picture(c: char) -> String {
    let picture = match u32::from(c) {
        code @ 0..=0x1f => 0x2400_u32.checked_add(code).and_then(char::from_u32),
        0x7f => Some('\u{2421}'),
        _ => None,
    };
    picture.map_or_else(|| c.escape_default().to_string(), |p| p.to_string())
}

fn escape_control(text: &str) -> String {
    text.chars()
        .map(|c| {
            if c.is_control() {
                control_picture(c)
            } else {
                c.to_string()
            }
        })
        .collect()
}

fn title(text: impl Display) -> Line<'static> {
    Line::styled(
        format!("{}:", escape_control(&text.to_string())),
        theme::STATUS.add_modifier(Modifier::BOLD),
    )
}

fn signed(sign: char, text: impl Display, style: Style) -> Vec<Line<'static>> {
    text.to_string()
        .split('\n')
        .enumerate()
        .map(|(index, part)| {
            let part = escape_control(part);
            let line = if index == 0 {
                format!("   {sign} {part}")
            } else {
                part
            };
            Line::styled(line, style)
        })
        .collect()
}

fn plus(text: impl Display) -> Vec<Line<'static>> {
    signed('+', text, Tone::Healthy.style())
}

fn minus(text: impl Display) -> Vec<Line<'static>> {
    signed('-', text, Tone::Failure.style())
}

fn sides(old: Option<String>, new: Option<String>) -> Vec<Line<'static>> {
    [old.map(minus), new.map(plus)]
        .into_iter()
        .flatten()
        .flatten()
        .collect()
}

fn shown<T: Display>(value: Option<&T>) -> String {
    value.map_or_else(|| "N/A".to_owned(), ToString::to_string)
}

fn replaced(label: String, old: String, new: String) -> Vec<Line<'static>> {
    [vec![title(label)], minus(old), plus(new)].concat()
}

fn amount<T: Display>(label: String, old: Option<&T>, new: Option<&T>) -> Vec<Line<'static>> {
    replaced(label, shown(old), shown(new))
}

fn container_amount(
    what: &str,
    container: &str,
    old: Option<i32>,
    new: Option<i32>,
) -> Vec<Line<'static>> {
    amount(
        format!("Container {what} changed ({container})"),
        old.as_ref(),
        new.as_ref(),
    )
}

fn change_lines(change: &TaskDefChange) -> Vec<Line<'static>> {
    match change {
        TaskDefChange::TaskCpuChanged { old, new } => {
            amount("Task CPU changed".to_owned(), old.as_ref(), new.as_ref())
        }
        TaskDefChange::TaskMemoryChanged { old, new } => {
            amount("Task Memory changed".to_owned(), old.as_ref(), new.as_ref())
        }
        TaskDefChange::ImageChanged {
            container,
            old,
            new,
        } => replaced(
            format!("Image changed for '{container}'"),
            old.clone(),
            new.clone(),
        ),
        TaskDefChange::ContainerCpuChanged {
            container,
            old,
            new,
        } => container_amount("CPU", container, *old, *new),
        TaskDefChange::ContainerMemoryChanged {
            container,
            old,
            new,
        } => container_amount("Memory", container, *old, *new),
        TaskDefChange::Env { container, change } => env_lines(container, change),
        TaskDefChange::Secret { container, change } => secret_lines(container, change),
        TaskDefChange::PortsChanged {
            container,
            old,
            new,
        } => ports_lines(container, old, new),
        TaskDefChange::CommandChanged {
            container,
            old,
            new,
        } => words_lines("Command", container, old.as_deref(), new.as_deref()),
        TaskDefChange::EntrypointChanged {
            container,
            old,
            new,
        } => words_lines("Entrypoint", container, old.as_deref(), new.as_deref()),
        TaskDefChange::VolumesChanged {
            container,
            old,
            new,
        } => volumes_lines(container, old, new),
        TaskDefChange::ContainerRemoved { container, image } => {
            container_lines("removed", container, minus(image))
        }
        TaskDefChange::ContainerAdded { container, image } => {
            container_lines("added", container, plus(image))
        }
    }
}

fn container_lines(what: &str, container: &str, image: Vec<Line<'static>>) -> Vec<Line<'static>> {
    [
        vec![title(format!("Container {what} ({container})"))],
        image,
    ]
    .concat()
}

fn env_lines(container: &str, change: &KeyChange) -> Vec<Line<'static>> {
    match change {
        KeyChange::Added { key, value } => [
            vec![title(format!("Environment variable added ({container})"))],
            plus(format!("{key}={value}")),
        ]
        .concat(),
        KeyChange::Removed { key, value } => [
            vec![title(format!("Environment variable removed ({container})"))],
            minus(format!("{key}={value}")),
        ]
        .concat(),
        KeyChange::Changed { key, old, new } => [
            vec![
                title(format!("Environment variable changed ({container})")),
                Line::from(format!("   {}:", escape_control(key))),
            ],
            minus(old),
            plus(new),
        ]
        .concat(),
    }
}

fn secret_lines(container: &str, change: &KeyChange) -> Vec<Line<'static>> {
    match change {
        KeyChange::Changed { key, .. } => vec![
            title(format!("Secret reference changed ({container})")),
            Line::styled(
                format!("   {}: ARN updated", escape_control(key)),
                theme::STATUS,
            ),
        ],
        KeyChange::Added { key, .. } => [
            vec![title(format!("Secret added ({container})"))],
            plus(key),
        ]
        .concat(),
        KeyChange::Removed { key, .. } => [
            vec![title(format!("Secret removed ({container})"))],
            minus(key),
        ]
        .concat(),
    }
}

fn full_port(port: &PortMapping) -> String {
    let fields = [
        ("containerPort", port.container_port.map(|v| v.to_string())),
        ("hostPort", port.host_port.map(|v| v.to_string())),
        ("protocol", port.protocol.clone()),
        ("name", port.name.clone()),
        ("appProtocol", port.app_protocol.clone()),
        ("containerPortRange", port.container_port_range.clone()),
    ];
    fields
        .into_iter()
        .filter_map(|(name, value)| value.map(|value| format!("{name}={value}")))
        .collect::<Vec<_>>()
        .join(" ")
}

fn join_ports(ports: &[PortMapping]) -> Option<String> {
    (!ports.is_empty()).then(|| ports.iter().map(full_port).collect::<Vec<_>>().join(", "))
}

fn ports_lines(container: &str, old: &[PortMapping], new: &[PortMapping]) -> Vec<Line<'static>> {
    let mut lines = vec![title(format!("Port mappings changed ({container})"))];
    lines.extend(sides(join_ports(old), join_ports(new)));
    lines
}

fn words_lines(
    what: &str,
    container: &str,
    old: Option<&[String]>,
    new: Option<&[String]>,
) -> Vec<Line<'static>> {
    let words = |value: Option<&[String]>| {
        value
            .filter(|words| !words.is_empty())
            .map(|words| words.join(" "))
    };
    let mut lines = vec![title(format!("{what} changed ({container})"))];
    lines.extend(sides(words(old), words(new)));
    lines
}

fn format_mount(mount: &MountPoint) -> String {
    let read_only = if mount.read_only { ":ro" } else { "" };
    format!(
        "{}:{}{read_only}",
        mount.source_volume, mount.container_path
    )
}

fn volumes_lines(container: &str, old: &[MountPoint], new: &[MountPoint]) -> Vec<Line<'static>> {
    let joined = |mounts: &[MountPoint]| {
        (!mounts.is_empty()).then(|| {
            mounts
                .iter()
                .map(format_mount)
                .collect::<Vec<_>>()
                .join(", ")
        })
    };
    let mut lines = vec![title(format!("Volume mounts changed ({container})"))];
    lines.extend(sides(joined(old), joined(new)));
    lines
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use lazy_ecs_core::error::{AwsError, AwsErrorKind};
    use lazy_ecs_core::taskdef::ContainerDefinition;
    use ratatui::crossterm::event::KeyCode;

    use super::*;
    use crate::app::screen::Nav;
    use crate::ui::testing::{key, render, test_context};

    const FAMILY_ARN: &str = "arn:aws:ecs:eu-west-1:123456789012:task-definition/web";

    fn arn(revision: i32) -> String {
        format!("{FAMILY_ARN}:{revision}")
    }

    fn container(image: &str) -> ContainerDefinition {
        ContainerDefinition {
            name: "web".to_owned(),
            image: image.to_owned(),
            cpu: None,
            memory: None,
            memory_reservation: None,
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

    fn definition(revision: i32, container: ContainerDefinition) -> TaskDefinition {
        TaskDefinition {
            arn: arn(revision),
            family: "web".to_owned(),
            revision,
            cpu: Some("256".to_owned()),
            memory: Some("512".to_owned()),
            containers: vec![container],
            volumes: Vec::new(),
        }
    }

    fn port(container: i32, host: Option<i32>) -> PortMapping {
        PortMapping {
            container_port: Some(container),
            host_port: host,
            protocol: Some("tcp".to_owned()),
            name: None,
            app_protocol: None,
            container_port_range: None,
        }
    }

    fn current() -> TaskDefinition {
        definition(5, container("nginx:1.0"))
    }

    fn fresh() -> CompareScreen {
        CompareScreen::new(ScreenId::next(), current())
    }

    fn loaded(arns: &[i32]) -> CompareScreen {
        let mut screen = fresh();
        screen.on_enter(&test_context());
        let arns = arns.iter().map(|r| arn(*r)).collect();
        screen.on_response(Response::TaskDefinitionRevisions(Ok(arns)), &test_context());
        screen
    }

    fn failed() -> CompareScreen {
        let mut screen = fresh();
        let err = AwsError::new(
            "ListTaskDefinitions",
            AwsErrorKind::AccessDenied,
            "AccessDenied: no",
        );
        screen.on_response(Response::TaskDefinitionRevisions(Err(err)), &test_context());
        screen
    }

    fn press(screen: &mut dyn Screen, code: KeyCode) -> Outcome {
        screen.on_key(key(code), &test_context())
    }

    fn pushed(outcome: Outcome) -> Box<dyn Screen> {
        match outcome.nav {
            Nav::Push(screen) => screen,
            Nav::Stay => panic!("expected a pushed screen"),
        }
    }

    fn opened(
        current: TaskDefinition,
        answer: Result<TaskDefinition, AwsError>,
    ) -> Box<dyn Screen> {
        let mut screen = CompareScreen::new(ScreenId::next(), current);
        screen.on_enter(&test_context());
        let arns = vec![arn(5), arn(4)];
        screen.on_response(Response::TaskDefinitionRevisions(Ok(arns)), &test_context());
        press(&mut screen, KeyCode::Down);
        let mut diff = pushed(press(&mut screen, KeyCode::Enter));
        diff.on_enter(&test_context());
        diff.on_response(Response::TaskDefinition(answer), &test_context());
        diff
    }

    fn describe_failure() -> AwsError {
        AwsError::new(
            "DescribeTaskDefinition",
            AwsErrorKind::NotFound,
            "ClientException: Unable to describe task definition.",
        )
    }

    fn text(lines: &[Line<'static>]) -> Vec<String> {
        lines.iter().map(ToString::to_string).collect()
    }

    fn lines_for(change: &TaskDefChange) -> Vec<String> {
        text(&change_lines(change))
    }

    #[test]
    fn entering_requests_ten_revisions_of_the_family() {
        let mut screen = fresh();
        let effects = screen.on_enter(&test_context());
        assert_eq!(
            effects,
            vec![Effect::Aws {
                origin: screen.id(),
                request: Request::TaskDefinitionRevisions {
                    family: "web".to_owned(),
                    limit: 10
                }
            }]
        );
        assert!(screen.is_busy());
    }

    #[test]
    fn revision_labels_mark_the_current_one() {
        let items = [
            (arn(5), "Revision 5 (current)"),
            (arn(4), "Revision 4"),
            (arn(15), "Revision 15"),
        ];
        for (arn, label) in items {
            assert_eq!(revision_item(&arn, 5).label.to_string(), label, "{arn}");
        }
    }

    #[test]
    fn fewer_than_two_revisions_show_the_message() {
        for arns in [&[][..], &[5][..]] {
            let mut screen = loaded(arns);
            assert!(!screen.is_busy());
            assert_eq!(press(&mut screen, KeyCode::Enter).effects, Vec::new());
            let shown = render(&mut screen, 80, 6);
            assert!(shown.contains(NOT_ENOUGH), "{arns:?}");
        }
    }

    #[test]
    fn an_error_response_fails_the_page() {
        let mut screen = failed();
        assert!(!screen.is_busy());
        let shown = render(&mut screen, 80, 6);
        assert!(shown.contains("AccessDenied: no"));
    }

    #[test]
    fn enter_pushes_a_diff_that_requests_the_chosen_definition() {
        let mut screen = loaded(&[5, 4]);
        press(&mut screen, KeyCode::Down);
        let outcome = press(&mut screen, KeyCode::Enter);
        assert_eq!(outcome.effects, Vec::new());
        let mut diff = pushed(outcome);
        assert_eq!(diff.title(), "v5 → v4");
        let effects = diff.on_enter(&test_context());
        assert_eq!(
            effects,
            vec![Effect::Aws {
                origin: diff.id(),
                request: Request::TaskDefinition { arn: arn(4) }
            }]
        );
        assert!(diff.is_busy());
    }

    #[test]
    fn r_reloads_the_revisions_from_ready_and_failed() {
        for mut screen in [loaded(&[5, 4]), failed()] {
            let outcome = press(&mut screen, KeyCode::Char('r'));
            assert!(matches!(
                &outcome.effects[..],
                [Effect::Aws {
                    request: Request::TaskDefinitionRevisions { .. },
                    ..
                }]
            ));
            assert!(screen.is_busy());
        }
    }

    #[test]
    fn keys_do_nothing_while_loading_or_failed_except_r() {
        let mut loading = fresh();
        for code in [KeyCode::Char('r'), KeyCode::Enter] {
            let outcome = press(&mut loading, code);
            assert!(outcome.effects.is_empty(), "{code:?}");
            assert!(matches!(outcome.nav, Nav::Stay), "{code:?}");
        }
        let outcome = press(&mut failed(), KeyCode::Enter);
        assert_eq!(outcome.effects, Vec::new());
        assert!(matches!(outcome.nav, Nav::Stay));
    }

    #[test]
    fn the_revision_screen_ignores_other_responses() {
        let mut screen = fresh();
        screen.on_response(Response::Clusters(Ok(Vec::new())), &test_context());
        screen.on_response(Response::TaskDefinition(Ok(current())), &test_context());
        assert!(screen.is_busy());
    }

    #[test]
    fn the_hints_are_the_filter_keys_while_the_filter_has_focus() {
        let mut screen = loaded(&[5, 4]);
        press(&mut screen, KeyCode::Char('/'));
        assert_eq!(screen.hints(), FILTER_HINTS);
        press(&mut screen, KeyCode::Enter);
        assert_ne!(screen.hints(), FILTER_HINTS);
    }

    #[test]
    fn the_filter_takes_text_input() {
        let mut screen = loaded(&[5, 4]);
        press(&mut screen, KeyCode::Char('/'));
        assert!(screen.wants_text_input());
        press(&mut screen, KeyCode::Esc);
        assert!(!screen.wants_text_input());
    }

    #[test]
    fn an_ok_response_renders_the_diff() {
        let mut diff = opened(current(), Ok(definition(4, container("nginx:2.0"))));
        assert!(!diff.is_busy());
        let shown = render(diff.as_mut(), 80, 10);
        assert!(
            shown.starts_with("Comparing: web:v5 → v4\nFound 1 changes:"),
            "{shown}"
        );
    }

    #[test]
    fn an_error_response_renders_the_message() {
        let mut diff = opened(current(), Err(describe_failure()));
        let shown = render(diff.as_mut(), 80, 5);
        assert!(shown.contains("ClientException: Unable to describe task definition."));
    }

    #[test]
    fn heading_and_no_changes_message() {
        let same = definition(4, container("nginx:1.0"));
        let lines = text(&diff_lines(&current(), &same, &[]));
        assert_eq!(
            lines,
            vec![
                "Comparing: web:v5 → v4",
                "No changes detected between these versions"
            ]
        );
    }

    #[test]
    fn found_n_changes_and_blocks() {
        let target = definition(4, container("nginx:2.0"));
        let changes = compare_task_definitions(&current(), &target);
        let lines = text(&diff_lines(&current(), &target, &changes));
        assert_eq!(
            lines,
            vec![
                "Comparing: web:v5 → v4",
                "Found 1 changes:",
                "",
                "Image changed for 'web':",
                "   - nginx:1.0",
                "   + nginx:2.0",
            ]
        );
    }

    #[test]
    fn plus_lines_are_healthy_and_minus_lines_are_failure() {
        assert_eq!(
            plus("x").first().map(|l| l.style),
            Some(Tone::Healthy.style())
        );
        assert_eq!(
            minus("x").first().map(|l| l.style),
            Some(Tone::Failure.style())
        );
    }

    #[test]
    fn task_level_changes_print_na_for_absent_values() {
        let change = TaskDefChange::TaskCpuChanged {
            old: Some("256".to_owned()),
            new: None,
        };
        assert_eq!(
            lines_for(&change),
            ["Task CPU changed:", "   - 256", "   + N/A"]
        );
        let change = TaskDefChange::ContainerMemoryChanged {
            container: "web".to_owned(),
            old: Some(256),
            new: Some(512),
        };
        assert_eq!(
            lines_for(&change),
            ["Container Memory changed (web):", "   - 256", "   + 512"]
        );
    }

    #[test]
    fn environment_changes() {
        let env = |change| TaskDefChange::Env {
            container: "web".to_owned(),
            change,
        };
        let added = KeyChange::Added {
            key: "DEBUG".to_owned(),
            value: "true".to_owned(),
        };
        let removed = KeyChange::Removed {
            key: "OLD".to_owned(),
            value: "old".to_owned(),
        };
        let changed = KeyChange::Changed {
            key: "PORT".to_owned(),
            old: "8080".to_owned(),
            new: "3000".to_owned(),
        };
        assert_eq!(
            lines_for(&env(added)),
            ["Environment variable added (web):", "   + DEBUG=true"]
        );
        assert_eq!(
            lines_for(&env(removed)),
            ["Environment variable removed (web):", "   - OLD=old"]
        );
        assert_eq!(
            lines_for(&env(changed)),
            [
                "Environment variable changed (web):",
                "   PORT:",
                "   - 8080",
                "   + 3000"
            ]
        );
    }

    #[test]
    fn a_changed_secret_never_prints_the_reference() {
        let change = TaskDefChange::Secret {
            container: "web".to_owned(),
            change: KeyChange::Changed {
                key: "API_KEY".to_owned(),
                old: "arn:secret:one".to_owned(),
                new: "arn:secret:two".to_owned(),
            },
        };
        assert_eq!(
            lines_for(&change),
            ["Secret reference changed (web):", "   API_KEY: ARN updated"]
        );
    }

    #[test]
    fn added_and_removed_secrets_print_the_name_only() {
        let secret = |change| TaskDefChange::Secret {
            container: "web".to_owned(),
            change,
        };
        let added = KeyChange::Added {
            key: "TOKEN".to_owned(),
            value: "arn:secret:token".to_owned(),
        };
        let removed = KeyChange::Removed {
            key: "OLD".to_owned(),
            value: "arn:secret:old".to_owned(),
        };
        assert_eq!(
            lines_for(&secret(added)),
            ["Secret added (web):", "   + TOKEN"]
        );
        assert_eq!(
            lines_for(&secret(removed)),
            ["Secret removed (web):", "   - OLD"]
        );
    }

    #[test]
    fn the_change_count_matches_the_blocks_shown() {
        let mut source = current();
        let mut target = definition(4, container("nginx:1.0"));
        let first = source.containers.first_mut().expect("container");
        first.secrets.insert("GONE".to_owned(), "arn:a".to_owned());
        let second = target.containers.first_mut().expect("container");
        second.secrets.insert("NEW".to_owned(), "arn:b".to_owned());
        let changes = compare_task_definitions(&source, &target);
        let lines = text(&diff_lines(&source, &target, &changes));
        assert_eq!(lines.get(1).map(String::as_str), Some("Found 2 changes:"));
        let blocks = lines.iter().filter(|line| line.ends_with("):")).count();
        assert_eq!(blocks, 2, "{lines:?}");
    }

    #[test]
    fn port_changes_print_every_field() {
        let change = TaskDefChange::PortsChanged {
            container: "web".to_owned(),
            old: vec![port(8080, None)],
            new: vec![port(3000, Some(80)), port(443, Some(0))],
        };
        assert_eq!(
            lines_for(&change),
            [
                "Port mappings changed (web):",
                "   - containerPort=8080 protocol=tcp",
                "   + containerPort=3000 hostPort=80 protocol=tcp, containerPort=443 hostPort=0 protocol=tcp"
            ]
        );
    }

    #[test]
    fn a_name_change_together_with_a_port_change_prints_the_name() {
        let mut named = port(3000, Some(80));
        named.name = Some("http".to_owned());
        let change = TaskDefChange::PortsChanged {
            container: "web".to_owned(),
            old: vec![port(8080, None)],
            new: vec![named],
        };
        assert_eq!(
            lines_for(&change),
            [
                "Port mappings changed (web):",
                "   - containerPort=8080 protocol=tcp",
                "   + containerPort=3000 hostPort=80 protocol=tcp name=http"
            ]
        );
    }

    #[test]
    fn added_and_removed_containers_show_the_image_on_one_side() {
        let removed = TaskDefChange::ContainerRemoved {
            container: "side".to_owned(),
            image: "busybox:1".to_owned(),
        };
        let added = TaskDefChange::ContainerAdded {
            container: "side".to_owned(),
            image: "busybox:2".to_owned(),
        };
        assert_eq!(
            lines_for(&removed),
            ["Container removed (side):", "   - busybox:1"]
        );
        assert_eq!(
            lines_for(&added),
            ["Container added (side):", "   + busybox:2"]
        );
    }

    #[test]
    fn a_diff_with_only_an_added_container_is_not_empty() {
        let source = current();
        let mut target = definition(5, container("nginx:1.0"));
        let mut side = container("busybox:1");
        side.name = "side".to_owned();
        target.containers.push(side);
        let changes = compare_task_definitions(&source, &target);
        let lines = text(&diff_lines(&source, &target, &changes));
        assert_eq!(lines.get(1).map(String::as_str), Some("Found 1 changes:"));
        assert!(
            lines.iter().any(|l| l == "Container added (side):"),
            "{lines:?}"
        );
    }

    #[test]
    fn a_port_change_in_name_prints_the_field() {
        let mut named = port(80, None);
        named.name = Some("http".to_owned());
        let change = TaskDefChange::PortsChanged {
            container: "web".to_owned(),
            old: vec![port(80, None)],
            new: vec![named],
        };
        assert_eq!(
            lines_for(&change),
            [
                "Port mappings changed (web):",
                "   - containerPort=80 protocol=tcp",
                "   + containerPort=80 protocol=tcp name=http"
            ]
        );
    }

    #[test]
    fn a_port_change_in_app_protocol_or_range_prints_the_field() {
        let mut app = port(80, None);
        app.app_protocol = Some("http2".to_owned());
        let mut range = port(80, None);
        range.container_port_range = Some("80-90".to_owned());
        let change = TaskDefChange::PortsChanged {
            container: "web".to_owned(),
            old: vec![app],
            new: vec![range],
        };
        assert_eq!(
            lines_for(&change),
            [
                "Port mappings changed (web):",
                "   - containerPort=80 protocol=tcp appProtocol=http2",
                "   + containerPort=80 protocol=tcp containerPortRange=80-90"
            ]
        );
    }

    #[test]
    fn an_empty_side_of_a_ports_change_is_skipped() {
        let change = TaskDefChange::PortsChanged {
            container: "web".to_owned(),
            old: Vec::new(),
            new: vec![port(80, None)],
        };
        assert_eq!(
            lines_for(&change),
            [
                "Port mappings changed (web):",
                "   + containerPort=80 protocol=tcp"
            ]
        );
    }

    #[test]
    fn command_and_entrypoint_changes_join_words() {
        let words = |list: &[&str]| Some(list.iter().map(|w| (*w).to_owned()).collect());
        let command = TaskDefChange::CommandChanged {
            container: "web".to_owned(),
            old: words(&["npm", "start"]),
            new: words(&["node", "server.js"]),
        };
        assert_eq!(
            lines_for(&command),
            [
                "Command changed (web):",
                "   - npm start",
                "   + node server.js"
            ]
        );
        let entry = TaskDefChange::EntrypointChanged {
            container: "web".to_owned(),
            old: None,
            new: words(&["sh"]),
        };
        assert_eq!(lines_for(&entry), ["Entrypoint changed (web):", "   + sh"]);
        let emptied = TaskDefChange::CommandChanged {
            container: "web".to_owned(),
            old: words(&["a"]),
            new: Some(Vec::new()),
        };
        assert_eq!(lines_for(&emptied), ["Command changed (web):", "   - a"]);
    }

    #[test]
    fn volume_changes_mark_read_only_mounts() {
        let mount = |volume: &str, path: &str, read_only| MountPoint {
            source_volume: volume.to_owned(),
            container_path: path.to_owned(),
            read_only,
        };
        let change = TaskDefChange::VolumesChanged {
            container: "web".to_owned(),
            old: vec![mount("data", "/data", false)],
            new: vec![mount("logs", "/logs", true), mount("tmp", "/tmp", false)],
        };
        assert_eq!(
            lines_for(&change),
            [
                "Volume mounts changed (web):",
                "   - data:/data",
                "   + logs:/logs:ro, tmp:/tmp"
            ]
        );
    }

    fn rich_target() -> TaskDefinition {
        let mut target = definition(4, container("nginx:2.0"));
        target.cpu = Some("512".to_owned());
        let first = target.containers.first_mut().expect("container");
        first
            .environment
            .insert("DEBUG".to_owned(), "true".to_owned());
        first
            .secrets
            .insert("API_KEY".to_owned(), "arn:secret:new".to_owned());
        first.port_mappings = vec![port(3000, Some(80))];
        first.command = Some(vec!["node".to_owned(), "server.js".to_owned()]);
        target
    }

    fn rich_current() -> TaskDefinition {
        let mut source = current();
        let first = source.containers.first_mut().expect("container");
        first
            .secrets
            .insert("API_KEY".to_owned(), "arn:secret:old".to_owned());
        first.port_mappings = vec![port(8080, None)];
        source
    }

    fn rich_diff() -> Box<dyn Screen> {
        opened(rich_current(), Ok(rich_target()))
    }

    #[test]
    fn escape_control_shows_control_characters_and_keeps_the_rest() {
        let cases = [
            ("a\tb", "a\u{2409}b"),
            ("a\u{1b}b", "a\u{241b}b"),
            ("a\r\nb", "a\u{240d}\u{240a}b"),
            ("a\u{0}b", "a\u{2400}b"),
            ("a\u{7f}b", "a\u{2421}b"),
            ("a\u{85}b", "a\\u{85}b"),
            ("a b ü→", "a b ü→"),
            ("", ""),
        ];
        for (input, expected) in cases {
            assert_eq!(escape_control(input), expected, "{input:?}");
        }
        assert_ne!(escape_control("a\tb"), escape_control("a\\tb"));
    }

    fn env_changed(old: &str, new: &str) -> TaskDefChange {
        TaskDefChange::Env {
            container: "web".to_owned(),
            change: KeyChange::Changed {
                key: "CONFIG".to_owned(),
                old: old.to_owned(),
                new: new.to_owned(),
            },
        }
    }

    #[test]
    fn a_line_break_in_a_value_splits_the_row_and_the_sides_differ() {
        assert_eq!(
            lines_for(&env_changed("a\nb", "ab")),
            [
                "Environment variable changed (web):",
                "   CONFIG:",
                "   - a",
                "b",
                "   + ab"
            ]
        );
    }

    #[test]
    fn a_tab_in_a_value_differs_from_a_space() {
        assert_eq!(
            lines_for(&env_changed("a\tb", "a b")),
            [
                "Environment variable changed (web):",
                "   CONFIG:",
                "   - a\u{2409}b",
                "   + a b"
            ]
        );
    }

    #[test]
    fn an_added_environment_value_with_a_line_break_prints_every_row() {
        let change = TaskDefChange::Env {
            container: "web".to_owned(),
            change: KeyChange::Added {
                key: "K".to_owned(),
                value: "x\ny".to_owned(),
            },
        };
        assert_eq!(
            lines_for(&change),
            ["Environment variable added (web):", "   + K=x", "y"]
        );
    }

    #[test]
    fn a_command_word_with_a_tab_prints_the_escape() {
        let change = TaskDefChange::CommandChanged {
            container: "web".to_owned(),
            old: Some(vec!["sh".to_owned(), "a\tb".to_owned()]),
            new: Some(vec!["sh".to_owned(), "a b".to_owned()]),
        };
        assert_eq!(
            lines_for(&change),
            [
                "Command changed (web):",
                "   - sh a\u{2409}b",
                "   + sh a b"
            ]
        );
    }

    fn rendered_diff(old: &str, new: &str) -> String {
        let mut source = current();
        let mut target = definition(4, container("nginx:1.0"));
        let first = source.containers.first_mut().expect("container");
        first
            .environment
            .insert("CONFIG".to_owned(), old.to_owned());
        let second = target.containers.first_mut().expect("container");
        second
            .environment
            .insert("CONFIG".to_owned(), new.to_owned());
        let mut diff = opened(source, Ok(target));
        render(diff.as_mut(), 80, 24)
    }

    #[test]
    fn a_rendered_diff_shows_a_line_break_and_a_tab_change() {
        let rows: Vec<String> = rendered_diff("a\nb", "ab")
            .lines()
            .map(str::to_owned)
            .collect();
        let at = rows
            .iter()
            .position(|row| row == "   - a")
            .expect("minus row");
        assert_eq!(rows.get(at + 1).map(String::as_str), Some("b"));
        assert_eq!(rows.get(at + 2).map(String::as_str), Some("   + ab"));
        let tab = rendered_diff("a\tb", "a b");
        assert!(tab.contains("   - a\u{2409}b"), "{tab}");
        assert!(tab.contains("   + a b"), "{tab}");
    }

    #[test]
    fn the_title_names_the_source_revision_even_when_the_list_lacks_it() {
        let mut screen = loaded(&[15, 14, 6]);
        assert_eq!(screen.title(), "Compare web:5");
        let shown = render(&mut screen, 80, 6);
        assert!(!shown.contains("(current)"), "{shown}");
        assert_eq!(loaded(&[5, 4]).title(), "Compare web:5");
    }

    #[test]
    fn revisions_snapshots() {
        let mut ready = loaded(&[5, 4, 3]);
        insta::assert_snapshot!("revisions_ready_80x24", render(&mut ready, 80, 24));
        insta::assert_snapshot!("revisions_ready_20x5", render(&mut loaded(&[4, 3]), 20, 5));
        let mut loading = fresh();
        insta::assert_snapshot!("revisions_loading_80x24", render(&mut loading, 80, 24));
        insta::assert_snapshot!("revisions_loading_20x5", render(&mut loading, 20, 5));
        let mut failed = failed();
        insta::assert_snapshot!("revisions_failed_80x24", render(&mut failed, 80, 24));
        insta::assert_snapshot!("revisions_failed_20x5", render(&mut failed, 20, 5));
        let mut empty = loaded(&[5]);
        insta::assert_snapshot!("revisions_empty_80x24", render(&mut empty, 80, 24));
        insta::assert_snapshot!("revisions_empty_20x5", render(&mut empty, 20, 5));
    }

    #[test]
    fn diff_snapshots() {
        let mut empty = opened(current(), Ok(definition(4, container("nginx:1.0"))));
        insta::assert_snapshot!("diff_empty_80x24", render(empty.as_mut(), 80, 24));
        insta::assert_snapshot!("diff_empty_20x5", render(empty.as_mut(), 20, 5));
        insta::assert_snapshot!("diff_ready_80x24", render(rich_diff().as_mut(), 80, 24));
        insta::assert_snapshot!("diff_ready_20x5", render(rich_diff().as_mut(), 20, 5));
    }
}
