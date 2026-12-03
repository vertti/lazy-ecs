#![expect(
    dead_code,
    reason = "the stub screens are constructed by the wave 2 screens"
)]

macro_rules! stub_screen {
    ($name:ident, $label:literal, ($($arg:ident: $ty:ty),*), $title:expr) => {
        pub(crate) struct $name {
            id: $crate::app::ScreenId,
            title: String,
        }

        impl $name {
            pub(crate) fn new(id: $crate::app::ScreenId, $($arg: $ty),*) -> Self {
                Self { id, title: $title }
            }
        }

        impl $crate::app::Screen for $name {
            fn id(&self) -> $crate::app::ScreenId {
                self.id
            }

            fn title(&self) -> String {
                self.title.clone()
            }

            fn hints(&self) -> Vec<$crate::app::Hint> {
                Vec::new()
            }

            fn is_busy(&self) -> bool {
                false
            }

            fn on_enter(&mut self, _ctx: &$crate::app::Context) -> Vec<$crate::app::Effect> {
                Vec::new()
            }

            fn on_key(
                &mut self,
                _key: ratatui::crossterm::event::KeyEvent,
                _ctx: &$crate::app::Context,
            ) -> $crate::app::Outcome {
                $crate::app::Outcome::default()
            }

            fn on_response(
                &mut self,
                _response: $crate::app::Response,
                _ctx: &$crate::app::Context,
            ) -> $crate::app::Outcome {
                $crate::app::Outcome::default()
            }

            fn draw(
                &mut self,
                frame: &mut ratatui::Frame<'_>,
                area: ratatui::layout::Rect,
                _ctx: &$crate::app::Context,
            ) {
                let text = concat!($label, ": not implemented yet");
                frame.render_widget(ratatui::widgets::Paragraph::new(text), area);
            }
        }
    };
}

pub(crate) mod cluster;
pub(crate) mod clusters;
pub(crate) mod compare;
pub(crate) mod env;
pub(crate) mod events;
pub(crate) mod history;
pub(crate) mod logs;
pub(crate) mod metrics;
pub(crate) mod ports;
pub(crate) mod secrets;
pub(crate) mod service;
pub(crate) mod task;
pub(crate) mod volumes;

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use lazy_ecs_core::taskdef::{ContainerDefinition, TaskDefinition};

    use super::*;
    use crate::app::{Screen, ScreenId};
    use crate::ui::testing::render;

    fn container() -> ContainerDefinition {
        ContainerDefinition {
            name: "app".to_owned(),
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
            log_driver: None,
            log_options: BTreeMap::new(),
        }
    }

    fn definition() -> TaskDefinition {
        TaskDefinition {
            arn: "arn".to_owned(),
            family: "web".to_owned(),
            revision: 1,
            cpu: None,
            memory: None,
            containers: Vec::new(),
            volumes: Vec::new(),
        }
    }

    fn stubs() -> Vec<(&'static str, Box<dyn Screen>)> {
        let (c, s, t) = ("production", "web", "arn:t/c/abc");
        let (c, s, t) = (c.to_owned(), s.to_owned(), t.to_owned());
        let id = ScreenId::next;
        vec![
            (
                "Service",
                Box::new(service::ServiceScreen::new(id(), c.clone(), s.clone())),
            ),
            (
                "Task",
                Box::new(task::TaskScreen::new(id(), c.clone(), s.clone(), t.clone())),
            ),
            (
                "Events",
                Box::new(events::EventsScreen::new(id(), c.clone(), s.clone())),
            ),
            (
                "Metrics",
                Box::new(metrics::MetricsScreen::new(id(), c.clone(), s.clone())),
            ),
            (
                "History",
                Box::new(history::HistoryScreen::new(id(), c.clone(), s.clone())),
            ),
            (
                "Compare",
                Box::new(compare::CompareScreen::new(id(), definition())),
            ),
            ("Env", Box::new(env::EnvScreen::new(id(), container()))),
            (
                "Secrets",
                Box::new(secrets::SecretsScreen::new(id(), container())),
            ),
            (
                "Ports",
                Box::new(ports::PortsScreen::new(id(), container())),
            ),
            (
                "Volumes",
                Box::new(volumes::VolumesScreen::new(id(), container(), definition())),
            ),
            (
                "Logs",
                Box::new(logs::LogsScreen::new(id(), c, s, t, container())),
            ),
        ]
    }

    #[test]
    fn every_stub_draws_its_name_at_20x5() {
        for (name, mut screen) in stubs() {
            let rendered = render(screen.as_mut(), 20, 5);
            let expected = format!("{name}: not");
            assert!(rendered.starts_with(&expected), "{name}: {rendered}");
        }
    }
}
