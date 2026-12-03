use lazy_ecs_core::container::port_mappings;
use lazy_ecs_core::taskdef::{ContainerDefinition, PortMapping};
use ratatui::Frame;
use ratatui::crossterm::event::KeyEvent;
use ratatui::layout::{Constraint, Rect};
use ratatui::text::Line;
use ratatui::widgets::{Paragraph, Row, Wrap};

use crate::app::{Context, Effect, Hint, Outcome, Response, Screen, ScreenId};
use crate::ui::chrome::hint;
use crate::ui::table_view::TableView;
use crate::ui::theme;

pub(crate) struct PortsScreen {
    id: ScreenId,
    title: String,
    empty_text: String,
    view: Option<TableView>,
}

fn row(mapping: &PortMapping) -> Row<'static> {
    Row::new([
        mapping
            .container_port
            .map_or_else(|| "N/A".to_owned(), |port| port.to_string()),
        mapping
            .host_port
            .map_or_else(|| "dynamic".to_owned(), |port| port.to_string()),
        mapping.protocol.clone().unwrap_or_else(|| "tcp".to_owned()),
    ])
}

impl PortsScreen {
    pub(crate) fn new(id: ScreenId, container: ContainerDefinition) -> Self {
        let rows: Vec<Row<'static>> = port_mappings(&container).iter().map(row).collect();
        let view = (!rows.is_empty()).then(|| {
            TableView::new(
                vec!["Container", "Host", "Protocol"],
                vec![
                    Constraint::Length(10),
                    Constraint::Length(8),
                    Constraint::Min(0),
                ],
                rows,
            )
        });
        let name = container.name;
        Self {
            id,
            title: format!("{name} ports"),
            empty_text: format!("No port mappings configured for container '{name}'"),
            view,
        }
    }
}

impl Screen for PortsScreen {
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

    use ratatui::crossterm::event::KeyCode;

    use super::*;
    use crate::app::screen::Nav;
    use crate::ui::testing::{key, render, test_context};

    fn mapping(
        container_port: Option<i32>,
        host_port: Option<i32>,
        protocol: Option<&str>,
    ) -> PortMapping {
        PortMapping {
            container_port,
            host_port,
            protocol: protocol.map(str::to_owned),
            name: None,
            app_protocol: None,
            container_port_range: None,
        }
    }

    fn container(port_mappings: Vec<PortMapping>) -> ContainerDefinition {
        ContainerDefinition {
            name: "web".to_owned(),
            image: "web:latest".to_owned(),
            cpu: None,
            memory: None,
            memory_reservation: None,
            environment: BTreeMap::new(),
            secrets: BTreeMap::new(),
            port_mappings,
            mount_points: Vec::new(),
            command: None,
            entry_point: None,
            log_driver: None,
            log_options: BTreeMap::new(),
        }
    }

    fn screen(port_mappings: Vec<PortMapping>) -> PortsScreen {
        PortsScreen::new(ScreenId::next(), container(port_mappings))
    }

    fn ready() -> PortsScreen {
        screen(vec![
            mapping(Some(80), Some(8080), Some("tcp")),
            mapping(Some(53), None, Some("udp")),
            mapping(None, Some(9000), None),
        ])
    }

    #[test]
    fn entering_sends_no_request_and_is_not_busy() {
        let mut screen = ready();
        assert_eq!(screen.on_enter(&test_context()).len(), 0);
        assert!(!screen.is_busy());
    }

    #[test]
    fn rows_keep_order_and_fill_python_defaults() {
        let text = render(&mut ready(), 80, 24);
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(
            lines[1].split_whitespace().collect::<Vec<_>>(),
            ["80", "8080", "tcp"]
        );
        assert_eq!(
            lines[2].split_whitespace().collect::<Vec<_>>(),
            ["53", "dynamic", "udp"]
        );
        assert_eq!(
            lines[3].split_whitespace().collect::<Vec<_>>(),
            ["N/A", "9000", "tcp"]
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
        let mut screen = screen(Vec::new());
        let outcome = screen.on_key(key(KeyCode::Down), &test_context());
        assert!(matches!(outcome.nav, Nav::Stay));
    }

    #[test]
    fn the_title_names_the_container() {
        assert_eq!(ready().title(), "web ports");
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
        insta::assert_snapshot!(render(&mut screen(Vec::new()), 80, 24));
    }

    #[test]
    fn renders_empty_at_20x5() {
        insta::assert_snapshot!(render(&mut screen(Vec::new()), 20, 5));
    }
}
