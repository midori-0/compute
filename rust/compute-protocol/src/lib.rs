//! Shared-memory layout used by the Compute VM and the Minecraft bridge.
//!
//! The Java side's copies of these constants are generated from `constants.txt`, which the
//! tests here write (see `constants_file_is_current`). A change to the layout or the
//! messages must bump [`PROTOCOL_VERSION`].

pub mod header;
pub mod msg;
pub mod ring;

/// Version of the bridge protocol. The VM refuses to start against a different version.
pub const PROTOCOL_VERSION: u32 = 13;

#[cfg(test)]
mod tests {
    use crate::{header, msg, ring};

    /// A constant as the Java side has it: generated into the field `java` (`Class.FIELD`)
    /// from the Rust constant `rust`.
    struct Constant {
        rust: &'static str,
        java: &'static str,
        value: i128,
    }

    impl Constant {
        /// `int` if the value fits one, as almost all do, so Java can `switch` on it.
        fn java_type(&self) -> &'static str {
            if i32::try_from(self.value).is_ok() {
                "int"
            } else {
                "long"
            }
        }
    }

    /// The constants of one Java class, as `FIELD = rust::PATH`.
    macro_rules! class {
        ($class:literal { $($field:ident = $($path:ident)::+),* $(,)? }) => {
            vec![$(Constant {
                rust: stringify!($($path)::+),
                java: concat!($class, ".", stringify!($field)),
                value: $($path)::+ as i128,
            }),*]
        };
    }

    /// Every constant the Java side uses, by the class it is generated into.
    fn constants() -> Vec<Constant> {
        [
            class!("BridgeLayout" {
                PROTOCOL_VERSION = crate::PROTOCOL_VERSION,
                MAGIC = header::MAGIC,
                HEADER_SIZE = header::HEADER_SIZE,
                OFFSET_MAGIC = header::OFFSET_MAGIC,
                OFFSET_PROTOCOL_VERSION = header::OFFSET_PROTOCOL_VERSION,
                OFFSET_STATE = header::OFFSET_STATE,
                OFFSET_NONCE = header::OFFSET_NONCE,
                OFFSET_VM_PID = header::OFFSET_VM_PID,
                OFFSET_VM_VERSION = header::OFFSET_VM_VERSION,
                VM_VERSION_LEN = header::VM_VERSION_LEN,
                OFFSET_RING_CAPACITY = header::OFFSET_RING_CAPACITY,
                STATE_INIT = header::STATE_INIT,
                STATE_READY = header::STATE_READY,
                STATE_FAILED = header::STATE_FAILED,
                RING_CONTROL_SIZE = ring::CONTROL_SIZE,
                RING_OFFSET_HEAD = ring::OFFSET_HEAD,
                RING_OFFSET_TAIL = ring::OFFSET_TAIL,
                RING_OFFSET_WAITING = ring::OFFSET_WAITING,
                RECORD_HEADER = ring::RECORD_HEADER,
                KIND_PAD = ring::KIND_PAD,
                MIN_RING_CAPACITY = ring::MIN_CAPACITY,
                RING_TO_VM = ring::TO_VM,
                RING_TO_JVM = ring::TO_JVM,
            }),
            class!("Messages" {
                START = msg::START,
                STOP = msg::STOP,
                EVENT = msg::EVENT,
                REPLY = msg::REPLY,
                REPLY_ERROR = msg::REPLY_ERROR,
                RESYNC = msg::RESYNC,
                DEVICES = msg::DEVICES,
                PING = msg::PING,
                MONITOR_VIEW = msg::MONITOR_VIEW,
                MONITOR_GONE = msg::MONITOR_GONE,
                FILES = msg::FILES,
                ANALYZE = msg::ANALYZE,
                COMPLETE = msg::COMPLETE,
                LINKS = msg::LINKS,
                RUN = msg::RUN,
                STOP_PROGRAM = msg::STOP_PROGRAM,
                STATS = msg::STATS,
                SCREEN = msg::SCREEN,
                STATE = msg::STATE,
                CALL = msg::CALL,
                LABEL = msg::LABEL,
                CANCEL = msg::CANCEL,
                PONG = msg::PONG,
                MONITOR = msg::MONITOR,
                FILES_REPLY = msg::FILES_REPLY,
                FILES_ERROR = msg::FILES_ERROR,
                ANALYSIS = msg::ANALYSIS,
                COMPLETIONS = msg::COMPLETIONS,
                PROGRAM = msg::PROGRAM,
                LINK_SET = msg::LINK_SET,
                LINK_REMOVE = msg::LINK_REMOVE,
                STATS_REPLY = msg::STATS_REPLY,
                MAX_SCREEN_UPDATE = msg::MAX_SCREEN_UPDATE,
                MAX_BATCH_REPLY = msg::MAX_BATCH_REPLY,
                STATE_OFF = msg::STATE_OFF,
                STATE_RUNNING = msg::STATE_RUNNING,
                STATE_CRASHED = msg::STATE_CRASHED,
                MAX_DEPTH = msg::MAX_DEPTH,
            }),
            class!("ScreenOps" {
                MAX_SIZE = msg::screen::MAX_SIZE,
                RESET = msg::screen::RESET,
                SCROLL = msg::screen::SCROLL,
                PIXELS = msg::screen::PIXELS,
                TEXT = msg::screen::TEXT,
                REMOVE = msg::screen::REMOVE,
                MASK = msg::screen::MASK,
                CURSOR = msg::screen::CURSOR,
                RUNS = msg::screen::RUNS,
            }),
            class!("LangKinds" {
                TOKEN_NAME = msg::lang::TOKEN_NAME,
                TOKEN_KEYWORD = msg::lang::TOKEN_KEYWORD,
                TOKEN_STRING = msg::lang::TOKEN_STRING,
                TOKEN_NUMBER = msg::lang::TOKEN_NUMBER,
                TOKEN_COMMENT = msg::lang::TOKEN_COMMENT,
                TOKEN_FUNCTION = msg::lang::TOKEN_FUNCTION,
                TOKEN_CLASS = msg::lang::TOKEN_CLASS,
                TOKEN_BUILTIN = msg::lang::TOKEN_BUILTIN,
                TOKEN_SELF = msg::lang::TOKEN_SELF,
                TOKEN_MODULE = msg::lang::TOKEN_MODULE,
                TOKEN_CONSTANT = msg::lang::TOKEN_CONSTANT,
                TOKEN_PUNCTUATION = msg::lang::TOKEN_PUNCTUATION,
                TOKEN_DECORATOR = msg::lang::TOKEN_DECORATOR,
                TOKEN_INVALID = msg::lang::TOKEN_INVALID,
                ITEM_KEYWORD = msg::lang::ITEM_KEYWORD,
                ITEM_VARIABLE = msg::lang::ITEM_VARIABLE,
                ITEM_FUNCTION = msg::lang::ITEM_FUNCTION,
                ITEM_CLASS = msg::lang::ITEM_CLASS,
                ITEM_MODULE = msg::lang::ITEM_MODULE,
                ITEM_METHOD = msg::lang::ITEM_METHOD,
                ITEM_ATTRIBUTE = msg::lang::ITEM_ATTRIBUTE,
                ITEM_CONSTANT = msg::lang::ITEM_CONSTANT,
            }),
        ]
        .into_iter()
        .flatten()
        .collect()
    }

    /// `constants.txt` is what the Java build generates its copies of these constants from
    /// (the bridge's `generateProtocolConstants` task), so neither side can drift.
    #[test]
    fn constants_file_is_current() {
        let mut text = String::from(
            "# Rust constant, Java field, value, Java type. The Java build generates its copies\n\
             # from this file. Written by compute-protocol's tests:\n\
             # UPDATE_CONSTANTS=1 cargo test -p compute-protocol\n",
        );
        for c in constants() {
            assert!(
                i64::try_from(c.value).is_ok(),
                "{} doesn't fit a Java long",
                c.rust
            );
            // `stringify!` spaces out paths.
            let rust = c.rust.replace(' ', "");
            let rust = rust.trim_start_matches("crate::");
            text += &format!("{rust} {} {} {}\n", c.java, c.value, c.java_type());
        }
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("constants.txt");
        if std::env::var_os("UPDATE_CONSTANTS").is_some() {
            std::fs::write(&path, &text).unwrap();
        }
        let current = std::fs::read_to_string(&path).unwrap_or_default();
        assert!(
            current == text,
            "constants.txt is out of date; run UPDATE_CONSTANTS=1 cargo test -p compute-protocol"
        );
    }
}
