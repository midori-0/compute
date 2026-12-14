//! The bridge header: the first page of the shared-memory file.
//!
//! The JVM creates the file, fills in `magic`, `protocol_version` and `nonce`, sets `state`
//! to [`STATE_INIT`], and then launches the VM. The VM validates the header, writes its own
//! `vm_pid` and `vm_version`, and publishes [`STATE_READY`] with a release store. The JVM
//! observes it with an acquire load, which makes the VM's earlier writes visible.
//!
//! All multi-byte fields are little-endian. Every field is accessed atomically, because the
//! other process may touch the page at any time.
//!
//! | Offset | Size | Field              |
//! |-------:|-----:|--------------------|
//! |      0 |    8 | `magic`            |
//! |      8 |    4 | `protocol_version` |
//! |     12 |    4 | `state`            |
//! |     16 |    8 | `nonce`            |
//! |     24 |    4 | `vm_pid`           |
//! |     28 |    4 | reserved           |
//! |     32 |   32 | `vm_version` (UTF-8, zero-padded) |
//! |     64 |    4 | `ring_capacity`: size of each ring's data area (see [`crate::ring`]) |

use std::marker::PhantomData;
use std::sync::atomic::{AtomicU8, AtomicU32, AtomicU64, Ordering};

/// `b"CMPTSHM\0"` read as a little-endian `u64`.
pub const MAGIC: u64 = u64::from_le_bytes(*b"CMPTSHM\0");

/// Size of the header region. The whole file is at least this large.
pub const HEADER_SIZE: usize = 4096;

pub const OFFSET_MAGIC: usize = 0;
pub const OFFSET_PROTOCOL_VERSION: usize = 8;
pub const OFFSET_STATE: usize = 12;
pub const OFFSET_NONCE: usize = 16;
pub const OFFSET_VM_PID: usize = 24;
pub const OFFSET_VM_VERSION: usize = 32;
pub const VM_VERSION_LEN: usize = 32;
pub const OFFSET_RING_CAPACITY: usize = 64;

// The VM version field must end inside the header page.
const _: () = assert!(OFFSET_VM_VERSION + VM_VERSION_LEN <= HEADER_SIZE);

/// Written by the JVM before it launches the VM.
pub const STATE_INIT: u32 = 0;
/// Published by the VM once the handshake has succeeded.
pub const STATE_READY: u32 = 1;
/// Published by the VM when it rejects the header.
pub const STATE_FAILED: u32 = 2;

/// Why a header was rejected.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HeaderError {
    TooSmall { len: usize },
    Misaligned,
    BadMagic { found: u64 },
    VersionMismatch { found: u32 },
    NonceMismatch { expected: u64, found: u64 },
}

impl std::fmt::Display for HeaderError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::TooSmall { len } => {
                write!(
                    f,
                    "shared memory is {len} bytes, need at least {HEADER_SIZE}"
                )
            }
            Self::Misaligned => write!(f, "shared memory is not 8-byte aligned"),
            Self::BadMagic { found } => write!(f, "bad magic {found:#018x}"),
            Self::VersionMismatch { found } => write!(
                f,
                "protocol version mismatch: JVM speaks {found}, VM speaks {}",
                crate::PROTOCOL_VERSION
            ),
            Self::NonceMismatch { expected, found } => {
                write!(
                    f,
                    "nonce mismatch: expected {expected:#x}, found {found:#x}"
                )
            }
        }
    }
}

impl std::error::Error for HeaderError {}

/// An atomic view over the header page of a mapped bridge file.
pub struct Header<'a> {
    base: *mut u8,
    _mapping: PhantomData<&'a mut [u8]>,
}

// SAFETY: every access goes through atomics, so sharing the view between threads is sound.
unsafe impl Send for Header<'_> {}
unsafe impl Sync for Header<'_> {}

impl<'a> Header<'a> {
    /// Creates a view over `mem`, which must be the start of the bridge file.
    pub fn new(mem: &'a mut [u8]) -> Result<Self, HeaderError> {
        // SAFETY: the borrow keeps `mem` valid, and to ourselves, for `'a`.
        unsafe { Self::from_raw(mem.as_mut_ptr(), mem.len()) }
    }

    /// Creates a view over the `len` bytes at `base`, the start of the mapped bridge file.
    /// Unlike [`Header::new`], this needs no Rust reference to memory that the other
    /// process writes.
    ///
    /// # Safety
    ///
    /// `base` must be valid for reads and writes of `len` bytes for `'a`, and accessed
    /// only through atomics while this view exists: by this process through `Header`
    /// views, and by the other process with its own atomic accesses.
    pub unsafe fn from_raw(base: *mut u8, len: usize) -> Result<Self, HeaderError> {
        if len < HEADER_SIZE {
            return Err(HeaderError::TooSmall { len });
        }
        if base.align_offset(8) != 0 {
            return Err(HeaderError::Misaligned);
        }
        Ok(Self {
            base,
            _mapping: PhantomData,
        })
    }

    fn u32_at(&self, offset: usize) -> &AtomicU32 {
        // SAFETY: `from_raw` checked the length and 8-byte alignment, all u32 offsets are
        // multiples of 4, and the memory is valid for `'a` (its contract).
        unsafe { AtomicU32::from_ptr(self.base.add(offset).cast()) }
    }

    fn u64_at(&self, offset: usize) -> &AtomicU64 {
        // SAFETY: as in `u32_at`; all u64 offsets are multiples of 8.
        unsafe { AtomicU64::from_ptr(self.base.add(offset).cast()) }
    }

    fn u8_at(&self, offset: usize) -> &AtomicU8 {
        // SAFETY: as in `u32_at`.
        unsafe { AtomicU8::from_ptr(self.base.add(offset)) }
    }

    /// Checks the fields the JVM wrote against what this VM expects.
    pub fn validate(&self, expected_nonce: u64) -> Result<(), HeaderError> {
        let magic = self.magic();
        if magic != MAGIC {
            return Err(HeaderError::BadMagic { found: magic });
        }
        let version = self.protocol_version();
        if version != crate::PROTOCOL_VERSION {
            return Err(HeaderError::VersionMismatch { found: version });
        }
        let nonce = self.nonce();
        if nonce != expected_nonce {
            return Err(HeaderError::NonceMismatch {
                expected: expected_nonce,
                found: nonce,
            });
        }
        Ok(())
    }

    pub fn magic(&self) -> u64 {
        u64::from_le(self.u64_at(OFFSET_MAGIC).load(Ordering::Acquire))
    }

    pub fn protocol_version(&self) -> u32 {
        u32::from_le(self.u32_at(OFFSET_PROTOCOL_VERSION).load(Ordering::Acquire))
    }

    pub fn nonce(&self) -> u64 {
        u64::from_le(self.u64_at(OFFSET_NONCE).load(Ordering::Acquire))
    }

    pub fn state(&self) -> u32 {
        u32::from_le(self.u32_at(OFFSET_STATE).load(Ordering::Acquire))
    }

    pub fn ring_capacity(&self) -> u32 {
        u32::from_le(self.u32_at(OFFSET_RING_CAPACITY).load(Ordering::Acquire))
    }

    pub fn vm_pid(&self) -> u32 {
        u32::from_le(self.u32_at(OFFSET_VM_PID).load(Ordering::Acquire))
    }

    /// Reads `vm_version`, stopping at the first zero byte.
    pub fn vm_version(&self) -> String {
        let bytes: Vec<u8> = (0..VM_VERSION_LEN)
            .map(|i| self.u8_at(OFFSET_VM_VERSION + i).load(Ordering::Acquire))
            .take_while(|&b| b != 0)
            .collect();
        String::from_utf8_lossy(&bytes).into_owned()
    }

    /// Writes the JVM's half of the header. Used by tests and by the Rust-side tooling;
    /// the real JVM does this in `SharedHeader`.
    pub fn init(&self, nonce: u64, ring_capacity: u32) {
        self.u32_at(OFFSET_RING_CAPACITY)
            .store(ring_capacity.to_le(), Ordering::Relaxed);
        self.u64_at(OFFSET_MAGIC)
            .store(MAGIC.to_le(), Ordering::Relaxed);
        self.u32_at(OFFSET_PROTOCOL_VERSION)
            .store(crate::PROTOCOL_VERSION.to_le(), Ordering::Relaxed);
        self.u64_at(OFFSET_NONCE)
            .store(nonce.to_le(), Ordering::Relaxed);
        self.u32_at(OFFSET_STATE)
            .store(STATE_INIT.to_le(), Ordering::Release);
    }

    /// Writes the VM's identity and publishes [`STATE_READY`].
    ///
    /// `version` is truncated to [`VM_VERSION_LEN`] bytes on a character boundary.
    pub fn publish_ready(&self, pid: u32, version: &str) {
        self.u32_at(OFFSET_VM_PID)
            .store(pid.to_le(), Ordering::Relaxed);
        let mut end = version.len().min(VM_VERSION_LEN);
        while !version.is_char_boundary(end) {
            end -= 1;
        }
        let bytes = &version.as_bytes()[..end];
        for i in 0..VM_VERSION_LEN {
            let b = bytes.get(i).copied().unwrap_or(0);
            self.u8_at(OFFSET_VM_VERSION + i)
                .store(b, Ordering::Relaxed);
        }
        self.u32_at(OFFSET_STATE)
            .store(STATE_READY.to_le(), Ordering::Release);
    }

    /// Publishes [`STATE_FAILED`].
    pub fn publish_failed(&self) {
        self.u32_at(OFFSET_STATE)
            .store(STATE_FAILED.to_le(), Ordering::Release);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An 8-byte-aligned buffer the size of the header.
    fn page() -> Vec<u64> {
        vec![0u64; HEADER_SIZE / 8]
    }

    fn bytes(page: &mut [u64]) -> &mut [u8] {
        // SAFETY: u64 -> u8 reinterpretation of an owned, aligned buffer.
        unsafe { std::slice::from_raw_parts_mut(page.as_mut_ptr().cast(), page.len() * 8) }
    }

    #[test]
    fn magic_spells_name() {
        assert_eq!(&MAGIC.to_le_bytes(), b"CMPTSHM\0");
    }

    #[test]
    fn handshake_round_trip() {
        let mut page = page();
        let header = Header::new(bytes(&mut page)).unwrap();
        header.init(0xdead_beef, 4096);
        assert_eq!(header.ring_capacity(), 4096);
        assert_eq!(header.state(), STATE_INIT);
        header.validate(0xdead_beef).unwrap();

        header.publish_ready(1234, "0.1.0");
        assert_eq!(header.state(), STATE_READY);
        assert_eq!(header.vm_pid(), 1234);
        assert_eq!(header.vm_version(), "0.1.0");
    }

    #[test]
    fn rejects_wrong_nonce_and_magic() {
        let mut page = page();
        let header = Header::new(bytes(&mut page)).unwrap();
        assert_eq!(header.validate(1), Err(HeaderError::BadMagic { found: 0 }));
        header.init(1, 4096);
        assert_eq!(
            header.validate(2),
            Err(HeaderError::NonceMismatch {
                expected: 2,
                found: 1
            })
        );
    }

    #[test]
    fn rejects_short_buffer() {
        let mut page = page();
        let short = &mut bytes(&mut page)[..HEADER_SIZE - 1];
        assert!(matches!(
            Header::new(short),
            Err(HeaderError::TooSmall { .. })
        ));
    }

    #[test]
    fn long_version_is_truncated_on_char_boundary() {
        let mut page = page();
        let header = Header::new(bytes(&mut page)).unwrap();
        let version = format!("{}é", "x".repeat(VM_VERSION_LEN - 1));
        header.publish_ready(1, &version);
        assert_eq!(header.vm_version(), "x".repeat(VM_VERSION_LEN - 1));
    }
}
