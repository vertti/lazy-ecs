use std::fmt::Display;

use lazy_ecs_core::arn::extract_task_def_revision;
use lazy_ecs_core::taskdef::{
    KeyChange, MountPoint, PortMapping, TaskDefChange, TaskDefinition, compare_task_definitions,
};
use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent};
use ratatui::layout::Rect;
use ratatui::style::Modifier;
use ratatui::text::Line;

use crate::app::{Context, Effect, Hint, Outcome, Request, Response, Screen, ScreenId};
use crate::ui::chrome::hint;
use crate::ui::list_page::{ListPage, PageEvent};
use crate::ui::load::{self, Load};
use crate::ui::menu::{Item, Menu};
use crate::ui::text_view::TextView;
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
            page: ListPage::new(Menu::new(NOT_ENOUGH, Vec::new())),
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
        "Compare".to_owned()
    }

    fn hints(&self) -> Vec<Hint> {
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
            Some(PageEvent::Chosen(arn)) => Outcome::push(Box::new(DiffScreen::new(
                ScreenId::next(),
                self.current.clone(),
                arn,
            ))),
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

struct DiffScreen {
    id: ScreenId,
    current: TaskDefinition,
    arn: String,
    load: Load<TextView>,
}

impl DiffScreen {
    const fn new(id: ScreenId, current: TaskDefinition, arn: String) -> Self {
        Self {
            id,
            current,
            arn,
            load: Load::Loading,
        }
    }

    fn request(&mut self) -> Vec<Effect> {
        self.load = Load::Loading;
        vec![Effect::Aws {
            origin: self.id,
            request: Request::TaskDefinition {
                arn: self.arn.clone(),
            },
        }]
    }
}

impl Screen for DiffScreen {
    fn id(&self) -> ScreenId {
        self.id
    }

    fn title(&self) -> String {
        format!(
            "v{} → v{}",
            self.current.revision,
            extract_task_def_revision(&self.arn)
        )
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
        match &mut self.load {
            Load::Ready(view) => {
                view.on_key(key);
            }
            Load::Failed(_) if key.code == KeyCode::Char('r') => {
                return Outcome::effects(self.request());
            }
            _ => {}
        }
        Outcome::default()
    }

    fn on_response(&mut self, response: Response, _ctx: &Context) -> Outcome {
        match response {
            Response::TaskDefinition(Ok(chosen)) => {
                let changes = compare_task_definitions(&self.current, &chosen);
                self.load =
                    Load::Ready(TextView::new(diff_lines(&self.current, &chosen, &changes)));
            }
            Response::TaskDefinition(Err(err)) => self.load = Load::Failed(err.message),
            _ => {}
        }
        Outcome::default()
    }

    fn draw(&mut self, frame: &mut Frame<'_>, area: Rect, _ctx: &Context) {
        if let Load::Ready(view) = &mut self.load {
            view.draw(frame, area);
        } else {
            load::draw_pending(frame, area, &self.load);
        }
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
    let mut lines = vec![Line::styled(heading, theme::HEADER)];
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

fn title(text: impl Display) -> Line<'static> {
    Line::styled(
        format!("{text}:"),
        theme::STATUS.add_modifier(Modifier::BOLD),
    )
}

fn plus(text: impl Display) -> Line<'static> {
    Line::styled(format!("   + {text}"), Tone::Healthy.style())
}

fn minus(text: impl Display) -> Line<'static> {
    Line::styled(format!("   - {text}"), Tone::Failure.style())
}

fn sides(old: Option<String>, new: Option<String>) -> impl Iterator<Item = Line<'static>> {
    old.map(minus).into_iter().chain(new.map(plus))
}

fn shown<T: Display>(value: Option<&T>) -> String {
    value.map_or_else(|| "None".to_owned(), ToString::to_string)
}

fn replaced(label: String, old: String, new: String) -> Vec<Line<'static>> {
    vec![title(label), minus(old), plus(new)]
}

#[expect(
    clippy::too_many_lines,
    reason = "one arm per TaskDefChange variant; the enum is closed"
)]
fn change_lines(change: &TaskDefChange) -> Vec<Line<'static>> {
    match change {
        TaskDefChange::TaskCpuChanged { old, new } => replaced(
            "Task CPU changed".to_owned(),
            shown(old.as_ref()),
            shown(new.as_ref()),
        ),
        TaskDefChange::TaskMemoryChanged { old, new } => replaced(
            "Task Memory changed".to_owned(),
            shown(old.as_ref()),
            shown(new.as_ref()),
        ),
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
        } => replaced(
            format!("Container CPU changed ({container})"),
            shown(old.as_ref()),
            shown(new.as_ref()),
        ),
        TaskDefChange::ContainerMemoryChanged {
            container,
            old,
            new,
        } => replaced(
            format!("Container Memory changed ({container})"),
            shown(old.as_ref()),
            shown(new.as_ref()),
        ),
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
        } => words_lines(
            format!("Command changed ({container})"),
            old.as_deref(),
            new.as_deref(),
        ),
        TaskDefChange::EntrypointChanged {
            container,
            old,
            new,
        } => words_lines(
            format!("Entrypoint changed ({container})"),
            old.as_deref(),
            new.as_deref(),
        ),
        TaskDefChange::VolumesChanged {
            container,
            old,
            new,
        } => volumes_lines(container, old, new),
    }
}

fn env_lines(container: &str, change: &KeyChange) -> Vec<Line<'static>> {
    match change {
        KeyChange::Added { key, value } => vec![
            title(format!("Environment variable added ({container})")),
            plus(format!("{key}={value}")),
        ],
        KeyChange::Removed { key, value } => vec![
            title(format!("Environment variable removed ({container})")),
            minus(format!("{key}={value}")),
        ],
        KeyChange::Changed { key, old, new } => vec![
            title(format!("Environment variable changed ({container})")),
            Line::from(format!("   {key}:")),
            minus(old),
            plus(new),
        ],
    }
}

fn secret_lines(container: &str, change: &KeyChange) -> Vec<Line<'static>> {
    match change {
        KeyChange::Changed { key, .. } => vec![
            title(format!("Secret reference changed ({container})")),
            Line::styled(format!("   {key}: ARN updated"), theme::STATUS),
        ],
        KeyChange::Added { .. } | KeyChange::Removed { .. } => Vec::new(),
    }
}

fn brief_port(port: &PortMapping) -> String {
    let container = port
        .container_port
        .map_or_else(|| "?".to_owned(), |value| value.to_string());
    let protocol = port.protocol.as_deref().unwrap_or("tcp");
    port.host_port.filter(|host| *host != 0).map_or_else(
        || format!("{container}/{protocol}"),
        |host| format!("{host}:{container}/{protocol}"),
    )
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

fn join_ports(ports: &[PortMapping], format: fn(&PortMapping) -> String) -> Option<String> {
    (!ports.is_empty()).then(|| ports.iter().map(format).collect::<Vec<_>>().join(", "))
}

fn ports_lines(container: &str, old: &[PortMapping], new: &[PortMapping]) -> Vec<Line<'static>> {
    let format = if join_ports(old, brief_port) == join_ports(new, brief_port) {
        full_port
    } else {
        brief_port
    };
    let mut lines = vec![title(format!("Port mappings changed ({container})"))];
    lines.extend(sides(join_ports(old, format), join_ports(new, format)));
    lines
}

fn words_lines(
    label: String,
    old: Option<&[String]>,
    new: Option<&[String]>,
) -> Vec<Line<'static>> {
    let words = |value: Option<&[String]>| {
        value
            .filter(|words| !words.is_empty())
            .map(|words| words.join(" "))
    };
    let mut lines = vec![title(label)];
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
            _ => panic!("expected a pushed screen"),
        }
    }

    fn diff_for(chosen: TaskDefinition) -> DiffScreen {
        let mut diff = DiffScreen::new(ScreenId::next(), current(), chosen.arn.clone());
        diff.on_enter(&test_context());
        diff.on_response(Response::TaskDefinition(Ok(chosen)), &test_context());
        diff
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
        let mut diff = pushed(press(&mut screen, KeyCode::Enter));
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
    fn the_filter_takes_text_input() {
        let mut screen = loaded(&[5, 4]);
        press(&mut screen, KeyCode::Char('/'));
        assert!(screen.wants_text_input());
        press(&mut screen, KeyCode::Esc);
        assert!(!screen.wants_text_input());
    }

    #[test]
    fn the_diff_compares_the_current_definition_with_the_chosen_one() {
        let diff = diff_for(definition(4, container("nginx:2.0")));
        assert!(!diff.is_busy());
        let Load::Ready(_) = diff.load else {
            panic!("expected a ready diff")
        };
    }

    #[test]
    fn a_failed_definition_request_fails_the_diff_and_r_retries() {
        let mut diff = DiffScreen::new(ScreenId::next(), current(), arn(4));
        let err = AwsError::new(
            "DescribeTaskDefinition",
            AwsErrorKind::NotFound,
            "ClientException: Unable to describe task definition.",
        );
        diff.on_response(Response::TaskDefinition(Err(err)), &test_context());
        assert!(matches!(diff.load, Load::Failed(_)));
        assert_eq!(press(&mut diff, KeyCode::Enter).effects, Vec::new());
        let outcome = press(&mut diff, KeyCode::Char('r'));
        assert!(matches!(
            &outcome.effects[..],
            [Effect::Aws {
                request: Request::TaskDefinition { .. },
                ..
            }]
        ));
        assert!(diff.is_busy());
    }

    #[test]
    fn the_diff_ignores_other_responses() {
        let mut diff = DiffScreen::new(ScreenId::next(), current(), arn(4));
        diff.on_response(Response::Clusters(Ok(Vec::new())), &test_context());
        assert!(diff.is_busy());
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
        assert_eq!(plus("x").style, Tone::Healthy.style());
        assert_eq!(minus("x").style, Tone::Failure.style());
    }

    #[test]
    fn task_level_changes_print_none_for_absent_values() {
        let change = TaskDefChange::TaskCpuChanged {
            old: Some("256".to_owned()),
            new: None,
        };
        assert_eq!(
            lines_for(&change),
            ["Task CPU changed:", "   - 256", "   + None"]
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
    fn added_and_removed_secrets_print_nothing_as_in_python() {
        for change in [
            KeyChange::Added {
                key: "K".to_owned(),
                value: "arn:x".to_owned(),
            },
            KeyChange::Removed {
                key: "K".to_owned(),
                value: "arn:x".to_owned(),
            },
        ] {
            let change = TaskDefChange::Secret {
                container: "web".to_owned(),
                change,
            };
            assert_eq!(lines_for(&change), Vec::<String>::new());
        }
    }

    #[test]
    fn port_changes_print_host_container_and_protocol() {
        let change = TaskDefChange::PortsChanged {
            container: "web".to_owned(),
            old: vec![port(8080, None)],
            new: vec![port(3000, Some(80)), port(443, Some(0))],
        };
        assert_eq!(
            lines_for(&change),
            [
                "Port mappings changed (web):",
                "   - 8080/tcp",
                "   + 80:3000/tcp, 443/tcp"
            ]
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
    fn ports_without_a_container_port_or_protocol_use_python_defaults() {
        let bare = PortMapping {
            container_port: None,
            host_port: None,
            protocol: None,
            name: None,
            app_protocol: None,
            container_port_range: None,
        };
        assert_eq!(brief_port(&bare), "?/tcp");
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
            ["Port mappings changed (web):", "   + 80/tcp"]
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

    #[test]
    fn j_scrolls_the_diff_and_back_keys_are_not_handled() {
        let mut diff = diff_for(definition(4, container("nginx:2.0")));
        let outcome = press(&mut diff, KeyCode::Char('j'));
        assert_eq!(outcome.effects, Vec::new());
        assert!(matches!(outcome.nav, Nav::Stay));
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

    fn rich_diff() -> DiffScreen {
        let mut diff = DiffScreen::new(ScreenId::next(), rich_current(), arn(4));
        diff.on_response(Response::TaskDefinition(Ok(rich_target())), &test_context());
        diff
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
        let mut loading = DiffScreen::new(ScreenId::next(), current(), arn(4));
        loading.on_enter(&test_context());
        insta::assert_snapshot!("diff_loading_80x24", render(&mut loading, 80, 24));
        insta::assert_snapshot!("diff_loading_20x5", render(&mut loading, 20, 5));
        let mut failed = DiffScreen::new(ScreenId::next(), current(), arn(4));
        let err = AwsError::new(
            "DescribeTaskDefinition",
            AwsErrorKind::NotFound,
            "ClientException: Unable to describe task definition.",
        );
        failed.on_response(Response::TaskDefinition(Err(err)), &test_context());
        insta::assert_snapshot!("diff_failed_80x24", render(&mut failed, 80, 24));
        insta::assert_snapshot!("diff_failed_20x5", render(&mut failed, 20, 5));
        let mut empty = diff_for(definition(4, container("nginx:1.0")));
        insta::assert_snapshot!("diff_empty_80x24", render(&mut empty, 80, 24));
        insta::assert_snapshot!("diff_empty_20x5", render(&mut empty, 20, 5));
        let mut ready = rich_diff();
        insta::assert_snapshot!("diff_ready_80x24", render(&mut ready, 80, 24));
        insta::assert_snapshot!("diff_ready_20x5", render(&mut rich_diff(), 20, 5));
    }
}
