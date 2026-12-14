//! Single-producer/single-consumer message rings inside the bridge file.
//!
//! The file holds two rings after the header page: ring 0 carries messages from the JVM to
//! the VM, ring 1 from the VM to the JVM. Each ring is a control block followed by a data
//! area whose size is a power of two:
//!
//! | Offset | Size | Field | Written by |
//! |-------:|-----:|-------|------------|
//! |      0 |    8 | `head`: bytes ever written | producer |
//! |    128 |    8 | `tail`: bytes ever read | consumer |
//! |    192 |    8 | `waiting`: 0 while the consumer is awake, else the number of its sleep | consumer |
//! |    256 |  cap | data | producer |
//!
//! `head` and `tail` only grow; a position's place in the data area is `pos % cap`. They
//! sit on separate cache lines so the two processes don't contend.
//!
//! A record is a 16-byte header followed by its payload, padded to a multiple of 8:
//!
//! | Offset | Size | Field |
//! |-------:|-----:|-------|
//! |      0 |    4 | payload length (unpadded) |
//! |      4 |    2 | kind ([`KIND_PAD`] for padding) |
//! |      6 |    2 | reserved, zero |
//! |      8 |    4 | computer ID |
//! |     12 |    4 | call ID |
//!
//! A record never wraps around the end of the data area. When it wouldn't fit, the producer
//! fills the rest of the area with a [`KIND_PAD`] record, or, if fewer than 16 bytes are left,
//! leaves them unused; the consumer skips both. Records are therefore at most half the
//! capacity, so a wrap can always make room once the consumer catches up.
//!
//! **Sleeping and waking.** A consumer with nothing to read first spins for a moment, since
//! more usually follows soon, then numbers its sleep (1, 2, ...; 64 bits never wrap),
//! stores the number in `waiting`, issues a full fence, and checks the ring once more
//! before blocking on its doorbell. A producer publishes `head`, issues a full fence, and
//! reads `waiting`: it rings the doorbell if that is a sleep it hasn't rung for yet. The two
//! fences make it impossible for both sides to miss each other, so no wake-up is lost, and
//! an idle bridge costs no CPU. Each sleep takes at most one ring, however many records
//! arrive before the consumer runs. An extra ring, for a sleep the consumer called off,
//! only wakes it once for nothing.

use std::sync::atomic::{AtomicU64, Ordering, fence};

/// Size of a ring's control block.
pub const CONTROL_SIZE: usize = 256;
/// Size of a record header.
pub const RECORD_HEADER: usize = 16;
/// The kind of padding records, which carry no message.
pub const KIND_PAD: u16 = 0;
/// Smallest allowed data-area size.
pub const MIN_CAPACITY: usize = 4096;
/// The index of the ring carrying messages from the JVM to the VM.
pub const TO_VM: usize = 0;
/// The index of the ring carrying messages from the VM to the JVM.
pub const TO_JVM: usize = 1;

pub(crate) const OFFSET_HEAD: usize = 0;
pub(crate) const OFFSET_TAIL: usize = 128;
pub(crate) const OFFSET_WAITING: usize = 192;

/// The routing fields of a record.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Record {
    pub kind: u16,
    pub computer: u32,
    pub call: u32,
}

/// Why a record couldn't be written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PushError {
    /// Not enough free space right now; try again once the consumer has read some.
    Full,
    /// The payload is larger than [`Ring::max_payload`] and can never fit.
    TooLarge,
}

/// Bytes a record with a `len`-byte payload occupies.
pub const fn record_size(len: usize) -> usize {
    RECORD_HEADER + ((len + 7) & !7)
}

/// The total size of a bridge file with two rings of `capacity` bytes each, or `None` on
/// arithmetic overflow.
pub const fn checked_file_size(capacity: usize) -> Option<usize> {
    let Some(ring) = CONTROL_SIZE.checked_add(capacity) else {
        return None;
    };
    let Some(both) = ring.checked_mul(2) else {
        return None;
    };
    crate::header::HEADER_SIZE.checked_add(both)
}

/// The total size of a bridge file with two rings of `capacity` bytes each.
pub const fn file_size(capacity: usize) -> usize {
    crate::header::HEADER_SIZE + 2 * (CONTROL_SIZE + capacity)
}

/// Offset of ring `index` ([`TO_VM`] or [`TO_JVM`]) from the start of the bridge file.
pub const fn ring_offset(index: usize, capacity: usize) -> usize {
    crate::header::HEADER_SIZE + index * (CONTROL_SIZE + capacity)
}

/// The writing end of a ring. There must be only one per ring, in either process; it is
/// `Send` but not `Sync`, and pushing takes `&mut self`, so only one thread pushes at a
/// time.
///
/// ```compile_fail
/// fn shared<T: Sync>() {}
/// shared::<compute_protocol::ring::Producer>();
/// ```
pub struct Producer {
    ring: Ring,
    /// The last sleep of the consumer's that this end rang the doorbell for.
    rung: u64,
}

/// The reading end of a ring. There must be only one per ring, in either process; like
/// [`Producer`], it can move between threads but not be shared by them.
///
/// ```compile_fail
/// fn shared<T: Sync>() {}
/// shared::<compute_protocol::ring::Consumer>();
/// ```
pub struct Consumer {
    ring: Ring,
    /// The number of the consumer's last sleep.
    sleeps: u64,
}

// SAFETY: a ring's memory stays valid wherever its end is used (`from_raw`'s contract).
// The control fields are only accessed atomically. The data area is written only by the
// one producer, in space the consumer has released, and read only by the one consumer, in
// space the producer has published (acquire/release on `head` and `tail`). Neither end is
// `Sync`, so each end's own accesses happen on one thread at a time.
unsafe impl Send for Producer {}
unsafe impl Send for Consumer {}

/// The memory of one ring, shared by its two ends.
struct Ring {
    base: *mut u8,
    cap: usize,
}

impl Ring {
    /// # Safety
    ///
    /// See [`Producer::from_raw`].
    unsafe fn from_raw(base: *mut u8, capacity: usize) -> Ring {
        assert!(
            capacity.is_power_of_two() && capacity >= MIN_CAPACITY,
            "ring capacity {capacity} must be a power of two >= {MIN_CAPACITY}"
        );
        assert!(base.align_offset(8) == 0, "ring is not 8-byte aligned");
        Ring {
            base,
            cap: capacity,
        }
    }

    fn u64_at(&self, offset: usize) -> &AtomicU64 {
        // SAFETY: `from_raw`'s contract; the offsets are 8-aligned and inside the block.
        unsafe { AtomicU64::from_ptr(self.base.add(offset).cast()) }
    }

    fn waiting(&self) -> &AtomicU64 {
        self.u64_at(OFFSET_WAITING)
    }

    fn data(&self) -> *mut u8 {
        // SAFETY: the data area follows the control block, per `from_raw`'s contract.
        unsafe { self.base.add(CONTROL_SIZE) }
    }

    fn max_payload(&self) -> usize {
        self.cap / 2 - RECORD_HEADER
    }

    /// Writes `len` bytes at data offset `at`, which with `len` stays inside the area.
    fn write(&self, at: usize, bytes: &[u8]) {
        debug_assert!(at + bytes.len() <= self.cap);
        // SAFETY: in bounds (above), and the space is free: the consumer has released it.
        unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), self.data().add(at), bytes.len()) };
    }

    fn read(&self, at: usize, out: &mut [u8]) {
        debug_assert!(at + out.len() <= self.cap);
        // SAFETY: in bounds, and the producer published these bytes before `head`.
        unsafe { std::ptr::copy_nonoverlapping(self.data().add(at), out.as_mut_ptr(), out.len()) };
    }

    fn write_header(&self, at: usize, len: u32, record: Record) {
        let mut h = [0u8; RECORD_HEADER];
        h[0..4].copy_from_slice(&len.to_le_bytes());
        h[4..6].copy_from_slice(&record.kind.to_le_bytes());
        h[8..12].copy_from_slice(&record.computer.to_le_bytes());
        h[12..16].copy_from_slice(&record.call.to_le_bytes());
        self.write(at, &h);
    }
}

impl Producer {
    /// Creates the writing end of the ring at `base`.
    ///
    /// # Safety
    ///
    /// `base` must be 8-byte aligned and valid for reads and writes of
    /// `CONTROL_SIZE + capacity` bytes for as long as this end exists. Only this ring's
    /// two ends, one [`Producer`] and one [`Consumer`] (in this or the other process), may
    /// access that memory.
    ///
    /// # Panics
    ///
    /// If `capacity` is not a power of two of at least [`MIN_CAPACITY`].
    pub unsafe fn from_raw(base: *mut u8, capacity: usize) -> Producer {
        // SAFETY: the caller's contract.
        let ring = unsafe { Ring::from_raw(base, capacity) };
        Producer { ring, rung: 0 }
    }

    /// The largest payload a record can carry.
    pub fn max_payload(&self) -> usize {
        self.ring.max_payload()
    }

    /// Appends a record. On success, returns whether the consumer is asleep and its
    /// doorbell must be rung (see [`Producer::wake_due`]).
    pub fn try_push(&mut self, record: Record, payload: &[u8]) -> Result<bool, PushError> {
        let ring = &self.ring;
        if payload.len() > ring.max_payload() {
            return Err(PushError::TooLarge);
        }
        let total = record_size(payload.len());
        let head = ring.u64_at(OFFSET_HEAD).load(Ordering::Relaxed);
        let tail = ring.u64_at(OFFSET_TAIL).load(Ordering::Acquire);
        // The other process writes `tail`: if it is behind by more than the ring or ahead of
        // `head`, it is corrupt, and no space can be trusted to be free.
        let used = head.wrapping_sub(tail);
        if used > ring.cap as u64 {
            return Err(PushError::Full);
        }
        let used = used as usize;
        let at = head as usize & (ring.cap - 1);
        let to_end = ring.cap - at;
        let pad = if to_end < total { to_end } else { 0 };
        if used + pad + total > ring.cap {
            return Err(PushError::Full);
        }
        let mut pos = head;
        if pad > 0 {
            if pad >= RECORD_HEADER {
                let pad_record = Record {
                    kind: KIND_PAD,
                    computer: 0,
                    call: 0,
                };
                ring.write_header(at, (pad - RECORD_HEADER) as u32, pad_record);
            }
            pos = pos.wrapping_add(pad as u64);
        }
        let at = pos as usize & (ring.cap - 1);
        ring.write_header(at, payload.len() as u32, record);
        ring.write(at + RECORD_HEADER, payload);
        ring.u64_at(OFFSET_HEAD)
            .store(pos.wrapping_add(total as u64), Ordering::Release);
        Ok(self.wake_due())
    }

    /// Whether the consumer is asleep, or about to be, and its doorbell hasn't been rung
    /// for this sleep yet. Returns `true` once per sleep: the caller must then ring it.
    pub fn wake_due(&mut self) -> bool {
        fence(Ordering::SeqCst);
        let sleep = self.ring.waiting().load(Ordering::Relaxed);
        if sleep == 0 || sleep == self.rung {
            return false;
        }
        self.rung = sleep;
        true
    }
}

impl Consumer {
    /// Creates the reading end of the ring at `base`.
    ///
    /// # Safety
    ///
    /// As for [`Producer::from_raw`].
    pub unsafe fn from_raw(base: *mut u8, capacity: usize) -> Consumer {
        // SAFETY: the caller's contract.
        let ring = unsafe { Ring::from_raw(base, capacity) };
        Consumer { ring, sleeps: 0 }
    }

    /// Takes the next record, replacing `payload`'s contents with its payload.
    pub fn pop(&mut self, payload: &mut Vec<u8>) -> Option<Record> {
        let ring = &self.ring;
        let start = ring.u64_at(OFFSET_TAIL).load(Ordering::Relaxed);
        let head = ring.u64_at(OFFSET_HEAD).load(Ordering::Acquire);
        // The other process writes `head`: one behind `tail`, or ahead by more than the ring,
        // is corrupt, and everything published is dropped. Tracking `remaining` with wrapping
        // arithmetic handles `head` near `u64::MAX` without overflow or infinite loops.
        let mut remaining = head.wrapping_sub(start);
        let mut tail = if remaining > ring.cap as u64 {
            remaining = 0;
            head
        } else {
            start
        };
        let found = loop {
            if remaining == 0 {
                break None;
            }
            let at = tail as usize & (ring.cap - 1);
            let to_end = ring.cap - at;
            if to_end < RECORD_HEADER {
                if remaining < to_end as u64 {
                    tail = head;
                    break None;
                }
                tail = tail.wrapping_add(to_end as u64);
                remaining -= to_end as u64;
                continue;
            }
            let mut h = [0u8; RECORD_HEADER];
            ring.read(at, &mut h);
            let len = u32::from_le_bytes(h[0..4].try_into().unwrap()) as usize;
            let kind = u16::from_le_bytes(h[4..6].try_into().unwrap());
            // Check `len` before `record_size(len)` so values near `u32::MAX` cannot wrap
            // `record_size` on 32-bit targets.
            if len > to_end - RECORD_HEADER {
                tail = head;
                break None;
            }
            let size = record_size(len);
            if size > to_end || remaining < size as u64 {
                // A corrupt record: the other process broke the protocol. Drop everything
                // published so far rather than read out of bounds.
                tail = head;
                break None;
            }
            if kind == KIND_PAD {
                tail = tail.wrapping_add(size as u64);
                remaining -= size as u64;
                continue;
            }
            payload.clear();
            payload.resize(len, 0);
            ring.read(at + RECORD_HEADER, payload);
            tail = tail.wrapping_add(size as u64);
            break Some(Record {
                kind,
                computer: u32::from_le_bytes(h[8..12].try_into().unwrap()),
                call: u32::from_le_bytes(h[12..16].try_into().unwrap()),
            });
        };
        if tail != start {
            ring.u64_at(OFFSET_TAIL).store(tail, Ordering::Release);
        }
        found
    }

    /// Whether there is nothing to read.
    pub fn is_empty(&self) -> bool {
        let ring = &self.ring;
        ring.u64_at(OFFSET_TAIL).load(Ordering::Relaxed)
            == ring.u64_at(OFFSET_HEAD).load(Ordering::Acquire)
    }

    /// Announces that the consumer is about to sleep on its doorbell. Check
    /// [`Consumer::is_empty`] once more afterwards and sleep only if it still is; either way,
    /// call [`Consumer::awake`] once running again.
    pub fn will_sleep(&mut self) {
        self.sleeps += 1;
        self.ring.waiting().store(self.sleeps, Ordering::Relaxed);
        fence(Ordering::SeqCst);
    }

    /// Announces that the consumer is running, so producers needn't ring.
    pub fn awake(&mut self) {
        self.ring.waiting().store(0, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Mem(Vec<u64>);

    impl Mem {
        fn new(cap: usize) -> Mem {
            Mem(vec![0; (CONTROL_SIZE + cap) / 8])
        }
        fn ring(&mut self, cap: usize) -> (Producer, Consumer) {
            let base = self.0.as_mut_ptr().cast();
            // SAFETY: the buffer is aligned, large enough, and outlives both ends in tests,
            // and only these two ends use it.
            unsafe { (Producer::from_raw(base, cap), Consumer::from_raw(base, cap)) }
        }
    }

    fn rec(kind: u16, computer: u32) -> Record {
        Record {
            kind,
            computer,
            call: computer * 2,
        }
    }

    #[test]
    fn round_trip_and_wrap() {
        let mut mem = Mem::new(MIN_CAPACITY);
        let (mut tx, mut rx) = mem.ring(MIN_CAPACITY);
        let mut buf = Vec::new();
        assert_eq!(rx.pop(&mut buf), None);
        // Odd sizes walk the head around the area many times, exercising both kinds of
        // padding.
        for i in 0..5000u32 {
            let payload: Vec<u8> = (0..(i as usize * 7) % 300).map(|b| b as u8).collect();
            assert_eq!(tx.try_push(rec(1 + (i % 5) as u16, i), &payload), Ok(false));
            assert_eq!(rx.pop(&mut buf), Some(rec(1 + (i % 5) as u16, i)));
            assert_eq!(buf, payload);
        }
        assert!(rx.is_empty());
    }

    #[test]
    fn full_and_too_large() {
        let mut mem = Mem::new(MIN_CAPACITY);
        let (mut tx, mut rx) = mem.ring(MIN_CAPACITY);
        assert_eq!(
            tx.try_push(rec(1, 0), &vec![0; tx.max_payload() + 1]),
            Err(PushError::TooLarge)
        );
        let mut n = 0;
        while tx.try_push(rec(1, n), &[0; 100]).is_ok() {
            n += 1;
        }
        assert_eq!(n as usize, MIN_CAPACITY / record_size(100));
        let mut buf = Vec::new();
        assert_eq!(rx.pop(&mut buf), Some(rec(1, 0)));
        assert!(tx.try_push(rec(1, n), &[0; 100]).is_ok());
    }

    #[test]
    fn rings_once_per_sleep() {
        let mut mem = Mem::new(MIN_CAPACITY);
        let (mut tx, mut rx) = mem.ring(MIN_CAPACITY);
        assert_eq!(tx.try_push(rec(1, 0), b"x"), Ok(false));
        rx.will_sleep();
        // However many records arrive before the consumer runs, one ring wakes it.
        assert_eq!(tx.try_push(rec(1, 0), b"x"), Ok(true));
        assert_eq!(tx.try_push(rec(1, 0), b"x"), Ok(false));
        assert!(!tx.wake_due());
        rx.awake();
        assert_eq!(tx.try_push(rec(1, 0), b"x"), Ok(false));
        // A new sleep needs a new ring.
        rx.will_sleep();
        assert!(tx.wake_due());
        assert!(!tx.wake_due());
    }

    #[test]
    fn two_threads_sleeping_and_waking() {
        // A consumer that sleeps whenever the ring is empty, with a counter for a doorbell:
        // every record must arrive, so no wake-up is ever lost.
        const CAP: usize = 1 << 12;
        const N: u32 = 100_000;
        let mut mem = Mem::new(CAP);
        let (mut tx, mut rx) = mem.ring(CAP);
        let bell = std::sync::Mutex::new(0u32);
        let rung = std::sync::Condvar::new();
        std::thread::scope(|s| {
            s.spawn(|| {
                for i in 0..N {
                    loop {
                        match tx.try_push(rec(1, i), &[0; 24]) {
                            Ok(wake) => {
                                if wake {
                                    *bell.lock().unwrap() += 1;
                                    rung.notify_one();
                                }
                                break;
                            }
                            Err(_) => std::thread::yield_now(),
                        }
                    }
                }
            });
            let mut buf = Vec::new();
            let mut next = 0;
            while next < N {
                while let Some(r) = rx.pop(&mut buf) {
                    assert_eq!(r, rec(1, next));
                    next += 1;
                }
                rx.will_sleep();
                if rx.is_empty() && next < N {
                    let mut rings = bell.lock().unwrap();
                    while *rings == 0 {
                        rings = rung.wait(rings).unwrap();
                    }
                    *rings -= 1;
                }
                rx.awake();
            }
        });
    }

    #[test]
    fn two_threads() {
        const CAP: usize = 1 << 14;
        let mut mem = Mem::new(CAP);
        let (mut tx, mut rx) = mem.ring(CAP);
        std::thread::scope(|s| {
            s.spawn(|| {
                for i in 0..200_000u32 {
                    let payload = i.to_le_bytes().repeat((i % 13) as usize);
                    while tx.try_push(rec(1, i), &payload).is_err() {
                        std::hint::spin_loop();
                    }
                }
            });
            let mut buf = Vec::new();
            let mut next = 0u32;
            while next < 200_000 {
                if let Some(r) = rx.pop(&mut buf) {
                    assert_eq!(r, rec(1, next));
                    assert_eq!(buf, next.to_le_bytes().repeat((next % 13) as usize));
                    next += 1;
                }
            }
        });
    }

    #[test]
    fn survives_whatever_the_other_process_writes() {
        // The other process owns `head` (for a consumer) or `tail` (for a producer) and the
        // records. Whatever it writes, every call must return, without panicking or
        // touching memory outside the ring.
        const CAP: usize = MIN_CAPACITY;
        let mut state = 0x2545_F491_4F6C_DD1Du64;
        let mut next = move || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        };
        let mut buf = Vec::new();
        for _ in 0..2_000 {
            let mut mem = Mem::new(CAP);
            for word in &mut mem.0[CONTROL_SIZE / 8..] {
                // Mostly zeros, which read as empty padding records, or noise.
                *word = if next().is_multiple_of(4) { next() } else { 0 };
            }
            let tail = next() % (1 << 40);
            // Near `tail`, or anything at all.
            let head = if next().is_multiple_of(2) {
                tail + next() % (2 * CAP as u64)
            } else {
                next()
            };
            mem.0[OFFSET_HEAD / 8] = head;
            mem.0[OFFSET_TAIL / 8] = tail;
            let (mut tx, mut rx) = mem.ring(CAP);
            for _ in 0..4 {
                rx.pop(&mut buf);
                assert!(buf.len() <= CAP);
                let _ = tx.try_push(rec(1, 0), &[0; 100]);
            }
        }
    }

    #[test]
    fn a_tail_ahead_of_head_means_no_space() {
        let mut mem = Mem::new(MIN_CAPACITY);
        mem.0[OFFSET_HEAD / 8] = 100;
        mem.0[OFFSET_TAIL / 8] = 200;
        let (mut tx, mut rx) = mem.ring(MIN_CAPACITY);
        assert_eq!(tx.try_push(rec(1, 0), b"x"), Err(PushError::Full));
        // The consumer drops the corrupt state and starts again from `head`.
        assert_eq!(rx.pop(&mut Vec::new()), None);
        assert_eq!(tx.try_push(rec(1, 0), b"x"), Ok(false));
        assert_eq!(rx.pop(&mut Vec::new()), Some(rec(1, 0)));
    }

    #[test]
    fn wraps_cleanly_across_u64_max() {
        const CAP: usize = MIN_CAPACITY;
        let mut mem = Mem::new(CAP);
        let start = u64::MAX - 23; // 24 bytes before u64::MAX, aligned to 8
        mem.0[OFFSET_HEAD / 8] = start;
        mem.0[OFFSET_TAIL / 8] = start;
        let (mut tx, mut rx) = mem.ring(CAP);
        let mut buf = Vec::new();
        for i in 0..8u32 {
            let payload = format!("msg-{i}");
            tx.try_push(rec(1, i), payload.as_bytes()).unwrap();
            let got = rx.pop(&mut buf).unwrap();
            assert_eq!(got, rec(1, i));
            assert_eq!(buf, payload.as_bytes());
        }
        assert_eq!(rx.pop(&mut buf), None);
    }

    #[test]
    fn corrupt_huge_length_is_dropped_safely() {
        const CAP: usize = MIN_CAPACITY;
        let mut mem = Mem::new(CAP);
        mem.0[OFFSET_TAIL / 8] = 0;
        mem.0[OFFSET_HEAD / 8] = 64;
        // Write a header with len = u32::MAX - 10 at offset 0 (would wrap record_size on 32-bit).
        let bad_len = u32::MAX - 10;
        let mut hdr = [0u8; 8];
        hdr[0..4].copy_from_slice(&bad_len.to_le_bytes());
        hdr[4..6].copy_from_slice(&1u16.to_le_bytes());
        mem.0[CONTROL_SIZE / 8] = u64::from_le_bytes(hdr);
        let (_, mut rx) = mem.ring(CAP);
        let mut buf = Vec::new();
        assert_eq!(rx.pop(&mut buf), None);
        assert_eq!(mem.0[OFFSET_TAIL / 8], 64);
    }

    #[test]
    fn checked_file_size_detects_overflow() {
        assert_eq!(
            checked_file_size(MIN_CAPACITY),
            Some(file_size(MIN_CAPACITY))
        );
        assert_eq!(checked_file_size(usize::MAX), None);
    }
}
