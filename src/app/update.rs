use lazy_ecs_core::arn;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};

use super::effect::Effect;
use super::model::Model;
use super::msg::Msg;
use super::request::Response;
use super::screen::{Nav, Outcome, ScreenId};

pub(crate) fn update(model: &mut Model, msg: Msg) -> Vec<Effect> {
    let effects = match msg {
        Msg::Tick => {
            model.tick = model.tick.wrapping_add(1);
            Vec::new()
        }
        Msg::Status(text) => {
            model.status = Some(text);
            Vec::new()
        }
        Msg::Key(key) => on_key(model, key),
        Msg::Paste(text) => on_paste(model, &text),
        Msg::Aws { origin, response } => on_response(model, origin, response),
    };
    for effect in &effects {
        if let Effect::OpenUrl(url) = effect {
            model.status = Some(format!("Opening {url}"));
        }
    }
    effects
}

fn is_ctrl_c(key: KeyEvent) -> bool {
    key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL)
}

fn is_typing(model: &Model) -> bool {
    !model.help
        && model
            .screens
            .last()
            .is_some_and(|top| top.wants_text_input() && !top.has_dialog())
}

fn is_chord(key: KeyEvent) -> bool {
    key.modifiers
        .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT)
}

fn on_paste(model: &mut Model, text: &str) -> Vec<Effect> {
    let mut effects = Vec::new();
    for character in text.chars().filter(|character| !character.is_control()) {
        if !is_typing(model) {
            break;
        }
        let key = KeyEvent::new(KeyCode::Char(character), KeyModifiers::NONE);
        effects.extend(on_key(model, key));
    }
    effects
}

// A held key repeats only where that is harmless: moving, scrolling and typing.
fn may_repeat(model: &Model, key: KeyEvent) -> bool {
    match key.code {
        KeyCode::Up
        | KeyCode::Down
        | KeyCode::Left
        | KeyCode::Right
        | KeyCode::PageUp
        | KeyCode::PageDown
        | KeyCode::Backspace
        | KeyCode::Delete
        | KeyCode::Char('j' | 'k') => !model.help,
        KeyCode::Char(_) => is_typing(model),
        _ => false,
    }
}

fn on_key(model: &mut Model, key: KeyEvent) -> Vec<Effect> {
    if is_ctrl_c(key) {
        return vec![Effect::Quit];
    }
    if key.kind == KeyEventKind::Repeat && !may_repeat(model, key) {
        return Vec::new();
    }
    if !model.help && is_chord(key) && !is_typing(model) {
        return Vec::new();
    }
    model.status = None;
    if model.help {
        model.help = false;
        return Vec::new();
    }
    let Some(top) = model.screens.last_mut() else {
        return vec![Effect::Quit];
    };
    if !top.wants_text_input() {
        match key.code {
            KeyCode::Char('q') => return vec![Effect::Quit],
            KeyCode::Char('?') => {
                model.help = true;
                return Vec::new();
            }
            KeyCode::Esc | KeyCode::Char('b') => {
                let mut effects = Vec::new();
                pop_top(model, &mut effects);
                return effects;
            }
            _ => {}
        }
    }
    let outcome = top.on_key(key, &model.context);
    apply(model, outcome, true)
}

fn on_response(model: &mut Model, origin: ScreenId, response: Response) -> Vec<Effect> {
    let shown = response.write_status().and_then(|_| model.status.take());
    let effects = deliver(model, origin, response);
    // A reload can return the focus to a filter, and help never opens over one.
    if model
        .screens
        .last()
        .is_some_and(|top| top.wants_text_input())
    {
        model.help = false;
    }
    if let Some(shown) = shown {
        model.status = Some(match model.status.take() {
            Some(result) => format!("{shown}\n{result}"),
            None => shown,
        });
    }
    effects
}

fn deliver(model: &mut Model, origin: ScreenId, response: Response) -> Vec<Effect> {
    let Some(position) = model
        .screens
        .iter()
        .position(|screen| screen.id() == origin)
    else {
        if let Some(result) = response.write_status() {
            model.status = Some(result);
        }
        return Vec::new();
    };
    if let Response::Clusters(Ok(clusters)) = &response
        && let Some(account) = clusters
            .first()
            .and_then(|cluster| arn::account_id(&cluster.arn))
    {
        model.context.account_id = Some(account.to_owned());
    }
    let is_top = position == model.screens.len().saturating_sub(1);
    let Some(screen) = model.screens.get_mut(position) else {
        return Vec::new();
    };
    let outcome = screen.on_response(response, &model.context);
    apply(model, outcome, is_top)
}

fn apply(model: &mut Model, outcome: Outcome, from_top: bool) -> Vec<Effect> {
    let Outcome {
        nav,
        mut effects,
        status,
    } = outcome;
    if status.is_some() {
        model.status = status;
    }
    if !from_top {
        return effects;
    }
    match nav {
        Nav::Stay => {}
        Nav::Push(mut screen) => {
            effects.extend(screen.on_enter(&model.context));
            model.screens.push(screen);
        }
    }
    effects
}

fn pop_top(model: &mut Model, effects: &mut Vec<Effect>) {
    if let Some(screen) = model.screens.pop() {
        effects.push(Effect::StopTail {
            origin: screen.id(),
        });
    }
    if model.screens.is_empty() {
        effects.push(Effect::Quit);
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use lazy_ecs_core::arn::Cluster;
    use lazy_ecs_core::error::{AwsError, AwsErrorKind};
    use lazy_ecs_core::time::TimeZone;
    use ratatui::Frame;
    use ratatui::layout::Rect;

    use super::*;
    use crate::app::model::Context;
    use crate::app::screen::{Hint, Screen};

    type Log = Rc<RefCell<Vec<String>>>;

    #[derive(Clone, Copy, PartialEq)]
    enum Focus {
        Screen,
        Text,
        Dialog,
        TextOnResponse,
    }

    struct TestScreen {
        id: ScreenId,
        focus: Focus,
        log: Log,
    }

    impl TestScreen {
        fn focused(focus: Focus, log: &Log) -> Box<dyn Screen> {
            Box::new(Self {
                id: ScreenId::next(),
                focus,
                log: Rc::clone(log),
            })
        }

        fn boxed(text_input: bool, log: &Log) -> Box<dyn Screen> {
            let focus = if text_input {
                Focus::Text
            } else {
                Focus::Screen
            };
            Self::focused(focus, log)
        }

        fn with_dialog(log: &Log) -> Box<dyn Screen> {
            Self::focused(Focus::Dialog, log)
        }
    }

    impl Screen for TestScreen {
        fn id(&self) -> ScreenId {
            self.id
        }
        fn title(&self) -> String {
            "test".to_owned()
        }
        fn hints(&self) -> Vec<Hint> {
            Vec::new()
        }
        fn is_busy(&self) -> bool {
            false
        }
        fn wants_text_input(&self) -> bool {
            matches!(self.focus, Focus::Text | Focus::Dialog)
        }
        fn has_dialog(&self) -> bool {
            self.focus == Focus::Dialog
        }
        fn on_enter(&mut self, _ctx: &Context) -> Vec<Effect> {
            vec![Effect::OpenUrl(format!("enter {:?}", self.id))]
        }
        fn on_key(&mut self, key: KeyEvent, _ctx: &Context) -> Outcome {
            self.log
                .borrow_mut()
                .push(format!("{:?} key {:?}", self.id, key.code));
            match key.code {
                KeyCode::Char('p') => Outcome {
                    nav: Nav::Push(Self::boxed(false, &self.log)),
                    ..Outcome::default()
                },
                _ => Outcome::default(),
            }
        }
        fn on_response(&mut self, response: Response, _ctx: &Context) -> Outcome {
            self.log
                .borrow_mut()
                .push(format!("{:?} response {response:?}", self.id));
            if self.focus == Focus::TextOnResponse {
                self.focus = Focus::Text;
                return Outcome::default();
            }
            Outcome {
                nav: Nav::Push(Self::boxed(false, &self.log)),
                effects: vec![Effect::OpenUrl("from response".to_owned())],
                status: Some("from response".to_owned()),
            }
        }
        fn draw(&mut self, _frame: &mut Frame<'_>, _area: Rect, _ctx: &Context) {}
    }

    fn model_with(screens: Vec<Box<dyn Screen>>) -> Model {
        Model {
            screens,
            context: Context {
                profile_label: "default".to_owned(),
                region: "us-east-1".to_owned(),
                account_id: None,
                time_zone: TimeZone::UTC,
            },
            status: None,
            tick: 0,
            help: false,
        }
    }

    fn key(code: KeyCode) -> Msg {
        Msg::Key(KeyEvent::new(code, KeyModifiers::NONE))
    }

    fn ctrl_c() -> Msg {
        Msg::Key(KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL))
    }

    fn response() -> Response {
        Response::LogTailEnded {
            generation: 0,
            error: None,
        }
    }

    fn ids(model: &Model) -> Vec<ScreenId> {
        model.screens.iter().map(|screen| screen.id()).collect()
    }

    #[test]
    fn q_quits() {
        let log = Log::default();
        let mut model = model_with(vec![TestScreen::boxed(false, &log)]);
        assert_eq!(
            update(&mut model, key(KeyCode::Char('q'))),
            vec![Effect::Quit]
        );
    }

    #[test]
    fn ctrl_c_quits_while_a_text_input_has_focus_and_q_does_not() {
        let log = Log::default();
        let mut model = model_with(vec![TestScreen::boxed(true, &log)]);
        assert_eq!(update(&mut model, ctrl_c()), vec![Effect::Quit]);
        assert_eq!(update(&mut model, key(KeyCode::Char('q'))), Vec::new());
        assert_eq!(log.borrow().len(), 1);
    }

    #[test]
    fn esc_and_b_pop_and_stop_the_tail_of_the_popped_screen() {
        for code in [KeyCode::Esc, KeyCode::Char('b')] {
            let log = Log::default();
            let mut model = model_with(vec![
                TestScreen::boxed(false, &log),
                TestScreen::boxed(false, &log),
            ]);
            let [bottom, top] = ids(&model)[..] else {
                panic!("two screens expected");
            };
            let effects = update(&mut model, key(code));
            assert_eq!(effects, vec![Effect::StopTail { origin: top }], "{code:?}");
            assert_eq!(ids(&model), vec![bottom], "{code:?}");
        }
    }

    #[test]
    fn b_reaches_a_text_input() {
        let log = Log::default();
        let mut model = model_with(vec![
            TestScreen::boxed(false, &log),
            TestScreen::boxed(true, &log),
        ]);
        assert_eq!(update(&mut model, key(KeyCode::Char('b'))), Vec::new());
        assert_eq!(model.screens.len(), 2);
    }

    #[test]
    fn popping_the_last_screen_quits() {
        let log = Log::default();
        let mut model = model_with(vec![TestScreen::boxed(false, &log)]);
        let only = ids(&model)[0];
        let effects = update(&mut model, key(KeyCode::Esc));
        assert_eq!(
            effects,
            vec![Effect::StopTail { origin: only }, Effect::Quit]
        );
        assert_eq!(model.screens.len(), 0);
    }

    #[test]
    fn a_push_calls_on_enter_and_collects_its_effects() {
        let log = Log::default();
        let mut model = model_with(vec![TestScreen::boxed(false, &log)]);
        let effects = update(&mut model, key(KeyCode::Char('p')));
        let child = ids(&model)[1];
        assert_eq!(effects, vec![Effect::OpenUrl(format!("enter {child:?}"))]);
        assert_eq!(model.screens.len(), 2);
    }

    #[test]
    fn a_response_reaches_the_matching_screen_when_it_is_not_on_top() {
        let log = Log::default();
        let mut model = model_with(vec![
            TestScreen::boxed(false, &log),
            TestScreen::boxed(false, &log),
        ]);
        let bottom = ids(&model)[0];
        let effects = update(
            &mut model,
            Msg::Aws {
                origin: bottom,
                response: response(),
            },
        );
        assert_eq!(log.borrow().len(), 1);
        assert!(log.borrow()[0].starts_with(&format!("{bottom:?} response")));
        assert_eq!(effects, vec![Effect::OpenUrl("from response".to_owned())]);
    }

    #[test]
    fn navigation_from_a_screen_that_is_not_on_top_is_ignored() {
        let log = Log::default();
        let mut model = model_with(vec![
            TestScreen::boxed(false, &log),
            TestScreen::boxed(false, &log),
        ]);
        let before = ids(&model);
        update(
            &mut model,
            Msg::Aws {
                origin: before[0],
                response: response(),
            },
        );
        assert_eq!(ids(&model), before);
    }

    #[test]
    fn navigation_from_the_top_screen_is_applied() {
        let log = Log::default();
        let mut model = model_with(vec![
            TestScreen::boxed(false, &log),
            TestScreen::boxed(false, &log),
        ]);
        let top = ids(&model)[1];
        let effects = update(
            &mut model,
            Msg::Aws {
                origin: top,
                response: response(),
            },
        );
        assert_eq!(
            effects.first(),
            Some(&Effect::OpenUrl("from response".to_owned()))
        );
        assert_eq!(effects.len(), 2);
        assert_eq!(model.screens.len(), 3);
    }

    #[test]
    fn a_response_for_an_unknown_screen_is_dropped() {
        let log = Log::default();
        let mut model = model_with(vec![TestScreen::boxed(false, &log)]);
        let unknown = ScreenId::next();
        let effects = update(
            &mut model,
            Msg::Aws {
                origin: unknown,
                response: response(),
            },
        );
        assert_eq!(effects, Vec::new());
        assert_eq!(log.borrow().len(), 0);
        assert_eq!(model.screens.len(), 1);
        assert_eq!(model.status, None);
    }

    fn chord(code: KeyCode, modifiers: KeyModifiers) -> Msg {
        Msg::Key(KeyEvent::new(code, modifiers))
    }

    fn paste(text: &str) -> Msg {
        Msg::Paste(text.to_owned())
    }

    #[test]
    fn a_paste_is_typed_into_a_text_input_without_its_control_characters() {
        let log = Log::default();
        let mut model = model_with(vec![TestScreen::boxed(true, &log)]);
        assert_eq!(update(&mut model, paste("a\nb\t\u{1b}")), Vec::new());
        let keys: Vec<String> = log.borrow().clone();
        assert_eq!(keys.len(), 2, "{keys:?}");
        assert!(keys[0].ends_with("key Char('a')"), "{keys:?}");
        assert!(keys[1].ends_with("key Char('b')"), "{keys:?}");
    }

    #[test]
    fn a_paste_outside_a_text_input_reaches_nothing() {
        let log = Log::default();
        let mut model = model_with(vec![
            TestScreen::boxed(false, &log),
            TestScreen::boxed(false, &log),
        ]);
        assert_eq!(update(&mut model, paste("q?bxpsy")), Vec::new());
        assert_eq!(log.borrow().len(), 0);
        assert_eq!(model.screens.len(), 2);
        assert!(!model.help);
    }

    #[test]
    fn a_paste_never_reaches_a_dialog() {
        let log = Log::default();
        let mut model = model_with(vec![TestScreen::with_dialog(&log)]);
        assert_eq!(update(&mut model, paste("y")), Vec::new());
        assert_eq!(log.borrow().len(), 0);
    }

    fn repeat(code: KeyCode) -> Msg {
        Msg::Key(KeyEvent::new_with_kind(
            code,
            KeyModifiers::NONE,
            KeyEventKind::Repeat,
        ))
    }

    #[test]
    fn a_held_command_key_acts_once() {
        for code in [
            KeyCode::Char('q'),
            KeyCode::Char('b'),
            KeyCode::Char('?'),
            KeyCode::Char('p'),
            KeyCode::Esc,
            KeyCode::Enter,
        ] {
            let log = Log::default();
            let mut model = model_with(vec![
                TestScreen::boxed(false, &log),
                TestScreen::boxed(false, &log),
            ]);
            assert_eq!(update(&mut model, repeat(code)), Vec::new(), "{code:?}");
            assert_eq!(log.borrow().len(), 0, "{code:?}");
            assert_eq!(model.screens.len(), 2, "{code:?}");
            assert!(!model.help, "{code:?}");
        }
    }

    #[test]
    fn a_held_key_does_not_close_help() {
        let log = Log::default();
        let mut model = model_with(vec![TestScreen::boxed(false, &log)]);
        model.help = true;
        for code in [KeyCode::Char('?'), KeyCode::Down, KeyCode::Backspace] {
            update(&mut model, repeat(code));
            assert!(model.help, "{code:?}");
        }
        assert_eq!(log.borrow().len(), 0);
    }

    #[test]
    fn a_held_key_still_moves_and_types() {
        let log = Log::default();
        let mut model = model_with(vec![TestScreen::boxed(false, &log)]);
        update(&mut model, repeat(KeyCode::Down));
        update(&mut model, repeat(KeyCode::Char('j')));
        update(&mut model, repeat(KeyCode::Char('z')));
        assert_eq!(log.borrow().len(), 2);
        let mut typing = model_with(vec![TestScreen::boxed(true, &log)]);
        update(&mut typing, repeat(KeyCode::Char('z')));
        update(&mut typing, repeat(KeyCode::Backspace));
        assert_eq!(log.borrow().len(), 4);
    }

    #[test]
    fn a_chord_closes_help_and_reaches_nothing() {
        let log = Log::default();
        let mut model = model_with(vec![TestScreen::boxed(false, &log)]);
        model.help = true;
        let effects = update(&mut model, chord(KeyCode::Enter, KeyModifiers::ALT));
        assert_eq!(effects, Vec::new());
        assert!(!model.help);
        assert_eq!(log.borrow().len(), 0);
    }

    #[test]
    fn a_write_result_from_a_screen_on_the_stack_keeps_the_shown_status() {
        let log = Log::default();
        let below = TestScreen::boxed(false, &log);
        let origin = below.id();
        let mut model = model_with(vec![below, TestScreen::boxed(false, &log)]);
        model.status = Some("Failed to stop task fedcba98: no".to_owned());
        on_response(&mut model, origin, deployment(Ok(())));
        assert_eq!(
            model.status.as_deref(),
            Some("Failed to stop task fedcba98: no\nfrom response")
        );
        on_response(&mut model, origin, Response::LogGroups(Ok(Vec::new())));
        assert_eq!(model.status.as_deref(), Some("from response"));
    }

    #[test]
    fn a_paste_while_help_is_open_is_dropped() {
        let log = Log::default();
        let mut model = model_with(vec![TestScreen::boxed(true, &log)]);
        model.help = true;
        assert_eq!(update(&mut model, paste("a")), Vec::new());
        assert_eq!(log.borrow().len(), 0);
        assert!(model.help);
    }

    #[test]
    fn control_and_alt_chords_do_nothing_outside_a_text_input() {
        for (code, modifiers) in [
            (KeyCode::Char('q'), KeyModifiers::CONTROL),
            (KeyCode::Char('b'), KeyModifiers::ALT),
            (KeyCode::Char('?'), KeyModifiers::CONTROL),
            (KeyCode::Char('p'), KeyModifiers::CONTROL),
            (
                KeyCode::Char('/'),
                KeyModifiers::CONTROL | KeyModifiers::ALT,
            ),
            (KeyCode::Enter, KeyModifiers::ALT),
            (KeyCode::Esc, KeyModifiers::ALT),
            (KeyCode::Tab, KeyModifiers::CONTROL),
        ] {
            let log = Log::default();
            let mut model = model_with(vec![
                TestScreen::boxed(false, &log),
                TestScreen::boxed(false, &log),
            ]);
            model.status = Some("kept".to_owned());
            let effects = update(&mut model, chord(code, modifiers));
            assert_eq!(effects, Vec::new(), "{code:?} {modifiers:?}");
            assert_eq!(log.borrow().len(), 0, "{code:?} {modifiers:?}");
            assert_eq!(model.screens.len(), 2, "{code:?} {modifiers:?}");
            assert!(!model.help, "{code:?} {modifiers:?}");
            assert_eq!(model.status.as_deref(), Some("kept"));
        }
    }

    #[test]
    fn a_chord_never_reaches_a_dialog() {
        for (code, modifiers) in [
            (KeyCode::Char('y'), KeyModifiers::CONTROL),
            (KeyCode::Char('y'), KeyModifiers::ALT),
            (
                KeyCode::Char('y'),
                KeyModifiers::CONTROL | KeyModifiers::ALT,
            ),
            (KeyCode::Enter, KeyModifiers::ALT),
            (KeyCode::Tab, KeyModifiers::CONTROL),
            (KeyCode::Left, KeyModifiers::ALT),
        ] {
            let log = Log::default();
            let mut model = model_with(vec![TestScreen::with_dialog(&log)]);
            let effects = update(&mut model, chord(code, modifiers));
            assert_eq!(effects, Vec::new(), "{code:?} {modifiers:?}");
            assert_eq!(log.borrow().len(), 0, "{code:?} {modifiers:?}");
        }
    }

    #[test]
    fn a_chord_reaches_a_text_input() {
        let log = Log::default();
        let mut model = model_with(vec![TestScreen::boxed(true, &log)]);
        update(&mut model, chord(KeyCode::Char('a'), KeyModifiers::CONTROL));
        assert_eq!(log.borrow().len(), 1);
    }

    #[test]
    fn shift_and_unmodified_keys_still_work() {
        let log = Log::default();
        let mut model = model_with(vec![TestScreen::boxed(false, &log)]);
        update(&mut model, chord(KeyCode::Char('Y'), KeyModifiers::SHIFT));
        update(&mut model, chord(KeyCode::Enter, KeyModifiers::NONE));
        assert_eq!(log.borrow().len(), 2);
    }

    fn denied(operation: &str) -> AwsError {
        AwsError::new(operation, AwsErrorKind::AccessDenied, "AccessDenied: no")
    }

    fn deployment(result: Result<(), AwsError>) -> Response {
        Response::ForceNewDeployment {
            cluster: "staging".to_owned(),
            service: "old-service".to_owned(),
            result,
        }
    }

    #[test]
    fn the_result_of_a_write_is_shown_after_its_screen_was_left() {
        let stop = |result| Response::StopTask {
            task_arn: "arn:aws:ecs:eu-west-1:123456789012:task/staging/abc123def456".to_owned(),
            result,
        };
        let responses = [
            stop(Err(denied("StopTask"))),
            stop(Ok(())),
            deployment(Err(denied("UpdateService"))),
            deployment(Ok(())),
        ];
        for response in responses {
            let log = Log::default();
            let mut model = model_with(vec![TestScreen::boxed(false, &log)]);
            let origin = ScreenId::next();
            let expected = response.write_status();
            assert!(expected.is_some(), "{response:?}");
            let effects = update(&mut model, Msg::Aws { origin, response });
            assert_eq!(effects, Vec::new());
            assert_eq!(model.status, expected);
            assert_eq!(log.borrow().len(), 0);
        }
    }

    #[test]
    fn a_late_write_result_is_added_under_a_shown_status() {
        let log = Log::default();
        let mut model = model_with(vec![TestScreen::boxed(false, &log)]);
        model.status = Some("Failed to stop task: AccessDenied: no".to_owned());
        let origin = ScreenId::next();
        let response = deployment(Ok(()));
        update(&mut model, Msg::Aws { origin, response });
        let status = model.status.unwrap_or_default();
        let lines: Vec<&str> = status.lines().collect();
        assert_eq!(lines.len(), 2, "{status}");
        assert_eq!(lines[0], "Failed to stop task: AccessDenied: no");
        assert!(
            lines[1].contains("old-service in cluster staging"),
            "{status}"
        );
    }

    #[test]
    fn a_clusters_response_for_an_unknown_screen_changes_nothing() {
        let log = Log::default();
        let mut model = model_with(vec![TestScreen::boxed(false, &log)]);
        let before = model.context.clone();
        let origin = ScreenId::next();
        let response = cluster_response("arn:aws:ecs:us-east-1:999988887777:cluster/c");
        let effects = update(&mut model, Msg::Aws { origin, response });
        assert_eq!(effects, Vec::new());
        assert_eq!(model.context, before);
        assert_eq!(model.context.account_id, None);
    }

    #[test]
    fn tick_increments_the_counter() {
        let log = Log::default();
        let mut model = model_with(vec![TestScreen::boxed(false, &log)]);
        assert_eq!(update(&mut model, Msg::Tick), Vec::new());
        update(&mut model, Msg::Tick);
        assert_eq!(model.tick, 2);
    }

    fn cluster_response(arn: &str) -> Response {
        Response::Clusters(Ok(vec![Cluster {
            arn: arn.to_owned(),
            name: "c".to_owned(),
        }]))
    }

    #[test]
    fn question_mark_opens_help_and_any_key_closes_it_and_is_consumed() {
        let log = Log::default();
        let mut model = model_with(vec![TestScreen::boxed(false, &log)]);
        update(&mut model, key(KeyCode::Char('?')));
        assert!(model.help);
        assert_eq!(log.borrow().len(), 0);
        assert_eq!(update(&mut model, key(KeyCode::Char('q'))), Vec::new());
        assert!(!model.help);
        assert_eq!(log.borrow().len(), 0);
    }

    #[test]
    fn a_response_that_gives_a_text_input_the_focus_closes_help() {
        let log = Log::default();
        let mut model = model_with(vec![TestScreen::focused(Focus::TextOnResponse, &log)]);
        update(&mut model, key(KeyCode::Char('?')));
        assert!(model.help);
        let origin = ids(&model)[0];
        update(
            &mut model,
            Msg::Aws {
                origin,
                response: response(),
            },
        );
        assert!(!model.help);
    }

    #[test]
    fn a_response_keeps_help_open_while_no_text_input_has_focus() {
        let log = Log::default();
        let mut model = model_with(vec![TestScreen::boxed(false, &log)]);
        update(&mut model, key(KeyCode::Char('?')));
        let origin = ids(&model)[0];
        update(
            &mut model,
            Msg::Aws {
                origin,
                response: response(),
            },
        );
        assert!(model.help);
    }

    #[test]
    fn ctrl_c_quits_while_help_is_open() {
        let log = Log::default();
        let mut model = model_with(vec![TestScreen::boxed(false, &log)]);
        model.help = true;
        assert_eq!(update(&mut model, ctrl_c()), vec![Effect::Quit]);
    }

    #[test]
    fn question_mark_reaches_a_text_input() {
        let log = Log::default();
        let mut model = model_with(vec![TestScreen::boxed(true, &log)]);
        update(&mut model, key(KeyCode::Char('?')));
        assert!(!model.help);
        assert_eq!(log.borrow().len(), 1);
    }

    #[test]
    fn any_key_clears_the_status_before_the_screen_handles_it() {
        let log = Log::default();
        let mut model = model_with(vec![TestScreen::boxed(false, &log)]);
        model.status = Some("old".to_owned());
        update(&mut model, key(KeyCode::Char('z')));
        assert_eq!(model.status, None);
        assert_eq!(log.borrow().len(), 1);
    }

    #[test]
    fn a_status_message_sets_the_status() {
        let log = Log::default();
        let mut model = model_with(vec![TestScreen::boxed(false, &log)]);
        update(
            &mut model,
            Msg::Status("Could not open the browser: x".to_owned()),
        );
        assert_eq!(
            model.status.as_deref(),
            Some("Could not open the browser: x")
        );
    }

    #[test]
    fn an_open_url_effect_sets_the_opening_status() {
        let log = Log::default();
        let mut model = model_with(vec![
            TestScreen::boxed(false, &log),
            TestScreen::boxed(false, &log),
        ]);
        let origin = ids(&model)[0];
        update(
            &mut model,
            Msg::Aws {
                origin,
                response: response(),
            },
        );
        assert_eq!(model.status.as_deref(), Some("Opening from response"));
    }

    #[test]
    fn a_status_from_a_screen_that_is_not_on_top_is_kept() {
        let log = Log::default();
        let mut model = model_with(vec![
            TestScreen::boxed(false, &log),
            TestScreen::boxed(false, &log),
        ]);
        let bottom = ids(&model)[0];
        let msg = Msg::Aws {
            origin: bottom,
            response: response(),
        };
        update(&mut model, msg);
        assert_eq!(model.status.as_deref(), Some("Opening from response"));
    }

    #[test]
    fn an_outcome_status_is_copied_to_the_model() {
        let log = Log::default();
        let mut model = model_with(vec![TestScreen::boxed(false, &log)]);
        let outcome = Outcome {
            status: Some("from outcome".to_owned()),
            ..Outcome::default()
        };
        apply(&mut model, outcome, true);
        assert_eq!(model.status.as_deref(), Some("from outcome"));
        apply(&mut model, Outcome::default(), true);
        assert_eq!(model.status.as_deref(), Some("from outcome"));
    }

    #[test]
    fn the_account_id_is_taken_from_the_first_cluster_arn() {
        let log = Log::default();
        let mut model = model_with(vec![TestScreen::boxed(false, &log)]);
        let origin = ids(&model)[0];
        let response = cluster_response("arn:aws:ecs:us-east-1:111122223333:cluster/c");
        update(&mut model, Msg::Aws { origin, response });
        assert_eq!(model.context.account_id.as_deref(), Some("111122223333"));
    }

    #[test]
    fn an_unparsable_cluster_arn_keeps_the_known_account() {
        let log = Log::default();
        let mut model = model_with(vec![TestScreen::boxed(false, &log)]);
        model.context.account_id = Some("111122223333".to_owned());
        let origin = ids(&model)[0];
        update(
            &mut model,
            Msg::Aws {
                origin,
                response: cluster_response("nonsense"),
            },
        );
        assert_eq!(model.context.account_id.as_deref(), Some("111122223333"));
    }
}
