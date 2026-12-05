use std::collections::BTreeMap;
use std::io::{self, Write};
use std::pin::pin;
use std::time::Duration;

use crossterm::event::{
    DisableBracketedPaste, EnableBracketedPaste, Event, EventStream, KeyEventKind,
};
use crossterm::execute;
use futures_util::{Stream, StreamExt as _};
use lazy_ecs_aws::{Aws, AwsError};
use lazy_ecs_core::logs::LogEvent;
use ratatui::DefaultTerminal;
use tokio::runtime::Builder;
use tokio::sync::mpsc::{self, UnboundedSender};
use tokio::task::AbortHandle;
use tokio::time::{self, MissedTickBehavior};

use crate::app::{Context, Effect, Model, Msg, Request, Response, Screen, ScreenId, update};
use crate::ui;

const TICK: Duration = Duration::from_millis(100);

pub(crate) fn block_on<T>(future: impl Future<Output = T>) -> io::Result<T> {
    Ok(Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(future))
}

#[expect(
    clippy::future_not_send,
    reason = "Screen is not Send; the loop runs on the current thread"
)]
pub(crate) async fn run(aws: &Aws, context: Context, root: Box<dyn Screen>) -> io::Result<()> {
    let mut terminal = ratatui::try_init()?;
    let session = event_loop(&mut terminal, aws, context, root);
    let result = with_bracketed_paste(&mut io::stdout(), session).await;
    ratatui::restore();
    result
}

// A console that refuses the mode delivers a paste as key presses, so the error is not fatal.
async fn with_bracketed_paste<T>(out: &mut impl Write, session: impl Future<Output = T>) -> T {
    drop(execute!(out, EnableBracketedPaste));
    let result = session.await;
    drop(execute!(out, DisableBracketedPaste));
    result
}

#[expect(
    clippy::future_not_send,
    reason = "Screen is not Send; the loop runs on the current thread"
)]
async fn event_loop(
    terminal: &mut DefaultTerminal,
    aws: &Aws,
    context: Context,
    root: Box<dyn Screen>,
) -> io::Result<()> {
    let (sender, mut receiver) = mpsc::unbounded_channel();
    let mut tasks = Tasks::new(aws.clone(), sender);
    let mut events = EventStream::new();
    let mut ticker = time::interval(TICK);
    ticker.set_missed_tick_behavior(MissedTickBehavior::Skip);

    let (mut model, start_effects) = Model::start(context, root);
    if tasks.run(start_effects) {
        return Ok(());
    }
    terminal.draw(|frame| ui::draw(frame, &mut model))?;

    loop {
        let msg = tokio::select! {
            event = events.next() => match event {
                Some(Ok(event)) => msg_from_event(&event),
                Some(Err(err)) => return Err(err),
                None => return Ok(()),
            },
            Some(msg) = receiver.recv() => Some(msg),
            _ = ticker.tick(), if model.is_busy() => Some(Msg::Tick),
        };
        if let Some(msg) = msg
            && tasks.run(update(&mut model, msg))
        {
            return Ok(());
        }
        terminal.draw(|frame| ui::draw(frame, &mut model))?;
    }
}

fn msg_from_event(event: &Event) -> Option<Msg> {
    match event {
        Event::Key(key) if key.kind == KeyEventKind::Press => Some(Msg::Key(*key)),
        Event::Paste(text) => Some(Msg::Paste(text.clone())),
        _ => None,
    }
}

struct Tasks {
    aws: Aws,
    tails: Tails,
}

impl Tasks {
    const fn new(aws: Aws, sender: UnboundedSender<Msg>) -> Self {
        Self {
            aws,
            tails: Tails::new(sender),
        }
    }

    fn run(&mut self, effects: Vec<Effect>) -> bool {
        let mut quit = false;
        for effect in effects {
            match effect {
                Effect::Aws { origin, request } => self.spawn_request(origin, request),
                Effect::StartTail {
                    origin,
                    generation,
                    target,
                    filter,
                } => {
                    let stream = self.aws.live_tail(target, filter);
                    self.tails.start(origin, generation, stream);
                }
                Effect::StopTail { origin } => self.tails.stop(origin),
                Effect::OpenUrl(url) => self.open_url(&url),
                Effect::Quit => quit = true,
            }
        }
        quit
    }

    fn open_url(&self, url: &str) {
        if let Err(err) = open::that_detached(url) {
            let status = format!("Could not open the browser: {err}");
            drop(self.tails.sender.send(Msg::Status(status)));
        }
    }

    fn spawn_request(&self, origin: ScreenId, request: Request) {
        let aws = self.aws.clone();
        let sender = self.tails.sender.clone();
        tokio::spawn(async move {
            let response = execute(&aws, request).await;
            drop(sender.send(Msg::Aws { origin, response }));
        });
    }
}

struct Tails {
    sender: UnboundedSender<Msg>,
    handles: BTreeMap<ScreenId, AbortHandle>,
}

impl Tails {
    const fn new(sender: UnboundedSender<Msg>) -> Self {
        Self {
            sender,
            handles: BTreeMap::new(),
        }
    }

    fn start(
        &mut self,
        origin: ScreenId,
        generation: u64,
        stream: impl Stream<Item = Result<Vec<LogEvent>, AwsError>> + Send + 'static,
    ) {
        let task = forward_tail(stream, origin, generation, self.sender.clone());
        let handle = tokio::spawn(task);
        if let Some(previous) = self.handles.insert(origin, handle.abort_handle()) {
            previous.abort();
        }
    }

    fn stop(&mut self, origin: ScreenId) {
        if let Some(handle) = self.handles.remove(&origin) {
            handle.abort();
        }
    }
}

async fn forward_tail(
    stream: impl Stream<Item = Result<Vec<LogEvent>, AwsError>>,
    origin: ScreenId,
    generation: u64,
    sender: UnboundedSender<Msg>,
) {
    let mut stream = pin!(stream);
    let mut error = None;
    while let Some(item) = stream.next().await {
        match item {
            Ok(events) => {
                let response = Response::LogTail { generation, events };
                if sender.send(Msg::Aws { origin, response }).is_err() {
                    return;
                }
            }
            Err(err) => {
                error = Some(err.to_string());
                break;
            }
        }
    }
    let response = Response::LogTailEnded { generation, error };
    drop(sender.send(Msg::Aws { origin, response }));
}

async fn execute(aws: &Aws, request: Request) -> Response {
    match request {
        Request::Clusters => Response::Clusters(aws.clusters().await),
        Request::Services { cluster } => Response::Services(aws.services(&cluster).await),
        Request::Service { cluster, service } => {
            Response::Service(aws.service(&cluster, &service).await)
        }
        Request::Tasks { cluster, service } => Response::Tasks(aws.tasks(&cluster, &service).await),
        Request::TaskHistory {
            cluster,
            service,
            stopped_limit,
        } => Response::TaskHistory(aws.task_history(&cluster, &service, stopped_limit).await),
        Request::TaskWithDefinition { cluster, task_arn } => {
            Response::TaskWithDefinition(aws.task_with_definition(&cluster, &task_arn).await)
        }
        Request::TaskDefinition { arn } => {
            Response::TaskDefinition(aws.task_definition(&arn).await)
        }
        Request::TaskDefinitionRevisions { family, limit } => {
            Response::TaskDefinitionRevisions(aws.task_definition_revisions(&family, limit).await)
        }
        Request::ServiceMetrics {
            cluster,
            service,
            hours,
        } => Response::ServiceMetrics(aws.service_metrics(&cluster, &service, hours).await),
        Request::ForceNewDeployment { cluster, service } => {
            let result = aws.force_new_deployment(&cluster, &service).await;
            Response::ForceNewDeployment {
                cluster,
                service,
                result,
            }
        }
        Request::StopTask {
            cluster,
            task_arn,
            reason,
        } => {
            let result = aws.stop_task(&cluster, &task_arn, &reason).await;
            Response::StopTask { task_arn, result }
        }
        Request::RecentLogs {
            target,
            filter,
            limit,
        } => Response::RecentLogs(aws.recent_logs(&target, filter.as_deref(), limit).await),
        Request::LogGroups { prefix } => Response::LogGroups(aws.log_groups(&prefix).await),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::task::Poll;

    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    use futures_util::stream;
    use tokio::task::yield_now;

    use super::*;

    struct DropFlag(Arc<AtomicBool>);

    impl Drop for DropFlag {
        fn drop(&mut self) {
            self.0.store(true, Ordering::SeqCst);
        }
    }

    fn silent_stream(
        flag: &Arc<AtomicBool>,
    ) -> impl Stream<Item = Result<Vec<LogEvent>, AwsError>> + Send + 'static {
        let guard = DropFlag(Arc::clone(flag));
        stream::poll_fn(move |_| {
            let _held = &guard;
            Poll::Pending
        })
    }

    async fn settle() {
        for _ in 0..3 {
            yield_now().await;
        }
    }

    fn tails() -> Tails {
        Tails::new(mpsc::unbounded_channel().0)
    }

    #[test]
    fn a_paste_is_one_message_and_never_key_presses() {
        let pasted = Event::Paste("sy".to_owned());
        assert_eq!(msg_from_event(&pasted), Some(Msg::Paste("sy".to_owned())));
    }

    #[cfg(unix)]
    #[tokio::test(flavor = "current_thread")]
    async fn bracketed_paste_is_on_for_the_session_and_off_after_it() {
        let mut out = Vec::new();
        let value = with_bracketed_paste(&mut out, async { 7 }).await;
        assert_eq!(value, 7);
        assert_eq!(out, b"\x1b[?2004h\x1b[?2004l");
    }

    #[test]
    fn only_a_key_press_is_a_message() {
        let y = |kind| KeyEvent::new_with_kind(KeyCode::Char('y'), KeyModifiers::NONE, kind);
        for kind in [KeyEventKind::Release, KeyEventKind::Repeat] {
            assert_eq!(msg_from_event(&Event::Key(y(kind))), None, "{kind:?}");
        }
        let press = y(KeyEventKind::Press);
        assert_eq!(msg_from_event(&Event::Key(press)), Some(Msg::Key(press)));
    }

    #[tokio::test(flavor = "current_thread")]
    async fn stopping_a_tail_drops_its_stream() {
        let flag = Arc::new(AtomicBool::new(false));
        let mut tails = tails();
        let origin = ScreenId::next();
        tails.start(origin, 1, silent_stream(&flag));
        settle().await;
        assert!(!flag.load(Ordering::SeqCst));
        tails.stop(origin);
        settle().await;
        assert!(flag.load(Ordering::SeqCst));
    }

    #[tokio::test(flavor = "current_thread")]
    async fn starting_a_second_tail_for_a_screen_drops_the_first() {
        let first = Arc::new(AtomicBool::new(false));
        let second = Arc::new(AtomicBool::new(false));
        let mut tails = tails();
        let origin = ScreenId::next();
        tails.start(origin, 1, silent_stream(&first));
        settle().await;
        tails.start(origin, 2, silent_stream(&second));
        settle().await;
        assert!(first.load(Ordering::SeqCst));
        assert!(!second.load(Ordering::SeqCst));
    }

    #[tokio::test(flavor = "current_thread")]
    async fn stopping_an_unknown_id_does_nothing() {
        let flag = Arc::new(AtomicBool::new(false));
        let mut tails = tails();
        let origin = ScreenId::next();
        tails.start(origin, 1, silent_stream(&flag));
        settle().await;
        tails.stop(ScreenId::next());
        settle().await;
        assert!(!flag.load(Ordering::SeqCst));
        assert_eq!(tails.handles.len(), 1);
    }

    #[tokio::test(flavor = "current_thread")]
    async fn messages_carry_the_generation_of_their_tail() {
        let (sender, mut receiver) = mpsc::unbounded_channel();
        let mut tails = Tails::new(sender);
        let origin = ScreenId::next();
        tails.start(origin, 7, stream::iter([Ok(Vec::new())]));
        let first = receiver.recv().await;
        let second = receiver.recv().await;
        assert_eq!(
            first,
            Some(Msg::Aws {
                origin,
                response: Response::LogTail {
                    generation: 7,
                    events: Vec::new()
                }
            })
        );
        assert_eq!(
            second,
            Some(Msg::Aws {
                origin,
                response: Response::LogTailEnded {
                    generation: 7,
                    error: None
                }
            })
        );
    }
}
