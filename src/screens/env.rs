use lazy_ecs_core::container::environment_variables;
use lazy_ecs_core::taskdef::ContainerDefinition;
use ratatui::Frame;
use ratatui::crossterm::event::KeyEvent;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Wrap};

use crate::app::{Context, Effect, Hint, Outcome, Response, Screen, ScreenId};
use crate::ui::chrome::hint;
use crate::ui::text_view::TextView;
use crate::ui::theme;

pub(crate) struct EnvScreen {
    id: ScreenId,
    title: String,
    empty_text: String,
    view: TextView,
    is_empty: bool,
}

fn printable(text: &str) -> String {
    text.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect()
}

fn variable_lines(name: &str, value: &str) -> Vec<Line<'static>> {
    let mut parts = value.split('\n');
    let first = parts.next().unwrap_or_default();
    let head = Line::from(vec![
        Span::styled(printable(name), theme::HEADER),
        Span::raw(format!("={}", printable(first))),
    ]);
    std::iter::once(head)
        .chain(parts.map(|part| Line::from(printable(part))))
        .collect()
}

impl EnvScreen {
    pub(crate) fn new(id: ScreenId, container: ContainerDefinition) -> Self {
        let lines: Vec<Line<'static>> = environment_variables(&container)
            .into_iter()
            .flat_map(|(name, value)| variable_lines(name, value))
            .collect();
        let name = container.name;
        Self {
            id,
            title: format!("{name} environment"),
            empty_text: format!("No environment variables found for container '{name}'"),
            is_empty: lines.is_empty(),
            view: TextView::new(lines),
        }
    }
}

impl Screen for EnvScreen {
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
        self.view.on_key(key);
        Outcome::default()
    }

    fn on_response(&mut self, _response: Response, _ctx: &Context) -> Outcome {
        Outcome::default()
    }

    fn draw(&mut self, frame: &mut Frame<'_>, area: Rect, _ctx: &Context) {
        if self.is_empty {
            let text = Paragraph::new(Line::styled(self.empty_text.clone(), theme::STATUS))
                .wrap(Wrap { trim: false });
            frame.render_widget(text, area);
        } else {
            self.view.draw(frame, area);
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

    fn container(env: &[(&str, &str)]) -> ContainerDefinition {
        ContainerDefinition {
            name: "web".to_owned(),
            image: "web:latest".to_owned(),
            cpu: None,
            memory: None,
            memory_reservation: None,
            environment: env
                .iter()
                .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
                .collect(),
            secrets: BTreeMap::new(),
            port_mappings: Vec::new(),
            mount_points: Vec::new(),
            command: None,
            entry_point: None,
            log_driver: None,
            log_options: BTreeMap::new(),
        }
    }

    fn screen(env: &[(&str, &str)]) -> EnvScreen {
        EnvScreen::new(ScreenId::next(), container(env))
    }

    fn ready() -> EnvScreen {
        screen(&[
            ("ZONE", "eu-west-1"),
            (
                "DATABASE_URL",
                "postgres://db.internal:5432/app?sslmode=require&application_name=web-service-with-a-long-name",
            ),
            ("API_KEY", "line one\nline two\tend"),
        ])
    }

    #[test]
    fn entering_sends_no_request_and_is_not_busy() {
        let mut screen = ready();
        assert_eq!(screen.on_enter(&test_context()).len(), 0);
        assert!(!screen.is_busy());
    }

    #[test]
    fn variables_are_sorted_by_name() {
        let text = render(&mut ready(), 80, 24);
        let api = text.find("API_KEY=").expect("API_KEY");
        let database = text.find("DATABASE_URL=").expect("DATABASE_URL");
        let zone = text.find("ZONE=").expect("ZONE");
        assert!(api < database && database < zone);
    }

    #[test]
    fn a_multi_line_value_becomes_several_lines_and_tabs_become_spaces() {
        let text = render(&mut ready(), 80, 24);
        assert!(text.contains("API_KEY=line one\nline two end"));
    }

    #[test]
    fn the_name_is_bold() {
        let lines = variable_lines("A", "b");
        assert_eq!(lines[0].spans[0].style, theme::HEADER);
        assert_eq!(lines[0].spans[1].content, "=b");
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
    fn the_title_names_the_container() {
        assert_eq!(ready().title(), "web environment");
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
