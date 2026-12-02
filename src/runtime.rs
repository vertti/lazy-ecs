#![expect(
    clippy::redundant_pub_crate,
    reason = "unreachable_pub rejects plain pub in a binary crate, so pub(crate) is the only visibility"
)]

use std::collections::BTreeMap;
use std::io;
use std::pin::pin;
use std::time::Duration;

use crossterm::event::{Event, EventStream, KeyEventKind};
use futures_util::{Stream, StreamExt as _};
use lazy_ecs_aws::{Aws, AwsError};
use lazy_ecs_core::container::LogTarget;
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
    let result = event_loop(&mut terminal, aws, context, root).await;
    ratatui::restore();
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
        Event::Key(key) if key.kind != KeyEventKind::Release => Some(Msg::Key(*key)),
        _ => None,
    }
}

struct Tasks {
    aws: Aws,
    sender: UnboundedSender<Msg>,
    tails: BTreeMap<ScreenId, AbortHandle>,
}

impl Tasks {
    const fn new(aws: Aws, sender: UnboundedSender<Msg>) -> Self {
        Self {
            aws,
            sender,
            tails: BTreeMap::new(),
        }
    }

    fn run(&mut self, effects: Vec<Effect>) -> bool {
        let mut quit = false;
        for effect in effects {
            match effect {
                Effect::Aws { origin, request } => self.spawn_request(origin, request),
                Effect::StartTail {
                    origin,
                    target,
                    filter,
                } => self.start_tail(origin, target, filter),
                Effect::StopTail { origin } => self.stop_tail(origin),
                Effect::OpenUrl(url) => drop(open::that_detached(url)),
                Effect::Quit => quit = true,
            }
        }
        quit
    }

    fn spawn_request(&self, origin: ScreenId, request: Request) {
        let aws = self.aws.clone();
        let sender = self.sender.clone();
        tokio::spawn(async move {
            let response = execute(&aws, request).await;
            drop(sender.send(Msg::Aws { origin, response }));
        });
    }

    fn start_tail(&mut self, origin: ScreenId, target: LogTarget, filter: Option<String>) {
        let stream = self.aws.live_tail(target, filter);
        let handle = tokio::spawn(forward_tail(stream, origin, self.sender.clone()));
        if let Some(previous) = self.tails.insert(origin, handle.abort_handle()) {
            previous.abort();
        }
    }

    fn stop_tail(&mut self, origin: ScreenId) {
        if let Some(handle) = self.tails.remove(&origin) {
            handle.abort();
        }
    }
}

async fn forward_tail(
    stream: impl Stream<Item = Result<Vec<LogEvent>, AwsError>>,
    origin: ScreenId,
    sender: UnboundedSender<Msg>,
) {
    let mut stream = pin!(stream);
    let mut ended = None;
    while let Some(item) = stream.next().await {
        match item {
            Ok(events) => {
                let response = Response::LogTail(events);
                if sender.send(Msg::Aws { origin, response }).is_err() {
                    return;
                }
            }
            Err(err) => {
                ended = Some(err.to_string());
                break;
            }
        }
    }
    let response = Response::LogTailEnded(ended);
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
            Response::ForceNewDeployment(aws.force_new_deployment(&cluster, &service).await)
        }
        Request::StopTask {
            cluster,
            task_arn,
            reason,
        } => Response::StopTask(aws.stop_task(&cluster, &task_arn, &reason).await),
        Request::RecentLogs {
            target,
            filter,
            limit,
        } => Response::RecentLogs(aws.recent_logs(&target, filter.as_deref(), limit).await),
        Request::LogGroups { prefix } => Response::LogGroups(aws.log_groups(&prefix).await),
    }
}
