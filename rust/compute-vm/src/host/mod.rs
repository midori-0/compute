//! Routes messages from Minecraft to computers, and starts and stops computer tasks.

use std::collections::HashMap;

use compute_lang::HostReply;
use compute_protocol::msg::{self, Value};
use compute_protocol::ring::Record;
use tokio::runtime::Handle;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

use crate::bridge::Outgoing;
use crate::computer::{Computer, Config, Devices, Input, to_host};
use crate::files;
use crate::fs::Volumes;
use crate::monitors::Monitors;

pub struct Host {
    computers: HashMap<u32, (mpsc::UnboundedSender<Input>, JoinHandle<()>)>,
    /// Recently stopped computers whose tasks are finishing teardown; a quick restart of
    /// the same ID awaits the old task before booting so messages never interleave.
    stopping: HashMap<u32, JoinHandle<()>>,
    out: mpsc::Sender<Outgoing>,
    /// The runtime computer tasks run on, separate from the bridge's I/O.
    compute: Handle,
    /// Every open volume, shared by computers and Minecraft's file requests.
    volumes: Volumes,
    /// Every monitor wall's picture, shared by computers.
    monitors: Monitors,
    /// Who looks at which wall, for the task that passes it on in order (see
    /// [`watch_views`]).
    views: mpsc::UnboundedSender<View>,
}

/// A [`msg::MONITOR_VIEW`]: how many players look at wall `wall`, and whether one just
/// started.
struct View {
    wall: u32,
    viewers: u32,
    keyframe: bool,
}

impl Host {
    pub fn new(out: mpsc::Sender<Outgoing>, compute: Handle) -> Host {
        let monitors = Monitors::default();
        let (views, rx) = mpsc::unbounded_channel();
        compute.spawn(watch_views(monitors.clone(), rx, out.clone()));
        Host {
            computers: HashMap::new(),
            stopping: HashMap::new(),
            out,
            compute,
            volumes: Volumes::default(),
            monitors,
            views,
        }
    }

    /// Handles one message from Minecraft.
    pub fn handle(&mut self, record: Record, payload: &[u8]) {
        let id = record.computer;
        let value = || Value::decode(payload).ok();
        match record.kind {
            msg::START => {
                let Some(config) = value().as_ref().and_then(Config::parse) else {
                    eprintln!("computer {id}: malformed START message");
                    return;
                };
                self.start(id, config);
            }
            msg::STOP => {
                if let Some((tx, task)) = self.computers.remove(&id) {
                    let _ = tx.send(Input::Stop);
                    if !task.is_finished() {
                        self.stopping.insert(id, task);
                    }
                }
            }
            msg::EVENT => {
                if let Some(v) = value() {
                    self.deliver(id, Input::Event(to_host(&v)));
                }
            }
            msg::REPLY => {
                if let Some(v) = value() {
                    let reply = HostReply::Value(to_host(&v));
                    self.deliver(
                        id,
                        Input::Reply {
                            call: record.call,
                            reply,
                        },
                    );
                }
            }
            msg::REPLY_ERROR => {
                if let Some(Value::List(items)) = value()
                    && let [Value::Str(exception), Value::Str(message)] = items.as_slice()
                {
                    let reply = HostReply::Error {
                        exception: exception.clone(),
                        message: message.clone(),
                    };
                    self.deliver(
                        id,
                        Input::Reply {
                            call: record.call,
                            reply,
                        },
                    );
                }
            }
            msg::RESYNC => self.deliver(id, Input::Resync),
            msg::DEVICES => match value().as_ref().and_then(Devices::parse) {
                Some(devices) => self.deliver(id, Input::Devices(devices)),
                None => eprintln!("computer {id}: malformed DEVICES message"),
            },
            msg::LINKS => {
                if let Some(Value::List(items)) = value()
                    && let [Value::Bool(on), Value::List(cards)] = items.as_slice()
                {
                    let cards = cards.iter().filter_map(Value::as_int).collect();
                    self.deliver(id, Input::Links { on: *on, cards });
                }
            }
            msg::RUN => {
                if let Some(Value::Str(path)) = value() {
                    self.deliver(id, Input::Run(path));
                }
            }
            msg::STOP_PROGRAM => self.deliver(id, Input::StopProgram),
            msg::STATS => {
                let call = record.call;
                if !self.try_deliver(id, Input::Stats { call }) {
                    let out = self.out.clone();
                    let record = Record {
                        kind: msg::STATS_REPLY,
                        computer: id,
                        call,
                    };
                    let payload = Value::None.encode();
                    // Fails only while the VM shuts down.
                    self.compute
                        .spawn(async move { out.send(Outgoing { record, payload }).await });
                }
            }
            msg::FILES => self.files(record.call, value()),
            msg::MONITOR_VIEW => {
                if let Some(Value::List(items)) = value()
                    && let [Value::Int(viewers), Value::Bool(keyframe)] = items.as_slice()
                {
                    let view = View {
                        wall: id,
                        viewers: (*viewers).clamp(0, u32::MAX as i64) as u32,
                        keyframe: *keyframe,
                    };
                    // Fails only while the VM shuts down.
                    let _ = self.views.send(view);
                }
            }
            msg::MONITOR_GONE => self.monitors.remove(id),
            kind => eprintln!("computer {id}: unknown message kind {kind}"),
        }
    }

    /// Serves a [`msg::FILES`] request on a blocking thread, since it does file I/O, and
    /// replies when it is done. Requests don't wait for each other; those on the same
    /// volume take turns on its lock.
    fn files(&mut self, call: u32, payload: Option<Value>) {
        let volumes = self.volumes.clone();
        let out = self.out.clone();
        self.compute.spawn(async move {
            let outcome = match payload {
                Some(payload) => {
                    tokio::task::spawn_blocking(move || files::request(&volumes, &payload))
                        .await
                        .unwrap_or_else(|_| {
                            Err(("OSError".into(), "internal error in the VM".into()))
                        })
                }
                None => Err(("ValueError".into(), "malformed files request".into())),
            };
            let (kind, value) = files::reply(outcome);
            let record = Record {
                kind,
                computer: 0,
                call,
            };
            // Fails only while the VM shuts down, when nothing can be sent anyway.
            let _ = out
                .send(Outgoing {
                    record,
                    payload: value.encode(),
                })
                .await;
        });
    }

    pub fn start(&mut self, id: u32, config: Config) {
        // Opportunistically prune finished computer/stopping entries.
        self.stopping.retain(|_, h| !h.is_finished());
        self.computers.retain(|_, (tx, _)| !tx.is_closed());
        if let Some((tx, _)) = self.computers.get(&id)
            && tx.send(Input::Restart(Box::new(config.clone()))).is_ok()
        {
            return;
        }
        let prev = self
            .computers
            .remove(&id)
            .map(|(_, h)| h)
            .or_else(|| self.stopping.remove(&id));
        let (tx, rx) = mpsc::unbounded_channel();
        let (volumes, monitors) = (self.volumes.clone(), self.monitors.clone());
        let out = self.out.clone();
        let handle = self.compute.clone();
        let computer = Computer::new(id, config, out.clone(), rx, volumes, monitors);
        let task = self.compute.spawn(async move {
            if let Some(prev) = prev {
                let _ = prev.await;
            }
            let mut guard = CrashGuard {
                id,
                out,
                handle,
                armed: true,
            };
            computer.run().await;
            guard.armed = false;
        });
        self.computers.insert(id, (tx, task));
    }

    fn deliver(&mut self, id: u32, input: Input) {
        self.try_deliver(id, input);
    }

    /// Passes `input` to computer `id`'s task. Returns whether there is one.
    fn try_deliver(&mut self, id: u32, input: Input) -> bool {
        let Some((tx, _)) = self.computers.get(&id) else {
            return false;
        };
        if tx.send(input).is_err() {
            self.computers.remove(&id);
            return false;
        }
        true
    }
}

/// Passes on who looks at each monitor wall, in the order Minecraft said it per wall,
/// without letting one busy or backpressured wall stall updates for other walls.
async fn watch_views(
    monitors: Monitors,
    mut views: mpsc::UnboundedReceiver<View>,
    out: mpsc::Sender<Outgoing>,
) {
    let mut active: HashMap<u32, mpsc::UnboundedSender<View>> = HashMap::new();
    while let Some(mut view) = views.recv().await {
        active.retain(|_, tx| !tx.is_closed());
        if let Some(tx) = active.get(&view.wall) {
            match tx.send(view) {
                Ok(()) => continue,
                Err(mpsc::error::SendError(v)) => {
                    active.remove(&v.wall);
                    view = v;
                }
            }
        }
        let wall_id = view.wall;
        let (tx, mut rx) = mpsc::unbounded_channel();
        let _ = tx.send(view);
        active.insert(wall_id, tx);
        let monitors = monitors.clone();
        let out = out.clone();
        tokio::spawn(async move {
            loop {
                while let Ok(v) = rx.try_recv() {
                    apply_view(&monitors, &out, v).await;
                }
                // Close before checking once more so no view sent concurrently is lost.
                rx.close();
                if let Ok(v) = rx.try_recv() {
                    apply_view(&monitors, &out, v).await;
                    continue;
                }
                break;
            }
        });
    }
}

async fn apply_view(monitors: &Monitors, out: &mpsc::Sender<Outgoing>, view: View) {
    let Some(wall) = monitors.get(view.wall) else {
        return;
    };
    let mut monitor = wall.lock().await;
    monitor.viewers = view.viewers;
    if view.keyframe {
        monitor.flush(view.wall, out, true).await;
    }
}

/// Reports computer `id` crashed if its task unwinds from a panic, without allocating a
/// second tokio task per computer.
struct CrashGuard {
    id: u32,
    out: mpsc::Sender<Outgoing>,
    handle: Handle,
    armed: bool,
}

impl Drop for CrashGuard {
    fn drop(&mut self) {
        if !self.armed || !std::thread::panicking() {
            return;
        }
        let message = "The computer crashed because of an internal error in the VM";
        let payload =
            Value::List(vec![Value::Int(msg::STATE_CRASHED), Value::str(message)]).encode();
        let msg = Outgoing {
            record: Record {
                kind: msg::STATE,
                computer: self.id,
                call: 0,
            },
            payload,
        };
        if let Err(mpsc::error::TrySendError::Full(msg)) = self.out.try_send(msg) {
            let out = self.out.clone();
            self.handle.spawn(async move {
                let _ = out.send(msg).await;
            });
        }
    }
}

#[cfg(test)]
mod tests;
