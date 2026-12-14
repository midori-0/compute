//! One computer, run as a tokio task: its program, screen, filesystem and event queue.
//!
//! The task runs the program in slices of [`FUEL_SLICE`] instructions and yields to tokio
//! between them, so busy computers share the worker threads fairly. A computer waiting for
//! input or a reply awaits its inbox and costs nothing until a message arrives.
//!
//! What a program asks of its computer, its host calls, is carried out in [`calls`].

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::path::PathBuf;
use std::time::Duration;

use compute_lang::{HostReply, HostRequest, HostValue, ModuleLoader, ModuleSource, Outcome, Vm};
use compute_protocol::msg::{self, Value};
use compute_protocol::ring::Record;
use tokio::sync::mpsc;
use tokio::time::Instant;

use crate::bridge::Outgoing;
use crate::fs::{Fs, Mount, Volumes};
use crate::input::LineEditor;
use crate::monitors::{Monitors, SharedMonitor};
use crate::rom;
use crate::screen::Screen;

mod calls;

use calls::error;

/// Maximum UTF-8 byte length of a `STATE` message (matches Java `ComputerStatePayload`).
const MAX_STATE_MESSAGE: usize = 4096;

/// Instructions run between yields to tokio: roughly a millisecond.
pub const FUEL_SLICE: u64 = 100_000;
/// How long a slice may keep answering host calls before yielding.
pub const SLICE_TIME: Duration = Duration::from_millis(1);
/// A program that stops to wait has its screen changes sent at once, so an animation that
/// draws a frame and then sleeps sends whole frames. One that runs this long without
/// waiting has its changes sent anyway, at most this often, so long work still shows.
pub const FRAME_INTERVAL: Duration = Duration::from_millis(33);
/// Events queued beyond this are dropped.
pub const MAX_EVENTS: usize = 256;
/// How far back a computer's CPU use is reported (see [`msg::STATS_REPLY`]).
const CPU_WINDOW: Duration = Duration::from_secs(60);
/// A computer that waits collects its garbage once its memory has grown by this much since
/// it last did, or by a quarter of what it held then if that is more.
const IDLE_COLLECT_GROWTH: usize = 16 * 1024;
/// Lines of `input()` history kept.
pub const MAX_HISTORY: usize = 100;
/// What a Handheld Programmer's Stop starts in place of the stopped program: the terminal
/// again, told to say why rather than show its banner. Read as boot reads it, so the
/// terminal's code is the ROM's shared code.
const STOPPED_BOOT: &str = "import computer\n\
import host\n\
computer.run(host.call('fs.read', '/rom/programs/terminal.py', False), \
'/rom/programs/terminal.py', ['terminal', '--stopped'])\n";

/// What Minecraft sets when it starts a computer (the START message).
#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    pub root: PathBuf,
    pub width: usize,
    pub height: usize,
    pub line_height: u32,
    pub memory_limit: usize,
    pub disk_capacity: u64,
    pub label: Option<String>,
    /// The mod's version, as Minecraft reports it.
    pub version: String,
    /// The most devices the computer may use (set by its tier).
    pub device_limit: usize,
    /// The devices it can reach when it starts.
    pub devices: Devices,
    /// The program to boot instead of the ROM's `boot.py` (tests only).
    pub boot: Option<(String, String)>,
    /// How long a program runs without waiting before its screen is sent anyway:
    /// [`FRAME_INTERVAL`], except in tests that must not depend on the machine's speed.
    pub frame_interval: Duration,
}

impl Config {
    /// Parses a START payload.
    pub fn parse(v: &Value) -> Option<Config> {
        let Value::List(items) = v else {
            return None;
        };
        let int = |i: usize| items.get(i).and_then(Value::as_int).filter(|&n| n > 0);
        Some(Config {
            root: PathBuf::from(items.first()?.as_str()?),
            width: int(1)? as usize,
            height: int(2)? as usize,
            line_height: int(3)? as u32,
            memory_limit: int(4)? as usize,
            disk_capacity: int(5)? as u64,
            label: items.get(6).and_then(Value::as_str).map(String::from),
            version: items
                .get(7)
                .and_then(Value::as_str)
                .unwrap_or(env!("CARGO_PKG_VERSION"))
                .to_string(),
            device_limit: items.get(8).and_then(Value::as_int).unwrap_or(0).max(0) as usize,
            devices: items.get(9).and_then(Devices::parse).unwrap_or_default(),
            boot: None,
            frame_interval: FRAME_INTERVAL,
        })
    }
}

/// A device the computer can reach: its name on the network, its types, the ID of the
/// block it is, for a drive the disc in it, and for a monitor its wall.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Device {
    pub name: String,
    pub types: Vec<String>,
    pub block: String,
    pub disc: Option<Disc>,
    pub monitor: Option<Wall>,
}

/// The monitor wall a monitor device is: its ID, which names its picture in
/// [`crate::monitors::Monitors`], its size in pixels and in blocks, and the height of its
/// text until a program sets it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Wall {
    pub id: u32,
    pub width: u32,
    pub height: u32,
    pub blocks_wide: u32,
    pub blocks_high: u32,
    pub line_height: u32,
}

impl Wall {
    /// Parses `[wall, width, height, blocks_wide, blocks_high, line_height]`, all ints.
    fn parse(v: &Value) -> Option<Wall> {
        let Value::List(items) = v else {
            return None;
        };
        let [id, width, height, blocks_wide, blocks_high, line_height] = items.as_slice() else {
            return None;
        };
        let int = |v: &Value| {
            v.as_int()
                .filter(|&n| n > 0 && n <= u32::MAX as i64)
                .map(|n| n as u32)
        };
        Some(Wall {
            id: int(id)?,
            width: int(width)?,
            height: int(height)?,
            blocks_wide: int(blocks_wide)?,
            blocks_high: int(blocks_high)?,
            line_height: int(line_height)?,
        })
    }
}

/// A data or ROM disc in a drive, which the computer mounts at `/discs/<drive name>`: the
/// directory holding its files, its capacity, and whether it is a ROM disc.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Disc {
    pub root: PathBuf,
    pub capacity: u64,
    pub read_only: bool,
}

impl Disc {
    /// Parses `[root: str, capacity: int, read_only: bool]`.
    fn parse(v: &Value) -> Option<Disc> {
        let Value::List(items) = v else {
            return None;
        };
        match items.as_slice() {
            [
                Value::Str(root),
                Value::Int(capacity),
                Value::Bool(read_only),
            ] => Some(Disc {
                root: PathBuf::from(root),
                capacity: (*capacity).max(0) as u64,
                read_only: *read_only,
            }),
            _ => None,
        }
    }
}

/// Types any block may have, beside the ones that say what kind of device it is (Java's
/// `DeviceTypes`).
const GENERIC_TYPES: &[&str] = &["inventory", "fluid_tank", "energy_storage"];

impl Device {
    /// Whether `other` is still this device: the same name, and the same kind. Its block
    /// and generic types can change while it stays itself, as when a cauldron fills or
    /// copper ages.
    fn is_same(&self, other: &Device) -> bool {
        self.name == other.name && self.kind().eq(other.kind())
    }

    /// Its types that say what kind of device it is.
    fn kind(&self) -> impl Iterator<Item = &String> {
        self.types
            .iter()
            .filter(|t| !GENERIC_TYPES.contains(&t.as_str()))
    }
}

/// The devices a computer can reach, from a DEVICES message or the START config.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Devices {
    /// How many devices its network has. Above the computer's limit, Minecraft sends none
    /// of them and the computer can't use any.
    pub count: usize,
    /// Sorted by name, each name once.
    pub list: Vec<Device>,
}

impl Devices {
    /// Parses `[count: int, [[name: str, types: [str], block: str, disc, wall], ...]]`,
    /// where `disc` is None or a drive's disc (see [`Disc::parse`]), and `wall`, only on a
    /// monitor's entry, its wall (see [`Wall::parse`]). Malformed entries are skipped.
    pub fn parse(v: &Value) -> Option<Devices> {
        let Value::List(items) = v else {
            return None;
        };
        let [Value::Int(count), Value::List(entries)] = items.as_slice() else {
            return None;
        };
        let mut list: Vec<Device> = entries
            .iter()
            .filter_map(|e| match e {
                Value::List(fields) => match fields.as_slice() {
                    [
                        Value::Str(name),
                        Value::List(types),
                        Value::Str(block),
                        rest @ ..,
                    ] if rest.len() <= 2 => Some(Device {
                        name: name.clone(),
                        types: types
                            .iter()
                            .filter_map(|t| t.as_str().map(String::from))
                            .collect(),
                        block: block.clone(),
                        disc: rest.first().and_then(Disc::parse),
                        monitor: rest.get(1).and_then(Wall::parse),
                    }),
                    _ => None,
                },
                _ => None,
            })
            .collect();
        list.sort_by(|a, b| a.name.cmp(&b.name));
        list.dedup_by(|a, b| a.name == b.name);
        Some(Devices {
            count: (*count).max(0) as usize,
            list,
        })
    }

    fn get(&self, name: &str) -> Option<&Device> {
        self.list
            .binary_search_by(|d| d.name.as_str().cmp(name))
            .ok()
            .map(|i| &self.list[i])
    }
}

/// Messages to a computer's task.
#[derive(Debug)]
pub enum Input {
    Event(HostValue),
    Reply {
        call: u32,
        reply: HostReply,
    },
    Devices(Devices),
    Resync,
    Restart(Box<Config>),
    Stop,
    /// The computer's links to Link Cards ([`msg::LINKS`]).
    Links {
        on: bool,
        cards: Vec<i64>,
    },
    /// A Handheld Programmer's Run ([`msg::RUN`]).
    Run(String),
    /// A Handheld Programmer's Stop ([`msg::STOP_PROGRAM`]).
    StopProgram,
    /// The admin commands' question ([`msg::STATS`]).
    Stats {
        call: u32,
    },
}

/// How long a computer ran in each of the last [`CPU_WINDOW`] seconds.
struct CpuMeter {
    started: Instant,
    /// Nanoseconds run in each second since `started`, at that second modulo their count.
    seconds: [u64; CPU_WINDOW.as_secs() as usize],
    /// The second since `started` that `seconds` was last brought up to.
    now: u64,
}

impl CpuMeter {
    fn new() -> CpuMeter {
        CpuMeter {
            started: Instant::now(),
            seconds: [0; CPU_WINDOW.as_secs() as usize],
            now: 0,
        }
    }

    /// Moves on to the second `at` is in, clearing the seconds that passed meanwhile.
    fn advance(&mut self, at: Instant) {
        let second = at.saturating_duration_since(self.started).as_secs();
        let n = self.seconds.len() as u64;
        if second >= self.now + n {
            self.seconds.fill(0);
        } else {
            for s in self.now + 1..=second {
                self.seconds[(s % n) as usize] = 0;
            }
        }
        self.now = self.now.max(second);
    }

    fn add(&mut self, at: Instant, ran: Duration) {
        self.advance(at);
        let n = self.seconds.len() as u64;
        self.seconds[(self.now % n) as usize] += ran.as_nanos() as u64;
    }

    /// Nanoseconds run lately, and how long lately is: [`CPU_WINDOW`], or less for a
    /// computer started more recently.
    fn recent(&mut self, at: Instant) -> (u64, u64) {
        self.advance(at);
        let window = at.saturating_duration_since(self.started).min(CPU_WINDOW);
        (self.seconds.iter().sum(), window.as_nanos() as u64)
    }
}

/// What the computer is running, as the ROM's boot and terminal programs report it.
#[derive(Clone, Debug, PartialEq)]
enum Program {
    /// Booting: nothing has reported yet.
    Starting,
    /// The terminal is at its prompt.
    Terminal,
    /// A program is running, from this path.
    Running(String),
}

/// Loads modules from the ROM's `lib/` directory. The ROM's code is shared by every
/// computer (see `ModuleLoader::static_source`).
struct RomLoader;

impl ModuleLoader for RomLoader {
    fn load(&mut self, name: &str) -> Option<ModuleSource> {
        let path = format!("lib/{}.py", name.replace('.', "/"));
        rom::file(&path).map(|source| ModuleSource {
            source: source.into(),
            filename: format!("/rom/{path}"),
        })
    }

    fn static_source(&self, filename: &str) -> Option<&'static str> {
        filename.strip_prefix("/rom/").and_then(rom::file)
    }
}

/// What the program is doing.
enum Wait {
    /// Ready to run more instructions.
    Running,
    /// Editing a line for `input()`.
    Input(LineEditor),
    /// Waiting for the next event (`events`).
    Event,
    /// Sleeping until the given time (`time.sleep`); events arriving meanwhile are queued.
    Sleep(Instant),
    /// Waiting for Minecraft to answer the CALL with this ID, until `until`; events
    /// arriving meanwhile are queued.
    Reply {
        call: u32,
        until: Instant,
        timeout: Duration,
    },
    /// The program finished or was shut down; the screen stays as it was.
    Off,
}

/// Why the task's main loop ended.
enum Exit {
    Stop,
    Restart(Box<Config>),
}

pub struct Computer {
    id: u32,
    config: Config,
    out: mpsc::Sender<Outgoing>,
    inbox: mpsc::UnboundedReceiver<Input>,
    screen: Screen,
    /// Where the computer's disk is opened, shared with Minecraft's file requests.
    volumes: Volumes,
    fs: Option<Fs>,
    vm: Option<Vm>,
    wait: Wait,
    events: VecDeque<HostValue>,
    history: Vec<String>,
    /// A terminate request to deliver at the program's next host call.
    terminate: bool,
    last_frame: Instant,
    /// When the program last went back to running after waiting.
    running_since: Instant,
    resync: bool,
    /// Set when the program asks to reboot.
    reboot: bool,
    boot_time: Instant,
    program: Program,
    /// A Run that arrived while the computer was starting, for the terminal's first prompt.
    pending_run: Option<String>,
    /// What the files were like when the terminal's prompt started, with `input`'s
    /// refresh: a key pressed after they changed sends the terminal to find its programs
    /// again.
    prompt_files: Option<[u64; 3]>,
    /// The line the prompt was editing meanwhile, which the next `input` carries on.
    suspended_input: Option<LineEditor>,
    /// Whether the computer accepts new links, and the cards linked to it, as Minecraft
    /// last sent them.
    linking_on: bool,
    linked_cards: Vec<i64>,
    devices: Devices,
    /// Every monitor wall's picture, shared by all computers.
    monitors: Monitors,
    /// The walls this computer drew on since their changes were last sent, by wall ID.
    touched: HashMap<u32, SharedMonitor>,
    /// A picture for a wall that is gone, which the program draws on until it hears of the
    /// change (see `calls::monitor`).
    detached: Option<(u32, SharedMonitor)>,
    /// The last CALL's ID. It keeps counting across reboots, so a reply meant for the
    /// previous program can't be taken for one to the next.
    last_call: u32,
    /// The time spent running the program and sending its screens, across reboots.
    cpu: CpuMeter,
    /// The program's memory use after its last collection while waiting.
    collected_to: usize,
}

impl Computer {
    pub fn new(
        id: u32,
        config: Config,
        out: mpsc::Sender<Outgoing>,
        inbox: mpsc::UnboundedReceiver<Input>,
        volumes: Volumes,
        monitors: Monitors,
    ) -> Computer {
        Computer {
            id,
            screen: Screen::new(config.width, config.height, config.line_height),
            config,
            out,
            inbox,
            volumes,
            fs: None,
            vm: None,
            wait: Wait::Off,
            events: VecDeque::new(),
            history: Vec::new(),
            terminate: false,
            last_frame: Instant::now(),
            running_since: Instant::now(),
            resync: false,
            reboot: false,
            boot_time: Instant::now(),
            program: Program::Starting,
            pending_run: None,
            prompt_files: None,
            suspended_input: None,
            linking_on: false,
            linked_cards: Vec::new(),
            devices: Devices::default(),
            monitors,
            touched: HashMap::new(),
            detached: None,
            last_call: 0,
            cpu: CpuMeter::new(),
            collected_to: 0,
        }
    }

    /// Runs the computer until Minecraft stops it.
    pub async fn run(mut self) {
        loop {
            self.boot().await;
            match self.run_until_exit().await {
                Exit::Stop => break,
                Exit::Restart(config) => self.config = *config,
            }
        }
        // Dropping the VM frees the computer's memory.
    }

    async fn send(&mut self, kind: u16, call: u32, payload: Vec<u8>) {
        let record = Record {
            kind,
            computer: self.id,
            call,
        };
        // Fails only while the VM shuts down, when nothing can be sent anyway.
        let _ = self.out.send(Outgoing { record, payload }).await;
    }

    async fn send_state(&mut self, state: i64, message: &str) {
        let message = if message.len() <= MAX_STATE_MESSAGE {
            message
        } else {
            let mut end = MAX_STATE_MESSAGE;
            while end > 0 && !message.is_char_boundary(end) {
                end -= 1;
            }
            &message[..end]
        };
        let payload = Value::List(vec![Value::Int(state), Value::str(message)]).encode();
        self.send(msg::STATE, 0, payload).await;
    }

    async fn boot(&mut self) {
        let c = &self.config;
        self.screen = Screen::new(c.width, c.height, c.line_height);
        self.events.clear();
        self.terminate = false;
        self.reboot = false;
        self.boot_time = Instant::now();
        self.devices = c.devices.clone();
        self.vm = None;
        self.wait = Wait::Off;
        self.resync = true;
        self.program = Program::Starting;
        self.pending_run = None;
        self.suspended_input = None;
        // Opening measures everything on the disk: slow, blocking I/O, semaphore-bounded
        // so booting many computers at once doesn't flood tokio's blocking thread pool.
        let _open_permit = self.volumes.acquire_open_permit().await;
        let (root, capacity, volumes) = (c.root.clone(), c.disk_capacity, self.volumes.clone());
        match blocking(move || volumes.open(&root, capacity).map(Fs::computer)).await {
            Ok(fs) => self.fs = Some(fs),
            Err(e) => {
                let message = format!("cannot open the computer's files ({e})");
                self.send_state(msg::STATE_CRASHED, &message).await;
                return;
            }
        }
        drop(_open_permit);
        self.mount_discs().await;
        let c = &self.config;
        let (source, filename) = match &c.boot {
            Some((s, f)) => (s.clone(), f.clone()),
            None => (
                rom::file("boot.py").unwrap_or_default().to_string(),
                "/rom/boot.py".to_string(),
            ),
        };
        let mut vm = Vm::with_options(c.memory_limit, Box::new(RomLoader));
        if let Err(report) = vm.start(&source, &filename) {
            let _ = self.screen.print(&format!("{report}\n"));
            self.flush_screen(true).await;
            self.send_state(msg::STATE_OFF, &report.to_string()).await;
            return;
        }
        self.vm = Some(vm);
        self.collected_to = 0;
        self.wait = Wait::Running;
        self.running_since = Instant::now();
        self.send_state(msg::STATE_RUNNING, "").await;
    }

    async fn run_until_exit(&mut self) -> Exit {
        loop {
            // Take whatever has arrived without waiting.
            while let Ok(input) = self.inbox.try_recv() {
                if let Some(exit) = self.handle(input).await {
                    return exit;
                }
            }
            if std::mem::take(&mut self.reboot) {
                self.flush_screen(true).await;
                return Exit::Restart(Box::new(self.config.clone()));
            }
            if let Wait::Sleep(until) = self.wait
                && until <= Instant::now()
            {
                self.resume(HostReply::Value(HostValue::None));
            }
            if let Wait::Reply { until, .. } = self.wait
                && until <= Instant::now()
            {
                self.call_timed_out().await;
            }
            if matches!(self.wait, Wait::Running) {
                self.run_slice().await;
                let running = matches!(self.wait, Wait::Running);
                self.flush_screen(!running).await;
                if running {
                    tokio::task::yield_now().await;
                }
                continue;
            }
            self.flush_screen(true).await;
            self.collect_while_waiting();
            let input = match self.wait {
                Wait::Sleep(until) | Wait::Reply { until, .. } => {
                    tokio::select! {
                        input = self.inbox.recv() => input,
                        _ = tokio::time::sleep_until(until) => continue,
                    }
                }
                _ => self.inbox.recv().await,
            };
            match input {
                Some(input) => {
                    if let Some(exit) = self.handle(input).await {
                        return exit;
                    }
                }
                None => return Exit::Stop,
            }
        }
    }

    /// Collects the program's garbage while it waits, if it made enough. A computer that
    /// started up and now waits at its prompt holds only what it uses: its heap's own
    /// collections start only after much more growth than an idle computer makes.
    fn collect_while_waiting(&mut self) {
        let Some(vm) = &mut self.vm else {
            return;
        };
        let used = vm.memory_stats().used_bytes;
        if used >= self.collected_to + IDLE_COLLECT_GROWTH.max(self.collected_to / 4) {
            // A program waiting for the host is paused between instructions.
            vm.collect_garbage();
            self.collected_to = vm.memory_stats().used_bytes;
        }
    }

    /// Gives up on the CALL the program waits for: tells Minecraft not to run it if it
    /// hasn't started, and raises `TimeoutError`.
    async fn call_timed_out(&mut self) {
        let Wait::Reply { call, timeout, .. } = self.wait else {
            return;
        };
        self.send(msg::CANCEL, call, Vec::new()).await;
        self.resume(error(
            "TimeoutError",
            &format!(
                "the device didn't answer within {} s",
                timeout.as_secs_f64()
            ),
        ));
    }

    /// Handles a message from Minecraft. Returns `Some` when the computer must stop or
    /// restart.
    async fn handle(&mut self, input: Input) -> Option<Exit> {
        match input {
            Input::Stop => {
                if let Wait::Reply { call, .. } = self.wait {
                    self.send(msg::CANCEL, call, Vec::new()).await;
                }
                return Some(Exit::Stop);
            }
            Input::Restart(config) => {
                // Minecraft has no use for the old program's call any more.
                if let Wait::Reply { call, .. } = self.wait {
                    self.send(msg::CANCEL, call, Vec::new()).await;
                }
                return Some(Exit::Restart(config));
            }
            Input::Resync => self.resync = true,
            Input::Reply { call, reply } => {
                // A reply to a call the program gave up on, or to the previous program's,
                // is dropped.
                if matches!(self.wait, Wait::Reply { call: c, .. } if c == call) {
                    self.resume(reply);
                }
            }
            Input::Devices(devices) => self.set_devices(devices).await,
            Input::Event(event) => self.event(event).await,
            Input::Links { on, mut cards } => {
                cards.sort_unstable();
                cards.dedup();
                self.linking_on = on;
                self.linked_cards = cards;
            }
            Input::Run(path) => self.run_from_programmer(path),
            Input::StopProgram => self.stop_program().await,
            Input::Stats { call } => {
                let (used, peak) = match &self.vm {
                    Some(vm) => {
                        let m = vm.memory_stats();
                        (m.used_bytes, m.peak_bytes)
                    }
                    None => (0, 0),
                };
                let (cpu, window) = self.cpu.recent(Instant::now());
                let int = |n: u64| Value::Int(n.min(i64::MAX as u64) as i64);
                let payload = Value::List(vec![
                    int(used as u64),
                    int(peak as u64),
                    int(self.config.memory_limit as u64),
                    int(cpu),
                    int(window),
                ]);
                self.send(msg::STATS_REPLY, call, payload.encode()).await;
            }
        }
        None
    }

    /// Runs `path` as if its name had been typed at the terminal's prompt: the line typed
    /// so far goes, and the terminal shows the name and runs it. While the computer starts,
    /// or the terminal is on its way to the prompt (it reports the prompt just before it
    /// waits there), the run waits for the prompt. While a program runs, Minecraft has
    /// already refused it, so a late one is dropped.
    fn run_from_programmer(&mut self, path: String) {
        match (&self.program, &mut self.wait) {
            (Program::Terminal, Wait::Input(editor)) => {
                editor.cancel(&mut self.screen);
                self.resume(HostReply::Value(run_request(path)));
            }
            (Program::Starting | Program::Terminal, _) => self.pending_run = Some(path),
            _ => {}
        }
    }

    /// Stops the running program at once, whatever it is doing: its interpreter is
    /// dropped, so nothing in it can catch the stop, and the terminal starts again below
    /// the program's output, saying it was stopped. At the prompt there is nothing to stop.
    async fn stop_program(&mut self) {
        if !matches!(self.program, Program::Running(_)) || self.vm.is_none() {
            return;
        }
        // Minecraft has no use for the stopped program's device call any more.
        if let Wait::Reply { call, .. } = self.wait {
            self.send(msg::CANCEL, call, Vec::new()).await;
        }
        self.vm = None;
        self.events.clear();
        self.terminate = false;
        self.pending_run = None;
        self.suspended_input = None;
        self.screen.set_cursor_visible(false);
        if self.screen.cursor_x != 0 {
            self.screen.newline();
        }
        let mut vm = Vm::with_options(self.config.memory_limit, Box::new(RomLoader));
        if let Err(report) = vm.start(STOPPED_BOOT, "/rom/stopped.py") {
            // The ROM is part of the VM, so this is a VM bug; the computer is left off.
            self.print(&format!("{report}\n"));
            self.wait = Wait::Off;
            return;
        }
        self.vm = Some(vm);
        self.collected_to = 0;
        self.wait = Wait::Running;
        self.running_since = Instant::now();
        self.program = Program::Starting;
    }

    /// Takes the new list of reachable devices, and tells the program what changed. While
    /// there are more than the computer may use, the last usable list is kept, so events
    /// describe the change between usable lists.
    async fn set_devices(&mut self, devices: Devices) {
        if devices.count > self.config.device_limit {
            self.devices.count = devices.count;
            return;
        }
        let old = std::mem::replace(&mut self.devices, devices);
        self.detached = None;
        // Before the events, so a program that hears of a drive finds its disc mounted.
        self.mount_discs().await;
        // A device that changes form keeps its name and stays itself, so it neither goes
        // nor comes.
        let gone: Vec<Device> = old
            .list
            .iter()
            .filter(|d| !self.devices.get(&d.name).is_some_and(|n| n.is_same(d)))
            .cloned()
            .collect();
        let new: Vec<Device> = self
            .devices
            .list
            .iter()
            .filter(|d| !old.get(&d.name).is_some_and(|o| o.is_same(d)))
            .cloned()
            .collect();
        for (name, list) in [("device_removed", gone), ("device_added", new)] {
            for d in list {
                let types = d.types.into_iter().map(HostValue::Str).collect();
                let event = HostValue::List(vec![
                    HostValue::Str(name.into()),
                    HostValue::Str(d.name),
                    HostValue::List(types),
                    HostValue::Str(d.block),
                ]);
                self.event(event).await;
            }
        }
    }

    /// Mounts the discs in the drives the computer can reach at `/discs/<drive name>`, and
    /// unmounts the ones no longer there. Opening a disc measures it, so this blocks.
    async fn mount_discs(&mut self) {
        let Some(mut fs) = self.fs.take() else {
            return;
        };
        // Over the device limit the drives can't be used, so neither can their discs.
        let usable = self.devices.count <= self.config.device_limit;
        let discs: Vec<(String, Disc)> = self
            .devices
            .list
            .iter()
            .filter(|_| usable)
            .filter_map(|d| Some((d.name.clone(), d.disc.clone()?)))
            .collect();
        let _open_permit = self.volumes.acquire_open_permit().await;
        let volumes = self.volumes.clone();
        let fs = blocking(move || {
            let mut mounts = BTreeMap::new();
            for (name, disc) in discs {
                // A disc whose files can't be opened is left out, as if the drive were empty.
                if let Ok(volume) = volumes.open(&disc.root, disc.capacity) {
                    let read_only = disc.read_only;
                    mounts.insert(name, Mount { volume, read_only });
                }
            }
            fs.set_discs(mounts);
            fs
        })
        .await;
        drop(_open_permit);
        self.fs = Some(fs);
    }

    /// Whether the files changed since the terminal's prompt started (see `prompt_files`).
    fn files_changed(&self) -> bool {
        match (&self.prompt_files, &self.fs) {
            (Some(then), Some(fs)) => fs.changes() != *then,
            _ => false,
        }
    }

    /// Fails unless the computer may use the devices it can reach.
    fn check_device_limit(&self) -> Result<(), HostReply> {
        let (count, limit) = (self.devices.count, self.config.device_limit);
        if count > limit {
            return Err(error(
                "DeviceError",
                &format!(
                    "this computer can use at most {limit} devices, and its network has {count}"
                ),
            ));
        }
        Ok(())
    }

    async fn event(&mut self, event: HostValue) {
        let is_terminate = matches!(&event, HostValue::List(items)
            if matches!(items.first(), Some(HostValue::Str(n)) if n == "terminate"));
        let files_changed = matches!(self.wait, Wait::Input(_)) && self.files_changed();
        match &mut self.wait {
            Wait::Off => {}
            Wait::Input(_) if is_terminate => {
                self.screen.set_cursor_visible(false);
                self.screen.newline();
                self.resume(HostReply::Error {
                    exception: "KeyboardInterrupt".into(),
                    message: String::new(),
                });
            }
            Wait::Input(_) if files_changed => {
                // Files changed while the prompt waited, perhaps saved from a Handheld
                // Programmer: the terminal finds its programs again before this key, and
                // the line carries on.
                if let Wait::Input(editor) = std::mem::replace(&mut self.wait, Wait::Running) {
                    self.suspended_input = Some(editor);
                }
                self.events.push_front(event);
                self.resume(HostReply::Value(HostValue::None));
            }
            Wait::Input(editor) => {
                if let Some(line) = editor.handle(&event, &mut self.screen, &self.history) {
                    self.remember(&line);
                    self.resume(HostReply::Value(HostValue::Str(line)));
                }
            }
            Wait::Event | Wait::Sleep(_) if is_terminate => {
                self.resume(HostReply::Error {
                    exception: "KeyboardInterrupt".into(),
                    message: String::new(),
                });
            }
            Wait::Reply { call, .. } if is_terminate => {
                let call = *call;
                self.send(msg::CANCEL, call, Vec::new()).await;
                self.resume(HostReply::Error {
                    exception: "KeyboardInterrupt".into(),
                    message: String::new(),
                });
            }
            Wait::Event => self.resume(HostReply::Value(event)),
            Wait::Running if is_terminate => self.terminate = true,
            Wait::Running | Wait::Sleep(_) | Wait::Reply { .. } => {
                if self.events.len() < MAX_EVENTS {
                    self.events.push_back(event);
                }
            }
        }
    }

    fn remember(&mut self, line: &str) {
        if !line.is_empty() && self.history.last().is_none_or(|l| l != line) {
            self.history.push(line.to_string());
            if self.history.len() > MAX_HISTORY {
                self.history.remove(0);
            }
        }
    }

    fn resume(&mut self, reply: HostReply) {
        if let Some(vm) = &mut self.vm {
            vm.resume(reply);
            // A host call answered on the spot, such as drawing, isn't a wait.
            if !matches!(self.wait, Wait::Running) {
                self.running_since = Instant::now();
            }
            self.wait = Wait::Running;
        }
    }

    /// Runs the program for about one slice: [`FUEL_SLICE`] instructions, plus any host
    /// calls answered on the spot, until it waits, ends, or uses its time.
    async fn run_slice(&mut self) {
        let start = Instant::now();
        while matches!(self.wait, Wait::Running) {
            let Some(vm) = &mut self.vm else {
                self.wait = Wait::Off;
                return;
            };
            // Deliver Ctrl+T even to pure CPU loops that make no host calls.
            if std::mem::take(&mut self.terminate) {
                vm.interrupt("KeyboardInterrupt", "");
            }
            let cpu_start = Instant::now();
            let outcome = vm.run(FUEL_SLICE);
            let output = vm.take_output();
            if !output.is_empty() {
                self.print(&output);
            }
            let now = Instant::now();
            self.cpu.add(now, now.saturating_duration_since(cpu_start));
            match outcome {
                Outcome::OutOfFuel => return,
                Outcome::HostCall(req) => self.host_call(req).await,
                Outcome::Finished => return self.power_off("").await,
                Outcome::Error(report) => {
                    self.print(&format!("{report}\n"));
                    return self.power_off(&report.to_string()).await;
                }
            }
            if start.elapsed() >= SLICE_TIME {
                return;
            }
        }
    }

    fn print(&mut self, text: &str) {
        if self.screen.print(text).is_err() {
            // The screen holds too much text: start the console afresh.
            self.screen.clear(crate::screen::BLACK);
            self.screen.set_cursor(0, 0);
            let _ = self.screen.print(text);
        }
    }

    async fn power_off(&mut self, message: &str) {
        self.vm = None;
        self.wait = Wait::Off;
        self.screen.set_cursor_visible(false);
        // The final screen goes out before the state change, so viewers see it.
        self.flush_screen(true).await;
        self.send_state(msg::STATE_OFF, message).await;
    }

    /// Answers a host call, or starts waiting for what it needs.
    async fn host_call(&mut self, req: HostRequest) {
        if std::mem::take(&mut self.terminate) {
            return self.resume(HostReply::Error {
                exception: "KeyboardInterrupt".into(),
                message: String::new(),
            });
        }
        let reply = match self.call(&req.name, req.args).await {
            Ok(Some(value)) => HostReply::Value(value),
            Ok(None) => return,
            Err(reply) => reply,
        };
        if self.vm.is_some() && matches!(self.wait, Wait::Running) {
            self.resume(reply);
        }
    }

    /// Sends the screen's changes, and those of the monitors the program drew on: always if
    /// `now`, otherwise only once the program has run the frame interval without waiting,
    /// and at most once per interval. A frame drawn between waits within the interval then
    /// goes out whole, never half drawn. A whole screen asked for (at boot, or for a new
    /// viewer) waits for the same moment.
    async fn flush_screen(&mut self, now: bool) {
        let interval = self.config.frame_interval;
        if !now && (self.running_since.elapsed() < interval || self.last_frame.elapsed() < interval)
        {
            return;
        }
        let full = std::mem::take(&mut self.resync);
        let encode_start = Instant::now();
        let payloads = self.screen.encode(full);
        let encode_end = Instant::now();
        self.cpu.add(
            encode_end,
            encode_end.saturating_duration_since(encode_start),
        );
        let mut sent = !payloads.is_empty();
        for payload in payloads {
            self.send(msg::SCREEN, 0, payload).await;
        }
        // Monitors drawn on go with the screen, so a frame drawn on both arrives together.
        for (id, wall) in std::mem::take(&mut self.touched) {
            sent |= wall.lock().await.flush(id, &self.out, false).await;
        }
        if sent {
            self.last_frame = Instant::now();
        }
    }
}

/// Runs blocking work, such as file I/O, on tokio's blocking threads rather than the
/// threads that run computers, so one computer's slow disk doesn't stall the others.
async fn blocking<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
    tokio::task::spawn_blocking(work)
        .await
        .unwrap_or_else(|e| std::panic::resume_unwind(e.into_panic()))
}

/// What the terminal's `input()` returns for a Run from a Handheld Programmer, in place of
/// a typed line: `["run", path]`.
fn run_request(path: String) -> HostValue {
    HostValue::List(vec![HostValue::Str("run".into()), HostValue::Str(path)])
}

/// Converts the language's host value to a payload value.
pub fn from_host(v: &HostValue) -> Value {
    match v {
        HostValue::None => Value::None,
        HostValue::Bool(b) => Value::Bool(*b),
        HostValue::Int(i) => Value::Int(*i),
        HostValue::Float(f) => Value::Float(*f),
        HostValue::Str(s) => Value::Str(s.clone()),
        HostValue::Bytes(b) => Value::Bytes(b.clone()),
        HostValue::List(items) => Value::List(items.iter().map(from_host).collect()),
        HostValue::Dict(pairs) => Value::Dict(
            pairs
                .iter()
                .map(|(k, v)| (from_host(k), from_host(v)))
                .collect(),
        ),
    }
}

/// Converts a payload value to the language's host value.
pub fn to_host(v: &Value) -> HostValue {
    match v {
        Value::None => HostValue::None,
        Value::Bool(b) => HostValue::Bool(*b),
        Value::Int(i) => HostValue::Int(*i),
        Value::Float(f) => HostValue::Float(*f),
        Value::Str(s) => HostValue::Str(s.clone()),
        Value::Bytes(b) => HostValue::Bytes(b.clone()),
        Value::List(items) => HostValue::List(items.iter().map(to_host).collect()),
        Value::Dict(pairs) => HostValue::Dict(
            pairs
                .iter()
                .map(|(k, v)| (to_host(k), to_host(v)))
                .collect(),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_device_that_changes_form_stays_itself() {
        let device = |name: &str, types: &[&str], block: &str| Device {
            name: name.into(),
            types: types.iter().map(|t| t.to_string()).collect(),
            block: block.into(),
            disc: None,
            monitor: None,
        };
        let empty = device(
            "cauldron_0",
            &["fluid_tank", "cauldron"],
            "minecraft:cauldron",
        );
        let snow = device(
            "cauldron_0",
            &["cauldron"],
            "minecraft:powder_snow_cauldron",
        );
        assert!(empty.is_same(&snow));
        let chest = device("storage", &["inventory"], "minecraft:chest");
        let barrel = device("storage", &["inventory"], "minecraft:barrel");
        assert!(chest.is_same(&barrel));
        // A different kind of block under the same name is a different device.
        let furnace = device("storage", &["inventory", "furnace"], "minecraft:furnace");
        assert!(!chest.is_same(&furnace));
        assert!(!empty.is_same(&device(
            "cauldron_1",
            &["fluid_tank", "cauldron"],
            "minecraft:cauldron"
        )));
    }

    #[test]
    fn parses_start_config() {
        let v = Value::List(vec![
            Value::str("/tmp/c1"),
            Value::Int(128),
            Value::Int(72),
            Value::Int(6),
            Value::Int(1 << 20),
            Value::Int(1 << 21),
            Value::None,
        ]);
        let c = Config::parse(&v).unwrap();
        assert_eq!((c.width, c.height, c.line_height), (128, 72, 6));
        assert_eq!(c.label, None);
        assert_eq!(Config::parse(&Value::List(vec![])), None);
    }

    #[test]
    fn cpu_use_covers_the_last_minute() {
        let mut cpu = CpuMeter::new();
        let start = cpu.started;
        let at = |s: u64| start + Duration::from_secs(s);
        cpu.add(at(1), Duration::from_millis(5));
        cpu.add(at(30), Duration::from_millis(7));
        assert_eq!(cpu.recent(at(40)), (12_000_000, 40_000_000_000));
        // The first second has passed out of the window, the 30th not yet.
        assert_eq!(cpu.recent(at(70)), (7_000_000, 60_000_000_000));
        assert_eq!(cpu.recent(at(200)).0, 0);
    }
}
