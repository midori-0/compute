//! `compute-vm`: the out-of-process VM host for Compute.
//!
//! Minecraft launches this binary with the path of a shared-memory file and a nonce:
//!
//! ```text
//! compute-vm --shm <path> --nonce <hex>
//! ```
//!
//! The VM validates the header Minecraft wrote, publishes its identity, and then serves the
//! message rings (see [`bridge`]) until its stdin closes. Minecraft holds the write end of
//! stdin, so the VM also exits on its own if Minecraft dies.
//!
//! Computers run on a tokio runtime. The bridge reads messages on the main thread and writes
//! them on a thread of its own (see [`bridge`]), so busy programs never delay either.
//!
//! With `--language-service`, the same binary serves the Handheld Programmer's editor on
//! a player's computer instead of running computers (see [`lang`]).

use std::ffi::OsString;
use std::fs::OpenOptions;
use std::path::PathBuf;
use std::process::ExitCode;

use compute_protocol::header::Header;
use compute_protocol::msg;
use compute_protocol::ring::{self, Consumer, Producer};
use memmap2::MmapRaw;
use tokio::sync::mpsc;

mod bridge;
mod computer;
mod files;
mod font;
mod fs;
mod host;
mod input;
mod lang;
mod monitors;
mod rom;
mod screen;

const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Exit code for bad command-line arguments.
const EXIT_USAGE: u8 = 64;
/// Exit code for a header that failed validation.
const EXIT_HANDSHAKE: u8 = 65;
/// Exit code for I/O failures, such as an unreadable shared-memory file.
const EXIT_IO: u8 = 74;

#[derive(Debug, PartialEq, Eq)]
struct Args {
    shm: PathBuf,
    nonce: u64,
    /// Serve the editor's language requests instead of running computers.
    language_service: bool,
}

impl Args {
    fn parse(mut args: impl Iterator<Item = OsString>) -> Result<Self, String> {
        let mut shm = None;
        let mut nonce = None;
        let mut language_service = false;
        while let Some(arg) = args.next() {
            match arg.to_str() {
                Some("--language-service") => language_service = true,
                Some("--shm") => {
                    shm = Some(PathBuf::from(args.next().ok_or("--shm needs a path")?));
                }
                Some("--nonce") => {
                    let value = args.next().ok_or("--nonce needs a value")?;
                    let value = value.to_str().ok_or("--nonce is not valid UTF-8")?;
                    nonce = Some(
                        u64::from_str_radix(value, 16)
                            .map_err(|e| format!("--nonce {value:?} is not hex: {e}"))?,
                    );
                }
                _ => return Err(format!("unexpected argument {arg:?}")),
            }
        }
        Ok(Self {
            shm: shm.ok_or("missing --shm <path>")?,
            nonce: nonce.ok_or("missing --nonce <hex>")?,
            language_service,
        })
    }
}

fn main() -> ExitCode {
    if std::env::args_os()
        .nth(1)
        .is_some_and(|arg| arg == "--version")
    {
        println!("compute-vm {VERSION}");
        return ExitCode::SUCCESS;
    }
    let args = match Args::parse(std::env::args_os().skip(1)) {
        Ok(args) => args,
        Err(message) => {
            eprintln!("{message}");
            eprintln!("usage: compute-vm [--language-service] --shm <path> --nonce <hex>");
            return ExitCode::from(EXIT_USAGE);
        }
    };

    let file = match OpenOptions::new().read(true).write(true).open(&args.shm) {
        Ok(file) => file,
        Err(e) => {
            eprintln!("cannot open shared memory {}: {e}", args.shm.display());
            return ExitCode::from(EXIT_IO);
        }
    };
    // Map as `MmapRaw` so no Rust `&[u8]`/`&mut [u8]` slice reference is ever formed over
    // memory concurrently written by the JVM; all accesses go through raw pointers via the
    // atomic `Header` view and the ring protocol.
    let mapping = match MmapRaw::map_raw(&file) {
        Ok(mapping) => mapping,
        Err(e) => {
            eprintln!("cannot map shared memory {}: {e}", args.shm.display());
            return ExitCode::from(EXIT_IO);
        }
    };
    let mapping_len = mapping.len();
    let base = mapping.as_mut_ptr();
    // The header and the rings point into the mapping for the rest of the process, so it is
    // never unmapped.
    std::mem::forget(mapping);
    // SAFETY: the mapping is valid for `mapping_len` bytes for the rest of the process, and
    // its header page is only accessed atomically (see above).
    let header = match unsafe { Header::from_raw(base, mapping_len) } {
        Ok(header) => header,
        Err(e) => {
            eprintln!("handshake failed: {e}");
            return ExitCode::from(EXIT_HANDSHAKE);
        }
    };
    if let Err(e) = header.validate(args.nonce) {
        eprintln!("handshake failed: {e}");
        header.publish_failed();
        return ExitCode::from(EXIT_HANDSHAKE);
    }

    let capacity = header.ring_capacity() as usize;
    if !capacity.is_power_of_two()
        || capacity < ring::MIN_CAPACITY
        || ring::checked_file_size(capacity).is_none_or(|need| mapping_len < need)
    {
        eprintln!(
            "handshake failed: ring capacity {capacity} doesn't fit a {mapping_len}-byte bridge file"
        );
        header.publish_failed();
        return ExitCode::from(EXIT_HANDSHAKE);
    }
    if capacity / 2 - ring::RECORD_HEADER < msg::MAX_SCREEN_UPDATE.max(msg::MAX_BATCH_REPLY) {
        eprintln!(
            "handshake failed: ring capacity {capacity} is too small for screen or batch updates"
        );
        header.publish_failed();
        return ExitCode::from(EXIT_HANDSHAKE);
    }
    // SAFETY: the offsets and sizes were checked against the mapping above, every offset
    // is a multiple of 8 from a page-aligned base, and the mapping is never unmapped, so the
    // rings stay valid for the life of the process. The VM makes one end of each ring and
    // the JVM the other, and nothing else touches their regions.
    let (mut inbound, outbound) = unsafe {
        (
            Consumer::from_raw(base.add(ring::ring_offset(ring::TO_VM, capacity)), capacity),
            Producer::from_raw(
                base.add(ring::ring_offset(ring::TO_JVM, capacity)),
                capacity,
            ),
        )
    };

    // Programs compile on the run threads, recursing once per level of their syntax tree;
    // compute-lang's nesting limits keep the worst case near 2 MiB. Only stack actually used
    // takes memory.
    let compute = match tokio::runtime::Builder::new_multi_thread()
        .thread_name("compute-vm-run")
        .thread_stack_size(8 << 20)
        .enable_all()
        .build()
    {
        Ok(compute) => compute,
        Err(e) => {
            eprintln!("cannot start async runtime: {e}");
            header.publish_failed();
            return ExitCode::from(EXIT_IO);
        }
    };
    let (out, outbox) = mpsc::channel(bridge::OUTBOX_CAPACITY);
    let priority = bridge::Priority::new();
    let writer_priority = priority.clone();
    let writer = std::thread::Builder::new()
        .name("compute-vm-write".into())
        .spawn(move || bridge::write_loop(outbound, outbox, writer_priority));
    if let Err(e) = writer {
        eprintln!("cannot start the bridge's writer: {e}");
        header.publish_failed();
        return ExitCode::from(EXIT_IO);
    }

    header.publish_ready(std::process::id(), VERSION);
    eprintln!("compute-vm {VERSION} ready (pid {})", std::process::id());

    // Message handlers start computers' tasks from this thread.
    let context = compute.enter();
    if args.language_service {
        let mut service = lang::Service::new(out.clone(), compute.handle().clone());
        bridge::read_loop(&mut inbound, &out, &priority, |record, payload| {
            service.handle(record, payload)
        });
    } else {
        let mut host = host::Host::new(out.clone(), compute.handle().clone());
        bridge::read_loop(&mut inbound, &out, &priority, |record, payload| {
            host.handle(record, payload)
        });
    }
    eprintln!("host closed the connection, shutting down");
    drop(context);
    compute.shutdown_background();
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Result<Args, String> {
        Args::parse(args.iter().map(OsString::from))
    }

    #[test]
    fn parses_shm_and_nonce() {
        assert_eq!(
            parse(&["--shm", "/tmp/x.shm", "--nonce", "ff"]),
            Ok(Args {
                shm: PathBuf::from("/tmp/x.shm"),
                nonce: 255,
                language_service: false,
            })
        );
        assert!(
            parse(&["--language-service", "--shm", "s", "--nonce", "1"])
                .unwrap()
                .language_service
        );
    }

    #[test]
    fn rejects_missing_and_bad_arguments() {
        assert!(parse(&["--shm", "/tmp/x.shm"]).is_err());
        assert!(parse(&["--nonce", "ff"]).is_err());
        assert!(parse(&["--shm", "/tmp/x.shm", "--nonce", "zz"]).is_err());
        assert!(parse(&["--bogus"]).is_err());
    }
}
