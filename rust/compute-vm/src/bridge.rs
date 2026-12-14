//! The VM's end of the shared-memory bridge. One thread reads ring 0 (JVM → VM) and another
//! writes ring 1 (VM → JVM), so messages never wait behind busy computers, and neither
//! needs async I/O, whose standard streams go through extra threads.
//!
//! Doorbells are the VM's standard streams. Minecraft writes a byte to the VM's stdin when
//! it puts a message in ring 0 while the VM sleeps, and the VM writes a byte to its stdout
//! when it puts a message in ring 1 while Minecraft sleeps. Stdin reaching end-of-file means
//! Minecraft is gone.

use std::collections::VecDeque;
use std::io::{ErrorKind, Read, Write};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use compute_protocol::msg;
use compute_protocol::ring::{Consumer, KIND_PAD, Producer, PushError, Record};
use tokio::sync::mpsc::{
    self,
    error::{TryRecvError, TrySendError},
};

/// A message for Minecraft.
pub struct Outgoing {
    pub record: Record,
    pub payload: Vec<u8>,
}

impl Outgoing {
    /// Zero-payload wake sentinel (ignored by `write_loop`) used to wake a sleeping writer
    /// when a high-priority control reply (`PONG`) is queued.
    fn wake() -> Outgoing {
        Outgoing {
            record: Record {
                kind: KIND_PAD,
                computer: 0,
                call: 0,
            },
            payload: Vec::new(),
        }
    }
}

/// Bounded high-priority lane for control replies (`PONG`), drained by `write_loop` ahead
/// of normal outbox traffic so `read_loop` never blocks on a full outbox.
#[derive(Clone)]
pub struct Priority(Arc<Mutex<VecDeque<Outgoing>>>);

const MAX_PRIORITY: usize = 64;

impl Priority {
    pub fn new() -> Priority {
        Priority(Arc::new(Mutex::new(VecDeque::new())))
    }

    fn push(&self, msg: Outgoing) {
        let mut q = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if q.len() >= MAX_PRIORITY {
            q.pop_front();
        }
        q.push_back(msg);
    }

    fn pop(&self) -> Option<Outgoing> {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).pop_front()
    }
}

/// How many messages may wait for ring space before senders have to wait.
pub const OUTBOX_CAPACITY: usize = 4096;

/// How long the writer first waits for room in a full ring, doubling up to the max.
const MIN_PAUSE: Duration = Duration::from_micros(20);
const MAX_PAUSE: Duration = Duration::from_millis(1);

/// How long a bridge thread spins with nothing to do before it sleeps. Messages come in
/// bursts, and waking a sleeping thread takes far longer than a short spin. With one core,
/// spinning only delays the work that would end it.
fn spin_time() -> Duration {
    static SPIN: OnceLock<Duration> = OnceLock::new();
    *SPIN.get_or_init(|| {
        let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
        if cores > 1 {
            Duration::from_micros(50)
        } else {
            Duration::ZERO
        }
    })
}

/// Reads messages from `ring` and passes each to `handle`, until stdin closes. Answers
/// [`msg::PING`] itself, through the non-blocking `priority` lane, so a full outbox never
/// stalls reading ring 0.
pub fn read_loop(
    ring: &mut Consumer,
    out: &mpsc::Sender<Outgoing>,
    priority: &Priority,
    mut handle: impl FnMut(Record, &[u8]),
) {
    let mut stdin = std::io::stdin().lock();
    let mut bell = [0u8; 256];
    let mut payload = Vec::new();
    loop {
        while let Some(record) = ring.pop(&mut payload) {
            if record.kind == msg::PING {
                let pong = Outgoing {
                    record: Record {
                        kind: msg::PONG,
                        ..record
                    },
                    payload: payload.clone(),
                };
                priority.push(pong);
                // Wake `write_loop` if it is sleeping on an empty outbox; if the outbox is
                // full, `write_loop` is already awake and checks `priority` first.
                match out.try_send(Outgoing::wake()) {
                    Ok(()) | Err(TrySendError::Full(_)) => {}
                    Err(TrySendError::Closed(_)) => return,
                }
            } else {
                handle(record, &payload);
            }
        }
        if spin_until(|| !ring.is_empty()) {
            continue;
        }
        ring.will_sleep();
        if !ring.is_empty() {
            ring.awake();
            continue;
        }
        let read = stdin.read(&mut bell);
        ring.awake();
        match read {
            Ok(0) => return,
            Err(e) if e.kind() != ErrorKind::Interrupted => return,
            _ => {}
        }
    }
}

/// Spins for up to [`spin_time`] until `ready`; returns whether it became so.
fn spin_until(mut ready: impl FnMut() -> bool) -> bool {
    let end = Instant::now() + spin_time();
    while Instant::now() < end {
        if ready() {
            return true;
        }
        std::hint::spin_loop();
    }
    false
}

/// Writes messages from `priority` (first) and `outbox` into `ring`, ringing Minecraft's
/// doorbell when it sleeps. Returns when every sender has gone, or Minecraft has.
pub fn write_loop(mut ring: Producer, mut outbox: mpsc::Receiver<Outgoing>, priority: Priority) {
    let mut stdout = std::io::stdout().lock();
    // Rung once everything queued is in the ring, rather than once per message.
    let mut wake = false;
    loop {
        let msg = if let Some(msg) = priority.pop() {
            msg
        } else {
            match outbox.try_recv() {
                Ok(msg) => msg,
                Err(TryRecvError::Disconnected) => match priority.pop() {
                    Some(msg) => msg,
                    None => break,
                },
                Err(TryRecvError::Empty) => {
                    if std::mem::take(&mut wake) && !ring_bell(&mut stdout) {
                        return;
                    }
                    match next(&mut outbox, &priority) {
                        Some(msg) => msg,
                        None => break,
                    }
                }
            }
        };
        if msg.record.kind == KIND_PAD {
            continue;
        }
        if !push(&mut ring, &msg, &mut wake, &mut stdout) {
            return;
        }
    }
    if wake {
        ring_bell(&mut stdout);
    }
}

/// Takes the next message, spinning for a moment before sleeping; `None` once every sender
/// has gone.
fn next(outbox: &mut mpsc::Receiver<Outgoing>, priority: &Priority) -> Option<Outgoing> {
    let end = Instant::now() + spin_time();
    loop {
        if let Some(msg) = priority.pop() {
            return Some(msg);
        }
        match outbox.try_recv() {
            Ok(msg) => return Some(msg),
            Err(TryRecvError::Disconnected) => return priority.pop(),
            Err(TryRecvError::Empty) if Instant::now() < end => std::hint::spin_loop(),
            Err(TryRecvError::Empty) => return outbox.blocking_recv(),
        }
    }
}

/// Puts `msg` in the ring, waiting as long as Minecraft takes to make room. Sets `wake` if
/// Minecraft's doorbell is due. Returns false if Minecraft is gone.
fn push(ring: &mut Producer, msg: &Outgoing, wake: &mut bool, stdout: &mut impl Write) -> bool {
    let mut pause = MIN_PAUSE;
    loop {
        match ring.try_push(msg.record, &msg.payload) {
            Ok(due) => {
                *wake |= due;
                return true;
            }
            Err(PushError::Full) => {
                // Minecraft must be awake to make room.
                if std::mem::take(wake) && !ring_bell(stdout) {
                    return false;
                }
                std::thread::sleep(pause);
                pause = (pause * 2).min(MAX_PAUSE);
            }
            Err(PushError::TooLarge) => {
                eprintln!(
                    "dropping a {}-byte message of kind {} for computer {}: larger than the ring allows",
                    msg.payload.len(),
                    msg.record.kind,
                    msg.record.computer
                );
                return true;
            }
        }
    }
}

/// Rings Minecraft's doorbell. Returns false if Minecraft is gone.
fn ring_bell(stdout: &mut impl Write) -> bool {
    stdout.write_all(&[1]).and_then(|()| stdout.flush()).is_ok()
}
