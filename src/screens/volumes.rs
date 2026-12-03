use lazy_ecs_core::container::{VolumeMount, volume_mounts};
use lazy_ecs_core::taskdef::{ContainerDefinition, TaskDefinition};
use ratatui::Frame;
use ratatui::crossterm::event::KeyEvent;
use ratatui::layout::{Constraint, Rect};
use ratatui::text::Line;
use ratatui::widgets::{Paragraph, Row, Wrap};

use crate::app::{Context, Effect, Hint, Outcome, Response, Screen, ScreenId};
use crate::ui::chrome::hint;
use crate::ui::table_view::TableView;
use crate::ui::theme;

pub(crate) struct VolumesScreen {
    id: ScreenId,
    title: String,
    empty_text: String,
    view: Option<TableView>,
}

fn row(mount: &VolumeMount) -> Row<'static> {
    Row::new([
        mount.source_volume.clone(),
        mount.container_path.clone(),
        if mount.read_only { "RO" } else { "RW" }.to_owned(),
        mount.host_path.clone().unwrap_or_else(|| "N/A".to_owned()),
    ])
}

impl VolumesScreen {
    #[expect(
        clippy::needless_pass_by_value,
        reason = "the constructor signature is fixed for the screens that open this one"
    )]
    pub(crate) fn new(
        id: ScreenId,
        container: ContainerDefinition,
        definition: TaskDefinition,
    ) -> Self {
        let rows: Vec<Row<'static>> = volume_mounts(&definition, &container)
            .iter()
            .map(row)
            .collect();
        let view = (!rows.is_empty()).then(|| {
            TableView::new(
                vec!["Volume", "Container path", "Mode", "Host path"],
                vec![
                    Constraint::Percentage(20),
                    Constraint::Percentage(30),
                    Constraint::Length(5),
                    Constraint::Min(0),
                ],
                rows,
            )
        });
        let name = container.name;
        Self {
            id,
            title: format!("{name} volumes"),
            empty_text: format!("No volume mounts configured for container '{name}'"),
            view,
        }
    }
}

impl Screen for VolumesScreen {
    fn id(&self) -> ScreenId {
        self.id
    }

    fn title(&self) -> String {
        self.title.clone()
    }

    fn hints(&self) -> Vec<Hint> {
        vec![hint("j/k", "scroll")]
    }

    fn is_busy(&self) -> bool {
        false
    }

    fn on_enter(&mut self, _ctx: &Context) -> Vec<Effect> {
        Vec::new()
    }

    fn on_key(&mut self, key: KeyEvent, _ctx: &Context) -> Outcome {
        if let Some(view) = &mut self.view {
            view.on_key(key);
        }
        Outcome::default()
    }

    fn on_response(&mut self, _response: Response, _ctx: &Context) -> Outcome {
        Outcome::default()
    }

    fn draw(&mut self, frame: &mut Frame<'_>, area: Rect, _ctx: &Context) {
        if let Some(view) = &mut self.view {
            view.draw(frame, area);
        } else {
            let text = Paragraph::new(Line::styled(self.empty_text.clone(), theme::STATUS))
                .wrap(Wrap { trim: false });
            frame.render_widget(text, area);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use lazy_ecs_core::taskdef::{MountPoint, Volume};
    use ratatui::crossterm::event::KeyCode;

    use super::*;
    use crate::app::screen::Nav;
    use crate::ui::testing::{key, render, test_context};

    fn mount(volume: &str, path: &str, read_only: bool) -> MountPoint {
        MountPoint {
            source_volume: volume.to_owned(),
            container_path: path.to_owned(),
            read_only,
        }
    }

    fn volume(name: &str, host_path: Option<&str>) -> Volume {
        Volume {
            name: name.to_owned(),
            host_path: host_path.map(str::to_owned),
        }
    }

    fn container(mount_points: Vec<MountPoint>) -> ContainerDefinition {
        ContainerDefinition {
            name: "web".to_owned(),
            image: "web:latest".to_owned(),
            cpu: None,
            memory: None,
            memory_reservation: None,
            environment: BTreeMap::new(),
            secrets: BTreeMap::new(),
            port_mappings: Vec::new(),
            mount_points,
            command: None,
            entry_point: None,
            log_driver: None,
            log_options: BTreeMap::new(),
        }
    }

    fn definition(volumes: Vec<Volume>) -> TaskDefinition {
        TaskDefinition {
            arn: String::new(),
            family: "app".to_owned(),
            revision: 1,
            cpu: None,
            memory: None,
            containers: Vec::new(),
            volumes,
        }
    }

    fn screen(mount_points: Vec<MountPoint>, volumes: Vec<Volume>) -> VolumesScreen {
        VolumesScreen::new(
            ScreenId::next(),
            container(mount_points),
            definition(volumes),
        )
    }

    fn ready() -> VolumesScreen {
        screen(
            vec![
                mount("data", "/var/lib/app", false),
                mount("config", "/etc/app", true),
                mount("scratch", "/tmp/scratch", false),
            ],
            vec![
                volume("data", Some("/mnt/data")),
                volume("config", None),
                volume("scratch", Some("")),
            ],
        )
    }

    #[test]
    fn entering_sends_no_request_and_is_not_busy() {
        let mut screen = ready();
        assert_eq!(screen.on_enter(&test_context()).len(), 0);
        assert!(!screen.is_busy());
    }

    #[test]
    fn rows_keep_order_with_mode_and_host_path() {
        let text = render(&mut ready(), 80, 24);
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(
            lines[1].split_whitespace().collect::<Vec<_>>(),
            ["data", "/var/lib/app", "RW", "/mnt/data"]
        );
        assert_eq!(
            lines[2].split_whitespace().collect::<Vec<_>>(),
            ["config", "/etc/app", "RO", "N/A"]
        );
        assert_eq!(
            lines[3].split_whitespace().collect::<Vec<_>>(),
            ["scratch", "/tmp/scratch", "RW", "N/A"]
        );
    }

    #[test]
    fn responses_and_keys_change_nothing() {
        let mut screen = ready();
        let ctx = test_context();
        let outcome = screen.on_response(Response::Clusters(Ok(Vec::new())), &ctx);
        assert!(matches!(outcome.nav, Nav::Stay) && outcome.effects.is_empty());
        for code in [KeyCode::Enter, KeyCode::Char('x'), KeyCode::Down] {
            let outcome = screen.on_key(key(code), &ctx);
            assert!(matches!(outcome.nav, Nav::Stay) && outcome.effects.is_empty());
        }
    }

    #[test]
    fn scrolling_moves_the_view() {
        let mut screen = ready();
        let before = render(&mut screen, 80, 2);
        screen.on_key(key(KeyCode::Down), &test_context());
        assert_ne!(render(&mut screen, 80, 2), before);
    }

    #[test]
    fn keys_on_the_empty_screen_are_ignored() {
        let mut screen = screen(Vec::new(), Vec::new());
        let outcome = screen.on_key(key(KeyCode::Down), &test_context());
        assert!(matches!(outcome.nav, Nav::Stay));
    }

    #[test]
    fn the_title_names_the_container() {
        assert_eq!(ready().title(), "web volumes");
    }

    #[test]
    fn renders_ready_at_80x24() {
        insta::assert_snapshot!(render(&mut ready(), 80, 24));
    }

    #[test]
    fn renders_ready_at_20x5() {
        insta::assert_snapshot!(render(&mut ready(), 20, 5));
    }

    #[test]
    fn renders_empty_at_80x24() {
        insta::assert_snapshot!(render(&mut screen(Vec::new(), Vec::new()), 80, 24));
    }

    #[test]
    fn renders_empty_at_20x5() {
        insta::assert_snapshot!(render(&mut screen(Vec::new(), Vec::new()), 20, 5));
    }
}
