use ratatui::Frame;
use ratatui::crossterm::event::KeyEvent;
use ratatui::layout::Rect;
use ratatui::text::Line;

use super::cluster::ClusterScreen;
use crate::app::{Context, Effect, Hint, Outcome, Request, Response, Screen, ScreenId};
use crate::ui::chrome::hint;
use crate::ui::list_page::{ListPage, PageEvent};
use crate::ui::menu::{FILTER_HINTS, Heading, Item, Menu};

pub(crate) struct ClustersScreen {
    id: ScreenId,
    page: ListPage<String>,
}

impl ClustersScreen {
    pub(crate) fn new(id: ScreenId) -> Self {
        let menu = Menu::new(
            Heading::Counted("Clusters"),
            "No ECS clusters found",
            Vec::new(),
        );
        Self {
            id,
            page: ListPage::new(menu),
        }
    }

    fn request(&mut self) -> Vec<Effect> {
        self.page.start_loading();
        vec![Effect::Aws {
            origin: self.id,
            request: Request::Clusters,
        }]
    }
}

impl Screen for ClustersScreen {
    fn id(&self) -> ScreenId {
        self.id
    }

    fn title(&self) -> String {
        "lazy-ecs".to_owned()
    }

    fn hints(&self) -> Vec<Hint> {
        if self.wants_text_input() {
            return FILTER_HINTS.to_vec();
        }
        vec![
            hint("enter", "open"),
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
            Some(PageEvent::Chosen(cluster)) => {
                Outcome::push(Box::new(ClusterScreen::new(ScreenId::next(), cluster)))
            }
            Some(PageEvent::Reload) => Outcome::effects(self.request()),
            None => Outcome::default(),
        }
    }

    fn on_response(&mut self, response: Response, _ctx: &Context) -> Outcome {
        match response {
            Response::Clusters(Ok(clusters)) => {
                let items = clusters
                    .into_iter()
                    .map(|cluster| Item {
                        label: Line::from(cluster.name.clone()),
                        value: cluster.name,
                    })
                    .collect();
                self.page.ready(items);
            }
            Response::Clusters(Err(err)) => self.page.failed(err.message),
            _ => {}
        }
        Outcome::default()
    }

    fn draw(&mut self, frame: &mut Frame<'_>, area: Rect, _ctx: &Context) {
        self.page.draw(frame, area);
    }
}

#[cfg(test)]
mod tests {
    use lazy_ecs_core::arn::Cluster;
    use lazy_ecs_core::error::{AwsError, AwsErrorKind};
    use lazy_ecs_core::service::Service;

    use super::*;
    use crate::app::screen::Nav;
    use ratatui::crossterm::event::KeyCode;

    use crate::ui::load::Load;
    use crate::ui::testing::{key, render, test_context};

    fn cluster(name: &str) -> Cluster {
        Cluster {
            arn: format!("arn:aws:ecs:eu-west-1:123456789012:cluster/{name}"),
            name: name.to_owned(),
        }
    }

    fn loaded(names: &[&str]) -> ClustersScreen {
        let mut screen = ClustersScreen::new(ScreenId::next());
        screen.on_enter(&test_context());
        let clusters = names.iter().map(|name| cluster(name)).collect();
        screen.on_response(Response::Clusters(Ok(clusters)), &test_context());
        screen
    }

    fn failed() -> ClustersScreen {
        let mut screen = ClustersScreen::new(ScreenId::next());
        let err = AwsError::new(
            "ListClusters",
            AwsErrorKind::AccessDenied,
            "AccessDeniedException: not allowed to list clusters",
        );
        screen.on_response(Response::Clusters(Err(err)), &test_context());
        screen
    }

    fn press(screen: &mut ClustersScreen, code: KeyCode) -> Outcome {
        screen.on_key(key(code), &test_context())
    }

    fn pushed_title(outcome: Outcome) -> Option<String> {
        match outcome.nav {
            Nav::Push(screen) => Some(screen.title()),
            Nav::Stay => None,
        }
    }

    #[test]
    fn entering_requests_the_clusters_and_is_busy() {
        let mut screen = ClustersScreen::new(ScreenId::next());
        let effects = screen.on_enter(&test_context());
        assert_eq!(
            effects,
            vec![Effect::Aws {
                origin: screen.id(),
                request: Request::Clusters
            }]
        );
        assert!(screen.is_busy());
        assert_eq!(screen.title(), "lazy-ecs");
    }

    #[test]
    fn a_response_makes_it_ready_and_idle() {
        let screen = loaded(&["a"]);
        assert!(!screen.is_busy());
        assert_eq!(screen.page.load(), &Load::Ready(()));
    }

    #[test]
    fn an_error_response_shows_the_aws_message() {
        let screen = failed();
        assert_eq!(
            screen.page.load(),
            &Load::Failed("AccessDeniedException: not allowed to list clusters".to_owned())
        );
        assert!(!screen.is_busy());
    }

    #[test]
    fn responses_for_other_requests_are_ignored() {
        let mut screen = ClustersScreen::new(ScreenId::next());
        let other = Response::Services(Ok(Vec::<Service>::new()));
        let outcome = screen.on_response(other, &test_context());
        assert!(matches!(outcome.nav, Nav::Stay));
        assert_eq!(screen.page.load(), &Load::Loading);
    }

    #[test]
    fn enter_pushes_the_cluster_screen_for_the_selected_name() {
        let mut screen = loaded(&["staging", "production"]);
        press(&mut screen, KeyCode::Down);
        let outcome = press(&mut screen, KeyCode::Enter);
        assert_eq!(pushed_title(outcome), Some("production".to_owned()));
    }

    #[test]
    fn clusters_keep_the_order_aws_returns() {
        let mut screen = loaded(&["zeta", "alpha"]);
        let outcome = press(&mut screen, KeyCode::Enter);
        assert_eq!(pushed_title(outcome), Some("zeta".to_owned()));
    }

    #[test]
    fn r_reloads_from_ready_and_from_failed() {
        for mut screen in [loaded(&["a"]), failed()] {
            let outcome = press(&mut screen, KeyCode::Char('r'));
            assert_eq!(
                outcome.effects,
                vec![Effect::Aws {
                    origin: screen.id(),
                    request: Request::Clusters
                }]
            );
            assert!(screen.is_busy());
        }
    }

    #[test]
    fn keys_do_nothing_while_loading() {
        let mut screen = ClustersScreen::new(ScreenId::next());
        for code in [KeyCode::Char('r'), KeyCode::Enter, KeyCode::Down] {
            let outcome = press(&mut screen, code);
            assert!(outcome.effects.is_empty(), "{code:?}");
            assert!(matches!(outcome.nav, Nav::Stay), "{code:?}");
        }
    }

    #[test]
    fn enter_does_nothing_in_the_failed_state() {
        let mut screen = failed();
        let outcome = press(&mut screen, KeyCode::Enter);
        assert!(matches!(outcome.nav, Nav::Stay));
    }

    #[test]
    fn enter_with_no_clusters_does_nothing() {
        let mut screen = loaded(&[]);
        assert!(matches!(press(&mut screen, KeyCode::Enter).nav, Nav::Stay));
    }

    #[test]
    fn the_hints_are_the_filter_keys_while_the_filter_has_focus() {
        let mut screen = loaded(&["prod", "staging"]);
        press(&mut screen, KeyCode::Char('/'));
        assert_eq!(screen.hints(), FILTER_HINTS);
        press(&mut screen, KeyCode::Enter);
        assert_ne!(screen.hints(), FILTER_HINTS);
    }

    #[test]
    fn slash_focuses_the_filter_and_r_is_typed_into_it() {
        let mut screen = loaded(&["prod", "staging"]);
        press(&mut screen, KeyCode::Char('/'));
        assert!(screen.wants_text_input());
        let outcome = press(&mut screen, KeyCode::Char('r'));
        assert_eq!(outcome.effects, Vec::new());
        assert!(!screen.is_busy());
        press(&mut screen, KeyCode::Esc);
        assert!(!screen.wants_text_input());
    }

    #[test]
    fn a_filter_narrows_what_enter_opens() {
        let mut screen = loaded(&["prod", "staging"]);
        press(&mut screen, KeyCode::Char('/'));
        for c in "stag".chars() {
            press(&mut screen, KeyCode::Char(c));
        }
        press(&mut screen, KeyCode::Enter);
        let outcome = press(&mut screen, KeyCode::Enter);
        assert_eq!(pushed_title(outcome), Some("staging".to_owned()));
    }

    #[test]
    fn a_reload_keeps_the_selected_cluster() {
        let mut screen = loaded(&["a", "b", "c"]);
        press(&mut screen, KeyCode::Down);
        press(&mut screen, KeyCode::Char('r'));
        let clusters = ["c", "b", "a"].iter().map(|name| cluster(name)).collect();
        screen.on_response(Response::Clusters(Ok(clusters)), &test_context());
        let outcome = press(&mut screen, KeyCode::Enter);
        assert_eq!(pushed_title(outcome), Some("b".to_owned()));
    }

    #[test]
    fn loading_snapshots() {
        let mut screen = ClustersScreen::new(ScreenId::next());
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
        let mut screen = loaded(&[]);
        insta::assert_snapshot!("empty_80x24", render(&mut screen, 80, 24));
        insta::assert_snapshot!("empty_24x5", render(&mut screen, 24, 5));
        let tiny = render(&mut screen, 20, 5);
        assert!(tiny.contains("No ECS clusters"), "{tiny}");
        assert!(!tiny.contains('>'), "{tiny}");
    }

    #[test]
    fn ready_snapshots() {
        let mut screen = loaded(&["production", "staging", "dev-sandbox"]);
        insta::assert_snapshot!("ready_80x24", render(&mut screen, 80, 24));
        insta::assert_snapshot!("ready_20x5", render(&mut screen, 20, 5));
    }

    #[test]
    fn filtered_snapshot() {
        let mut screen = loaded(&["production", "staging", "dev-sandbox"]);
        press(&mut screen, KeyCode::Char('/'));
        for c in "ST".chars() {
            press(&mut screen, KeyCode::Char(c));
        }
        insta::assert_snapshot!(render(&mut screen, 80, 10));
    }
}
