//! Host calls: what a program asks of its computer through `host.call(name, *args)`, which
//! the ROM's libraries and the language's built-ins wrap (`screen.rect`, `open`, ...).
//!
//! [`host_calls!`] below lists every one, once, with the function that carries it out; the
//! functions live in a module per area. The list also gives [`NAMES`], against which a test
//! checks every host call the ROM and the built-ins make.

use compute_lang::{HostReply, HostValue};

use super::Computer;

mod computer;
mod devices;
mod events;
mod fs;
mod link;
mod monitor;
mod screen;
mod terminal;
mod time;

/// What a host call gives the program: a value, `None` if the program now waits (or was
/// shut down), or an error to raise.
pub(super) type CallResult = Result<Option<HostValue>, HostReply>;

/// The result of a call that returns nothing.
fn done() -> CallResult {
    Ok(Some(HostValue::None))
}

/// Defines [`Computer::call`], which carries out a host call by name, and [`NAMES`], from
/// one list of `"name" => what to do` arms. Dispatch stays a plain `match`.
macro_rules! host_calls {
    ($this:tt, $a:ident, $owned:ident; $($name:literal => $call:expr),* $(,)?) => {
        /// Every host call, by name.
        #[cfg_attr(not(test), allow(dead_code))]
        pub(super) const NAMES: &[&str] = &[$($name),*];

        impl Computer {
            /// Carries out host call `name` with `args`.
            pub(super) async fn call(
                &mut $this,
                name: &str,
                mut $owned: Vec<HostValue>,
            ) -> CallResult {
                match name {
                    $($name => {
                        #[allow(unused_variables)]
                        let $a = Args(&$owned);
                        $call
                    })*
                    _ => Err(error("RuntimeError", &format!("unknown host call '{name}'"))),
                }
            }
        }
    };
}

host_calls! { self, a, owned;
    // What the user types, and what runs: the ROM's terminal and boot.
    "input" => terminal::input(self, a),
    "program" => terminal::program(self, a).await,
    "fs.stamp" => terminal::files_stamp(self),

    "screen.size" => screen::size(&self.screen),
    "screen.clear" => screen::clear(&mut self.screen, a),
    "screen.pixel" => screen::pixel(&mut self.screen, a),
    "screen.get_pixel" => screen::get_pixel(&self.screen, a),
    "screen.rect" => screen::rect(&mut self.screen, a),
    "screen.blit" => screen::blit(&mut self.screen, a),
    "screen.text" => screen::text(&mut self.screen, a),
    "screen.measure" => screen::measure(&self.screen, a),
    "screen.set_text_color" => screen::set_text_color(&mut self.screen, a),
    "screen.set_text_scale" => screen::set_text_scale(&mut self.screen, a),
    "screen.clear_text" => screen::clear_text(&mut self.screen),
    "screen.set_cursor" => screen::set_cursor(&mut self.screen, a),
    "screen.get_cursor" => screen::get_cursor(&self.screen),
    "screen.scroll" => screen::scroll(&mut self.screen, a),

    // Monitor walls: as the screen calls, on the monitor named first.
    "monitor.size" => monitor::size(self, a),
    "monitor.viewers" => monitor::viewers(self, a).await,
    "monitor.clear" => monitor::draw(self, a, screen::clear).await,
    "monitor.pixel" => monitor::draw(self, a, screen::pixel).await,
    "monitor.get_pixel" => monitor::get_pixel(self, a).await,
    "monitor.rect" => monitor::draw(self, a, screen::rect).await,
    "monitor.blit" => monitor::draw(self, a, screen::blit).await,
    "monitor.text" => monitor::draw(self, a, screen::text).await,
    "monitor.measure" => monitor::measure(self, a).await,
    "monitor.set_text_color" => monitor::draw(self, a, screen::set_text_color).await,
    "monitor.set_text_scale" => monitor::draw(self, a, screen::set_text_scale).await,
    "monitor.clear_text" => monitor::draw(self, a, |s, _| screen::clear_text(s)).await,
    "monitor.scroll" => monitor::draw(self, a, screen::scroll).await,

    "event.poll" => events::poll(self),
    "event.pull" => events::pull(self),

    "time.time" => time::time(),
    "time.time_ns" => time::time_ns(),
    "time.monotonic" => time::monotonic(self),
    "time.monotonic_ns" => time::monotonic_ns(self),
    "time.sleep" => time::sleep(self, a),

    "devices.list" => devices::list(self),
    "devices.get" => devices::get(self, a),
    "device.call" => devices::call(self, a).await,
    "device.batch" => devices::batch(self, a).await,
    "computer.call" => devices::computer_call(self, a).await,

    "computer.id" => computer::id(self),
    "computer.version" => computer::version(self),
    "computer.label" => computer::label(self),
    "computer.set_label" => computer::set_label(self, a).await,
    "computer.shutdown" => computer::shutdown(self).await,
    "computer.reboot" => computer::reboot(self),

    // Links to Link Cards: the ROM program `link`.
    "link.state" => link::state(self),
    "link.set" => link::set(self, a).await,
    "link.remove" => link::remove(self, a).await,

    // Files: their work blocks, so it runs on tokio's blocking threads.
    "fs.read" => { let _ = a; fs::run(self, std::mem::take(&mut owned), fs::read).await },
    "fs.write" => { let _ = a; fs::run(self, std::mem::take(&mut owned), fs::write).await },
    "fs.listdir" => { let _ = a; fs::run(self, std::mem::take(&mut owned), fs::listdir).await },
    "fs.exists" => { let _ = a; fs::run(self, std::mem::take(&mut owned), fs::exists).await },
    "fs.isdir" => { let _ = a; fs::run(self, std::mem::take(&mut owned), fs::isdir).await },
    "fs.makedirs" => { let _ = a; fs::run(self, std::mem::take(&mut owned), fs::makedirs).await },
    "fs.remove" => { let _ = a; fs::run(self, std::mem::take(&mut owned), fs::remove).await },
    "fs.rename" => { let _ = a; fs::run(self, std::mem::take(&mut owned), fs::rename).await },
    "fs.copy" => { let _ = a; fs::run(self, std::mem::take(&mut owned), fs::copy).await },
    "fs.getcwd" => { let _ = a; fs::run(self, std::mem::take(&mut owned), fs::getcwd).await },
    "fs.chdir" => { let _ = a; fs::run(self, std::mem::take(&mut owned), fs::chdir).await },
    "fs.getsize" => { let _ = a; fs::run(self, std::mem::take(&mut owned), fs::getsize).await },
    "fs.free" => { let _ = a; fs::run(self, std::mem::take(&mut owned), fs::free).await },
    "fs.usage" => { let _ = a; fs::run(self, std::mem::take(&mut owned), fs::usage).await },
}

/// An error for the program to raise.
pub(super) fn error(exception: &str, message: &str) -> HostReply {
    HostReply::Error {
        exception: exception.to_string(),
        message: message.to_string(),
    }
}

/// A host call's arguments, with checked accessors that fail with a `TypeError`.
#[derive(Clone, Copy)]
pub(super) struct Args<'a>(pub(super) &'a [HostValue]);

impl<'a> Args<'a> {
    fn get(&self, i: usize) -> Result<&'a HostValue, HostReply> {
        self.0
            .get(i)
            .ok_or_else(|| error("TypeError", &format!("missing argument {}", i + 1)))
    }

    fn int(&self, i: usize) -> Result<i64, HostReply> {
        match self.get(i)? {
            HostValue::Int(n) => Ok(*n),
            HostValue::Bool(b) => Ok(*b as i64),
            _ => Err(error(
                "TypeError",
                &format!("argument {} must be an int", i + 1),
            )),
        }
    }

    fn i32(&self, i: usize) -> Result<i32, HostReply> {
        Ok(self.int(i)?.clamp(i32::MIN as i64, i32::MAX as i64) as i32)
    }

    fn color(&self, i: usize) -> Result<u32, HostReply> {
        let c = self.int(i)?;
        if !(0..=0xFF_FFFF).contains(&c) {
            return Err(error(
                "ValueError",
                "colours are 0xRRGGBB, from 0 to 0xFFFFFF",
            ));
        }
        Ok(c as u32)
    }

    fn float(&self, i: usize) -> Result<f64, HostReply> {
        match self.get(i)? {
            HostValue::Int(n) => Ok(*n as f64),
            HostValue::Float(f) => Ok(*f),
            _ => Err(error(
                "TypeError",
                &format!("argument {} must be a number", i + 1),
            )),
        }
    }

    fn bool(&self, i: usize) -> Result<bool, HostReply> {
        match self.get(i)? {
            HostValue::Bool(b) => Ok(*b),
            _ => Err(error(
                "TypeError",
                &format!("argument {} must be a bool", i + 1),
            )),
        }
    }

    fn str(&self, i: usize) -> Result<&'a str, HostReply> {
        match self.get(i)? {
            HostValue::Str(s) => Ok(s),
            _ => Err(error(
                "TypeError",
                &format!("argument {} must be a str", i + 1),
            )),
        }
    }

    fn bytes(&self, i: usize) -> Result<&'a [u8], HostReply> {
        match self.get(i)? {
            HostValue::Bytes(b) => Ok(b),
            _ => Err(error(
                "TypeError",
                &format!("argument {} must be bytes", i + 1),
            )),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::NAMES;
    use crate::rom;

    /// The string literal that each `marker` in `source` is followed by.
    fn names_after<'a>(source: &'a str, marker: &str) -> Vec<&'a str> {
        source
            .match_indices(marker)
            .filter_map(|(at, _)| {
                let rest = &source[at + marker.len()..];
                let quote = rest.chars().next().filter(|&c| c == '"' || c == '\'')?;
                rest[1..].split(quote).next()
            })
            .collect()
    }

    #[test]
    fn every_host_call_the_rom_and_built_ins_make_exists() {
        let mut made = Vec::new();
        for (path, source) in rom::FILES {
            if path.ends_with(".py") {
                made.extend(names_after(source, "host.call("));
            }
        }
        let rom_calls = made.len();
        // The language's own Python prelude, and its native functions.
        made.extend(names_after(
            include_str!("../../../../compute-lang/src/vm/builtins/prelude.py"),
            "host.call(",
        ));
        let native = include_str!("../../../../compute-lang/src/vm/builtins/modules.rs");
        made.extend(names_after(native, "forward(vm, "));
        made.extend(names_after(native, "name: "));
        // Each source is really searched: a moved file or a changed spelling fails here.
        assert!(
            rom_calls > 30,
            "only {rom_calls} host calls found in the ROM"
        );
        assert!(
            made.len() > rom_calls + 8,
            "too few host calls found in compute-lang"
        );
        for name in &made {
            assert!(NAMES.contains(name), "nothing answers host call '{name}'");
        }
    }

    #[test]
    fn each_name_is_listed_once() {
        let mut names = NAMES.to_vec();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), NAMES.len());
    }
}
