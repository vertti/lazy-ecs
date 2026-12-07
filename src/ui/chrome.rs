use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Clear, Paragraph, Wrap};

use super::theme;
use crate::app::{Hint, Model};

const SPINNER: [&str; 4] = ["|", "/", "-", "\\"];
const MAX_STATUS_ROWS: usize = 3;

pub(crate) const fn hint(key: &'static str, label: &'static str) -> Hint {
    Hint { key, label }
}

const GLOBAL_HINTS: [Hint; 3] = [hint("?", "help"), hint("b", "back"), hint("q", "quit")];

const HELP_KEYS: [Hint; 6] = [
    hint("up/down j/k", "move"),
    hint("enter", "select"),
    hint("esc b", "back"),
    hint("q", "quit"),
    hint("ctrl-c", "quit from anywhere"),
    hint("?", "close this help"),
];

pub(crate) fn draw(frame: &mut Frame<'_>, model: &mut Model) {
    let statuses = status_paragraphs(model);
    let room = frame.area().height.saturating_sub(2);
    let status_rows = fit_status_rows(wanted_rows(&statuses, frame.area().width), room);
    let [header, body, status_area, footer] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Min(0),
        Constraint::Length(status_rows.iter().sum()),
        Constraint::Length(1),
    ])
    .areas(frame.area());
    draw_header(frame, header, model);
    if let Some(screen) = model.screens.last_mut() {
        screen.draw(frame, body, &model.context);
    }
    let status_areas = Layout::vertical(status_rows.into_iter().map(Constraint::Length));
    for (status, area) in statuses
        .into_iter()
        .zip(status_areas.split(status_area).iter())
    {
        frame.render_widget(status, *area);
    }
    draw_footer(frame, footer, model);
    if model.help {
        draw_help(frame, body, model);
    }
}

fn draw_header(frame: &mut Frame<'_>, area: Rect, model: &Model) {
    let left = breadcrumb_line(model);
    let [left_area, right_area] = Layout::horizontal([
        Constraint::Length(u16::try_from(left.width().saturating_add(1)).unwrap_or(u16::MAX)),
        Constraint::Min(0),
    ])
    .areas(area);
    frame.render_widget(Paragraph::new(left), left_area);
    let right = Line::styled(context_text(model), theme::DIM).right_aligned();
    frame.render_widget(Paragraph::new(right), right_area);
}

fn breadcrumb_line(model: &Model) -> Line<'static> {
    let titles: Vec<String> = model.screens.iter().map(|screen| screen.title()).collect();
    let mut spans = vec![Span::styled(titles.join(" > "), theme::HEADER)];
    if model.is_busy() {
        let frame_index = usize::try_from(model.tick)
            .ok()
            .and_then(|tick| tick.checked_rem(SPINNER.len()));
        let symbol = frame_index
            .and_then(|index| SPINNER.get(index))
            .copied()
            .unwrap_or("");
        spans.push(Span::styled(format!(" {symbol}"), theme::KEY_HINT));
    }
    Line::from(spans)
}

fn context_text(model: &Model) -> String {
    let context = &model.context;
    let mut parts = vec![context.profile_label.clone(), context.region.clone()];
    parts.extend(context.account_id.clone());
    parts.join("  ")
}

fn status_paragraphs(model: &Model) -> Vec<Paragraph<'static>> {
    let messages = model.status.iter().flat_map(|status| status.lines());
    messages
        .map(|message| {
            Paragraph::new(Line::styled(message.to_owned(), theme::STATUS))
                .wrap(Wrap { trim: false })
        })
        .collect()
}

fn wanted_rows(statuses: &[Paragraph<'_>], width: u16) -> Vec<u16> {
    let rows = |status: &Paragraph<'_>| status.line_count(width).min(MAX_STATUS_ROWS);
    statuses
        .iter()
        .map(|status| u16::try_from(rows(status)).unwrap_or(u16::MAX))
        .collect()
}

// Older messages give up rows first: down to one row each, then to none.
fn fit_status_rows(mut rows: Vec<u16>, room: u16) -> Vec<u16> {
    let mut excess = rows.iter().sum::<u16>().saturating_sub(room);
    for floor in [1, 0] {
        for row in &mut rows {
            let cut = row.saturating_sub(floor).min(excess);
            *row = row.saturating_sub(cut);
            excess = excess.saturating_sub(cut);
        }
    }
    rows
}

fn hint_spans(hints: &[Hint]) -> Vec<Span<'static>> {
    let mut spans = Vec::new();
    for hint in hints {
        spans.push(Span::styled(hint.key, theme::KEY_HINT));
        spans.push(Span::raw(format!(" {}  ", hint.label)));
    }
    spans
}

fn top_hints(model: &Model) -> Vec<Hint> {
    model
        .screens
        .last()
        .map_or_else(Vec::new, |screen| screen.hints())
}

fn hints_width(hints: &[Hint]) -> usize {
    hint_spans(hints).iter().map(Span::width).sum()
}

pub(crate) fn footer_hints(mut screen: Vec<Hint>, width: u16) -> Vec<Hint> {
    // The two spaces after the last hint may hang off the edge.
    let room = usize::from(width)
        .saturating_add(2)
        .saturating_sub(hints_width(&GLOBAL_HINTS));
    while hints_width(&screen) > room {
        screen.pop();
    }
    screen.extend(GLOBAL_HINTS);
    screen
}

fn draw_footer(frame: &mut Frame<'_>, area: Rect, model: &Model) {
    let typing = model
        .screens
        .last()
        .is_some_and(|screen| screen.wants_text_input());
    let hints = if typing {
        top_hints(model)
    } else {
        footer_hints(top_hints(model), area.width)
    };
    frame.render_widget(Paragraph::new(Line::from(hint_spans(&hints))), area);
}

fn draw_help(frame: &mut Frame<'_>, area: Rect, model: &Model) {
    let screen_hints = top_hints(model);
    let mut lines = vec![Line::styled("Keys", theme::HEADER)];
    lines.extend(HELP_KEYS.iter().map(help_line));
    if !screen_hints.is_empty() {
        lines.push(Line::default());
        lines.push(Line::styled("On this screen", theme::HEADER));
        lines.extend(screen_hints.iter().map(help_line));
    }
    let height = u16::try_from(lines.len().saturating_add(2)).unwrap_or(u16::MAX);
    let popup = area.centered(Constraint::Max(48), Constraint::Max(height));
    frame.render_widget(Clear, popup);
    let block = Block::bordered().title(" Help ");
    frame.render_widget(Paragraph::new(lines).block(block), popup);
}

fn help_line(hint: &Hint) -> Line<'static> {
    Line::from(vec![
        Span::styled(format!("{:<12}", hint.key), theme::KEY_HINT),
        Span::raw(hint.label),
    ])
}

#[cfg(test)]
mod tests {
    use lazy_ecs_core::arn::Cluster;
    use ratatui::crossterm::event::KeyCode;

    use super::*;
    use crate::app::{Msg, Response, ScreenId, update};
    use crate::screens::clusters::ClustersScreen;
    use crate::ui::testing::{key, render_frame, test_context};

    fn model() -> Model {
        let root = Box::new(ClustersScreen::new(ScreenId::next()));
        Model::start(test_context(), root).0
    }

    fn clusters_response(arn_account: &str) -> Response {
        let clusters = ["production", "staging"]
            .iter()
            .map(|name| Cluster {
                arn: format!("arn:aws:ecs:eu-west-1:{arn_account}:cluster/{name}"),
                name: (*name).to_owned(),
            })
            .collect();
        Response::Clusters(Ok(clusters))
    }

    fn deliver(model: &mut Model, response: Response) {
        let origin = model.screens.first().map(|screen| screen.id()).unwrap();
        update(model, Msg::Aws { origin, response });
    }

    fn loaded_model() -> Model {
        let mut model = model();
        deliver(&mut model, clusters_response("123456789012"));
        model
    }

    fn key_msg(code: KeyCode) -> Msg {
        Msg::Key(key(code))
    }

    fn render(model: &mut Model, width: u16, height: u16) -> String {
        render_frame(width, height, |frame| draw(frame, model))
    }

    #[test]
    fn loading_shows_the_spinner_and_it_advances_with_the_tick() {
        let mut model = model();
        let first = render(&mut model, 80, 4);
        update(&mut model, Msg::Tick);
        let second = render(&mut model, 80, 4);
        assert_ne!(first.lines().next(), second.lines().next());
        insta::assert_snapshot!("loading_80x24", first);
    }

    #[test]
    fn the_spinner_stops_when_nothing_is_loading() {
        let mut model = loaded_model();
        let first = render(&mut model, 80, 4);
        update(&mut model, Msg::Tick);
        assert_eq!(first, render(&mut model, 80, 4));
    }

    #[test]
    fn ready_shows_breadcrumb_context_and_hints() {
        let mut model = loaded_model();
        insta::assert_snapshot!("ready_80x24", render(&mut model, 80, 24));
        insta::assert_snapshot!("ready_20x5", render(&mut model, 20, 5));
    }

    #[test]
    fn the_breadcrumb_lists_every_screen() {
        let mut model = loaded_model();
        update(&mut model, key_msg(KeyCode::Enter));
        assert!(render(&mut model, 80, 3).starts_with("lazy-ecs > production"));
    }

    #[test]
    fn the_account_comes_from_the_first_cluster_arn() {
        let mut model = loaded_model();
        model.context.account_id = None;
        deliver(&mut model, clusters_response("999999999999"));
        assert_eq!(model.context.account_id.as_deref(), Some("999999999999"));
        assert!(render(&mut model, 80, 2).contains("999999999999"));
    }

    #[test]
    fn a_status_line_takes_a_row_above_the_footer() {
        let mut model = loaded_model();
        model.status = Some("Opening https://example.com".to_owned());
        insta::assert_snapshot!("status_80x24", render(&mut model, 80, 6));
    }

    #[test]
    fn a_long_status_wraps_so_its_end_stays_visible() {
        let mut model = loaded_model();
        model.status = Some(format!(
            "Failed to stop task: {} end-of-message",
            "x".repeat(100)
        ));
        let rendered = render(&mut model, 80, 8);
        assert!(rendered.contains("end-of-message"), "{rendered}");
        assert!(rendered.contains("q quit"), "{rendered}");
    }

    #[test]
    fn a_status_of_two_messages_shows_one_per_row() {
        let mut model = loaded_model();
        model.status = Some("first message\nsecond message".to_owned());
        let rendered = render(&mut model, 80, 8);
        let rows: Vec<&str> = rendered
            .lines()
            .filter(|line| line.contains("message"))
            .map(str::trim)
            .collect();
        assert_eq!(rows, ["first message", "second message"], "{rendered}");
    }

    #[test]
    fn a_late_result_stays_visible_under_a_long_status() {
        let mut model = loaded_model();
        model.status = Some(format!(
            "Failed to trigger a deployment: {}\nStop requested for task fedcba98",
            "AccessDenied ".repeat(40)
        ));
        for (width, height) in [(20, 5), (40, 8), (80, 24)] {
            let rendered = render(&mut model, width, height);
            assert!(rendered.contains("Failed to trigger"), "{rendered}");
            assert!(rendered.contains("fedcba98"), "{rendered}");
            let footer = rendered.lines().last().unwrap_or_default();
            assert!(footer.contains("? help"), "{rendered}");
        }
    }

    #[test]
    fn the_newest_results_win_when_there_are_more_than_rows() {
        let mut model = loaded_model();
        model.status = Some("first\nsecond\nthird\nfourth".to_owned());
        let rendered = render(&mut model, 20, 5);
        let rows: Vec<&str> = rendered.lines().map(str::trim).collect();
        assert_eq!(
            rows.get(1..4),
            Some(["second", "third", "fourth"].as_slice())
        );
        assert!(rows.last().is_some_and(|row| row.contains("? help")));
    }

    #[test]
    fn a_status_takes_at_most_three_rows() {
        let mut model = loaded_model();
        model.status = Some("word ".repeat(200));
        let rendered = render(&mut model, 40, 10);
        let rows = rendered.lines().filter(|line| line.contains("word"));
        assert_eq!(rows.count(), 3, "{rendered}");
        let footer = rendered.lines().last().unwrap_or_default();
        assert!(footer.contains("? help"), "{rendered}");
    }

    #[test]
    fn help_lists_global_keys_and_the_screen_hints() {
        let mut model = loaded_model();
        update(&mut model, key_msg(KeyCode::Char('?')));
        insta::assert_snapshot!("help_80x24", render(&mut model, 80, 24));
        insta::assert_snapshot!("help_20x5", render(&mut model, 20, 5));
    }

    fn keys(hints: &[Hint]) -> Vec<&'static str> {
        hints.iter().map(|hint| hint.key).collect()
    }

    #[test]
    fn the_footer_keeps_every_hint_that_fits() {
        let screen = vec![hint("enter", "open"), hint("/", "filter")];
        assert_eq!(
            keys(&footer_hints(screen, 80)),
            ["enter", "/", "?", "b", "q"]
        );
    }

    #[test]
    fn the_footer_drops_screen_hints_from_the_end_to_keep_help_back_and_quit() {
        let screen = vec![
            hint("enter", "open"),
            hint("/", "filter"),
            hint("e", "events"),
            hint("m", "metrics"),
            hint("h", "history"),
            hint("o", "console"),
            hint("f", "deploy"),
            hint("r", "reload"),
        ];
        assert_eq!(
            keys(&footer_hints(screen, 80)),
            ["enter", "/", "e", "m", "h", "?", "b", "q"]
        );
    }

    #[test]
    fn the_last_hint_may_end_in_the_last_column() {
        let screen = vec![hint("enter", "open")];
        assert_eq!(
            keys(&footer_hints(screen.clone(), 34)),
            ["enter", "?", "b", "q"]
        );
        assert_eq!(keys(&footer_hints(screen, 33)), ["?", "b", "q"]);
    }

    #[test]
    fn a_footer_narrower_than_help_back_and_quit_shows_only_those() {
        let screen = vec![hint("enter", "open")];
        assert_eq!(keys(&footer_hints(screen, 0)), ["?", "b", "q"]);
    }

    #[test]
    fn a_narrow_footer_ends_with_help_back_and_quit() {
        let mut model = loaded_model();
        let rendered = render(&mut model, 50, 4);
        assert_eq!(
            rendered.lines().last().map(str::trim_end),
            Some("enter open  / filter  ? help  b back  q quit")
        );
    }

    #[test]
    fn a_focused_filter_shows_its_own_keys_and_no_global_ones() {
        let mut model = loaded_model();
        update(&mut model, key_msg(KeyCode::Char('/')));
        let rendered = render(&mut model, 80, 4);
        assert_eq!(
            rendered.lines().last().map(str::trim_end),
            Some("enter apply  esc clear")
        );
    }

    #[test]
    fn renders_without_panicking_in_tiny_areas() {
        let mut model = loaded_model();
        model.status = Some("status".to_owned());
        model.help = true;
        for (width, height) in [(1, 1), (2, 1), (1, 2), (20, 1), (3, 3), (200, 1)] {
            render(&mut model, width, height);
        }
    }
}
