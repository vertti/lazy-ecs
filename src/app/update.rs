use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::effect::Effect;
use super::model::Model;
use super::msg::Msg;
use super::request::Response;
use super::screen::{Nav, Outcome, ScreenId};

pub(crate) fn update(model: &mut Model, msg: Msg) -> Vec<Effect> {
    match msg {
        Msg::Tick => {
            model.tick = model.tick.wrapping_add(1);
            Vec::new()
        }
        Msg::Key(key) => on_key(model, key),
        Msg::Aws { origin, response } => on_response(model, origin, response),
    }
}

fn is_ctrl_c(key: KeyEvent) -> bool {
    key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL)
}

fn on_key(model: &mut Model, key: KeyEvent) -> Vec<Effect> {
    if is_ctrl_c(key) {
        return vec![Effect::Quit];
    }
    let Some(top) = model.screens.last_mut() else {
        return vec![Effect::Quit];
    };
    if !top.wants_text_input() {
        match key.code {
            KeyCode::Char('q') => return vec![Effect::Quit],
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
    let Some(position) = model
        .screens
        .iter()
        .position(|screen| screen.id() == origin)
    else {
        return Vec::new();
    };
    let is_top = position == model.screens.len().saturating_sub(1);
    let Some(screen) = model.screens.get_mut(position) else {
        return Vec::new();
    };
    let outcome = screen.on_response(response, &model.context);
    apply(model, outcome, is_top)
}

fn apply(model: &mut Model, outcome: Outcome, from_top: bool) -> Vec<Effect> {
    let Outcome { nav, mut effects } = outcome;
    if !from_top {
        return effects;
    }
    match nav {
        Nav::Stay => {}
        Nav::Push(mut screen) => {
            effects.extend(screen.on_enter(&model.context));
            model.screens.push(screen);
        }
        Nav::Pop => pop_top(model, &mut effects),
        Nav::Quit => effects.push(Effect::Quit),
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

    use lazy_ecs_core::time::TimeZone;
    use ratatui::Frame;
    use ratatui::layout::Rect;

    use super::*;
    use crate::app::model::Context;
    use crate::app::screen::{Hint, Screen};

    type Log = Rc<RefCell<Vec<String>>>;

    struct TestScreen {
        id: ScreenId,
        text_input: bool,
        log: Log,
    }

    impl TestScreen {
        fn boxed(text_input: bool, log: &Log) -> Box<dyn Screen> {
            Box::new(Self {
                id: ScreenId::next(),
                text_input,
                log: Rc::clone(log),
            })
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
            self.text_input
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
                    effects: Vec::new(),
                },
                KeyCode::Char('x') => Outcome {
                    nav: Nav::Pop,
                    effects: Vec::new(),
                },
                _ => Outcome::default(),
            }
        }
        fn on_response(&mut self, response: Response, _ctx: &Context) -> Outcome {
            self.log
                .borrow_mut()
                .push(format!("{:?} response {response:?}", self.id));
            Outcome {
                nav: Nav::Pop,
                effects: vec![Effect::OpenUrl("from response".to_owned())],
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
    fn a_pop_from_the_screen_stops_its_tail() {
        let log = Log::default();
        let mut model = model_with(vec![
            TestScreen::boxed(false, &log),
            TestScreen::boxed(false, &log),
        ]);
        let top = ids(&model)[1];
        let effects = update(&mut model, key(KeyCode::Char('x')));
        assert_eq!(effects, vec![Effect::StopTail { origin: top }]);
        assert_eq!(model.screens.len(), 1);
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
            effects,
            vec![
                Effect::OpenUrl("from response".to_owned()),
                Effect::StopTail { origin: top }
            ]
        );
        assert_eq!(model.screens.len(), 1);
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
    }

    #[test]
    fn tick_increments_the_counter() {
        let log = Log::default();
        let mut model = model_with(vec![TestScreen::boxed(false, &log)]);
        assert_eq!(update(&mut model, Msg::Tick), Vec::new());
        update(&mut model, Msg::Tick);
        assert_eq!(model.tick, 2);
    }
}
