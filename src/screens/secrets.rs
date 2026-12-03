use lazy_ecs_core::container::{SecretRow, secrets};
use lazy_ecs_core::taskdef::ContainerDefinition;
use ratatui::Frame;
use ratatui::crossterm::event::KeyEvent;
use ratatui::layout::{Constraint, Rect};
use ratatui::text::Line;
use ratatui::widgets::{Paragraph, Row, Wrap};

use crate::app::{Context, Effect, Hint, Outcome, Response, Screen, ScreenId};
use crate::ui::chrome::hint;
use crate::ui::table_view::TableView;
use crate::ui::theme;

pub(crate) struct SecretsScreen {
    id: ScreenId,
    title: String,
    empty_text: String,
    view: Option<TableView>,
}

fn row(secret: &SecretRow<'_>) -> Row<'static> {
    Row::new([
        secret.name.to_owned(),
        secret
            .source
            .map_or_else(String::new, |source| source.label().to_owned()),
        secret.display_name.clone(),
    ])
}

impl SecretsScreen {
    pub(crate) fn new(id: ScreenId, container: ContainerDefinition) -> Self {
        let rows: Vec<Row<'static>> = secrets(&container).iter().map(row).collect();
        let view = (!rows.is_empty()).then(|| {
            TableView::new(
                vec!["Name", "Source", "Reference"],
                vec![
                    Constraint::Percentage(30),
                    Constraint::Length(16),
                    Constraint::Min(0),
                ],
                rows,
            )
        });
        let name = container.name;
        Self {
            id,
            title: format!("{name} secrets"),
            empty_text: format!("No secrets configured for container '{name}'"),
            view,
        }
    }
}

impl Screen for SecretsScreen {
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

    fn container(secrets: &[(&str, &str)]) -> ContainerDefinition {
        ContainerDefinition {
            name: "web".to_owned(),
            image: "web:latest".to_owned(),
            cpu: None,
            memory: None,
            memory_reservation: None,
            environment: BTreeMap::new(),
            secrets: secrets
                .iter()
                .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
                .collect(),
            port_mappings: Vec::new(),
            mount_points: Vec::new(),
            command: None,
            entry_point: None,
            log_driver: None,
            log_options: BTreeMap::new(),
        }
    }

    fn screen(secrets: &[(&str, &str)]) -> SecretsScreen {
        SecretsScreen::new(ScreenId::next(), container(secrets))
    }

    fn ready() -> SecretsScreen {
        screen(&[
            (
                "DB_PASSWORD",
                "arn:aws:secretsmanager:us-east-1:123456789012:secret:prod/db-password-AbCdEf",
            ),
            (
                "API_TOKEN",
                "arn:aws:ssm:us-east-1:123456789012:parameter/prod/api-token",
            ),
            ("PLAIN", "some-reference"),
        ])
    }

    #[test]
    fn entering_sends_no_request_and_is_not_busy() {
        let mut screen = ready();
        assert_eq!(screen.on_enter(&test_context()).len(), 0);
        assert!(!screen.is_busy());
    }

    #[test]
    fn rows_are_sorted_and_show_source_and_reference_only() {
        let text = render(&mut ready(), 80, 24);
        let lines: Vec<&str> = text.lines().collect();
        assert!(lines[1].starts_with("API_TOKEN"));
        assert!(lines[1].contains("Parameter Store"));
        assert!(lines[1].ends_with("prod/api-token"));
        assert!(lines[2].starts_with("DB_PASSWORD"));
        assert!(lines[2].contains("Secrets Manager"));
        assert!(lines[3].starts_with("PLAIN"));
        assert!(lines[3].ends_with("some-reference"));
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
        let mut screen = screen(&[]);
        let outcome = screen.on_key(key(KeyCode::Down), &test_context());
        assert!(matches!(outcome.nav, Nav::Stay));
    }

    #[test]
    fn the_title_names_the_container() {
        assert_eq!(ready().title(), "web secrets");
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
        insta::assert_snapshot!(render(&mut screen(&[]), 80, 24));
    }

    #[test]
    fn renders_empty_at_20x5() {
        insta::assert_snapshot!(render(&mut screen(&[]), 20, 5));
    }
}
