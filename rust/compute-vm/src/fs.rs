//! Filesystems: a directory on the host, confined and size-capped (a [`Volume`]), seen
//! through an [`Fs`] that adds a current directory and, for computers, the read-only ROM
//! mounted at `/rom` and the discs in the drives they reach mounted at `/discs/<name>`.
//!
//! Programs see Unix-style paths. Relative paths start at the current directory, `..` stops
//! at the root, and names that some host system couldn't store (such as `a:b` or `CON`)
//! are refused, so the same world works on every platform. Writes go to a temporary file
//! that is then renamed into place, so a crash never leaves half a file.
//!
//! A computer's disk and a data disc are both volumes, under the same rules. Minecraft
//! also reads and writes them directly (for the Handheld Programmer), so every user of
//! one directory shares one [`Volume`] through [`Volumes`], and one count of what it
//! uses.

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::fs;
use std::io::{ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, Weak};

use tokio::sync::Semaphore;

use crate::rom;

/// A filesystem error, mapped onto a Python exception by [`FsError::exception`].
#[derive(Debug, PartialEq, Eq)]
pub enum FsError {
    NotFound(String),
    Exists(String),
    NotADirectory(String),
    IsADirectory(String),
    ReadOnly(String),
    Full,
    /// The volume holds more than its capacity (its capacity shrank after a config
    /// change): it is read-only until enough is deleted.
    OverCapacity,
    Invalid(String),
    Io(String),
    /// The path is on a disc that was taken out of its drive.
    DiscRemoved,
}

impl FsError {
    /// The name of the exception class and its message.
    pub fn exception(&self) -> (&'static str, String) {
        match self {
            FsError::NotFound(p) => (
                "FileNotFoundError",
                format!("No such file or directory: '{p}'"),
            ),
            FsError::Exists(p) => ("OSError", format!("File exists: '{p}'")),
            FsError::NotADirectory(p) => ("OSError", format!("Not a directory: '{p}'")),
            FsError::IsADirectory(p) => ("OSError", format!("Is a directory: '{p}'")),
            FsError::ReadOnly(p) => ("PermissionError", format!("Read-only: '{p}'")),
            FsError::Full => ("OSError", "Out of space".to_string()),
            FsError::OverCapacity => (
                "PermissionError",
                "the disc is over its capacity. Delete files to free space".to_string(),
            ),
            FsError::Invalid(m) => ("ValueError", m.clone()),
            FsError::Io(m) => ("OSError", m.clone()),
            FsError::DiscRemoved => ("OSError", "the disc was removed".to_string()),
        }
    }
}

type FsResult<T> = Result<T, FsError>;

/// What each file and directory costs on top of its contents, so that empty files and
/// directories can't fill the host's disk for free.
const ENTRY_COST: u64 = 512;

/// The files in one directory on the host, with a cap on what they may use.
#[derive(Debug)]
pub struct Volume {
    root: PathBuf,
    capacity: u64,
    used: u64,
}

/// Normalizes a volume root path by removing trailing separators so `{root}.tmp` always
/// sits beside the volume directory rather than inside it.
fn normalize_root(root: PathBuf) -> PathBuf {
    let normalized: PathBuf = root.components().collect();
    if normalized.as_os_str().is_empty() {
        root
    } else {
        normalized
    }
}

impl Volume {
    /// Opens (creating if needed) the volume stored in `root`, measuring what it holds.
    pub fn open(root: PathBuf, capacity: u64) -> std::io::Result<Volume> {
        let root = normalize_root(root);
        fs::create_dir_all(&root)?;
        // The root itself is free.
        let used = tree_size(&root).saturating_sub(ENTRY_COST);
        Ok(Volume {
            root,
            capacity,
            used,
        })
    }

    /// Changes the cap. A volume left holding more than its new capacity becomes
    /// read-only until enough is deleted.
    pub fn set_capacity(&mut self, capacity: u64) {
        self.capacity = capacity;
    }

    /// Refuses a change while the volume is over its capacity.
    fn check_writable(&self) -> FsResult<()> {
        if self.used > self.capacity {
            return Err(FsError::OverCapacity);
        }
        Ok(())
    }
}

/// Wrapper pairing a locked [`Volume`] with a lock-free atomic change counter so async
/// worker threads can poll [`Fs::changes`] without ever blocking on a `std::sync::Mutex`.
#[derive(Debug)]
pub struct VolumeSlot {
    inner: Mutex<Volume>,
    changes: AtomicU64,
}

impl VolumeSlot {
    fn new(volume: Volume) -> VolumeSlot {
        VolumeSlot {
            inner: Mutex::new(volume),
            changes: AtomicU64::new(0),
        }
    }

    fn changes(&self) -> u64 {
        self.changes.load(Ordering::Relaxed)
    }

    fn bump_changes(&self) {
        self.changes.fetch_add(1, Ordering::Relaxed);
    }
}

/// A volume shared by everything using its directory.
pub type SharedVolume = Arc<VolumeSlot>;

/// How many volumes opened for Minecraft's requests stay open after their last use, so a
/// player editing a disc doesn't make the VM measure it again for every request.
const KEPT_OPEN: usize = 32;

/// Maximum concurrent disk-measuring `Volume::open` calls so booting 1,000 computers at
/// once doesn't flood tokio's blocking thread pool.
const MAX_CONCURRENT_OPENS: usize = 16;

/// Every volume the VM has open, by directory, so that a computer and Minecraft's
/// requests for the same files share one count of what they use.
#[derive(Clone)]
pub struct Volumes {
    inner: Arc<Mutex<VolumesInner>>,
    open_limit: Arc<Semaphore>,
}

impl Default for Volumes {
    fn default() -> Volumes {
        Volumes {
            inner: Arc::new(Mutex::new(VolumesInner::default())),
            open_limit: Arc::new(Semaphore::new(MAX_CONCURRENT_OPENS)),
        }
    }
}

#[derive(Default)]
struct VolumesInner {
    open: HashMap<PathBuf, Weak<VolumeSlot>>,
    /// The volumes used most recently for requests, kept open (newest last).
    recent: VecDeque<SharedVolume>,
}

impl Volumes {
    /// Returns a semaphore permit limiting concurrent cold `Volume::open` disk walks.
    pub async fn acquire_open_permit(&self) -> tokio::sync::OwnedSemaphorePermit {
        self.open_limit
            .clone()
            .acquire_owned()
            .await
            .expect("open_limit semaphore is never closed")
    }

    /// The volume stored in `root`, opening it if no one has it open, with its cap set
    /// to `capacity`. Blocks while a new volume is measured.
    pub fn open(&self, root: &Path, capacity: u64) -> std::io::Result<SharedVolume> {
        let key = normalize_root(root.to_path_buf());
        if let Some(volume) = self.lock().open.get(&key).and_then(Weak::upgrade) {
            lock(&volume).set_capacity(capacity);
            return Ok(volume);
        }
        // Measured without holding the registry, which other computers need meanwhile.
        let fresh = Arc::new(VolumeSlot::new(Volume::open(key.clone(), capacity)?));
        let mut inner = self.lock();
        // Someone else may have opened it while this one was measured; theirs wins.
        if let Some(volume) = inner.open.get(&key).and_then(Weak::upgrade) {
            lock(&volume).set_capacity(capacity);
            return Ok(volume);
        }
        inner.open.retain(|_, v| v.strong_count() > 0);
        inner.open.insert(key, Arc::downgrade(&fresh));
        Ok(fresh)
    }

    /// Like [`Volumes::open`], and keeps the volume open for a while after its last use.
    pub fn open_kept(&self, root: &Path, capacity: u64) -> std::io::Result<SharedVolume> {
        let volume = self.open(root, capacity)?;
        let mut inner = self.lock();
        inner.recent.retain(|v| !Arc::ptr_eq(v, &volume));
        inner.recent.push_back(volume.clone());
        while inner.recent.len() > KEPT_OPEN {
            inner.recent.pop_front();
        }
        Ok(volume)
    }

    fn lock(&self) -> MutexGuard<'_, VolumesInner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// Locks a volume. A panic while it was locked (a VM bug) leaves its count as it was,
/// which is still a count of real files, so the lock is taken anyway.
fn lock(volume: &VolumeSlot) -> MutexGuard<'_, Volume> {
    volume.inner.lock().unwrap_or_else(|e| e.into_inner())
}

/// Locks two distinct volumes in deterministic pointer-address order so concurrent
/// opposite cross-volume operations can never deadlock.
fn lock_two<'a>(
    a: &'a VolumeSlot,
    b: &'a VolumeSlot,
) -> (MutexGuard<'a, Volume>, MutexGuard<'a, Volume>) {
    if (a as *const VolumeSlot as usize) < (b as *const VolumeSlot as usize) {
        let ga = lock(a);
        let gb = lock(b);
        (ga, gb)
    } else {
        let gb = lock(b);
        let ga = lock(a);
        (ga, gb)
    }
}

/// A file or directory, as [`Fs::tree`] lists them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// The absolute path, such as `/lib/util.py`.
    pub path: String,
    pub is_dir: bool,
    /// The file's size in bytes; 0 for directories.
    pub size: u64,
}

/// A disc mounted on a computer at `/discs/<name>`: its volume, and whether programs may
/// only read it (a ROM disc).
#[derive(Clone)]
pub struct Mount {
    pub volume: SharedVolume,
    pub read_only: bool,
}

/// A view of a volume: a current directory and, for computers, the ROM at `/rom` and the
/// discs in drives they can reach at `/discs`.
pub struct Fs {
    volume: SharedVolume,
    /// The current directory, normalised, without a leading slash (empty for the root).
    cwd: String,
    /// Whether `/rom` is the ROM. On a disc, `rom` is an ordinary name.
    rom: bool,
    /// Refuses every change, as for a ROM disc.
    read_only: bool,
    /// The discs mounted at `/discs`, by name, on a computer's view; None elsewhere, where
    /// `discs` is an ordinary name.
    discs: Option<BTreeMap<String, Mount>>,
    /// Names whose disc was taken out, until a disc is mounted there again, so paths under
    /// them say so rather than that they don't exist.
    removed: BTreeSet<String>,
    /// How many times the discs mounted at `/discs` changed.
    mounts: u64,
}

/// Where a normalised path lives.
enum Target {
    /// A path inside the ROM, relative to `/rom` (empty for `/rom` itself).
    Rom(String),
    /// `/discs` itself, which lists the mounted discs.
    Discs,
    /// A path under `/discs/<name>` where no disc was ever mounted.
    NoDisc,
    Disk(Place),
}

/// A path on a volume: the computer's own, or a disc's.
struct Place {
    volume: SharedVolume,
    read_only: bool,
    path: PathBuf,
}

impl Fs {
    /// Opens (creating if needed) a computer's filesystem stored in `root`, on its own.
    #[cfg(test)]
    pub fn open(root: PathBuf, capacity: u64) -> std::io::Result<Fs> {
        let volume = Volume::open(root, capacity)?;
        Ok(Fs::computer(Arc::new(VolumeSlot::new(volume))))
    }

    /// A computer's view of its disk: the ROM is mounted at `/rom`, and discs at `/discs`.
    pub fn computer(volume: SharedVolume) -> Fs {
        Fs {
            volume,
            cwd: String::new(),
            rom: true,
            read_only: false,
            discs: Some(BTreeMap::new()),
            removed: BTreeSet::new(),
            mounts: 0,
        }
    }

    /// A view of a volume for Minecraft's own requests: with nothing mounted in it, as a
    /// disc's files are edited, or with the ROM at `/rom` when `rom` (a computer's files,
    /// as its programs see them).
    pub fn view(volume: SharedVolume, read_only: bool, rom: bool) -> Fs {
        Fs {
            volume,
            cwd: String::new(),
            rom,
            read_only,
            discs: None,
            removed: BTreeSet::new(),
            mounts: 0,
        }
    }

    /// Mounts `discs` at `/discs/<name>` in place of what was there. Paths under a name
    /// whose disc went away then say the disc was removed, until a disc is mounted there
    /// again. Does nothing on a view with no `/discs`.
    pub fn set_discs(&mut self, discs: BTreeMap<String, Mount>) {
        let Some(old) = self.discs.replace(discs) else {
            return;
        };
        let now = self.discs.as_ref().expect("just set");
        for name in old.keys() {
            if !now.contains_key(name) {
                self.removed.insert(name.clone());
            }
        }
        self.removed.retain(|name| !now.contains_key(name));
        let same = old.len() == now.len()
            && old
                .iter()
                .zip(now)
                .all(|((a, m), (b, n))| a == b && Arc::ptr_eq(&m.volume, &n.volume));
        if !same {
            self.mounts += 1;
        }
    }

    /// Changes whenever anything this view shows changes: a file on its volume or on a
    /// mounted disc, made through any view, or which discs are mounted. Lock-free.
    pub fn changes(&self) -> [u64; 3] {
        let discs = self.discs.iter().flatten();
        let on_discs = discs.map(|(_, m)| m.volume.changes()).sum();
        [self.volume.changes(), self.mounts, on_discs]
    }

    fn vol(&self) -> MutexGuard<'_, Volume> {
        lock(&self.volume)
    }

    pub fn free(&self) -> u64 {
        let v = self.vol();
        v.capacity.saturating_sub(v.used)
    }

    /// What the volume uses and its capacity, in bytes.
    pub fn usage(&self) -> (u64, u64) {
        let v = self.vol();
        (v.used, v.capacity)
    }

    /// What the volume holding `path` uses and its capacity, in bytes: the computer's own
    /// disk, or a disc mounted at `/discs`.
    pub fn usage_of(&self, path: &str) -> FsResult<(u64, u64)> {
        match self.resolve(path)? {
            (Target::Disk(place), _) => {
                let v = lock(&place.volume);
                // A ROM disc is as full as what it holds, so it shows no free space.
                let capacity = if place.read_only { v.used } else { v.capacity };
                Ok((v.used, capacity))
            }
            (Target::NoDisc, shown) => Err(FsError::NotFound(shown)),
            (_, shown) => Err(FsError::Invalid(format!("'{shown}' is on no disc"))),
        }
    }

    pub fn cwd(&self) -> String {
        format!("/{}", self.cwd)
    }

    pub fn chdir(&mut self, path: &str) -> FsResult<()> {
        let parts = self.normalize(path)?;
        if !self.is_dir(path)? {
            return Err(FsError::NotADirectory(join(&parts)));
        }
        self.cwd = join(&parts);
        Ok(())
    }

    /// The absolute, normalised form of `path`.
    #[cfg(test)]
    pub fn abspath(&self, path: &str) -> FsResult<String> {
        Ok(format!("/{}", join(&self.normalize(path)?)))
    }

    fn normalize(&self, path: &str) -> FsResult<Vec<String>> {
        if path.contains('\0') {
            return Err(FsError::Invalid("path contains a NUL character".into()));
        }
        let mut parts: Vec<String> = if path.starts_with('/') {
            Vec::new()
        } else {
            self.cwd
                .split('/')
                .filter(|p| !p.is_empty())
                .map(String::from)
                .collect()
        };
        for part in path.split('/') {
            match part {
                "" | "." => {}
                ".." => {
                    parts.pop();
                }
                name => {
                    check_name(name)?;
                    parts.push(name.to_string());
                }
            }
        }
        Ok(parts)
    }

    fn resolve(&self, path: &str) -> FsResult<(Target, String)> {
        let parts = self.normalize(path)?;
        let shown = format!("/{}", join(&parts));
        if self.rom && parts.first().is_some_and(|p| p == "rom") {
            return Ok((Target::Rom(parts[1..].join("/")), shown));
        }
        let (volume, read_only, rest) = match &self.discs {
            Some(discs) if parts.first().is_some_and(|p| p == "discs") => {
                let Some(name) = parts.get(1) else {
                    return Ok((Target::Discs, shown));
                };
                match discs.get(name) {
                    Some(m) => (m.volume.clone(), m.read_only, &parts[2..]),
                    None if self.removed.contains(name) => return Err(FsError::DiscRemoved),
                    None => return Ok((Target::NoDisc, shown)),
                }
            }
            _ => (self.volume.clone(), self.read_only, &parts[..]),
        };
        // A volume's root never changes.
        let root = lock(&volume).root.clone();
        let mut path = root;
        // Programs can't make symbolic links, but one placed on the host must not lead out
        // of the volume's directory: refuse paths through any.
        for part in rest {
            path.push(part);
            if path
                .symlink_metadata()
                .is_ok_and(|m| m.file_type().is_symlink())
            {
                return Err(FsError::Invalid(format!("'{shown}' is a symbolic link")));
            }
        }
        let place = Place {
            volume,
            read_only,
            path,
        };
        Ok((Target::Disk(place), shown))
    }

    fn writable(&self, path: &str) -> FsResult<(Place, String)> {
        match self.resolve(path)? {
            (Target::Disk(place), shown) if place.read_only => Err(FsError::ReadOnly(shown)),
            (Target::Disk(place), shown) => Ok((place, shown)),
            (Target::NoDisc, shown) => Err(FsError::NotFound(shown)),
            (_, shown) => Err(FsError::ReadOnly(shown)),
        }
    }

    pub fn exists(&self, path: &str) -> FsResult<bool> {
        Ok(match self.resolve(path)?.0 {
            Target::Rom(rel) => rom::is_file(&rel) || rom::is_dir(&rel),
            Target::Discs => true,
            Target::NoDisc => false,
            Target::Disk(place) => place.path.symlink_metadata().is_ok(),
        })
    }

    pub fn is_dir(&self, path: &str) -> FsResult<bool> {
        Ok(match self.resolve(path)?.0 {
            Target::Rom(rel) => rom::is_dir(&rel),
            Target::Discs => true,
            Target::NoDisc => false,
            Target::Disk(place) => place.path.is_dir(),
        })
    }

    pub fn size(&self, path: &str) -> FsResult<u64> {
        match self.resolve(path)? {
            (Target::Rom(rel), shown) => match rom::file(&rel) {
                Some(f) => Ok(f.len() as u64),
                None if rom::is_dir(&rel) => Ok(0),
                None => Err(FsError::NotFound(shown)),
            },
            (Target::Discs, _) => Ok(0),
            (Target::NoDisc, shown) => Err(FsError::NotFound(shown)),
            (Target::Disk(place), shown) => match place.path.metadata() {
                Ok(m) if m.is_dir() => Ok(0),
                Ok(m) => Ok(m.len()),
                Err(_) => Err(FsError::NotFound(shown)),
            },
        }
    }

    pub fn list(&self, path: &str) -> FsResult<Vec<String>> {
        let (target, shown) = self.resolve(path)?;
        match target {
            Target::Rom(rel) => {
                if !rom::is_dir(&rel) {
                    return Err(if rom::is_file(&rel) {
                        FsError::NotADirectory(shown)
                    } else {
                        FsError::NotFound(shown)
                    });
                }
                Ok(rom::list(&rel))
            }
            Target::Discs => Ok(self
                .discs
                .as_ref()
                .map(|d| d.keys().cloned().collect())
                .unwrap_or_default()),
            Target::NoDisc => Err(FsError::NotFound(shown)),
            Target::Disk(place) => {
                let p = place.path;
                let entries = fs::read_dir(&p).map_err(|e| match e.kind() {
                    ErrorKind::NotFound => FsError::NotFound(shown.clone()),
                    _ if p.is_file() => FsError::NotADirectory(shown.clone()),
                    _ => io_error(e),
                })?;
                let mut names: Vec<String> = entries
                    .filter_map(|e| e.ok())
                    .filter(|e| e.file_type().is_ok_and(|t| !t.is_symlink()))
                    .filter_map(|e| e.file_name().into_string().ok())
                    .filter(|n| check_name(n).is_ok())
                    .collect();
                if shown == "/" {
                    // What is mounted there hides anything on the disk by that name.
                    if self.rom {
                        names.retain(|n| n != "rom");
                        names.push("rom".into());
                    }
                    if self.discs.is_some() {
                        names.retain(|n| n != "discs");
                        names.push("discs".into());
                    }
                }
                names.sort();
                Ok(names)
            }
        }
    }

    #[cfg(test)]
    pub fn read(&self, path: &str) -> FsResult<Vec<u8>> {
        self.read_bounded(path, u64::MAX)
    }

    /// Reads `path` up to `max` bytes, refusing larger files before reading them into RAM
    /// (and capping the actual read so concurrent growth on disk cannot bypass `max`).
    /// Returns `Ok(Err(size))` if the file exceeds `max`.
    pub fn read_checked_limit(&self, path: &str, max: u64) -> FsResult<Result<Vec<u8>, u64>> {
        match self.resolve(path)? {
            (Target::Rom(rel), shown) => match rom::file(&rel) {
                Some(f) => {
                    let len = f.len() as u64;
                    if len > max {
                        Ok(Err(len))
                    } else {
                        Ok(Ok(f.as_bytes().to_vec()))
                    }
                }
                None if rom::is_dir(&rel) => Err(FsError::IsADirectory(shown)),
                None => Err(FsError::NotFound(shown)),
            },
            (Target::Discs, shown) => Err(FsError::IsADirectory(shown)),
            (Target::NoDisc, shown) => Err(FsError::NotFound(shown)),
            (Target::Disk(place), shown) => {
                let meta = place
                    .path
                    .symlink_metadata()
                    .map_err(|_| FsError::NotFound(shown.clone()))?;
                if meta.is_dir() {
                    return Err(FsError::IsADirectory(shown));
                }
                if meta.len() > max {
                    return Ok(Err(meta.len()));
                }
                let file = fs::File::open(&place.path).map_err(|e| match e.kind() {
                    ErrorKind::NotFound => FsError::NotFound(shown),
                    _ => io_error(e),
                })?;
                let cap = max.saturating_add(1);
                let mut buf = Vec::with_capacity(meta.len().min(64 * 1024) as usize);
                file.take(cap).read_to_end(&mut buf).map_err(io_error)?;
                if buf.len() as u64 > max {
                    return Ok(Err(buf.len() as u64));
                }
                Ok(Ok(buf))
            }
        }
    }

    fn read_bounded(&self, path: &str, max: u64) -> FsResult<Vec<u8>> {
        match self.read_checked_limit(path, max)? {
            Ok(data) => Ok(data),
            Err(size) => Err(FsError::Invalid(format!(
                "'{}' is {size} bytes, more than {max}",
                self.resolve(path)?.1
            ))),
        }
    }

    /// Writes `data` to `path`, creating parent directories; `append` adds to the end.
    pub fn write(&mut self, path: &str, data: &[u8], append: bool) -> FsResult<()> {
        let (place, shown) = self.writable(path)?;
        let p = place.path;
        let mut v = lock(&place.volume);
        v.check_writable()?;
        if p == v.root || p.is_dir() {
            return Err(FsError::IsADirectory(shown));
        }
        let parent = p.parent().expect("disk paths are inside the root");
        if parent.is_file() {
            return Err(FsError::NotADirectory(shown));
        }
        let (old, entries) = match p.metadata() {
            Ok(m) => (m.len(), 0),
            Err(_) => (0, 1 + missing_dirs(parent, &v.root)),
        };
        let new = if append {
            old + data.len() as u64
        } else {
            data.len() as u64
        };
        let used = v.used - old.min(v.used) + new + entries * ENTRY_COST;
        if used > v.capacity {
            return Err(FsError::Full);
        }
        fs::create_dir_all(parent).map_err(|e| match e.kind() {
            ErrorKind::AlreadyExists | ErrorKind::NotADirectory => {
                FsError::NotADirectory(shown.clone())
            }
            _ => io_error(e),
        })?;
        if append {
            let mut f = fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(&p)
                .map_err(io_error)?;
            f.write_all(data).map_err(io_error)?;
        } else {
            // Beside the volume's directory, where no program path reaches, and on the
            // same filesystem, so the rename is atomic.
            let mut tmp = v.root.clone().into_os_string();
            tmp.push(".tmp");
            fs::write(&tmp, data).map_err(io_error)?;
            fs::rename(&tmp, &p).map_err(|e| {
                let _ = fs::remove_file(&tmp);
                io_error(e)
            })?;
        }
        v.used = used;
        place.volume.bump_changes();
        Ok(())
    }

    pub fn mkdir(&mut self, path: &str) -> FsResult<()> {
        let (place, shown) = self.writable(path)?;
        let p = place.path;
        let mut v = lock(&place.volume);
        v.check_writable()?;
        if p.is_file() {
            return Err(FsError::Exists(shown));
        }
        let cost = missing_dirs(&p, &v.root) * ENTRY_COST;
        if v.used + cost > v.capacity {
            return Err(FsError::Full);
        }
        fs::create_dir_all(&p).map_err(|e| match e.kind() {
            ErrorKind::AlreadyExists | ErrorKind::NotADirectory => FsError::NotADirectory(shown),
            _ => io_error(e),
        })?;
        v.used += cost;
        place.volume.bump_changes();
        Ok(())
    }

    /// Deletes a file, or a directory and everything in it.
    pub fn delete(&mut self, path: &str) -> FsResult<()> {
        let (place, shown) = self.writable(path)?;
        let p = place.path;
        // Deleting is allowed over capacity: it is how a volume gets back under.
        let mut v = lock(&place.volume);
        if p == v.root {
            return Err(FsError::Invalid("cannot delete the root directory".into()));
        }
        let meta = p.symlink_metadata().map_err(|_| FsError::NotFound(shown))?;
        // What it was charged: its contents and an entry for each file and directory.
        let size = tree_size(&p);
        if meta.is_dir() {
            fs::remove_dir_all(&p).map_err(io_error)?;
        } else {
            fs::remove_file(&p).map_err(io_error)?;
        }
        v.used = v.used.saturating_sub(size);
        place.volume.bump_changes();
        Ok(())
    }

    /// Moves a file or directory. Between volumes (the computer's disk and a disc, or two
    /// discs) it is copied and then deleted, so each volume's count stays right.
    pub fn rename(&mut self, from: &str, to: &str) -> FsResult<()> {
        let (src, src_shown) = self.writable(from)?;
        let (dst, dst_shown) = self.writable(to)?;
        if !Arc::ptr_eq(&src.volume, &dst.volume) {
            if src.path == lock(&src.volume).root {
                return Err(FsError::Invalid("cannot move the root directory".into()));
            }
            self.copy(from, to)?;
            return self.delete(from);
        }
        let volume = src.volume;
        let (src, dst) = (src.path, dst.path);
        let mut v = lock(&volume);
        v.check_writable()?;
        if src == v.root {
            return Err(FsError::Invalid("cannot move the root directory".into()));
        }
        if src.symlink_metadata().is_err() {
            return Err(FsError::NotFound(src_shown));
        }
        if dst.symlink_metadata().is_ok() {
            return Err(FsError::Exists(dst_shown));
        }
        if dst.starts_with(&src) {
            return Err(FsError::Invalid(
                "cannot move a directory into itself".into(),
            ));
        }
        let parent = dst.parent().expect("disk paths are inside the root");
        let cost = missing_dirs(parent, &v.root) * ENTRY_COST;
        if v.used + cost > v.capacity {
            return Err(FsError::Full);
        }
        fs::create_dir_all(parent).map_err(|e| match e.kind() {
            ErrorKind::AlreadyExists | ErrorKind::NotADirectory => {
                FsError::NotADirectory(dst_shown.clone())
            }
            _ => io_error(e),
        })?;
        v.used += cost;
        volume.bump_changes();
        fs::rename(&src, &dst).map_err(io_error)
    }

    /// Copies a file or directory, from the ROM or any volume, to a new path on a volume.
    pub fn copy(&mut self, from: &str, to: &str) -> FsResult<()> {
        let (src, src_shown) = self.resolve(from)?;
        let (dst_place, dst_shown) = self.writable(to)?;
        let dst = dst_place.path;
        // Lock source and destination volumes in pointer order when they differ so source
        // cannot mutate mid-copy and opposite cross-volume copies cannot deadlock.
        let (_src_guard, mut v) = match &src {
            Target::Disk(src_place) if !Arc::ptr_eq(&src_place.volume, &dst_place.volume) => {
                let (sg, dg) = lock_two(&src_place.volume, &dst_place.volume);
                (Some(sg), dg)
            }
            _ => (None, lock(&dst_place.volume)),
        };
        v.check_writable()?;
        if dst.symlink_metadata().is_ok() {
            return Err(FsError::Exists(dst_shown));
        }
        // Each file's path under `dst` and where its contents come from, read only as each
        // is written, plus every subdirectory (including empty ones).
        let mut subdirs: BTreeSet<String> = BTreeSet::new();
        let (single, files): (bool, Vec<(String, Source)>) = match &src {
            Target::Rom(rel) => {
                if let Some(f) = rom::file(rel) {
                    (true, vec![(String::new(), Source::Rom(f))])
                } else if rom::is_dir(rel) {
                    subdirs.insert(String::new());
                    let files: Vec<(String, Source)> = rom::files_under(rel)
                        .into_iter()
                        .map(|(sub, data)| {
                            for (i, _) in sub.match_indices('/') {
                                subdirs.insert(sub[..i].to_string());
                            }
                            (sub, Source::Rom(data))
                        })
                        .collect();
                    (false, files)
                } else {
                    return Err(FsError::NotFound(src_shown));
                }
            }
            Target::Discs => {
                return Err(FsError::Invalid(
                    "cannot copy /discs, only the discs in it".into(),
                ));
            }
            Target::NoDisc => return Err(FsError::NotFound(src_shown)),
            Target::Disk(place) => {
                let p = &place.path;
                let Ok(meta) = p.symlink_metadata() else {
                    return Err(FsError::NotFound(src_shown));
                };
                if dst.starts_with(p) {
                    return Err(FsError::Invalid(
                        "cannot copy a directory into itself".into(),
                    ));
                }
                let mut files = Vec::new();
                let is_file = meta.is_file();
                collect_tree(p, String::new(), &mut files, &mut subdirs).map_err(io_error)?;
                (is_file, files)
            }
        };
        let parent = dst.parent().expect("disk paths are inside the root");
        let entries = (files.len() + subdirs.len()) as u64 + missing_dirs(parent, &v.root);
        let total = files.iter().map(|(_, f)| f.len()).sum::<u64>() + entries * ENTRY_COST;
        if v.used + total > v.capacity {
            return Err(FsError::Full);
        }
        let copy_res: std::io::Result<()> = (|| {
            if single {
                fs::create_dir_all(parent)?;
                files[0].1.copy_to(&dst)?;
            } else {
                fs::create_dir_all(&dst)?;
                for dir in &subdirs {
                    if !dir.is_empty() {
                        fs::create_dir_all(dst.join(dir))?;
                    }
                }
                for (sub, file) in &files {
                    let target = dst.join(sub);
                    if let Some(p) = target.parent() {
                        fs::create_dir_all(p)?;
                    }
                    file.copy_to(&target)?;
                }
            }
            Ok(())
        })();
        if let Err(e) = copy_res {
            // Reconcile quota with what actually landed on disk on partial failure.
            v.used = tree_size(&v.root).saturating_sub(ENTRY_COST);
            dst_place.volume.bump_changes();
            return Err(match e.kind() {
                ErrorKind::AlreadyExists | ErrorKind::NotADirectory => {
                    FsError::NotADirectory(dst_shown)
                }
                _ => io_error(e),
            });
        }
        v.used += total;
        dst_place.volume.bump_changes();
        Ok(())
    }

    /// Reads a file of at most `max` bytes; a larger one is refused unread.
    pub fn read_at_most(&self, path: &str, max: u64) -> FsResult<Vec<u8>> {
        self.read_bounded(path, max)
    }

    /// Every file and directory on the volume, depth first in name order, up to `max`
    /// of them. The flag says whether some were left out. With the ROM mounted, it is
    /// listed at `/rom` in place of anything on the disk by that name, as programs see it.
    /// Discs mounted at `/discs` are not listed.
    pub fn tree(&self, max: usize) -> FsResult<(Vec<Entry>, bool)> {
        let root = self.vol().root.clone();
        let mut out = Vec::new();
        let mut truncated = walk(&root, String::new(), max, &mut out).map_err(io_error)?;
        if self.discs.is_some() {
            out.retain(|e| e.path != "/discs" && !e.path.starts_with("/discs/"));
        }
        if self.rom {
            out.retain(|e| e.path != "/rom" && !e.path.starts_with("/rom/"));
            out.extend(rom_entries());
            // Depth first in name order is the order of the paths' parts.
            out.sort_by(|a, b| a.path.split('/').cmp(b.path.split('/')));
            if out.len() > max {
                out.truncate(max);
                truncated = true;
            }
        }
        Ok((out, truncated))
    }
}

/// The ROM's files and directories, as [`Fs::tree`] lists them under `/rom`.
fn rom_entries() -> Vec<Entry> {
    let mut out = vec![Entry {
        path: "/rom".to_string(),
        is_dir: true,
        size: 0,
    }];
    let mut dirs = std::collections::BTreeSet::new();
    for (rel, data) in rom::files_under("") {
        let mut at = 0;
        while let Some(slash) = rel[at..].find('/') {
            at += slash + 1;
            dirs.insert(rel[..at - 1].to_string());
        }
        out.push(Entry {
            path: format!("/rom/{rel}"),
            is_dir: false,
            size: data.len() as u64,
        });
    }
    out.extend(dirs.into_iter().map(|d| Entry {
        path: format!("/rom/{d}"),
        is_dir: true,
        size: 0,
    }));
    out
}

/// Lists `dir` into `out` for [`Fs::tree`]; returns whether `max` cut the list short.
/// Names no host could share (see [`check_name`]) and symbolic links are skipped, as in
/// [`Fs::list`].
fn walk(dir: &Path, rel: String, max: usize, out: &mut Vec<Entry>) -> std::io::Result<bool> {
    let mut entries: Vec<(String, PathBuf)> = fs::read_dir(dir)?
        .filter_map(|e| e.ok())
        .filter_map(|e| Some((e.file_name().into_string().ok()?, e.path())))
        .filter(|(name, _)| check_name(name).is_ok())
        .collect();
    entries.sort();
    for (name, path) in entries {
        let Ok(meta) = path.symlink_metadata() else {
            continue;
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        if out.len() >= max {
            return Ok(true);
        }
        let shown = format!("{rel}/{name}");
        out.push(Entry {
            path: shown.clone(),
            is_dir: meta.is_dir(),
            size: if meta.is_dir() { 0 } else { meta.len() },
        });
        if meta.is_dir() && walk(&path, shown, max, out)? {
            return Ok(true);
        }
    }
    Ok(false)
}

fn join(parts: &[String]) -> String {
    parts.join("/")
}

fn io_error(e: std::io::Error) -> FsError {
    FsError::Io(e.to_string())
}

/// Refuses names that some host system can't store or would treat specially.
fn check_name(name: &str) -> FsResult<()> {
    const RESERVED: [&str; 22] = [
        "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
        "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
    ];
    let bad_char = name
        .chars()
        .find(|&c| c < ' ' || matches!(c, '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|'));
    if let Some(c) = bad_char {
        return Err(FsError::Invalid(format!(
            "invalid character {c:?} in file name {name:?}"
        )));
    }
    let stem = name.split('.').next().unwrap_or("");
    if RESERVED.iter().any(|r| r.eq_ignore_ascii_case(stem)) {
        return Err(FsError::Invalid(format!("reserved file name {name:?}")));
    }
    if name.ends_with('.') || name.ends_with(' ') || name.len() > 255 {
        return Err(FsError::Invalid(format!("invalid file name {name:?}")));
    }
    Ok(())
}

/// What `path` and everything under it cost against the quota, not following symbolic
/// links.
fn tree_size(path: &Path) -> u64 {
    let Ok(meta) = path.symlink_metadata() else {
        return 0;
    };
    if meta.is_file() {
        return ENTRY_COST + meta.len();
    }
    if !meta.is_dir() {
        return 0;
    }
    ENTRY_COST
        + fs::read_dir(path)
            .map(|entries| {
                entries
                    .filter_map(|e| e.ok())
                    .map(|e| tree_size(&e.path()))
                    .sum::<u64>()
            })
            .unwrap_or(0)
}

/// How many directories `create_dir_all(dir)` would create inside `root`. Stops at `root`
/// so external deletion of `root` cannot walk past the volume boundary or panic.
fn missing_dirs(mut dir: &Path, root: &Path) -> u64 {
    let mut n = 0;
    while dir != root && dir.symlink_metadata().is_err() {
        n += 1;
        let Some(parent) = dir.parent() else {
            break;
        };
        dir = parent;
    }
    n
}

/// Where a copied file's contents come from.
enum Source {
    Rom(&'static str),
    Disk { path: PathBuf, len: u64 },
}

impl Source {
    fn len(&self) -> u64 {
        match self {
            Source::Rom(data) => data.len() as u64,
            Source::Disk { len, .. } => *len,
        }
    }

    fn copy_to(&self, target: &Path) -> std::io::Result<()> {
        match self {
            Source::Rom(data) => fs::write(target, data),
            Source::Disk { path, .. } => fs::copy(path, target).map(|_| ()),
        }
    }
}

/// Every file and directory (including empty subdirectories) under `path`, skipping
/// symlinks, with paths relative to `path`.
fn collect_tree(
    path: &Path,
    rel: String,
    files: &mut Vec<(String, Source)>,
    dirs: &mut BTreeSet<String>,
) -> std::io::Result<()> {
    let meta = path.symlink_metadata()?;
    if meta.file_type().is_symlink() {
        return Ok(());
    }
    if meta.is_file() {
        let source = Source::Disk {
            path: path.to_path_buf(),
            len: meta.len(),
        };
        files.push((rel, source));
    } else if meta.is_dir() {
        dirs.insert(rel.clone());
        for entry in fs::read_dir(path)? {
            let entry = entry?;
            let name = entry.file_name().to_string_lossy().into_owned();
            let sub = if rel.is_empty() {
                name
            } else {
                format!("{rel}/{name}")
            };
            collect_tree(&entry.path(), sub, files, dirs)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_fs(capacity: u64) -> (Fs, PathBuf) {
        let dir = std::env::temp_dir().join(format!(
            "compute-fs-test-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = fs::remove_dir_all(&dir);
        (Fs::open(dir.clone(), capacity).unwrap(), dir)
    }

    fn disc(tag: &str, capacity: u64) -> (SharedVolume, PathBuf) {
        let dir = std::env::temp_dir().join(format!(
            "compute-disc-test-{tag}-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = fs::remove_dir_all(&dir);
        let volume = Arc::new(VolumeSlot::new(
            Volume::open(dir.clone(), capacity).unwrap(),
        ));
        (volume, dir)
    }

    #[test]
    fn discs_mount_at_discs_with_their_own_space() {
        let (mut f, _) = temp_fs(100_000);
        let (data, data_dir) = disc("data", 2_000);
        let (_, rom_dir) = disc("rom", 10_000);
        fs::write(rom_dir.join("tool.py"), "print(1)").unwrap();
        let rom = Arc::new(VolumeSlot::new(Volume::open(rom_dir, 10_000).unwrap()));
        let mut discs = BTreeMap::new();
        discs.insert(
            "drive_0".to_string(),
            Mount {
                volume: data.clone(),
                read_only: false,
            },
        );
        discs.insert(
            "drive_1".to_string(),
            Mount {
                volume: rom,
                read_only: true,
            },
        );
        f.set_discs(discs);

        assert!(f.list("/").unwrap().contains(&"discs".to_string()));
        assert_eq!(f.list("/discs").unwrap(), ["drive_0", "drive_1"]);
        assert!(f.is_dir("/discs/drive_0").unwrap());
        assert!(!f.exists("/discs/drive_9/x").unwrap());

        // Files on a disc go to its directory, and count against its space only.
        f.write("/discs/drive_0/notes.txt", b"hello", false)
            .unwrap();
        assert_eq!(fs::read(data_dir.join("notes.txt")).unwrap(), b"hello");
        assert_eq!(f.usage_of("/discs/drive_0").unwrap(), (512 + 5, 2_000));
        assert_eq!(f.usage(), (0, 100_000));
        assert_eq!(
            f.write("/discs/drive_0/big", &[0; 2_000], false),
            Err(FsError::Full)
        );

        // A ROM disc is read, never written.
        assert_eq!(f.read("/discs/drive_1/tool.py").unwrap(), b"print(1)");
        assert!(matches!(
            f.write("/discs/drive_1/x", b"x", false),
            Err(FsError::ReadOnly(_))
        ));
        assert_eq!(f.usage_of("/discs/drive_1").unwrap(), (512 + 8, 512 + 8));

        // Copying and moving between the disk and a disc keep both counts right.
        f.write("/main.py", b"print(2)", false).unwrap();
        f.copy("/main.py", "/discs/drive_0/main.py").unwrap();
        f.rename("/discs/drive_0/notes.txt", "/notes.txt").unwrap();
        assert_eq!(f.read("/notes.txt").unwrap(), b"hello");
        assert!(!data_dir.join("notes.txt").exists());
        assert_eq!(f.usage_of("/discs/drive_0").unwrap().0, 512 + 8);
        assert_eq!(f.usage().0, 512 + 8 + 512 + 5);

        // Taking a disc out unmounts it: its paths say so until a disc is there again.
        let mut rest = BTreeMap::new();
        rest.insert(
            "drive_1".to_string(),
            f.discs.as_ref().unwrap()["drive_1"].clone(),
        );
        f.set_discs(rest);
        assert_eq!(f.list("/discs").unwrap(), ["drive_1"]);
        assert_eq!(f.read("/discs/drive_0/main.py"), Err(FsError::DiscRemoved));
        assert_eq!(
            FsError::DiscRemoved.exception(),
            ("OSError", "the disc was removed".to_string())
        );
        let mut back = BTreeMap::new();
        back.insert(
            "drive_0".to_string(),
            Mount {
                volume: data,
                read_only: false,
            },
        );
        f.set_discs(back);
        assert_eq!(f.read("/discs/drive_0/main.py").unwrap(), b"print(2)");
    }

    #[test]
    fn discs_is_an_ordinary_name_off_a_computer() {
        let (volume, dir) = disc("plain", 10_000);
        let mut f = Fs::view(volume, false, false);
        f.write("/discs/a.txt", b"x", false).unwrap();
        assert!(dir.join("discs").join("a.txt").is_file());
        assert_eq!(f.list("/").unwrap(), ["discs"]);
    }

    #[test]
    fn paths_stay_inside_the_root() {
        let (mut f, dir) = temp_fs(1000);
        f.write("../../escape.txt", b"x", false).unwrap();
        assert!(dir.join("escape.txt").is_file());
        assert_eq!(f.abspath("a/../../b/./c").unwrap(), "/b/c");
        assert!(matches!(
            f.write("a:b", b"", false),
            Err(FsError::Invalid(_))
        ));
        assert!(matches!(
            f.write("con.txt", b"", false),
            Err(FsError::Invalid(_))
        ));
        assert!(matches!(f.delete("/"), Err(FsError::Invalid(_))));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn read_write_list_and_quota() {
        // Room for a directory and a file of 10 bytes.
        let (mut f, dir) = temp_fs(2 * ENTRY_COST + 10);
        f.write("a/b.txt", b"hello", false).unwrap();
        f.write("a/b.txt", b"!!", true).unwrap();
        assert_eq!(f.read("/a/b.txt").unwrap(), b"hello!!");
        assert_eq!(f.free(), 3);
        assert_eq!(f.write("a/b.txt", b"1234", true), Err(FsError::Full));
        assert_eq!(f.list("/").unwrap(), ["a", "discs", "rom"]);
        f.chdir("a").unwrap();
        assert_eq!(f.cwd(), "/a");
        assert_eq!(f.list("").unwrap(), ["b.txt"]);
        f.copy("b.txt", "/c.txt").unwrap_err();
        f.delete("/a").unwrap();
        assert_eq!(f.free(), 2 * ENTRY_COST + 10);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn files_and_directories_cost_an_entry_each() {
        let (mut f, dir) = temp_fs(10 * ENTRY_COST);
        f.write("empty", b"", false).unwrap();
        assert_eq!(f.free(), 9 * ENTRY_COST);
        f.mkdir("a/b").unwrap();
        f.mkdir("a/b").unwrap();
        assert_eq!(f.free(), 7 * ENTRY_COST);
        // a/b/c.txt, a copy of a (a2, a2/b, a2/b/c.txt) and x/ for the rename.
        f.write("a/b/c.txt", b"", false).unwrap();
        f.copy("a", "a2").unwrap();
        f.rename("empty", "x/empty").unwrap();
        assert_eq!(f.free(), 2 * ENTRY_COST);
        assert_eq!(f.mkdir("d/e/f"), Err(FsError::Full));
        assert_eq!(f.copy("a2", "a3"), Err(FsError::Full));
        // Reopening counts the same.
        let free = f.free();
        assert_eq!(Fs::open(dir.clone(), 10 * ENTRY_COST).unwrap().free(), free);
        f.delete("a").unwrap();
        assert_eq!(f.free(), 5 * ENTRY_COST);
        // Deleting a file gives back its entry as well as its contents, so creating and
        // deleting files again and again never fills the disk.
        for _ in 0..20 {
            f.write("tmp", b"12345", false).unwrap();
            f.delete("tmp").unwrap();
        }
        assert_eq!(f.free(), 5 * ENTRY_COST);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn rom_is_read_only() {
        let (mut f, dir) = temp_fs(100_000);
        assert!(f.is_dir("/rom").unwrap());
        assert!(f.list("/rom").unwrap().contains(&"boot.py".to_string()));
        assert!(!f.read("/rom/boot.py").unwrap().is_empty());
        assert!(matches!(
            f.write("/rom/x", b"", false),
            Err(FsError::ReadOnly(_))
        ));
        assert!(matches!(
            f.delete("/rom/boot.py"),
            Err(FsError::ReadOnly(_))
        ));
        f.copy("/rom/boot.py", "boot.py").unwrap();
        assert!(f.size("boot.py").unwrap() > 0);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn writes_leave_other_files_alone() {
        let (mut f, dir) = temp_fs(100_000);
        // A file named like a temporary file of the old scheme.
        f.write(".x.tmp", b"mine", false).unwrap();
        f.write("x", b"data", false).unwrap();
        assert_eq!(f.read(".x.tmp").unwrap(), b"mine");
        assert_eq!(f.list("/").unwrap(), [".x.tmp", "discs", "rom", "x"]);
        fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn symbolic_links_are_not_followed() {
        let (mut f, dir) = temp_fs(100_000);
        let outside = std::env::temp_dir();
        std::os::unix::fs::symlink(&outside, dir.join("out")).unwrap();
        // Listing the root must filter out symlinks rather than exposing them.
        assert!(!f.list("/").unwrap().contains(&"out".to_string()));
        for result in [f.list("out").map(|_| ()), f.read("out/x").map(|_| ())] {
            assert!(matches!(result, Err(FsError::Invalid(_))), "{result:?}");
        }
        assert!(matches!(
            f.write("out/x", b"", false),
            Err(FsError::Invalid(_))
        ));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn trailing_slash_root_empty_dir_copy_and_deleted_root_are_safe() {
        // Opening with a trailing slash must still normalize and work cleanly.
        let dir = std::env::temp_dir().join(format!(
            "compute-fs-trailing-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = fs::remove_dir_all(&dir);
        let with_slash = PathBuf::from(format!("{}/", dir.display()));
        let mut f = Fs::open(with_slash, 100_000).unwrap();
        f.mkdir("src/empty_sub").unwrap();
        f.write("src/a.txt", b"hi", false).unwrap();
        // Copying a directory must preserve empty subdirectories too.
        f.copy("src", "dst").unwrap();
        assert!(f.is_dir("dst/empty_sub").unwrap());
        assert_eq!(f.read("dst/a.txt").unwrap(), b"hi");
        // Removing the backing root must not cause missing_dirs to loop forever.
        fs::remove_dir_all(&dir).unwrap();
        assert_eq!(missing_dirs(&dir.join("deep/a/b"), &dir), 3);
    }
}
