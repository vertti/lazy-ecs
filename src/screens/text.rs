use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent};
use ratatui::layout::Rect;
use ratatui::text::Line;

use crate::app::{Context, Effect, Hint, Outcome, Request, Response, Screen, ScreenId};
use crate::ui::chrome::hint;
use crate::ui::load::{self, Load};
use crate::ui::text_view::TextView;

pub(crate) type Lines = Vec<Line<'static>>;

type Read = Box<dyn Fn(Response, &Context) -> Option<Result<Lines, String>>>;

struct Source {
    request: Request,
    read: Read,
}

pub(crate) struct TextScreen {
    id: ScreenId,
    title: String,
    source: Option<Source>,
    load: Load<TextView>,
}

impl TextScreen {
    pub(crate) fn fixed(id: ScreenId, title: String, lines: Lines) -> Self {
        Self {
            id,
            title,
            source: None,
            load: Load::Ready(TextView::new(lines)),
        }
    }

    /// `read` returns `None` for a response that does not answer `request`.
    pub(crate) fn loaded_by(
        id: ScreenId,
        title: String,
        request: Request,
        read: impl Fn(Response, &Context) -> Option<Result<Lines, String>> + 'static,
    ) -> Self {
        Self {
            id,
            title,
            source: Some(Source {
                request,
                read: Box::new(read),
            }),
            load: Load::Loading,
        }
    }

    fn request(&mut self) -> Vec<Effect> {
        let Some(source) = &self.source else {
            return Vec::new();
        };
        self.load = Load::Loading;
        vec![Effect::Aws {
            origin: self.id,
            request: source.request.clone(),
        }]
    }
}

impl Screen for TextScreen {
    fn id(&self) -> ScreenId {
        self.id
    }

    fn title(&self) -> String {
        self.title.clone()
    }

    fn hints(&self) -> Vec<Hint> {
        let scroll = hint("↑↓", "scroll");
        if self.source.is_some() {
            vec![scroll, hint("r", "reload")]
        } else {
            vec![scroll]
        }
    }

    fn is_busy(&self) -> bool {
        self.load.is_loading()
    }

    fn on_enter(&mut self, _ctx: &Context) -> Vec<Effect> {
        self.request()
    }

    fn on_key(&mut self, key: KeyEvent, _ctx: &Context) -> Outcome {
        if self.load.is_loading() {
            return Outcome::default();
        }
        if key.code == KeyCode::Char('r') {
            return Outcome::effects(self.request());
        }
        if let Load::Ready(view) = &mut self.load {
            view.on_key(key);
        }
        Outcome::default()
    }

    fn on_response(&mut self, response: Response, ctx: &Context) -> Outcome {
        let Some(source) = &self.source else {
            return Outcome::default();
        };
        match (source.read)(response, ctx) {
            Some(Ok(lines)) => self.load = Load::Ready(TextView::new(lines)),
            Some(Err(message)) => self.load = Load::Failed(message),
            None => {}
        }
        Outcome::default()
    }

    fn draw(&mut self, frame: &mut Frame<'_>, area: Rect, _ctx: &Context) {
        match &mut self.load {
            Load::Ready(view) => view.draw(frame, area),
            pending => load::draw_pending(frame, area, pending),
        }
    }
}

#[cfg(test)]
mod tests {
    use lazy_ecs_core::arn::Cluster;
    use lazy_ecs_core::error::{AwsError, AwsErrorKind};

    use super::*;
    use crate::ui::testing::{key, render, test_context};

    fn numbered(count: usize) -> Lines {
        (1..=count)
            .map(|n| Line::from(format!("line {n}")))
            .collect()
    }

    fn fixed() -> TextScreen {
        TextScreen::fixed(ScreenId::next(), "Fixed".to_owned(), numbered(30))
    }

    fn cluster_count() -> TextScreen {
        TextScreen::loaded_by(
            ScreenId::next(),
            "Count".to_owned(),
            Request::Clusters,
            |response, ctx| match response {
                Response::Clusters(Ok(clusters)) => Some(Ok(vec![Line::from(format!(
                    "{} clusters in {}",
                    clusters.len(),
                    ctx.region
                ))])),
                Response::Clusters(Err(err)) => Some(Err(err.message)),
                _ => None,
            },
        )
    }

    fn clusters(count: usize) -> Response {
        let cluster = Cluster {
            arn: "arn".to_owned(),
            name: "c".to_owned(),
        };
        Response::Clusters(Ok(vec![cluster; count]))
    }

    fn denied() -> Response {
        Response::Clusters(Err(AwsError::new(
            "ListClusters",
            AwsErrorKind::AccessDenied,
            "AccessDeniedException: no",
        )))
    }

    fn text(screen: &mut TextScreen) -> String {
        render(screen, 40, 5).trim_end().to_owned()
    }

    fn press(screen: &mut TextScreen, code: KeyCode) -> Vec<Effect> {
        screen.on_key(key(code), &test_context()).effects
    }

    fn the_request(screen: &TextScreen) -> Vec<Effect> {
        vec![Effect::Aws {
            origin: screen.id(),
            request: Request::Clusters,
        }]
    }

    #[test]
    fn a_fixed_screen_shows_its_lines_and_asks_for_nothing() {
        let mut screen = fixed();
        assert_eq!(screen.title(), "Fixed");
        assert_eq!(screen.on_enter(&test_context()), Vec::new());
        assert!(!screen.is_busy());
        assert_eq!(press(&mut screen, KeyCode::Char('r')), Vec::new());
        assert!(render(&mut screen, 40, 5).starts_with("line 1\nline 2"));
        assert_eq!(screen.hints(), vec![hint("↑↓", "scroll")]);
    }

    #[test]
    fn scroll_keys_move_the_text() {
        let mut screen = fixed();
        render(&mut screen, 40, 5);
        press(&mut screen, KeyCode::Down);
        assert!(render(&mut screen, 40, 5).starts_with("line 2\nline 3"));
    }

    #[test]
    fn entering_sends_the_request_and_shows_loading() {
        let mut screen = cluster_count();
        assert_eq!(screen.on_enter(&test_context()), the_request(&screen));
        assert!(screen.is_busy());
        assert_eq!(text(&mut screen), "Loading...");
        assert_eq!(
            screen.hints(),
            vec![hint("↑↓", "scroll"), hint("r", "reload")]
        );
    }

    #[test]
    fn keys_do_nothing_while_loading() {
        let mut screen = cluster_count();
        screen.on_enter(&test_context());
        assert_eq!(press(&mut screen, KeyCode::Char('r')), Vec::new());
        assert_eq!(press(&mut screen, KeyCode::Down), Vec::new());
        assert!(screen.is_busy());
    }

    #[test]
    fn an_answer_becomes_the_text() {
        let mut screen = cluster_count();
        screen.on_enter(&test_context());
        let outcome = screen.on_response(clusters(3), &test_context());
        assert_eq!(outcome.effects, Vec::new());
        assert!(!screen.is_busy());
        assert_eq!(text(&mut screen), "3 clusters in eu-west-1");
    }

    #[test]
    fn a_failed_answer_shows_the_message_and_r_asks_again() {
        let mut screen = cluster_count();
        screen.on_enter(&test_context());
        screen.on_response(denied(), &test_context());
        assert!(!screen.is_busy());
        assert_eq!(
            text(&mut screen),
            "AccessDeniedException: no\nPress r to retry"
        );
        assert_eq!(press(&mut screen, KeyCode::Down), Vec::new());
        assert_eq!(press(&mut screen, KeyCode::Char('r')), the_request(&screen));
        assert!(screen.is_busy());
    }

    #[test]
    fn r_reloads_a_ready_screen() {
        let mut screen = cluster_count();
        screen.on_enter(&test_context());
        screen.on_response(clusters(1), &test_context());
        assert_eq!(press(&mut screen, KeyCode::Char('r')), the_request(&screen));
        assert_eq!(text(&mut screen), "Loading...");
    }

    #[test]
    fn a_response_that_is_not_the_answer_is_ignored() {
        let mut screen = cluster_count();
        screen.on_enter(&test_context());
        screen.on_response(Response::LogGroups(Ok(Vec::new())), &test_context());
        assert!(screen.is_busy());
        let mut fixed = fixed();
        fixed.on_response(clusters(1), &test_context());
        assert!(render(&mut fixed, 40, 5).starts_with("line 1"));
    }

    #[test]
    fn a_response_that_is_not_the_answer_keeps_ready_and_failed_states() {
        let other = || Response::LogGroups(Ok(Vec::new()));
        let mut ready = TextScreen::loaded_by(
            ScreenId::next(),
            "Lines".to_owned(),
            Request::Clusters,
            |response, _ctx| matches!(response, Response::Clusters(_)).then(|| Ok(numbered(30))),
        );
        ready.on_enter(&test_context());
        ready.on_response(clusters(1), &test_context());
        render(&mut ready, 40, 5);
        press(&mut ready, KeyCode::Down);
        let outcome = ready.on_response(other(), &test_context());
        assert_eq!(outcome.effects, Vec::new());
        assert!(!ready.is_busy());
        assert!(render(&mut ready, 40, 5).starts_with("line 2\nline 3"));

        let mut failed = cluster_count();
        failed.on_enter(&test_context());
        failed.on_response(denied(), &test_context());
        failed.on_response(other(), &test_context());
        assert!(!failed.is_busy());
        assert!(text(&mut failed).starts_with("AccessDeniedException: no"));
    }

    #[test]
    fn renders_in_tiny_and_empty_areas() {
        for (width, height) in [(20, 5), (1, 1), (0, 0)] {
            render(&mut fixed(), width, height);
            render(&mut cluster_count(), width, height);
        }
    }
}
