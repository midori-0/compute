use super::*;
use compute_lang::HostValue;
use compute_protocol::msg::screen as op;
use std::time::Duration;

fn config(boot: &str) -> Config {
    let root = std::env::temp_dir().join(format!(
        "compute-host-test-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    Config {
        root,
        width: 128,
        height: 72,
        line_height: 6,
        memory_limit: 4 << 20,
        disk_capacity: 1 << 20,
        label: None,
        version: "test".to_string(),
        device_limit: 16,
        devices: Devices::default(),
        boot: Some((boot.to_string(), "test.py".to_string())),
        frame_interval: crate::computer::FRAME_INTERVAL,
    }
}

async fn next(rx: &mut mpsc::Receiver<Outgoing>) -> Outgoing {
    tokio::time::timeout(Duration::from_secs(10), rx.recv())
        .await
        .expect("timed out waiting for the VM")
        .expect("outbox closed")
}

/// Collects messages until a STATE message with `state` arrives; returns the text of
/// every TEXT operation seen in screen updates.
async fn until_state(rx: &mut mpsc::Receiver<Outgoing>, state: i64) -> Vec<String> {
    let mut texts = Vec::new();
    loop {
        let m = next(rx).await;
        match m.record.kind {
            msg::SCREEN => texts.extend(screen_texts(&m.payload)),
            msg::STATE => {
                let v = Value::decode(&m.payload).unwrap();
                if let Value::List(items) = v
                    && items[0] == Value::Int(state)
                {
                    return texts;
                }
            }
            _ => {}
        }
    }
}

/// The strings of the TEXT operations in a screen update.
fn screen_texts(p: &[u8]) -> Vec<String> {
    let mut out = Vec::new();
    let mut i = 4;
    let u16_at = |i: usize| u16::from_le_bytes([p[i], p[i + 1]]) as usize;
    while i < p.len() {
        let code = p[i];
        i += 1;
        match code {
            op::RESET => {}
            op::SCROLL => i += 2,
            op::PIXELS => {
                let (w, h) = (u16_at(i + 4), u16_at(i + 6));
                i += 8 + w * h * 3;
            }
            op::RUNS => {
                i += 12 + u32::from_le_bytes([p[i + 8], p[i + 9], p[i + 10], p[i + 11]]) as usize;
            }
            op::TEXT => {
                let len = u16_at(i + 13);
                out.push(String::from_utf8(p[i + 15..i + 15 + len].to_vec()).unwrap());
                i += 15 + len;
            }
            op::REMOVE => i += 4,
            op::MASK => {
                let (w, h) = (u16_at(i + 4), u16_at(i + 6));
                i += 8 + (w * h).div_ceil(8);
            }
            op::CURSOR => i += 10,
            c => panic!("unknown op {c}"),
        }
    }
    out
}

#[tokio::test]
async fn a_panicking_computer_is_reported_crashed() {
    let (out, mut rx) = mpsc::channel(64);
    let handle = Handle::current();
    let task = tokio::spawn(async move {
        let _guard = CrashGuard {
            id: 9,
            out,
            handle,
            armed: true,
        };
        panic!("a VM bug");
    });
    let _ = task.await;
    let m = next(&mut rx).await;
    assert_eq!((m.record.kind, m.record.computer), (msg::STATE, 9));
    let Value::List(items) = Value::decode(&m.payload).unwrap() else {
        panic!("not a list")
    };
    assert_eq!(items[0], Value::Int(msg::STATE_CRASHED));
}

fn event(items: Vec<HostValue>) -> Input {
    Input::Event(HostValue::List(items))
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn frames_drawn_between_sleeps_arrive_whole() {
    // Each frame takes many host calls, so several slices; only the wait after it
    // should send it. Drawing one takes longer than a frame interval on a busy machine,
    // when the screen is rightly sent half drawn, so the interval is set out of reach.
    let (out, mut rx) = mpsc::channel(64);
    let mut host = Host::new(out, Handle::current());
    let mut c = config(
        "import screen, time\nfor f in range(1, 9):\n    screen.clear(0)\n    for i in range(1200):\n        screen.rect(i % 60, i // 60, 1, 1, f)\n    time.sleep(0.05)\n",
    );
    c.frame_interval = Duration::from_secs(3600);
    host.start(2, c);
    let mut viewer = crate::screen::viewer::Viewer::default();
    let mut frames = Vec::new();
    loop {
        let m = next(&mut rx).await;
        if m.record.kind == msg::SCREEN {
            viewer.apply(&m.payload);
            let area: Vec<u32> = (0..1200)
                .map(|i| viewer.pixels[i / 60 * 128 + i % 60])
                .collect();
            assert!(
                area.iter().all(|&p| p == area[0]),
                "a frame arrived half drawn"
            );
            frames.push(area[0]);
        } else if m.record.kind == msg::STATE
            && Value::decode(&m.payload).unwrap()
                == Value::List(vec![Value::Int(msg::STATE_OFF), Value::str("")])
        {
            break;
        }
    }
    frames.dedup();
    assert!(frames.ends_with(&[1, 2, 3, 4, 5, 6, 7, 8]), "{frames:?}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn long_work_without_waiting_still_shows() {
    // The red pixel goes out while the program is still busy, before the green one.
    let (out, mut rx) = mpsc::channel(64);
    let mut host = Host::new(out, Handle::current());
    host.start(
            3,
            config(
                "import screen, time\nscreen.rect(0, 0, 1, 1, 0xFF0000)\nend = time.monotonic() + 0.5\nwhile time.monotonic() < end:\n    pass\nscreen.rect(1, 0, 1, 1, 0x00FF00)\n",
            ),
        );
    let mut viewer = crate::screen::viewer::Viewer::default();
    loop {
        let m = next(&mut rx).await;
        if m.record.kind == msg::SCREEN {
            viewer.apply(&m.payload);
            if viewer.pixels[0] == 0xFF0000 {
                assert_eq!(
                    viewer.pixels[1], 0,
                    "the screen waited for the program to finish"
                );
                break;
            }
        }
        if m.record.kind == msg::STATE {
            let Value::List(state) = Value::decode(&m.payload).unwrap() else {
                panic!("malformed STATE")
            };
            assert_ne!(
                state[0],
                Value::Int(msg::STATE_OFF),
                "the program ended before its screen was sent"
            );
        }
    }
    until_state(&mut rx, msg::STATE_OFF).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn runs_a_program_and_shows_its_output() {
    let (out, mut rx) = mpsc::channel(64);
    let mut host = Host::new(out, Handle::current());
    host.start(1, config("print('hello from', 'compute')\n"));
    until_state(&mut rx, msg::STATE_RUNNING).await;
    let texts = until_state(&mut rx, msg::STATE_OFF).await;
    assert!(
        texts.iter().any(|t| t.contains("hello from compute")),
        "{texts:?}"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn input_reads_typed_keys() {
    let (out, mut rx) = mpsc::channel(64);
    let mut host = Host::new(out, Handle::current());
    host.start(2, config("name = input('Name? ')\nprint('Hi ' + name)\n"));
    until_state(&mut rx, msg::STATE_RUNNING).await;
    let tx = host.computers.get(&2).unwrap().0.clone();
    for c in ["B", "o", "b"] {
        tx.send(event(vec![
            HostValue::Str("char".into()),
            HostValue::Str(c.into()),
        ]))
        .unwrap();
    }
    tx.send(event(vec![
        HostValue::Str("key".into()),
        HostValue::Int(crate::input::keys::ENTER),
        HostValue::Bool(false),
    ]))
    .unwrap();
    let texts = until_state(&mut rx, msg::STATE_OFF).await;
    assert!(texts.iter().any(|t| t == "Hi Bob"), "{texts:?}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn computers_report_their_memory_and_cpu() {
    let (out, mut rx) = mpsc::channel(256);
    let mut host = Host::new(out, Handle::current());
    host.start(3, config("data = [0] * 10000\nwhile True:\n    pass\n"));
    until_state(&mut rx, msg::STATE_RUNNING).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    send(&mut host, msg::STATS, 3, 7, &Value::None);
    let m = until_kind(&mut rx, msg::STATS_REPLY, &mut Vec::new()).await;
    assert_eq!((m.record.computer, m.record.call), (3, 7));
    let Ok(Value::List(stats)) = Value::decode(&m.payload) else {
        panic!("malformed STATS_REPLY")
    };
    let [used, peak, limit, cpu, window] = stats.as_slice() else {
        panic!("{stats:?}")
    };
    let [used, peak, limit, cpu, window] =
        [used, peak, limit, cpu, window].map(|v| v.as_int().unwrap());
    // The list alone takes 80 KB.
    assert!(
        used > 80_000 && peak >= used && limit == 4 << 20,
        "{stats:?}"
    );
    // It runs whenever it gets a worker.
    assert!(
        window >= 300_000_000 && cpu >= 10_000_000 && cpu <= window,
        "{stats:?}"
    );
    send(&mut host, msg::STATS, 99, 8, &Value::None);
    let m = until_kind(&mut rx, msg::STATS_REPLY, &mut Vec::new()).await;
    assert_eq!((m.record.computer, m.record.call), (99, 8));
    assert_eq!(Value::decode(&m.payload), Ok(Value::None));
    send(&mut host, msg::STOP, 3, 0, &Value::None);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_computer_at_its_prompt_holds_little() {
    let (out, mut rx) = mpsc::channel(4096);
    let mut host = Host::new(out, Handle::current());
    host.start(
        6,
        Config {
            boot: None,
            ..config("")
        },
    );
    // The terminal reports its prompt just before it waits there.
    until(&mut rx, |m, _| {
        m.record.kind == msg::PROGRAM && Value::decode(&m.payload) == Ok(Value::None)
    })
    .await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    send(&mut host, msg::STATS, 6, 1, &Value::None);
    let m = until_kind(&mut rx, msg::STATS_REPLY, &mut Vec::new()).await;
    let Ok(Value::List(stats)) = Value::decode(&m.payload) else {
        panic!("malformed STATS_REPLY")
    };
    // 336 KB before the prelude was built lazily and the ROM's code shared.
    assert!(stats[0].as_int().unwrap() < 100 * 1024, "{stats:?}");
    send(&mut host, msg::STOP, 6, 0, &Value::None);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn waiting_computers_collect_their_garbage() {
    let (out, mut rx) = mpsc::channel(256);
    let mut host = Host::new(out, Handle::current());
    // 80 KB of garbage, far less than the heap's own collections wait for.
    let program = "import time\ndata = [0] * 10000\ndata = None\nwhile True:\n    time.sleep(1)\n";
    host.start(4, config(program));
    until_state(&mut rx, msg::STATE_RUNNING).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    send(&mut host, msg::STATS, 4, 1, &Value::None);
    let m = until_kind(&mut rx, msg::STATS_REPLY, &mut Vec::new()).await;
    let Ok(Value::List(stats)) = Value::decode(&m.payload) else {
        panic!("malformed STATS_REPLY")
    };
    let (used, peak) = (stats[0].as_int().unwrap(), stats[1].as_int().unwrap());
    assert!(used + 70_000 < peak, "{stats:?}");
    send(&mut host, msg::STOP, 4, 0, &Value::None);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn busy_computers_share_the_workers_and_stop_on_request() {
    let (out, mut rx) = mpsc::channel(256);
    let mut host = Host::new(out, Handle::current());
    for id in 10..20 {
        host.start(id, config("while True:\n    pass\n"));
    }
    host.start(5, config("print('still responsive')\n"));
    let texts = until_state(&mut rx, msg::STATE_OFF).await;
    assert!(texts.iter().any(|t| t == "still responsive"), "{texts:?}");
    for id in 10..20 {
        host.handle(
            Record {
                kind: msg::STOP,
                computer: id,
                call: 0,
            },
            &[],
        );
    }
    assert!(host.computers.keys().all(|&id| id == 5));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn terminate_interrupts_input() {
    let (out, mut rx) = mpsc::channel(64);
    let mut host = Host::new(out, Handle::current());
    let program = "try:\n    input()\nexcept KeyboardInterrupt:\n    print('interrupted')\n";
    host.start(3, config(program));
    until_state(&mut rx, msg::STATE_RUNNING).await;
    // Give the program time to reach input().
    tokio::time::sleep(Duration::from_millis(50)).await;
    let tx = host.computers.get(&3).unwrap().0.clone();
    tx.send(event(vec![HostValue::Str("terminate".into())]))
        .unwrap();
    let texts = until_state(&mut rx, msg::STATE_OFF).await;
    assert!(texts.iter().any(|t| t == "interrupted"), "{texts:?}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn programs_use_the_computer_modules() {
    let (out, mut rx) = mpsc::channel(256);
    let mut host = Host::new(out, Handle::current());
    let program = r#"
import screen, fs, time, computer, keys
from events import events, on, poll

assert (screen.width, screen.height) == (128, 72)
screen.rect(0, 0, 10, 10, 0xFF0000)
assert screen.get_pixel(5, 5) == 0xFF0000
screen.set_text_color(0x00FF00)
w = screen.text(2, 2, "Hi")
assert w == screen.measure("Hi") > 0

with open("notes/a.txt", "w") as f:
    f.write("one\n")
    f.write("two\n")
with open("notes/a.txt", "a") as f:
    f.write("three\n")
with open("notes/a.txt") as f:
    assert [line.strip() for line in f] == ["one", "two", "three"]
with open("blob.bin", "wb") as f:
    f.write(bytes([1, 2, 3]))
assert open("blob.bin", "rb").read() == bytes([1, 2, 3])
assert fs.listdir("/") == ["blob.bin", "discs", "notes", "rom"]
assert fs.isdir("notes") and fs.getsize("notes/a.txt") == 14
fs.rename("blob.bin", "notes/blob.bin")
fs.chdir("notes")
assert fs.getcwd() == "/notes" and fs.exists("blob.bin")
try:
    open("missing.txt")
except FileNotFoundError:
    pass

start = time.monotonic()
time.sleep(0.05)
assert time.monotonic() - start >= 0.04
assert time.time() > 1.6e9
a = time.monotonic_ns()
b = time.monotonic_ns()
assert type(a) is int and b >= a and time.time_ns() > 1600000000 * 1000000000
assert computer.id() == 4

got = []
@on("char")
def typed(e):
    got.append(e.char)

for e in events():
    if e.name == "key" and e.key == keys.ENTER:
        break
    if e.name == "char":
        typed(e)
assert poll() is None
print("typed " + "".join(got))
"#;
    host.start(4, config(program));
    until_state(&mut rx, msg::STATE_RUNNING).await;
    let tx = host.computers.get(&4).unwrap().0.clone();
    for c in ["o", "k"] {
        tx.send(event(vec![
            HostValue::Str("char".into()),
            HostValue::Str(c.into()),
        ]))
        .unwrap();
    }
    tx.send(event(vec![
        HostValue::Str("key".into()),
        HostValue::Int(crate::input::keys::ENTER),
        HostValue::Bool(false),
    ]))
    .unwrap();
    let texts = until_state(&mut rx, msg::STATE_OFF).await;
    assert!(texts.iter().any(|t| t == "typed ok"), "{texts:?}");
    let _ = std::fs::remove_dir_all(config("").root);
}

/// The block a test device is: its name less the number, as automatic names are made,
/// so "chest_0" is a "minecraft:chest".
fn block_of(name: &str) -> String {
    let base = name.rsplit_once('_').map_or(name, |(base, _)| base);
    format!("minecraft:{base}")
}

fn devices(count: usize, list: &[(&str, &[&str])]) -> Devices {
    let list = list
        .iter()
        .map(|(name, types)| crate::computer::Device {
            name: name.to_string(),
            types: types.iter().map(|t| t.to_string()).collect(),
            block: block_of(name),
            disc: None,
            monitor: None,
        })
        .collect();
    Devices { count, list }
}

fn devices_payload(count: i64, list: &[(&str, &[&str])]) -> Vec<u8> {
    let list = list
        .iter()
        .map(|(name, types)| {
            let types = types.iter().map(|t| Value::str(*t)).collect();
            Value::List(vec![
                Value::str(*name),
                Value::List(types),
                Value::str(block_of(name)),
            ])
        })
        .collect();
    Value::List(vec![Value::Int(count), Value::List(list)]).encode()
}

/// Waits for the next message of `kind`, collecting the text of screen updates on the
/// way into `texts`.
async fn until_kind(
    rx: &mut mpsc::Receiver<Outgoing>,
    kind: u16,
    texts: &mut Vec<String>,
) -> Outgoing {
    loop {
        let m = next(rx).await;
        if m.record.kind == kind {
            return m;
        }
        if m.record.kind == msg::SCREEN {
            texts.extend(screen_texts(&m.payload));
        }
        assert_ne!(m.record.kind, msg::CALL, "an unexpected CALL");
    }
}

fn send(host: &mut Host, kind: u16, computer: u32, call: u32, payload: &Value) {
    host.handle(
        Record {
            kind,
            computer,
            call,
        },
        &payload.encode(),
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn device_calls_wait_for_minecraft_to_answer() {
    let (out, mut rx) = mpsc::channel(256);
    let mut host = Host::new(out, Handle::current());
    let program = r#"
import host
print("size", host.call("device.call", "chest_0", None, "inventory.size"))
try:
    host.call("device.call", "chest_0", 2, "inventory.get", 99)
except IndexError as e:
    print("error", e)
try:
    host.call("device.call", "nope", None, "inventory.size")
except DeviceError as e:
    print("missing", e)
try:
    host.call("device.call", "chest_0", 61, "inventory.size")
except ValueError:
    print("bad timeout")
"#;
    let mut c = config(program);
    c.devices = devices(1, &[("chest_0", &["inventory"])]);
    host.start(20, c);
    let mut texts = Vec::new();
    let call = until_kind(&mut rx, msg::CALL, &mut texts).await;
    assert_eq!(
        Value::decode(&call.payload).unwrap(),
        Value::List(vec![Value::str("inventory.size"), Value::str("chest_0")])
    );
    send(&mut host, msg::REPLY, 20, call.record.call, &Value::Int(27));
    let call = until_kind(&mut rx, msg::CALL, &mut texts).await;
    assert_eq!(
        Value::decode(&call.payload).unwrap(),
        Value::List(vec![
            Value::str("inventory.get"),
            Value::str("chest_0"),
            Value::Int(99)
        ])
    );
    let failure = Value::List(vec![Value::str("IndexError"), Value::str("no slot 99")]);
    send(&mut host, msg::REPLY_ERROR, 20, call.record.call, &failure);
    // The unknown device and the bad timeout fail without asking Minecraft:
    // until_kind fails on any further CALL.
    let off = until_kind(&mut rx, msg::STATE, &mut texts).await;
    assert_eq!(
        Value::decode(&off.payload).unwrap(),
        Value::List(vec![Value::Int(msg::STATE_OFF), Value::str("")])
    );
    for line in [
        "size 27",
        "error no slot 99",
        "missing no device named 'nope'",
        "bad timeout",
    ] {
        assert!(texts.iter().any(|t| t == line), "{line}: {texts:?}");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_call_that_times_out_is_cancelled_and_its_late_reply_dropped() {
    let (out, mut rx) = mpsc::channel(256);
    let mut host = Host::new(out, Handle::current());
    let program = r#"
import host
try:
    host.call("device.call", "chest_0", 0.05, "inventory.size")
except TimeoutError:
    print("timed out")
print("size", host.call("device.call", "chest_0", None, "inventory.size"))
"#;
    let mut c = config(program);
    c.devices = devices(1, &[("chest_0", &["inventory"])]);
    host.start(21, c);
    let mut texts = Vec::new();
    let first = until_kind(&mut rx, msg::CALL, &mut texts).await.record.call;
    let cancel = until_kind(&mut rx, msg::CANCEL, &mut texts).await;
    assert_eq!(cancel.record.call, first);
    let second = until_kind(&mut rx, msg::CALL, &mut texts).await.record.call;
    assert_ne!(first, second);
    // The first call's reply arrives late; it must not answer the second.
    send(&mut host, msg::REPLY, 21, first, &Value::Int(99));
    send(&mut host, msg::REPLY, 21, second, &Value::Int(27));
    texts.extend(until_state(&mut rx, msg::STATE_OFF).await);
    assert!(texts.iter().any(|t| t == "timed out"), "{texts:?}");
    assert!(texts.iter().any(|t| t == "size 27"), "{texts:?}");
    assert!(!texts.iter().any(|t| t == "size 99"), "{texts:?}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn device_changes_become_events_and_the_limit_is_enforced() {
    let (out, mut rx) = mpsc::channel(256);
    let mut host = Host::new(out, Handle::current());
    let program = r#"
import host
print(host.call("devices.list"))
print(host.call("event.pull"))
print(host.call("event.pull"))
host.call("event.pull")
try:
    host.call("devices.list")
except DeviceError as e:
    print("limit", e)
try:
    host.call("device.call", "furnace_0", None, "furnace.progress")
except DeviceError:
    print("call refused")
"#;
    let mut c = config(program);
    c.device_limit = 2;
    c.devices = devices(1, &[("chest_0", &["inventory"])]);
    host.start(22, c);
    until_state(&mut rx, msg::STATE_RUNNING).await;
    // The program reads the first list before the devices change; after that it waits
    // for events, so what follows arrives in order.
    let (first, _) = until(&mut rx, |_, t| {
        t.concat()
            .contains("[['chest_0', ['inventory'], 'minecraft:chest']]")
    })
    .await;
    let both: &[(&str, &[&str])] = &[
        ("chest_0", &["inventory"]),
        ("furnace_0", &["inventory", "furnace"]),
    ];
    host.handle(
        Record {
            kind: msg::DEVICES,
            computer: 22,
            call: 0,
        },
        &devices_payload(2, both),
    );
    host.handle(
        Record {
            kind: msg::DEVICES,
            computer: 22,
            call: 0,
        },
        &devices_payload(1, &[("furnace_0", &["inventory", "furnace"])]),
    );
    // Over the limit: no events, and the devices can't be used.
    host.handle(
        Record {
            kind: msg::DEVICES,
            computer: 22,
            call: 0,
        },
        &devices_payload(3, &[]),
    );
    let wake = Value::List(vec![Value::str("char"), Value::str("x")]);
    send(&mut host, msg::EVENT, 22, 0, &wake);
    // Long lines wrap on the screen.
    let text = first.concat() + &until_state(&mut rx, msg::STATE_OFF).await.concat();
    for line in [
        "[['chest_0', ['inventory'], 'minecraft:chest']]",
        "['device_added', 'furnace_0', ['inventory', 'furnace'], 'minecraft:furnace']",
        "['device_removed', 'chest_0', ['inventory'], 'minecraft:chest']",
        "limit this computer can use at most 2 devices, and its network has 3",
        "call refused",
    ] {
        assert!(text.contains(line), "{line}: {text}");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_device_that_changes_form_keeps_its_handle_and_sends_no_events() {
    let (out, mut rx) = mpsc::channel(256);
    let mut host = Host::new(out, Handle::current());
    let program = r#"
import time
from devices import find
from events import poll
c = find("cauldron_0")
print("before", c.block, c.types)
while c.block == "minecraft:cauldron":
    time.sleep(0.01)
print("after", c.block, c.types, poll())
"#;
    let mut c = config(program);
    c.width = 1024;
    c.devices = devices(1, &[("cauldron_0", &["fluid_tank", "cauldron"])]);
    host.start(34, c);
    let (first, _) = until(&mut rx, |_, t| t.concat().contains("before")).await;
    // Filled with powder snow: the same cauldron, no longer a tank.
    let s = Value::str;
    let snow = Value::List(vec![
        Value::Int(1),
        Value::List(vec![Value::List(vec![
            s("cauldron_0"),
            Value::List(vec![s("cauldron")]),
            s("minecraft:powder_snow_cauldron"),
        ])]),
    ]);
    send(&mut host, msg::DEVICES, 34, 0, &snow);
    let text = first.concat() + &until_state(&mut rx, msg::STATE_OFF).await.concat();
    for line in [
        "before minecraft:cauldron ('fluid_tank', 'cauldron')",
        "after minecraft:powder_snow_cauldron ('cauldron',) None",
    ] {
        assert!(text.contains(line), "{line}: {text}");
    }
}

/// A network with a chest and a monitor on wall `wall`, 128 by 64 pixels.
fn monitor_network(wall: i64) -> Devices {
    let entry = Value::List(vec![
        Value::str("monitor_0"),
        Value::List(vec![Value::str("monitor")]),
        Value::str("compute:monitor"),
        Value::None,
        Value::List([wall, 128, 64, 2, 1, 6].map(Value::Int).to_vec()),
    ]);
    let chest = Value::List(vec![
        Value::str("chest_0"),
        Value::List(vec![Value::str("inventory")]),
        Value::str("minecraft:chest"),
    ]);
    Devices::parse(&Value::List(vec![
        Value::Int(2),
        Value::List(vec![entry, chest]),
    ]))
    .unwrap()
}

/// The MONITOR messages among `others`, as sent.
fn monitor_updates(others: &[Outgoing]) -> Vec<&Outgoing> {
    others
        .iter()
        .filter(|m| m.record.kind == msg::MONITOR)
        .collect()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn computers_share_a_monitor_and_only_viewers_are_sent_it() {
    let (out, mut rx) = mpsc::channel(256);
    let mut host = Host::new(out, Handle::current());
    let first = r#"
import host
print("size", host.call("monitor.size", "monitor_0"))
host.call("monitor.rect", "monitor_0", 0, 0, 8, 8, 0xFF0000)
print("width", host.call("monitor.text", "monitor_0", 0, 20, "hi"))
try:
    host.call("monitor.clear", "chest_0", 0)
except AttributeError as e:
    print("refused", e)
try:
    host.call("monitor.clear", "nothing", 0)
except DeviceError as e:
    print("refused", e)
try:
    host.call("monitor.rect", "monitor_0", 0, 0, 1, "red", 0)
except TypeError as e:
    print("refused", e)
host.call("event.pull")
print("viewers", host.call("monitor.viewers", "monitor_0"))
host.call("event.pull")
host.call("monitor.rect", "monitor_0", 0, 0, 8, 8, 0xFFFFFF)
print("gone", host.call("monitor.get_pixel", "monitor_0", 0, 0))
"#;
    let second = r#"
import host
host.call("event.pull")
host.call("monitor.rect", "monitor_0", 8, 0, 8, 8, 0x00FF00)
print("seen", host.call("monitor.get_pixel", "monitor_0", 0, 0))
"#;
    let wake = Value::List(vec![Value::str("char"), Value::str("x")]);
    let mut c = config(first);
    c.devices = monitor_network(5);
    host.start(40, c);
    let (texts, others) = until(&mut rx, |_, t| t.concat().contains("refused argument 4")).await;
    let text = texts.concat();
    for line in [
        "size [128, 64, 2, 1]",
        "width 6",
        "refused 'chest_0' isn't a monitor device",
        "refused no device named 'nothing'",
        "refused argument 4 must be an int",
    ] {
        assert!(text.contains(line), "{line}: {text}");
    }
    // Nobody looks yet, so nothing is sent; the first to look gets the whole picture.
    assert!(monitor_updates(&others).is_empty());
    send(
        &mut host,
        msg::MONITOR_VIEW,
        5,
        0,
        &Value::List(vec![Value::Int(1), Value::Bool(true)]),
    );
    let m = until_kind(&mut rx, msg::MONITOR, &mut Vec::new()).await;
    assert_eq!(m.record.computer, 5);
    let mut viewer = crate::screen::viewer::Viewer::default();
    viewer.apply(&m.payload);
    assert_eq!((viewer.width, viewer.height), (128, 64));
    assert_eq!(viewer.pixels[0], 0xFF0000);
    assert_eq!(viewer.texts.len(), 1);
    assert_eq!(viewer.texts[0].1, "hi");

    // Another computer on the network draws on the same picture, and only its change
    // is sent.
    let mut c = config(second);
    c.devices = monitor_network(5);
    host.start(41, c);
    until_state(&mut rx, msg::STATE_RUNNING).await;
    send(&mut host, msg::EVENT, 41, 0, &wake);
    let (texts, others) = until(&mut rx, |m, _| {
        m.record.kind == msg::STATE && m.record.computer == 41
    })
    .await;
    assert!(texts.concat().contains("seen 16711680"), "{texts:?}");
    let updates = monitor_updates(&others);
    assert_eq!(updates.len(), 1);
    assert_ne!(updates[0].payload[4], op::RESET, "only the change is sent");
    viewer.apply(&updates[0].payload);
    assert_eq!((viewer.pixels[0], viewer.pixels[8]), (0xFF0000, 0x00FF00));

    send(&mut host, msg::EVENT, 40, 0, &wake);
    let (texts, _) = until(&mut rx, |_, t| t.concat().contains("viewers")).await;
    assert!(texts.concat().contains("viewers 1"), "{texts:?}");

    // Once the wall is gone, a program that hasn't heard yet draws on nothing, and
    // the wall doesn't come back.
    send(&mut host, msg::MONITOR_GONE, 5, 0, &Value::None);
    send(&mut host, msg::EVENT, 40, 0, &wake);
    let (texts, others) = until(&mut rx, |m, _| {
        m.record.kind == msg::STATE && m.record.computer == 40
    })
    .await;
    assert!(texts.concat().contains("gone 16777215"), "{texts:?}");
    send(
        &mut host,
        msg::MONITOR_VIEW,
        5,
        0,
        &Value::List(vec![Value::Int(1), Value::Bool(true)]),
    );
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(monitor_updates(&others).is_empty());
    assert!(rx.try_recv().is_err(), "the gone wall was sent");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_devices_module_draws_on_monitors() {
    let (out, mut rx) = mpsc::channel(256);
    let mut host = Host::new(out, Handle::current());
    let program = r#"
from devices import find, Monitor
from events import events
mon = find(Monitor)
print(mon, mon.width, mon.height, mon.size, mon.viewers, mon.methods[:3])
mon.clear(0x101820)
mon.rect(0, 0, mon.width, 11, 0x285A96)
mon.set_text_color(0xF0F4FA)
print("text", mon.text(2, 1, "Storage"), mon.measure("Storage"), hex(mon.get_pixel(0, 20)))
for e in events():
    print("event", e.name, e.device, e.x, e.y, e.player)
    if e.name == "monitor_resized":
        break
"#;
    let mut c = config(program);
    c.width = 1024;
    c.devices = monitor_network(3);
    host.start(42, c);
    let (first, _) = until(&mut rx, |_, t| t.concat().contains("text")).await;
    let mon = Value::List(vec![
        Value::str("monitor_0"),
        Value::List(vec![Value::str("monitor")]),
        Value::str("compute:monitor"),
    ]);
    let touched = vec![
        Value::str("monitor_touched"),
        mon.clone(),
        Value::Int(40),
        Value::Int(7),
        Value::str("Steve"),
    ];
    send(&mut host, msg::EVENT, 42, 0, &Value::List(touched));
    send(
        &mut host,
        msg::EVENT,
        42,
        0,
        &Value::List(vec![Value::str("monitor_resized"), mon]),
    );
    let text = first.concat() + &until_state(&mut rx, msg::STATE_OFF).await.concat();
    for line in [
        "Monitor('monitor_0') 128 64 (2, 1) 0 ('clear', 'clear_text', 'pixel')",
        "text 27 27 0x101820",
        "event monitor_touched Monitor('monitor_0') 40 7 Steve",
        "event monitor_resized Monitor('monitor_0') None None None",
    ] {
        assert!(text.contains(line), "{line}: {text}");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_drives_disc_is_mounted_until_it_is_taken_out() {
    let (out, mut rx) = mpsc::channel(256);
    let mut host = Host::new(out, Handle::current());
    let program = r#"
import fs, host
print("discs", fs.listdir("/discs"))
with open("/discs/drive_0/a.txt", "w") as f:
    f.write("hi")
print("usage", host.call("fs.usage", "/discs/drive_0"))
host.call("event.pull")
try:
    open("/discs/drive_0/a.txt")
except OSError as e:
    print("gone", e)
print("discs", fs.listdir("/discs"))
"#;
    let disc = std::env::temp_dir().join(format!("compute-host-disc-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&disc);
    let s = Value::str;
    let drive = |disc: Option<Value>| {
        let mut entry = vec![
            s("drive_0"),
            Value::List(vec![s("inventory"), s("drive")]),
            s("compute:disc_drive"),
        ];
        entry.extend(disc);
        Value::List(vec![Value::Int(1), Value::List(vec![Value::List(entry)])])
    };
    let mut c = config(program);
    c.devices = Devices::parse(&drive(Some(Value::List(vec![
        s(disc.to_str().unwrap()),
        Value::Int(4096),
        Value::Bool(false),
    ]))))
    .unwrap();
    host.start(35, c);
    let (first, _) = until(&mut rx, |_, t| t.concat().contains("usage")).await;
    // The disc comes out, then something wakes the program.
    send(&mut host, msg::DEVICES, 35, 0, &drive(None));
    let wake = Value::List(vec![s("char"), s("x")]);
    send(&mut host, msg::EVENT, 35, 0, &wake);
    let text = first.concat() + &until_state(&mut rx, msg::STATE_OFF).await.concat();
    assert_eq!(std::fs::read(disc.join("a.txt")).unwrap(), b"hi");
    for line in [
        "discs ['drive_0']",
        "usage [514, 4096]",
        "gone the disc was removed",
        "discs []",
    ] {
        assert!(text.contains(line), "{line}: {text}");
    }
    std::fs::remove_dir_all(disc).unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn terminate_cancels_the_call_a_program_waits_for() {
    let (out, mut rx) = mpsc::channel(256);
    let mut host = Host::new(out, Handle::current());
    let program = r#"
import host
try:
    host.call("device.call", "chest_0", None, "inventory.size")
except KeyboardInterrupt:
    print("interrupted")
"#;
    let mut c = config(program);
    c.devices = devices(1, &[("chest_0", &["inventory"])]);
    host.start(23, c);
    let mut texts = Vec::new();
    let call = until_kind(&mut rx, msg::CALL, &mut texts).await.record.call;
    send(
        &mut host,
        msg::EVENT,
        23,
        0,
        &Value::List(vec![Value::str("terminate")]),
    );
    let cancel = until_kind(&mut rx, msg::CANCEL, &mut texts).await;
    assert_eq!(cancel.record.call, call);
    texts.extend(until_state(&mut rx, msg::STATE_OFF).await);
    assert!(texts.iter().any(|t| t == "interrupted"), "{texts:?}");
}

/// Plays Minecraft for computer `id`: answers its CALLs with `answer` until it turns
/// off, and returns everything it printed, joined. After answering the method named in
/// `then`, it also sends that DEVICES payload.
async fn serve(
    host: &mut Host,
    rx: &mut mpsc::Receiver<Outgoing>,
    id: u32,
    mut answer: impl FnMut(&str, &[Value]) -> Result<Value, &'static str>,
    then: Option<(&str, u16, Vec<u8>)>,
) -> String {
    let mut texts = Vec::new();
    loop {
        let m = next(rx).await;
        match m.record.kind {
            msg::SCREEN => texts.extend(screen_texts(&m.payload)),
            msg::CALL => {
                let Ok(Value::List(items)) = Value::decode(&m.payload) else {
                    panic!("malformed CALL")
                };
                let method = items[0].as_str().unwrap();
                match answer(method, &items[1..]) {
                    Ok(v) => send(host, msg::REPLY, id, m.record.call, &v),
                    Err(e) => {
                        let e = Value::List(vec![Value::str("DeviceError"), Value::str(e)]);
                        send(host, msg::REPLY_ERROR, id, m.record.call, &e)
                    }
                }
                // After that method's reply, Minecraft sends a message of its own.
                if let Some((after, kind, payload)) = &then
                    && *after == method
                {
                    let record = Record {
                        kind: *kind,
                        computer: id,
                        call: 0,
                    };
                    host.handle(record, payload);
                }
            }
            msg::STATE => {
                let Value::List(state) = Value::decode(&m.payload).unwrap() else {
                    panic!("malformed STATE")
                };
                if state[0] == Value::Int(msg::STATE_OFF) {
                    // A program that fails turns off with its error as the message.
                    assert_eq!(state[1], Value::str(""), "{}", texts.concat());
                    return texts.concat();
                }
            }
            _ => {}
        }
    }
}

fn item(id: &str, count: i64) -> Value {
    Value::List(vec![
        Value::str(id),
        Value::Int(count),
        Value::str("Thing"),
        Value::None,
        Value::None,
        Value::Int(64),
        Value::Dict(vec![]),
    ])
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_devices_module_finds_devices_and_uses_inventories() {
    let (out, mut rx) = mpsc::channel(256);
    let mut host = Host::new(out, Handle::current());
    let program = r##"
import devices
from devices import find, Inventory, Device
from events import events
store = find("storage")
print("found", repr(store), store.types, store.methods, store.block)
print("first", find(Inventory), find(Device), find(lambda d: d.name.startswith("s")))
print("all", len([d for d in devices.list() if isinstance(d, Inventory)]), len(devices.list()))
print("by block", find(lambda d: d.block == "minecraft:chest"))
try:
    find(lambda d: False)
except DeviceError as e:
    print("none match:", e)
try:
    find(3)
except TypeError:
    print("bad find")
print("len", len(store), "slot0", store[0], "slot1", store[1], "last", store[-1])
print("items", [(slot, item.id, item.count, sorted(item.tags)) for slot, item in store.items()])
print("count", store.count("minecraft:oak_log"), store.count("#minecraft:logs"), store.count(lambda i: i.count < 5))
print("find", store.find("minecraft:dirt"), store.find("minecraft:stone"), "minecraft:dirt" in store)
print("moved", store.move(0, to=find("chest_0"), count=5, timeout=2))
try:
    find("nope")
except DeviceError as e:
    print("missing:", e)
try:
    store.move(0, to="chest_0")
except TypeError:
    print("bad target")
for e in events():
    print("event", e.name, e.device, e.device.types, e.device.block)
    break
"##;
    let mut c = config(program);
    c.width = 1024;
    c.devices = devices(
        3,
        &[
            ("chest_0", &["inventory"]),
            ("lamp_0", &["redstone"]),
            ("storage", &["inventory"]),
        ],
    );
    host.start(24, c);
    let mut moves = Vec::new();
    let added = devices_payload(
        4,
        &[
            ("chest_0", &["inventory"]),
            ("furnace_0", &["inventory", "furnace"]),
            ("lamp_0", &["redstone"]),
            ("storage", &["inventory"]),
        ],
    );
    let text = {
        let (host, rx) = (&mut host, &mut rx);
        let answer = |method: &str, args: &[Value]| {
            assert_eq!(args[0], Value::str("storage"), "{method}");
            let slots = [
                Some(item("minecraft:oak_log", 10)),
                None,
                Some(item("minecraft:dirt", 3)),
            ];
            Ok(match method {
                "inventory.size" => Value::Int(3),
                "inventory.get" => {
                    let slot = args[2].as_int().unwrap();
                    let slot = if slot < 0 { slot + 3 } else { slot };
                    match &slots[slot as usize] {
                        Some(i) => Value::List(vec![i.clone(), Value::List(vec![])]),
                        None => Value::None,
                    }
                }
                "inventory.list" => {
                    assert_eq!(&args[1..], &[Value::None, Value::Int(0), Value::Int(128)]);
                    let listed = slots
                        .iter()
                        .enumerate()
                        .filter_map(|(n, i)| {
                            i.clone()
                                .map(|i| Value::List(vec![Value::Int(n as i64), i]))
                        })
                        .collect();
                    let tags = Value::Dict(vec![
                        (
                            Value::str("minecraft:oak_log"),
                            Value::List(vec![Value::str("minecraft:logs")]),
                        ),
                        (Value::str("minecraft:dirt"), Value::List(vec![])),
                    ]);
                    Value::List(vec![Value::Int(3), Value::List(listed), tags])
                }
                "inventory.move" => {
                    moves.push(args.to_vec());
                    Value::Int(5)
                }
                // As Minecraft matches them: the whole ID, or a tag the item has.
                "inventory.count" | "inventory.find" => {
                    let want = args[2].as_str().unwrap();
                    let matching = slots.iter().enumerate().filter_map(|(n, i)| {
                        let Some(Value::List(i)) = i else { return None };
                        let id = i[0].as_str().unwrap();
                        let tagged = id == "minecraft:oak_log" && want == "#minecraft:logs";
                        (id == want || tagged).then(|| (n as i64, i[1].as_int().unwrap()))
                    });
                    if method == "inventory.count" {
                        Value::Int(matching.map(|(_, count)| count).sum())
                    } else {
                        matching
                            .map(|(n, _)| Value::Int(n))
                            .next()
                            .unwrap_or(Value::None)
                    }
                }
                _ => return Err("unexpected"),
            })
        };
        serve(
            host,
            rx,
            24,
            answer,
            Some(("inventory.move", msg::DEVICES, added)),
        )
        .await
    };
    for line in [
        "found Inventory('storage') ('inventory',) ('count', 'find', 'items', 'map', 'move', 'pages', 'sort') minecraft:storage",
        "first Inventory('chest_0') Inventory('chest_0') Inventory('storage')",
        "all 2 3",
        "by block Inventory('chest_0')",
        "none match: no devices match",
        "bad find",
        "len 3 slot0 Item('minecraft:oak_log', 10) slot1 None last Item('minecraft:dirt', 3)",
        "items [(0, 'minecraft:oak_log', 10, ['minecraft:logs']), (2, 'minecraft:dirt', 3, [])]",
        "count 10 10 3",
        "find 2 None True",
        "moved 5",
        "missing: no device named 'nope'",
        "bad target",
        "event device_added Furnace('furnace_0') ('inventory', 'furnace') minecraft:furnace",
    ] {
        assert!(text.contains(line), "{line}: {text}");
    }
    assert_eq!(
        moves,
        vec![vec![
            Value::str("storage"),
            Value::None,
            Value::Int(0),
            Value::str("chest_0"),
            Value::None,
            Value::Int(5),
            Value::None
        ]]
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn redstone_sides_and_interfaces_call_minecraft() {
    let (out, mut rx) = mpsc::channel(256);
    let mut host = Host::new(out, Handle::current());
    let program = r#"
import redstone
from devices import find, RedstoneInterface
from events import events
redstone.left.output = 15
print("computer", redstone.left.input, redstone.left.output, repr(redstone.back), redstone.SIDES)
door = find(RedstoneInterface)
door.top.output = 7
print("interface", repr(door), door.top.input, door.top.output)
for e in events():
    print("event", e.name, e.device, e.side, e.level)
    break
"#;
    let mut c = config(program);
    c.width = 1024;
    c.devices = devices(1, &[("redstone_interface_0", &["redstone_interface"])]);
    host.start(26, c);
    let mut calls = Vec::new();
    let answer = |method: &str, args: &[Value]| {
        calls.push((method.to_string(), args.to_vec()));
        Ok(match method {
            "computer.set_redstone_output" | "redstone_interface.set_output" => Value::None,
            "computer.redstone_input" => Value::Int(3),
            "computer.redstone_output" => Value::Int(15),
            "redstone_interface.input" => Value::Int(2),
            "redstone_interface.output" => Value::Int(7),
            _ => return Err("unexpected"),
        })
    };
    let s = Value::str;
    let event = Value::List(vec![
        s("redstone"),
        Value::List(vec![
            s("redstone_interface_0"),
            Value::List(vec![s("redstone_interface")]),
            s("compute:redstone_interface"),
        ]),
        s("back"),
        Value::Int(9),
    ])
    .encode();
    let then = Some(("redstone_interface.output", msg::EVENT, event));
    let text = serve(&mut host, &mut rx, 26, answer, then).await;
    for line in [
        "computer 3 15 Side('back') ('front', 'back', 'left', 'right', 'top', 'bottom')",
        "interface RedstoneInterface('redstone_interface_0') 2 7",
        "event redstone RedstoneInterface('redstone_interface_0') back 9",
    ] {
        assert!(text.contains(line), "{line}: {text}");
    }
    let int = Value::Int;
    assert_eq!(
        calls,
        [
            ("computer.set_redstone_output", vec![s("left"), int(15)]),
            ("computer.redstone_input", vec![s("left")]),
            ("computer.redstone_output", vec![s("left")]),
            (
                "redstone_interface.set_output",
                vec![s("redstone_interface_0"), s("top"), int(7)]
            ),
            (
                "redstone_interface.input",
                vec![s("redstone_interface_0"), s("top")]
            ),
            (
                "redstone_interface.output",
                vec![s("redstone_interface_0"), s("top")]
            ),
        ]
        .map(|(m, a)| (m.to_string(), a))
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn furnaces_have_their_state_and_slot_views() {
    let (out, mut rx) = mpsc::channel(256);
    let mut host = Host::new(out, Handle::current());
    let program = r#"
from devices import find, Furnace, Inventory
furnace = find(Furnace)
print("furnace", repr(furnace), isinstance(furnace, Inventory), repr(furnace.fuel))
print(f"state {furnace.progress:.0%} {furnace.fuel_time} {furnace.burning}")
print("slots", len(furnace.output), furnace.output[0])
print("moved", find("chest_0").move(3, to=furnace.fuel, count=8))
print("taken", furnace.output.move(0, to=find("chest_0")))
"#;
    let mut c = config(program);
    c.width = 1024;
    c.devices = devices(
        2,
        &[
            ("chest_0", &["inventory"]),
            ("furnace_0", &["inventory", "furnace"]),
        ],
    );
    host.start(25, c);
    let mut calls = Vec::new();
    let answer = |method: &str, args: &[Value]| {
        calls.push((method.to_string(), args.to_vec()));
        Ok(match method {
            "furnace.progress" => Value::Float(0.25),
            "furnace.fuel_time" => Value::Float(7.5),
            "furnace.burning" => Value::Bool(true),
            "inventory.size" => Value::Int(1),
            "inventory.get" => Value::None,
            "inventory.move" => Value::Int(8),
            _ => return Err("unexpected"),
        })
    };
    let text = serve(&mut host, &mut rx, 25, answer, None).await;
    for line in [
        "furnace Furnace('furnace_0') True SlotView('furnace_0', 'fuel')",
        "state 25% 7.5 True",
        "slots 1 None",
        "moved 8",
        "taken 8",
    ] {
        assert!(text.contains(line), "{line}: {text}");
    }
    let s = Value::str;
    assert_eq!(
        calls[3..],
        [
            (
                "inventory.size".to_string(),
                vec![s("furnace_0"), s("output")]
            ),
            (
                "inventory.get".to_string(),
                vec![s("furnace_0"), s("output"), Value::Int(0)]
            ),
            (
                "inventory.move".to_string(),
                vec![
                    s("chest_0"),
                    Value::None,
                    Value::Int(3),
                    s("furnace_0"),
                    s("fuel"),
                    Value::Int(8),
                    Value::None
                ]
            ),
            (
                "inventory.move".to_string(),
                vec![
                    s("furnace_0"),
                    s("output"),
                    Value::Int(0),
                    s("chest_0"),
                    Value::None,
                    Value::None,
                    Value::None
                ]
            ),
        ]
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn vanilla_blocks_have_their_own_classes() {
    let (out, mut rx) = mpsc::channel(256);
    let mut host = Host::new(out, Handle::current());
    let program = r#"
from devices import (find, Inventory, FluidTank, BrewingStand, NoteBlock, Sign, Beacon, Lectern, Cauldron,
                     ItemFrame, CopperBlock, CopperBulb, DaylightDetector, Crafter, EnergyStorage)
cell = find(EnergyStorage)
print("energy", repr(cell), cell.energy, cell.capacity, cell.can_insert, cell.can_extract)
stand = find(BrewingStand)
print("stand", repr(stand), isinstance(stand, Inventory), stand.progress, stand.fuel_left, repr(stand.bottles))
note = find(NoteBlock)
note.note = 12
print("note", note.instrument, note.note, note.play())
sign = find(Sign)
sign.front.lines = ["hi", 2]
print("sign", sign.waxed, sign.front.lines, sign.back.color, sign.back.glowing, sign.front.use(find("chest_0"), 4))
beacon = find(Beacon)
beacon.set_effects("minecraft:speed", pay=(find("chest_0"), 1))
try:
    beacon.set_effects("minecraft:speed")
except TypeError:
    print("beacon needs pay")
lectern = find(Lectern)
lectern.page = 2
print("lectern", lectern.page, lectern.text())
cauldron = find(Cauldron)
print("cauldron", repr(cauldron), isinstance(cauldron, FluidTank), cauldron.contents, len(cauldron), cauldron[0])
print("poured", cauldron.move(find("cauldron_1"), amount=1000))
frame = find(ItemFrame)
frame.rotation = 3
print("frame", repr(frame), isinstance(frame, Inventory), frame.rotation, frame.block)
bulb = find(CopperBulb)
print("bulb", isinstance(bulb, CopperBlock), bulb.oxidation, bulb.lit)
detector = find(DaylightDetector)
detector.inverted = True
print("daylight", detector.light, detector.biome)
crafter = find(Crafter)
crafter.lock(3)
print("crafter", crafter.locked, crafter.result, crafter.methods)
"#;
    let mut c = config(program);
    c.width = 1024;
    c.devices = devices(
        13,
        &[
            ("battery_0", &["energy_storage"]),
            ("beacon_0", &["beacon"]),
            ("brewing_stand_0", &["inventory", "brewing_stand"]),
            ("cauldron_0", &["fluid_tank", "cauldron"]),
            ("cauldron_1", &["fluid_tank", "cauldron"]),
            ("chest_0", &["inventory"]),
            ("copper_bulb_0", &["copper", "copper_bulb"]),
            ("crafter_0", &["inventory", "crafter"]),
            ("daylight_detector_0", &["daylight_detector"]),
            ("item_frame_0", &["inventory", "item_frame"]),
            ("lectern_0", &["lectern"]),
            ("note_block_0", &["note_block"]),
            ("oak_sign_0", &["sign"]),
        ],
    );
    host.start(27, c);
    let s = Value::str;
    let mut calls = Vec::new();
    let answer = |method: &str, args: &[Value]| {
        calls.push((method.to_string(), args.to_vec()));
        Ok(match method {
            "energy_storage.energy" => Value::Int(4000),
            "energy_storage.capacity" => Value::Int(10000),
            "energy_storage.can_insert" => Value::Bool(true),
            "energy_storage.can_extract" => Value::Bool(false),
            "brewing_stand.progress" => Value::Float(0.5),
            "brewing_stand.fuel_left" => Value::Int(19),
            "note_block.instrument" => s("harp"),
            "note_block.note" | "lectern.page" => Value::Int(12),
            "note_block.play" | "sign.use" | "copper_bulb.lit" => Value::Bool(true),
            "sign.waxed" => Value::Bool(false),
            "sign.text" => Value::List(vec![
                Value::List(vec![s("hi"), s("2"), s(""), s("")]),
                s("black"),
                Value::Bool(false),
            ]),
            "lectern.text" => s("Once upon a time"),
            "cauldron.contents" => s("water"),
            "fluid_tank.size" => Value::Int(1),
            "fluid_tank.get" => Value::List(vec![
                s("minecraft:water"),
                Value::Int(1000),
                Value::Int(1000),
            ]),
            "fluid_tank.move" => Value::Int(1000),
            "item_frame.rotation" => Value::Int(3),
            "copper.oxidation" => s("exposed"),
            "daylight_detector.light" => Value::Int(15),
            "daylight_detector.biome" => s("minecraft:plains"),
            "crafter.locked" => Value::List(vec![Value::Int(3)]),
            "crafter.result" => Value::None,
            _ => Value::None,
        })
    };
    let text = serve(&mut host, &mut rx, 27, answer, None).await;
    for line in [
        "energy EnergyStorage('battery_0') 4000 10000 True False",
        "stand BrewingStand('brewing_stand_0') True 0.5 19 SlotView('brewing_stand_0', 'bottles')",
        "note harp 12 True",
        "sign False ['hi', '2', '', ''] black False True",
        "beacon needs pay",
        "lectern 12 Once upon a time",
        "cauldron Cauldron('cauldron_0') True water 1 Fluid('minecraft:water', 1000)",
        "poured 1000",
        "frame ItemFrame('item_frame_0') True 3 minecraft:item_frame",
        "bulb True exposed True",
        "daylight 15 minecraft:plains",
        "crafter {3} None ('count', 'find', 'items', 'map', 'move', 'pages', 'sort', 'craft', 'lock', 'unlock')",
    ] {
        assert!(text.contains(line), "{line}: {text}");
    }
    let int = Value::Int;
    let none = Value::None;
    // The calls that change something, with the arguments Minecraft gets.
    let writes: Vec<_> = calls
        .into_iter()
        .filter(|(m, _)| {
            m.contains("set_")
                || matches!(
                    m.as_str(),
                    "sign.use" | "fluid_tank.move" | "crafter.lock" | "note_block.play"
                )
        })
        .collect();
    assert_eq!(
        writes,
        [
            ("note_block.set_note", vec![s("note_block_0"), int(12)]),
            ("note_block.play", vec![s("note_block_0")]),
            (
                "sign.set_lines",
                vec![
                    s("oak_sign_0"),
                    Value::Bool(true),
                    Value::List(vec![s("hi"), s("2")])
                ]
            ),
            (
                "sign.use",
                vec![
                    s("oak_sign_0"),
                    Value::Bool(true),
                    s("chest_0"),
                    none.clone(),
                    int(4)
                ]
            ),
            (
                "beacon.set_effects",
                vec![
                    s("beacon_0"),
                    s("minecraft:speed"),
                    none.clone(),
                    s("chest_0"),
                    none.clone(),
                    int(1)
                ]
            ),
            ("lectern.set_page", vec![s("lectern_0"), int(2)]),
            (
                "fluid_tank.move",
                vec![s("cauldron_0"), s("cauldron_1"), int(1000), none.clone()]
            ),
            ("item_frame.set_rotation", vec![s("item_frame_0"), int(3)]),
            (
                "daylight_detector.set_inverted",
                vec![s("daylight_detector_0"), Value::Bool(true)]
            ),
            ("crafter.lock", vec![s("crafter_0"), int(3)]),
        ]
        .map(|(m, a)| (m.to_string(), a))
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn items_have_details_and_recipes_can_be_looked_up() {
    let (out, mut rx) = mpsc::channel(256);
    let mut host = Host::new(out, Handle::current());
    let program = r#"
import recipes
from devices import find
chest = find("chest_0")
stew = chest[0]
print("stew", stew.effects, stew.effects[0].seconds, stew.food, stew.food.saturation)
print("more", stew.burn_time, stew.compost_chance, stew.lore, stew.title, stew.author)
print("pages", chest.pages(1))
image = chest.map(2)
print("map", image, image.scale, image.locked, len(image.rgb))
for r in recipes.making("minecraft:torch"):
    print("making", r, r.kind, r.result, r.count, r.ingredients, r.shape, r.cook_time, r.base)
print("using", recipes.using("minecraft:coal"))
try:
    recipes.making(3)
except TypeError:
    print("by ID")
"#;
    let mut c = config(program);
    c.width = 1024;
    c.devices = devices(1, &[("chest_0", &["inventory"])]);
    host.start(28, c);
    let s = Value::str;
    let int = Value::Int;
    let none = || Value::None;
    let mut calls = Vec::new();
    let answer = |method: &str, args: &[Value]| {
        calls.push((method.to_string(), args.to_vec()));
        Ok(match method {
            "inventory.get" => {
                let Value::List(mut raw) = item("minecraft:suspicious_stew", 1) else {
                    unreachable!()
                };
                raw.extend([
                    Value::List(vec![Value::List(vec![
                        s("minecraft:night_vision"),
                        int(1),
                        Value::Float(5.0),
                    ])]),
                    Value::List(vec![int(6), Value::Float(7.2)]),
                    none(),
                    none(),
                    Value::List(vec![s("Smells odd")]),
                    none(),
                    none(),
                ]);
                Value::List(vec![Value::List(raw), Value::List(vec![])])
            }
            "inventory.pages" => Value::List(vec![s("one"), s("two")]),
            "inventory.map" => Value::List(vec![
                int(7),
                int(0),
                Value::Bool(true),
                Value::Bytes(vec![0; 128 * 128 * 3]),
            ]),
            "computer.recipes_making" => Value::List(vec![Value::List(vec![
                s("minecraft:torch"),
                s("crafting"),
                s("minecraft:torch"),
                int(4),
                Value::List(vec![
                    Value::List(vec![s("minecraft:coal"), s("minecraft:charcoal")]),
                    Value::List(vec![s("minecraft:stick")]),
                ]),
                Value::List(vec![int(1), int(2)]),
                none(),
                none(),
                none(),
            ])]),
            "computer.recipes_using" => Value::List(vec![]),
            _ => return Err("unexpected"),
        })
    };
    let text = serve(&mut host, &mut rx, 28, answer, None).await;
    for line in [
        "stew [Effect('minecraft:night_vision', 1)] 5.0 Food(6, 7.2) 7.2",
        "more None None ['Smells odd'] None None",
        "pages ['one', 'two']",
        "map MapImage(7) 0 True 49152",
        "making Recipe('minecraft:torch') crafting minecraft:torch 4 \
             [['minecraft:coal', 'minecraft:charcoal'], ['minecraft:stick']] (1, 2) None None",
        "using []",
        "by ID",
    ] {
        assert!(text.contains(line), "{line}: {text}");
    }
    assert_eq!(
        calls[1..],
        [
            ("inventory.pages", vec![s("chest_0"), none(), int(1)]),
            ("inventory.map", vec![s("chest_0"), none(), int(2)]),
            ("computer.recipes_making", vec![s("minecraft:torch")]),
            ("computer.recipes_using", vec![s("minecraft:coal")]),
        ]
        .map(|(m, a)| (m.to_string(), a))
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn device_events_say_what_happened() {
    let (out, mut rx) = mpsc::channel(256);
    let mut host = Host::new(out, Handle::current());
    let program = r#"
from events import events
print("ready")
seen = 0
for e in events():
    print("event", e.name, e.device, e.frequency, e.side, e.page, e.slot, e.item)
    seen += 1
    if seen == 8:
        break
"#;
    let mut c = config(program);
    c.width = 1024;
    host.start(29, c);
    until(&mut rx, |_, t| t.concat().contains("ready")).await;
    let s = Value::str;
    let int = Value::Int;
    let device = |name: &str, types: &[&str]| {
        Value::List(vec![
            Value::str(name),
            Value::List(types.iter().map(|t| Value::str(*t)).collect()),
            Value::str(block_of(name)),
        ])
    };
    let crafted = Value::List(vec![
        item("minecraft:torch", 4),
        Value::List(vec![s("minecraft:light")]),
    ]);
    for event in [
        vec![
            s("vibration"),
            device("sculk_sensor_0", &["sculk_sensor"]),
            int(5),
        ],
        vec![
            s("jukebox_finished"),
            device("jukebox_0", &["inventory", "jukebox"]),
        ],
        vec![
            s("lightning"),
            device("lightning_rod_0", &["lightning_rod"]),
        ],
        vec![s("sign_edited"), device("oak_sign_0", &["sign"]), s("back")],
        vec![s("page_turned"), device("lectern_0", &["lectern"]), int(3)],
        vec![
            s("book_changed"),
            device("chiseled_bookshelf_0", &["inventory", "chiseled_bookshelf"]),
            int(5),
        ],
        vec![
            s("crafted"),
            device("crafter_0", &["inventory", "crafter"]),
            crafted,
        ],
        vec![s("inventory_changed"), device("chest_0", &["inventory"])],
    ] {
        send(&mut host, msg::EVENT, 29, 0, &Value::List(event));
    }
    let text = until_state(&mut rx, msg::STATE_OFF).await.concat();
    for line in [
        "event vibration SculkSensor('sculk_sensor_0') 5 None None None None",
        "event jukebox_finished Jukebox('jukebox_0') None None None None None",
        "event lightning LightningRod('lightning_rod_0') None None None None None",
        "event sign_edited Sign('oak_sign_0') None back None None None",
        "event page_turned Lectern('lectern_0') None None 3 None None",
        "event book_changed ChiseledBookshelf('chiseled_bookshelf_0') None None None 5 None",
        "event crafted Crafter('crafter_0') None None None None Item('minecraft:torch', 4)",
        "event inventory_changed Inventory('chest_0') None None None None None",
    ] {
        assert!(text.contains(line), "{line}: {text}");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn batches_run_their_calls_together() {
    let (out, mut rx) = mpsc::channel(256);
    let mut host = Host::new(out, Handle::current());
    let program = r#"
import redstone
from devices import find, batch, BatchError, Furnace
chest = find("chest_0")
furnace = find(Furnace)
with batch():
    coal = chest.count("minecraft:coal")
    moved = chest.move(0, to=furnace.fuel, count=8)
    progress = furnace.progress
    first = chest[0]
    redstone.left.output = 15
    try:
        coal.value
    except RuntimeError as e:
        print("early", e)
    try:
        len(chest)
    except RuntimeError as e:
        print("len", e)
    try:
        "minecraft:coal" in chest
    except RuntimeError as e:
        print("in", e)
print("values", coal.value, moved.value, progress.value, first.value)
try:
    with batch():
        a = chest.count("minecraft:coal")
        bad = chest[99]
        c = furnace.progress
except BatchError as e:
    print("batch error", e)
    print("errors", [(i, type(err).__name__) for i, err in e.errors])
    try:
        bad.value
    except IndexError as err:
        print("bad", err)
    print("others", a.value, c.value)
with batch(raise_errors=False, stop_on_error=True, timeout=5):
    x = chest[99]
    y = furnace.progress
try:
    y.value
except DeviceError as e:
    print("skipped", e)
try:
    with batch():
        z = furnace.progress
        raise ValueError("oops")
except ValueError:
    pass
try:
    z.value
except RuntimeError as e:
    print("dropped", e)
try:
    with batch():
        with batch():
            pass
except RuntimeError as e:
    print("nested", e)
with batch():
    pass
print("done")
"#;
    let mut c = config(program);
    c.width = 1024;
    c.devices = devices(
        2,
        &[
            ("chest_0", &["inventory"]),
            ("furnace_0", &["inventory", "furnace"]),
        ],
    );
    host.start(35, c);
    let s = Value::str;
    let mut batches = Vec::new();
    let answer = |method: &str, args: &[Value]| {
        assert_eq!(method, "batch");
        batches.push(args.to_vec());
        let [Value::Bool(stop), Value::List(calls)] = args else {
            panic!("malformed batch {args:?}")
        };
        let mut results = Vec::new();
        for call in calls {
            let Value::List(call) = call else {
                panic!("malformed call {call:?}")
            };
            let ok = |v: Value| Value::List(vec![Value::Bool(true), v]);
            let result = match (call[0].as_str().unwrap(), call.get(3)) {
                ("inventory.count", _) => ok(Value::Int(12)),
                ("inventory.move", _) => ok(Value::Int(8)),
                ("furnace.progress", _) => ok(Value::Float(0.5)),
                ("inventory.get", Some(Value::Int(99))) => Value::List(vec![
                    Value::Bool(false),
                    s("IndexError"),
                    s("slot 99 is out of range"),
                ]),
                ("inventory.get", _) => ok(Value::List(vec![
                    item("minecraft:coal", 4),
                    Value::List(vec![]),
                ])),
                ("computer.set_redstone_output", _) => ok(Value::None),
                (m, _) => panic!("unexpected {m}"),
            };
            let failed = matches!(&result, Value::List(r) if r[0] == Value::Bool(false));
            results.push(result);
            if *stop && failed {
                break;
            }
        }
        Ok(Value::List(results))
    };
    let text = serve(&mut host, &mut rx, 35, answer, None).await;
    for line in [
        "early the batch hasn't run yet, as it runs when its with block ends",
        "len len() can't be batched, as its answer is needed at once",
        "in 'in' can't be batched, as its answer is needed at once",
        "values 12 8 0.5 Item('minecraft:coal', 4)",
        "batch error 1 of 3 calls in the batch failed, the first (call 1) with IndexError (slot 99 is out of range)",
        "errors [(1, 'IndexError')]",
        "bad slot 99 is out of range",
        "others 12 0.5",
        "skipped the call didn't run, as the batch stopped when call 0 failed",
        "dropped the call didn't run, as its batch's with block raised an error",
        "nested batches can't be nested",
        "done",
    ] {
        assert!(text.contains(line), "{line}: {text}");
    }
    // Three batches reached Minecraft, each in one message: not the dropped, nested
    // or empty ones.
    assert_eq!(batches.len(), 3);
    let none = Value::None;
    let int = Value::Int;
    assert_eq!(
        batches[0],
        [
            Value::Bool(false),
            Value::List(vec![
                Value::List(vec![
                    s("inventory.count"),
                    s("chest_0"),
                    none.clone(),
                    s("minecraft:coal")
                ]),
                Value::List(vec![
                    s("inventory.move"),
                    s("chest_0"),
                    none.clone(),
                    int(0),
                    s("furnace_0"),
                    s("fuel"),
                    int(8),
                    none.clone()
                ]),
                Value::List(vec![s("furnace.progress"), s("furnace_0")]),
                Value::List(vec![s("inventory.get"), s("chest_0"), none.clone(), int(0)]),
                Value::List(vec![s("computer.set_redstone_output"), s("left"), int(15)]),
            ])
        ]
    );
    assert_eq!(batches[2][0], Value::Bool(true));
}

#[test]
fn parses_device_lists() {
    let v = Value::decode(&devices_payload(
        2,
        &[("b", &["inventory"]), ("a", &[]), ("b", &["furnace"])],
    ))
    .unwrap();
    let d = Devices::parse(&v).unwrap();
    // Sorted by name, each name once.
    assert_eq!(d, devices(2, &[("a", &[]), ("b", &["inventory"])]));
    assert_eq!(d.list[1].block, "minecraft:b");
    // An entry without its block is malformed, and skipped.
    let no_block = Value::List(vec![
        Value::Int(1),
        Value::List(vec![Value::List(vec![
            Value::str("a"),
            Value::List(vec![]),
        ])]),
    ]);
    assert_eq!(Devices::parse(&no_block).unwrap().list, vec![]);
    assert_eq!(Devices::parse(&Value::List(vec![])), None);
    assert_eq!(Devices::parse(&Value::Int(1)), None);
}

/// A text piece drawn in a screen update: its text, position and colour.
#[derive(Debug)]
struct Drawn {
    text: String,
    x: i32,
    y: i32,
    color: u32,
}

/// The text pieces drawn in a screen update, and whether it starts afresh (RESET).
fn drawn(p: &[u8]) -> (Vec<Drawn>, bool) {
    let mut out = Vec::new();
    let mut reset = false;
    let mut i = 4;
    let u16_at = |i: usize| u16::from_le_bytes([p[i], p[i + 1]]) as usize;
    let i16_at = |i: usize| i16::from_le_bytes([p[i], p[i + 1]]) as i32;
    while i < p.len() {
        let code = p[i];
        i += 1;
        match code {
            op::RESET => reset = true,
            op::SCROLL => i += 2,
            op::PIXELS => {
                let (w, h) = (u16_at(i + 4), u16_at(i + 6));
                i += 8 + w * h * 3;
            }
            op::RUNS => {
                i += 12 + u32::from_le_bytes([p[i + 8], p[i + 9], p[i + 10], p[i + 11]]) as usize;
            }
            op::TEXT => {
                let len = u16_at(i + 13);
                out.push(Drawn {
                    text: String::from_utf8(p[i + 15..i + 15 + len].to_vec()).unwrap(),
                    x: i16_at(i + 4),
                    y: i16_at(i + 6),
                    color: u32::from_be_bytes([0, p[i + 10], p[i + 11], p[i + 12]]),
                });
                i += 15 + len;
            }
            op::REMOVE => i += 4,
            op::MASK => {
                let (w, h) = (u16_at(i + 4), u16_at(i + 6));
                i += 8 + (w * h).div_ceil(8);
            }
            op::CURSOR => i += 10,
            c => panic!("unknown op {c}"),
        }
    }
    (out, reset)
}

/// Reads screen updates until a text piece matching `want` is drawn, and returns it.
async fn until_drawn(rx: &mut mpsc::Receiver<Outgoing>, want: impl Fn(&Drawn) -> bool) -> Drawn {
    loop {
        let m = next(rx).await;
        if m.record.kind == msg::SCREEN {
            for d in drawn(&m.payload).0 {
                if want(&d) {
                    return d;
                }
            }
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn edit_edits_and_saves_files_and_clear_clears_the_screen() {
    let (out, mut rx) = mpsc::channel(256);
    let mut host = Host::new(out, Handle::current());
    let mut c = config("");
    c.boot = None;
    c.root = c.root.with_file_name("compute-edit-test");
    // Updates are checked whole, as each wait sends them, so a busy machine mustn't
    // send part of one early.
    c.frame_interval = Duration::from_secs(3600);
    let _ = std::fs::remove_dir_all(&c.root);
    std::fs::create_dir_all(&c.root).unwrap();
    std::fs::write(c.root.join("a.py"), "x = 1\n").unwrap();
    host.start(26, c.clone());
    let tx = host.computers.get(&26).unwrap().0.clone();
    let send = |items: Vec<HostValue>| tx.send(event(items)).unwrap();
    let ch = |s: &str| vec![HostValue::Str("char".into()), HostValue::Str(s.into())];
    let key = |k: i64| {
        vec![
            HostValue::Str("key".into()),
            HostValue::Int(k),
            HostValue::Bool(false),
        ]
    };
    let click = |d: &Drawn| {
        vec![
            HostValue::Str("mouse_click".into()),
            HostValue::Int(0),
            HostValue::Int(d.x as i64 + 1),
            HostValue::Int(d.y as i64 + 1),
        ]
    };
    use crate::input::keys;
    until_drawn(&mut rx, |d| d.text.starts_with("ComputeOS")).await;
    send(ch("edit a.py"));
    send(key(keys::ENTER));
    // Both buttons are drawn in the same update.
    let buttons = loop {
        let m = next(&mut rx).await;
        if m.record.kind == msg::SCREEN {
            let (pieces, _) = drawn(&m.payload);
            if pieces.iter().any(|d| d.text == "Save") {
                break pieces;
            }
        }
    };
    let button = |label: &str| buttons.iter().find(|d| d.text == label).unwrap();
    let (save, exit) = (button("Save"), button("Exit"));

    // A new line after the first, an indented block, and a completed word.
    send(key(keys::END));
    send(key(keys::ENTER));
    send(ch("if x:"));
    let keyword = until_drawn(&mut rx, |d| d.text == "if").await;
    assert_eq!(keyword.color, 0x569CD6, "keywords are coloured");
    send(key(keys::ENTER));
    send(ch("pri"));
    let hint = until_drawn(&mut rx, |d| d.text == "nt").await;
    assert_eq!(hint.color, 0x808080, "the suggestion is grey");
    send(key(keys::TAB));
    send(ch("(x)"));
    until_drawn(&mut rx, |d| d.text == "    print(x)").await;
    send(click(save));
    until_drawn(&mut rx, |d| d.text == "Saved").await;
    let file = c.root.join("a.py");
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        "x = 1\nif x:\n    print(x)\n"
    );

    // Exit with unsaved changes asks again, and the changes are dropped.
    send(ch("zzz"));
    until_drawn(&mut rx, |d| d.text.contains("zzz")).await;
    send(click(exit));
    until_drawn(&mut rx, |d| d.text == "Unsaved! Exit again").await;
    send(click(exit));
    until_drawn(&mut rx, |d| d.text == "> " && d.y == 0).await;
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        "x = 1\nif x:\n    print(x)\n"
    );

    // clear blanks the screen and the prompt comes back at the top.
    send(ch("nothing"));
    send(key(keys::ENTER));
    until_drawn(&mut rx, |d| d.text.starts_with("No program")).await;
    send(ch("clear"));
    send(key(keys::ENTER));
    // The screen starts afresh, then the prompt is drawn at the top (often in the same
    // update).
    let mut reset = false;
    loop {
        let m = next(&mut rx).await;
        if m.record.kind == msg::SCREEN {
            let (pieces, fresh) = drawn(&m.payload);
            reset |= fresh;
            if reset && pieces.iter().any(|d| d.text == "> " && d.y == 0) {
                break;
            }
        }
    }
    let _ = std::fs::remove_dir_all(&c.root);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn boot_runs_startup_or_the_rom_terminal() {
    let (out, mut rx) = mpsc::channel(64);
    let mut host = Host::new(out, Handle::current());
    let mut c = config("");
    c.boot = None;
    c.root = c.root.with_file_name("compute-boot-test");
    let _ = std::fs::remove_dir_all(&c.root);
    // No startup program: the ROM terminal starts, and runs programs by name.
    std::fs::create_dir_all(c.root.join("games")).unwrap();
    std::fs::write(c.root.join("games/hello.py"), "print('hi', argv[1:])\n").unwrap();
    host.start(6, c.clone());
    until_state(&mut rx, msg::STATE_RUNNING).await;
    let tx = host.computers.get(&6).unwrap().0.clone();
    let ch = |s: &str| {
        event(vec![
            HostValue::Str("char".into()),
            HostValue::Str(s.into()),
        ])
    };
    let key = |k: i64| {
        event(vec![
            HostValue::Str("key".into()),
            HostValue::Int(k),
            HostValue::Bool(false),
        ])
    };
    // "hel" + Tab completes to "hello"; then an argument and Enter.
    for e in [
        ch("hel"),
        key(crate::input::keys::TAB),
        ch(" x"),
        key(crate::input::keys::ENTER),
    ] {
        tx.send(e).unwrap();
    }
    let mut texts = Vec::new();
    while !texts.iter().any(|t: &String| t.starts_with("hi")) {
        let m = next(&mut rx).await;
        if m.record.kind == msg::SCREEN {
            texts.extend(screen_texts(&m.payload));
        }
    }
    assert!(
        texts.iter().any(|t| t.starts_with("ComputeOS test")),
        "{texts:?}"
    );
    assert!(texts.iter().any(|t| t == "hi ['x']"), "{texts:?}");
    // With a startup program, it runs instead.
    std::fs::write(c.root.join("startup.py"), "print('from startup')\n").unwrap();
    host.start(6, c.clone());
    let texts = until_state(&mut rx, msg::STATE_OFF).await;
    assert!(texts.iter().any(|t| t == "from startup"), "{texts:?}");
    let _ = std::fs::remove_dir_all(&c.root);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_traceback_module_formats_like_cpython() {
    let (out, mut rx) = mpsc::channel(256);
    let mut host = Host::new(out, Handle::current());
    let mut c = config(
        "import computer\nwith open('/traceback_test.py') as f:\n    computer.run(f.read(), '/traceback_test.py')\n",
    );
    c.root = c.root.with_file_name("compute-traceback-test");
    let _ = std::fs::remove_dir_all(&c.root);
    std::fs::create_dir_all(&c.root).unwrap();
    std::fs::write(
        c.root.join("traceback_test.py"),
        include_str!("../testdata/traceback.py"),
    )
    .unwrap();
    host.start(30, c.clone());
    let texts = until_state(&mut rx, msg::STATE_OFF).await;
    let written = std::fs::read_to_string(c.root.join("out.txt"))
        .unwrap_or_else(|_| panic!("the program failed: {texts:?}"));
    assert_eq!(written, include_str!("../testdata/traceback.expected"));
    let _ = std::fs::remove_dir_all(&c.root);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_terminal_shows_where_a_program_failed() {
    let (out, mut rx) = mpsc::channel(256);
    let mut host = Host::new(out, Handle::current());
    let mut c = config("");
    c.boot = None;
    c.width = 1024;
    c.root = c.root.with_file_name("compute-terminal-traceback-test");
    let _ = std::fs::remove_dir_all(&c.root);
    std::fs::create_dir_all(&c.root).unwrap();
    std::fs::write(
        c.root.join("sorter.py"),
        "import devices\n\ndef sort(name):\n    return devices.find(name)\n\nsort('nope')\n",
    )
    .unwrap();
    host.start(31, c.clone());
    until_state(&mut rx, msg::STATE_RUNNING).await;
    let tx = host.computers.get(&31).unwrap().0.clone();
    tx.send(event(vec![
        HostValue::Str("char".into()),
        HostValue::Str("sorter".into()),
    ]))
    .unwrap();
    tx.send(event(vec![
        HostValue::Str("key".into()),
        HostValue::Int(crate::input::keys::ENTER),
        HostValue::Bool(false),
    ]))
    .unwrap();
    let (texts, _) = until(&mut rx, |_, texts| {
        texts.iter().any(|t| t.starts_with("DeviceError"))
    })
    .await;
    let find = crate::rom::file("lib/devices.py")
        .unwrap()
        .lines()
        .position(|l| l.contains("raise DeviceError(missing)"))
        .unwrap()
        + 1;
    let expected = [
        "Traceback (most recent call last):".to_string(),
        "  File \"/sorter.py\", line 6, in <module>".to_string(),
        "    sort('nope')".to_string(),
        "  File \"/sorter.py\", line 4, in sort".to_string(),
        "    return devices.find(name)".to_string(),
        format!("  File \"/rom/lib/devices.py\", line {find}, in find"),
        "    raise DeviceError(missing)".to_string(),
        "DeviceError: no device named 'nope'".to_string(),
    ];
    let start = texts
        .iter()
        .position(|t| t.starts_with("Traceback"))
        .unwrap();
    assert_eq!(&texts[start..], &expected, "{texts:?}");
    let _ = std::fs::remove_dir_all(&c.root);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_crashing_startup_shows_its_traceback() {
    let (out, mut rx) = mpsc::channel(256);
    let mut host = Host::new(out, Handle::current());
    let mut c = config("");
    c.boot = None;
    c.width = 1024;
    c.root = c.root.with_file_name("compute-startup-traceback-test");
    let _ = std::fs::remove_dir_all(&c.root);
    std::fs::create_dir_all(&c.root).unwrap();
    std::fs::write(
        c.root.join("startup.py"),
        "print('starting')\nchests = []\nchests[0]\n",
    )
    .unwrap();
    host.start(33, c.clone());
    let texts = until_state(&mut rx, msg::STATE_OFF).await;
    let start = texts.iter().position(|t| t == "starting").unwrap();
    assert_eq!(
        &texts[start + 1..],
        [
            "Traceback (most recent call last):",
            "  File \"/startup.py\", line 3, in <module>",
            "    chests[0]",
            "IndexError: list index out of range",
        ],
        "{texts:?}"
    );
    let _ = std::fs::remove_dir_all(&c.root);
}

/// What arrives until `done` says stop: the screen's texts, and the other messages.
async fn until(
    rx: &mut mpsc::Receiver<Outgoing>,
    mut done: impl FnMut(&Outgoing, &[String]) -> bool,
) -> (Vec<String>, Vec<Outgoing>) {
    let (mut texts, mut others) = (Vec::new(), Vec::new());
    loop {
        let m = next(rx).await;
        if m.record.kind == msg::SCREEN {
            texts.extend(screen_texts(&m.payload));
        }
        let stop = done(&m, &texts);
        if m.record.kind != msg::SCREEN {
            others.push(m);
        }
        if stop {
            return (texts, others);
        }
    }
}

fn is_program(m: &Outgoing, program: Value) -> bool {
    m.record.kind == msg::PROGRAM && Value::decode(&m.payload).unwrap() == program
}

/// Starts computer `id` on the ROM (boot.py and the terminal) with `files` on its disk,
/// and waits for the terminal's prompt.
async fn rom_computer(
    host: &mut Host,
    rx: &mut mpsc::Receiver<Outgoing>,
    id: u32,
    files: &[(&str, &str)],
) -> (mpsc::UnboundedSender<Input>, Config) {
    let mut c = config("");
    c.boot = None;
    // Wide enough that no line of output wraps.
    c.width = 1024;
    c.root = c.root.with_file_name(format!("compute-rom-test-{id}"));
    let _ = std::fs::remove_dir_all(&c.root);
    std::fs::create_dir_all(&c.root).unwrap();
    for (name, text) in files {
        std::fs::write(c.root.join(name), text).unwrap();
    }
    host.start(id, c.clone());
    until(rx, |m, _| is_program(m, Value::None)).await;
    (host.computers.get(&id).unwrap().0.clone(), c)
}

fn type_line(tx: &mpsc::UnboundedSender<Input>, line: &str) {
    tx.send(event(vec![
        HostValue::Str("char".into()),
        HostValue::Str(line.into()),
    ]))
    .unwrap();
    tx.send(event(vec![
        HostValue::Str("key".into()),
        HostValue::Int(crate::input::keys::ENTER),
        HostValue::Bool(false),
    ]))
    .unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_terminal_runs_a_program_saved_while_its_prompt_waits() {
    let (out, mut rx) = mpsc::channel(256);
    let mut host = Host::new(out, Handle::current());
    let (tx, c) = rom_computer(&mut host, &mut rx, 36, &[]).await;
    // A Handheld Programmer with a Link Card saves a new program on the computer.
    let save = Value::List(vec![
        Value::str(c.root.to_str().unwrap()),
        Value::Int(c.disk_capacity as i64),
        Value::Bool(false),
        Value::Bool(true),
        Value::str("write"),
        Value::str("/hello.py"),
        Value::Bytes(b"print('saved meanwhile')".to_vec()),
    ]);
    send(&mut host, msg::FILES, 0, 9, &save);
    until(&mut rx, |m, _| m.record.kind == msg::FILES_REPLY).await;
    // Its name completes with Tab, and runs.
    for key in [
        vec![HostValue::Str("char".into()), HostValue::Str("hel".into())],
        vec![
            HostValue::Str("key".into()),
            HostValue::Int(crate::input::keys::TAB),
            HostValue::Bool(false),
        ],
        vec![
            HostValue::Str("key".into()),
            HostValue::Int(crate::input::keys::ENTER),
            HostValue::Bool(false),
        ],
    ] {
        tx.send(event(key)).unwrap();
    }
    let (texts, _) = until(&mut rx, |m, t| {
        is_program(m, Value::None) && t.iter().any(|x| x == "saved meanwhile")
    })
    .await;
    assert!(
        !texts.iter().any(|t| t.starts_with("No program")),
        "{texts:?}"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_link_program_shows_and_changes_links() {
    let (out, mut rx) = mpsc::channel(256);
    let mut host = Host::new(out, Handle::current());
    let (tx, c) = rom_computer(&mut host, &mut rx, 30, &[]).await;
    host.handle(
        Record {
            kind: msg::LINKS,
            computer: 30,
            call: 0,
        },
        &Value::List(vec![
            Value::Bool(false),
            Value::List(vec![Value::Int(12), Value::Int(7)]),
        ])
        .encode(),
    );
    let prompt = |m: &Outgoing, _: &[String]| is_program(m, Value::None);
    let lines = |t: &[String], want: &[&str]| want.iter().all(|w| t.iter().any(|x| x == w));

    type_line(&tx, "link");
    let (texts, _) = until(&mut rx, prompt).await;
    assert!(
        lines(
            &texts,
            &[
                "Linking is off. 2 Link Cards are linked.",
                "Commands are link on, link off, link list and link remove <id>"
            ]
        ),
        "{texts:?}"
    );
    type_line(&tx, "link list");
    let (texts, _) = until(&mut rx, prompt).await;
    let at = texts.iter().position(|t| t == "7").expect("7 listed");
    assert_eq!(texts[at + 1], "12", "{texts:?}");

    type_line(&tx, "link on");
    let (texts, others) = until(&mut rx, prompt).await;
    assert!(others.iter().any(|m| m.record.kind == msg::LINK_SET
        && m.record.computer == 30
        && Value::decode(&m.payload).unwrap() == Value::Bool(true)));
    assert!(
        lines(
            &texts,
            &[
                "Linking is on. Shift+right-click this computer with a Link Card to link it.",
                "Type 'link off' to turn it off again."
            ]
        ),
        "{texts:?}"
    );

    type_line(&tx, "link remove 7");
    let (texts, others) = until(&mut rx, prompt).await;
    assert!(others.iter().any(|m| m.record.kind == msg::LINK_REMOVE
        && Value::decode(&m.payload).unwrap() == Value::Int(7)));
    assert!(
        lines(
            &texts,
            &["Removed Link Card 7. It can no longer reach this computer."]
        ),
        "{texts:?}"
    );
    for (line, answer) in [
        (
            "link remove 7",
            "No Link Card 7 is linked to this computer.",
        ),
        (
            "link remove x",
            "Give an ID from 'link list', such as 'link remove 7'",
        ),
        (
            "link what",
            "Commands are link on, link off, link list and link remove <id>",
        ),
        ("link", "Linking is on. 1 Link Card is linked."),
    ] {
        type_line(&tx, line);
        let (texts, others) = until(&mut rx, prompt).await;
        assert!(lines(&texts, &[answer]), "{line}: {texts:?}");
        assert!(others.iter().all(|m| m.record.kind != msg::LINK_REMOVE));
    }
    type_line(&tx, "link off");
    let (texts, _) = until(&mut rx, prompt).await;
    assert!(
        lines(
            &texts,
            &["Linking is off. Linked cards still work. 'link remove <id>' removes one."]
        ),
        "{texts:?}"
    );
    type_line(&tx, "link list");
    let (texts, _) = until(&mut rx, prompt).await;
    assert!(
        lines(&texts, &["12"]) && !lines(&texts, &["7"]),
        "{texts:?}"
    );
    let _ = std::fs::remove_dir_all(&c.root);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_programmer_runs_and_stops_programs() {
    let (out, mut rx) = mpsc::channel(256);
    let mut host = Host::new(out, Handle::current());
    let files = [
        ("hello.py", "print('hello', argv)\n"),
        (
            "loop.py",
            "print('looping')\ntry:\n    while True:\n        pass\nexcept BaseException:\n    print('caught')\n",
        ),
    ];
    let (tx, c) = rom_computer(&mut host, &mut rx, 31, &files).await;
    let send = |host: &mut Host, kind: u16, payload: Vec<u8>| {
        host.handle(
            Record {
                kind,
                computer: 31,
                call: 0,
            },
            &payload,
        )
    };
    // Something half typed at the prompt goes; the program runs as if typed.
    tx.send(event(vec![
        HostValue::Str("char".into()),
        HostValue::Str("hel".into()),
    ]))
    .unwrap();
    send(&mut host, msg::RUN, Value::str("/hello.py").encode());
    let (texts, others) = until(&mut rx, |m, _| is_program(m, Value::None)).await;
    // The prompt and the name arrive as one text or two, depending on whether the
    // screen goes out whole or as changes.
    assert!(texts.concat().contains("> hello"), "{texts:?}");
    assert!(texts.iter().any(|t| t == "hello ['hello']"), "{texts:?}");
    assert!(
        others
            .iter()
            .any(|m| is_program(m, Value::str("/hello.py")))
    );

    // While a program runs, a Run is dropped (Minecraft refuses it first).
    send(&mut host, msg::RUN, Value::str("/loop.py").encode());
    until(&mut rx, |_, t| t.iter().any(|x| x == "looping")).await;
    send(&mut host, msg::RUN, Value::str("/hello.py").encode());
    // Stop can't be caught: the program's own handler never runs.
    send(&mut host, msg::STOP_PROGRAM, Vec::new());
    let (texts, others) = until(&mut rx, |m, _| is_program(m, Value::None)).await;
    assert!(
        texts
            .iter()
            .any(|t| t == "Stopped from a Handheld Programmer."),
        "{texts:?}"
    );
    assert!(
        !texts
            .iter()
            .any(|t| t == "caught" || t.starts_with("ComputeOS"))
    );
    assert!(
        !others
            .iter()
            .any(|m| is_program(m, Value::str("/hello.py")))
    );

    // At the prompt, Stop does nothing; the terminal still answers.
    send(&mut host, msg::STOP_PROGRAM, Vec::new());
    send(&mut host, msg::RUN, Value::str("/hello.py").encode());
    let (texts, _) = until(&mut rx, |m, _| is_program(m, Value::None)).await;
    assert!(texts.iter().any(|t| t == "hello ['hello']"), "{texts:?}");
    assert!(!texts.iter().any(|t| t.starts_with("Stopped")), "{texts:?}");
    let _ = std::fs::remove_dir_all(&c.root);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_run_sent_while_starting_waits_for_the_prompt() {
    let (out, mut rx) = mpsc::channel(256);
    let mut host = Host::new(out, Handle::current());
    let mut c = config("");
    c.boot = None;
    c.root = c.root.with_file_name("compute-rom-test-32");
    let _ = std::fs::remove_dir_all(&c.root);
    std::fs::create_dir_all(&c.root).unwrap();
    std::fs::write(c.root.join("hello.py"), "print('hello early')\n").unwrap();
    host.start(32, c.clone());
    // As when Run turns an off computer on: START, then RUN at once.
    host.handle(
        Record {
            kind: msg::RUN,
            computer: 32,
            call: 0,
        },
        &Value::str("/hello.py").encode(),
    );
    let (texts, others) = until(&mut rx, |_, t| t.iter().any(|x| x == "hello early")).await;
    // The prompt, then the name as if typed.
    assert!(texts.iter().any(|t| t.ends_with("hello")), "{texts:?}");
    assert!(
        others
            .iter()
            .any(|m| is_program(m, Value::str("/hello.py")))
    );

    // With a startup program, that is what runs, and a waiting Run is dropped.
    std::fs::write(c.root.join("startup.py"), "print('from startup')\n").unwrap();
    host.start(32, c.clone());
    host.handle(
        Record {
            kind: msg::RUN,
            computer: 32,
            call: 0,
        },
        &Value::str("/hello.py").encode(),
    );
    let (texts, others) = until(&mut rx, |m, _| {
        m.record.kind == msg::STATE
            && matches!(Value::decode(&m.payload).unwrap(),
                    Value::List(ref items) if items[0] == Value::Int(msg::STATE_OFF))
    })
    .await;
    assert!(texts.iter().any(|t| t == "from startup"), "{texts:?}");
    assert!(!texts.iter().any(|t| t == "hello early"), "{texts:?}");
    assert!(
        others
            .iter()
            .any(|m| is_program(m, Value::str("/startup.py")))
    );
    let _ = std::fs::remove_dir_all(&c.root);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn terminate_interrupts_cpu_loop() {
    let (out, mut rx) = mpsc::channel(64);
    let mut host = Host::new(out, Handle::current());
    let program = "try:\n    while True:\n        pass\nexcept KeyboardInterrupt:\n    print('loop stopped')\n";
    host.start(40, config(program));
    until_state(&mut rx, msg::STATE_RUNNING).await;
    tokio::time::sleep(Duration::from_millis(40)).await;
    let tx = host.computers.get(&40).unwrap().0.clone();
    tx.send(event(vec![HostValue::Str("terminate".into())]))
        .unwrap();
    let texts = until_state(&mut rx, msg::STATE_OFF).await;
    assert!(texts.iter().any(|t| t == "loop stopped"), "{texts:?}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn oversized_exception_message_is_truncated_in_state() {
    let (out, mut rx) = mpsc::channel(64);
    let mut host = Host::new(out, Handle::current());
    host.start(41, config("raise ValueError('é' * 5000)\n"));
    let (_, others) = until(&mut rx, |m, _| {
        m.record.kind == msg::STATE
            && matches!(Value::decode(&m.payload).unwrap(),
                Value::List(ref items) if items[0] == Value::Int(msg::STATE_OFF))
    })
    .await;
    let state = others
        .iter()
        .rev()
        .find(|m| m.record.kind == msg::STATE)
        .unwrap();
    let Value::List(items) = Value::decode(&state.payload).unwrap() else {
        panic!("expected STATE list");
    };
    let Value::Str(message) = &items[1] else {
        panic!("expected STATE error message string");
    };
    assert!(message.len() <= 4096, "message was {} bytes", message.len());
    assert!(message.contains("ValueError"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn stop_followed_by_immediate_start_serializes_cleanly() {
    let (out, mut rx) = mpsc::channel(128);
    let mut host = Host::new(out, Handle::current());
    let mut c1 = config("while True:\n    pass\n");
    c1.root = c1.root.with_file_name("compute-stop-start-42");
    let _ = std::fs::remove_dir_all(&c1.root);
    host.start(42, c1.clone());
    until_state(&mut rx, msg::STATE_RUNNING).await;

    host.handle(
        Record {
            kind: msg::STOP,
            computer: 42,
            call: 0,
        },
        &[],
    );
    let mut c2 = c1.clone();
    c2.boot = Some(("print('restarted ok')\n".to_string(), "test.py".to_string()));
    host.start(42, c2);

    let (texts, _) = until(&mut rx, |_, t| t.iter().any(|x| x == "restarted ok")).await;
    assert!(texts.iter().any(|t| t == "restarted ok"), "{texts:?}");
    let _ = std::fs::remove_dir_all(&c1.root);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn terminal_handles_deep_dirs_and_clears_event_handlers() {
    let (out, mut rx) = mpsc::channel(256);
    let mut host = Host::new(out, Handle::current());
    let mut c = config("");
    c.boot = None;
    c.root = c.root.with_file_name("compute-deep-term-43");
    let _ = std::fs::remove_dir_all(&c.root);
    // 60 nested directories would exercise deep traversal; iterative walk handles arbitrary depth.
    let mut dir = c.root.clone();
    for i in 0..60 {
        dir = dir.join(format!("d{i}"));
    }
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("deep.py"), "print('deep ok')\n").unwrap();
    std::fs::write(
        c.root.join("reg.py"),
        "import events\n@events.on('char')\ndef leaked(e):\n    print('LEAKED')\nprint('reg done')\n",
    )
    .unwrap();
    std::fs::write(
        c.root.join("check.py"),
        "import events\nprint('handlers', len(events._handlers))\n",
    )
    .unwrap();

    host.start(43, c.clone());
    until(&mut rx, |m, _| is_program(m, Value::None)).await;

    let run_prog = |host: &mut Host, path: &str| {
        host.handle(
            Record {
                kind: msg::RUN,
                computer: 43,
                call: 0,
            },
            &Value::str(path).encode(),
        );
    };

    run_prog(&mut host, "/reg.py");
    let (texts, _) = until(&mut rx, |m, _| is_program(m, Value::None)).await;
    assert!(texts.iter().any(|t| t == "reg done"), "{texts:?}");

    run_prog(&mut host, "/check.py");
    let (texts, _) = until(&mut rx, |m, _| is_program(m, Value::None)).await;
    assert!(texts.iter().any(|t| t == "handlers 0"), "{texts:?}");

    host.handle(
        Record {
            kind: msg::STOP,
            computer: 43,
            call: 0,
        },
        &[],
    );
    let _ = std::fs::remove_dir_all(&c.root);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn devices_find_uses_direct_lookup_and_enforces_limit() {
    let (out, mut rx) = mpsc::channel(128);
    let mut host = Host::new(out, Handle::current());
    let mut c = config(
        r#"
import devices
d = devices.find('chest_0')
print(d.name)
try:
    devices.find('missing')
except DeviceError as e:
    print('missing', 'missing' in str(e))
"#,
    );
    c.devices = Devices::parse(&Value::List(vec![
        Value::Int(1),
        Value::List(vec![Value::List(vec![
            Value::str("chest_0"),
            Value::List(vec![Value::str("inventory")]),
            Value::str("minecraft:chest"),
        ])]),
    ]))
    .unwrap();
    host.start(44, c);
    let texts = until_state(&mut rx, msg::STATE_OFF).await;
    assert!(texts.iter().any(|t| t == "chest_0"), "{texts:?}");
    assert!(texts.iter().any(|t| t == "missing True"), "{texts:?}");

    // Over device limit: devices.find(name) still raises the device-limit DeviceError.
    let mut c_over = config(
        r#"
import devices
try:
    devices.find('chest_0')
except DeviceError as e:
    print('over', 'at most' in str(e))
"#,
    );
    c_over.device_limit = 1;
    c_over.devices =
        Devices::parse(&Value::List(vec![Value::Int(5), Value::List(vec![])])).unwrap();
    host.start(45, c_over);
    let texts = until_state(&mut rx, msg::STATE_OFF).await;
    assert!(texts.iter().any(|t| t == "over True"), "{texts:?}");
}
