//! Minecraft's own requests on a volume's files ([`msg::FILES`]), such as the Handheld
//! Programmer loading and saving a disc's files. They go through [`Fs`], so they follow
//! exactly the rules programs do: confined paths, the quota with its charge per entry,
//! and atomic writes.

use std::path::Path;

use compute_protocol::msg::{self, Value};

use crate::fs::{Fs, FsError, Volumes};

/// The most bytes of paths a `tree` result lists, so the reply always fits in a message.
const MAX_TREE_BYTES: usize = 256 * 1024;

/// A failed request: the exception's name and its message.
pub type Failure = (String, String);

/// What a successful request returns: its result, then the volume's use and capacity.
pub type Success = (Value, u64, u64);

/// Carries out one [`msg::FILES`] request. Blocks on file I/O.
pub fn request(volumes: &Volumes, payload: &Value) -> Result<Success, Failure> {
    let Value::List(items) = payload else {
        return Err(malformed());
    };
    let (root, capacity, read_only, rom, op, args) = match items.as_slice() {
        [
            Value::Str(root),
            Value::Int(capacity),
            Value::Bool(read_only),
            Value::Bool(rom),
            Value::Str(op),
            args @ ..,
        ] => (root, *capacity, *read_only, *rom, op.as_str(), args),
        _ => return Err(malformed()),
    };
    let root = Path::new(root);
    // Minecraft names every volume by its absolute path; anything else is a bug there.
    if !root.is_absolute() || capacity < 0 {
        return Err(malformed());
    }
    let volume = volumes
        .open_kept(root, capacity as u64)
        .map_err(|e| failure(FsError::Io(e.to_string())))?;
    let mut fs = Fs::view(volume, read_only, rom);
    let a = Args(args);
    let result = match op {
        "tree" => {
            let (mut entries, mut truncated) = fs.tree(a.count(0)?).map_err(failure)?;
            let mut bytes = 0;
            if let Some(cut) = entries.iter().position(|e| {
                // Each entry's path, plus what encoding its fields costs.
                bytes += e.path.len() + 32;
                bytes > MAX_TREE_BYTES
            }) {
                entries.truncate(cut);
                truncated = true;
            }
            let entries = entries
                .into_iter()
                .map(|e| {
                    Value::List(vec![
                        Value::Str(e.path),
                        Value::Bool(e.is_dir),
                        Value::Int(e.size as i64),
                    ])
                })
                .collect();
            Value::List(vec![Value::List(entries), Value::Bool(truncated)])
        }
        "read" => Value::Bytes(
            fs.read_at_most(a.str(0)?, a.count(1)? as u64)
                .map_err(failure)?,
        ),
        "write" => {
            fs.write(a.str(0)?, a.bytes(1)?, false).map_err(failure)?;
            Value::None
        }
        "mkdir" => {
            fs.mkdir(a.str(0)?).map_err(failure)?;
            Value::None
        }
        "rename" => {
            fs.rename(a.str(0)?, a.str(1)?).map_err(failure)?;
            Value::None
        }
        "delete" => {
            fs.delete(a.str(0)?).map_err(failure)?;
            Value::None
        }
        "usage" => Value::None,
        _ => return Err(malformed()),
    };
    let (used, capacity) = fs.usage();
    Ok((result, used, capacity))
}

/// The [`msg::FILES_REPLY`] or [`msg::FILES_ERROR`] message for a request's outcome.
pub fn reply(outcome: Result<Success, Failure>) -> (u16, Value) {
    match outcome {
        Ok((result, used, capacity)) => (
            msg::FILES_REPLY,
            Value::List(vec![
                result,
                Value::Int(used as i64),
                Value::Int(capacity as i64),
            ]),
        ),
        Err((exception, message)) => (
            msg::FILES_ERROR,
            Value::List(vec![Value::Str(exception), Value::Str(message)]),
        ),
    }
}

fn failure(e: FsError) -> Failure {
    let (exception, message) = e.exception();
    (exception.to_string(), message)
}

fn malformed() -> Failure {
    ("ValueError".into(), "malformed files request".into())
}

/// A request's arguments, with checked accessors.
struct Args<'a>(&'a [Value]);

impl<'a> Args<'a> {
    fn str(&self, i: usize) -> Result<&'a str, Failure> {
        self.0.get(i).and_then(Value::as_str).ok_or_else(malformed)
    }

    fn bytes(&self, i: usize) -> Result<&'a [u8], Failure> {
        match self.0.get(i) {
            Some(Value::Bytes(b)) => Ok(b),
            _ => Err(malformed()),
        }
    }

    /// A non-negative int.
    fn count(&self, i: usize) -> Result<usize, Failure> {
        match self.0.get(i).and_then(Value::as_int) {
            Some(n) if n >= 0 => Ok(usize::try_from(n).unwrap_or(usize::MAX)),
            _ => Err(malformed()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ENTRY: i64 = 512;

    fn temp_root(name: &str) -> std::path::PathBuf {
        let dir =
            std::env::temp_dir().join(format!("compute-files-test-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    fn req(
        volumes: &Volumes,
        root: &Path,
        capacity: i64,
        op: &str,
        args: Vec<Value>,
    ) -> Result<Success, Failure> {
        let mut items = vec![
            Value::str(root.to_str().unwrap()),
            Value::Int(capacity),
            Value::Bool(false),
            Value::Bool(false),
            Value::str(op),
        ];
        items.extend(args);
        request(volumes, &Value::List(items))
    }

    fn s(v: &str) -> Value {
        Value::str(v)
    }

    #[test]
    fn writes_reads_lists_and_counts_like_programs() {
        let volumes = Volumes::default();
        let root = temp_root("basic");
        let cap = 10 * ENTRY;
        let (_, used, capacity) = req(
            &volumes,
            &root,
            cap,
            "write",
            vec![s("lib/util.py"), Value::Bytes(b"x = 1\n".to_vec())],
        )
        .unwrap();
        // The file and the directory each cost an entry on top of the contents.
        assert_eq!((used, capacity), (2 * ENTRY as u64 + 6, cap as u64));
        let (data, ..) = req(
            &volumes,
            &root,
            cap,
            "read",
            vec![s("/lib/util.py"), Value::Int(100)],
        )
        .unwrap();
        assert_eq!(data, Value::Bytes(b"x = 1\n".to_vec()));
        req(&volumes, &root, cap, "mkdir", vec![s("games")]).unwrap();
        req(
            &volumes,
            &root,
            cap,
            "rename",
            vec![s("lib/util.py"), s("games/util.py")],
        )
        .unwrap();
        let (tree, ..) = req(&volumes, &root, cap, "tree", vec![Value::Int(100)]).unwrap();
        let entry = |p: &str, dir: bool, size: i64| {
            Value::List(vec![s(p), Value::Bool(dir), Value::Int(size)])
        };
        assert_eq!(
            tree,
            Value::List(vec![
                Value::List(vec![
                    entry("/games", true, 0),
                    entry("/games/util.py", false, 6),
                    entry("/lib", true, 0),
                ]),
                Value::Bool(false),
            ])
        );
        // A disc has no ROM: "rom" is an ordinary name on it.
        req(
            &volumes,
            &root,
            cap,
            "write",
            vec![s("rom"), Value::Bytes(vec![])],
        )
        .unwrap();
        req(&volumes, &root, cap, "delete", vec![s("lib")]).unwrap();
        let (_, used, _) = req(&volumes, &root, cap, "usage", vec![]).unwrap();
        assert_eq!(used, 3 * ENTRY as u64 + 6);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn requests_share_a_volume_with_computers() {
        let volumes = Volumes::default();
        let root = temp_root("shared");
        let volume = volumes.open(&root, 4 * ENTRY as u64).unwrap();
        let mut computer = Fs::computer(volume);
        computer.write("a", b"", false).unwrap();
        // The request sees the computer's file in its count, so together they can't go
        // over the cap.
        req(
            &volumes,
            &root,
            4 * ENTRY,
            "write",
            vec![s("b"), Value::Bytes(vec![])],
        )
        .unwrap();
        req(
            &volumes,
            &root,
            4 * ENTRY,
            "write",
            vec![s("c"), Value::Bytes(vec![])],
        )
        .unwrap();
        assert_eq!(computer.write("d", b"", false), Ok(()));
        assert_eq!(computer.write("e", b"", false), Err(FsError::Full));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_volume_over_capacity_is_read_only_until_enough_is_deleted() {
        let volumes = Volumes::default();
        let root = temp_root("over");
        let big = Value::Bytes(vec![b'x'; 1000]);
        req(
            &volumes,
            &root,
            10 * ENTRY,
            "write",
            vec![s("a"), big.clone()],
        )
        .unwrap();
        req(
            &volumes,
            &root,
            10 * ENTRY,
            "write",
            vec![s("b"), big.clone()],
        )
        .unwrap();
        // The config shrank the capacity below what the disc holds.
        let cap = ENTRY + 1200;
        let over = (
            "PermissionError".to_string(),
            "the disc is over its capacity. Delete files to free space".to_string(),
        );
        assert_eq!(
            req(
                &volumes,
                &root,
                cap,
                "write",
                vec![s("a"), Value::Bytes(vec![])]
            ),
            Err(over.clone())
        );
        assert_eq!(
            req(&volumes, &root, cap, "mkdir", vec![s("d")]),
            Err(over.clone())
        );
        assert_eq!(
            req(&volumes, &root, cap, "rename", vec![s("a"), s("c")]),
            Err(over)
        );
        req(&volumes, &root, cap, "read", vec![s("a"), Value::Int(1000)]).unwrap();
        req(&volumes, &root, cap, "delete", vec![s("b")]).unwrap();
        req(
            &volumes,
            &root,
            cap,
            "write",
            vec![s("a"), Value::Bytes(vec![1])],
        )
        .unwrap();
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn read_only_volumes_refuse_changes() {
        let volumes = Volumes::default();
        let root = temp_root("rom-disc");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("hello.py"), "print(1)\n").unwrap();
        let ro = |op: &str, args: Vec<Value>| {
            let mut items = vec![
                s(root.to_str().unwrap()),
                Value::Int(1 << 20),
                Value::Bool(true),
                Value::Bool(false),
                s(op),
            ];
            items.extend(args);
            request(&volumes, &Value::List(items))
        };
        assert!(ro("read", vec![s("hello.py"), Value::Int(100)]).is_ok());
        for (op, args) in [
            ("write", vec![s("x"), Value::Bytes(vec![])]),
            ("mkdir", vec![s("d")]),
            ("delete", vec![s("hello.py")]),
            ("rename", vec![s("hello.py"), s("b.py")]),
        ] {
            assert_eq!(ro(op, args).unwrap_err().0, "PermissionError", "{op}");
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_computers_files_show_the_rom_read_only() {
        let volumes = Volumes::default();
        let root = temp_root("with-rom");
        std::fs::create_dir_all(root.join("rom")).unwrap();
        std::fs::write(root.join("rom/hidden.py"), "x").unwrap();
        std::fs::write(root.join("main.py"), "print(1)\n").unwrap();
        let computer = |op: &str, args: Vec<Value>| {
            let mut items = vec![
                s(root.to_str().unwrap()),
                Value::Int(1 << 20),
                Value::Bool(false),
                Value::Bool(true),
                s(op),
            ];
            items.extend(args);
            request(&volumes, &Value::List(items))
        };
        let (tree, ..) = computer("tree", vec![Value::Int(10_000)]).unwrap();
        let Value::List(parts) = tree else { panic!() };
        let Value::List(entries) = &parts[0] else {
            panic!()
        };
        let paths: Vec<&str> = entries
            .iter()
            .map(|e| match e {
                Value::List(f) => f[0].as_str().unwrap(),
                _ => panic!(),
            })
            .collect();
        // The ROM, as programs see it, in place of the disk's own "rom", in name order.
        let at = |p: &str| paths.iter().position(|x| *x == p).unwrap();
        assert!(at("/main.py") < at("/rom"));
        assert!(at("/rom") < at("/rom/boot.py") && at("/rom/boot.py") < at("/rom/lib"));
        assert!(at("/rom/lib") < at("/rom/lib/events.py"));
        assert!(at("/rom/programs/terminal.py") > at("/rom/programs"));
        assert!(!paths.contains(&"/rom/hidden.py"), "{paths:?}");
        let (boot, ..) = computer("read", vec![s("/rom/boot.py"), Value::Int(1 << 16)]).unwrap();
        assert!(matches!(boot, Value::Bytes(b) if !b.is_empty()));
        for (op, args) in [
            ("write", vec![s("/rom/boot.py"), Value::Bytes(vec![])]),
            ("delete", vec![s("/rom/lib")]),
            ("rename", vec![s("/rom/boot.py"), s("/boot.py")]),
        ] {
            assert!(computer(op, args).is_err(), "{op}");
        }
        // The computer's own files are writable as ever.
        computer("write", vec![s("/main.py"), Value::Bytes(b"x".to_vec())]).unwrap();
        // A truncated tree stops at the limit.
        let (tree, ..) = computer("tree", vec![Value::Int(3)]).unwrap();
        let Value::List(parts) = tree else { panic!() };
        assert!(matches!(&parts[0], Value::List(e) if e.len() == 3));
        assert_eq!(parts[1], Value::Bool(true));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn hostile_requests_are_refused() {
        let volumes = Volumes::default();
        let root = temp_root("hostile");
        let cap = 100 * ENTRY;
        // Paths can't leave the volume: ".." stops at its root.
        req(
            &volumes,
            &root,
            cap,
            "write",
            vec![s("../../../escape"), Value::Bytes(vec![1])],
        )
        .unwrap();
        assert!(root.join("escape").is_file());
        for bad in [
            "a\0b",
            "con.txt",
            "a:b",
            "x/aux",
            "trailing.",
            &"n".repeat(256),
        ] {
            let err = req(
                &volumes,
                &root,
                cap,
                "write",
                vec![s(bad), Value::Bytes(vec![])],
            )
            .unwrap_err();
            assert_eq!(err.0, "ValueError", "{bad:?}");
        }
        assert_eq!(
            req(&volumes, &root, cap, "delete", vec![s("/")])
                .unwrap_err()
                .0,
            "ValueError"
        );
        assert_eq!(
            req(
                &volumes,
                &root,
                cap,
                "write",
                vec![s("/"), Value::Bytes(vec![])]
            )
            .unwrap_err()
            .0,
            "OSError"
        );
        // Malformed requests: wrong shapes, types, ops, and relative or negative roots.
        let malformed = (
            "ValueError".to_string(),
            "malformed files request".to_string(),
        );
        assert_eq!(request(&volumes, &Value::Int(3)), Err(malformed.clone()));
        assert_eq!(
            request(&volumes, &Value::List(vec![])),
            Err(malformed.clone())
        );
        assert_eq!(
            req(&volumes, &root, cap, "format", vec![]),
            Err(malformed.clone())
        );
        assert_eq!(
            req(&volumes, &root, cap, "write", vec![s("a"), s("not bytes")]),
            Err(malformed.clone())
        );
        assert_eq!(
            req(&volumes, &root, cap, "read", vec![s("a")]),
            Err(malformed.clone())
        );
        assert_eq!(
            req(&volumes, &root, cap, "tree", vec![Value::Int(-1)]),
            Err(malformed.clone())
        );
        assert_eq!(
            req(&volumes, &root, -1, "usage", vec![]),
            Err(malformed.clone())
        );
        assert_eq!(
            req(&volumes, Path::new("relative/dir"), cap, "usage", vec![]),
            Err(malformed)
        );
        // Reads are capped, and the cap is checked before reading.
        req(
            &volumes,
            &root,
            cap,
            "write",
            vec![s("big"), Value::Bytes(vec![0; 2000])],
        )
        .unwrap();
        let err = req(
            &volumes,
            &root,
            cap,
            "read",
            vec![s("big"), Value::Int(1999)],
        )
        .unwrap_err();
        assert_eq!(err.0, "ValueError");
        // The tree is capped too, and says when it was cut short.
        for i in 0..10 {
            req(
                &volumes,
                &root,
                cap,
                "write",
                vec![s(&format!("f{i}")), Value::Bytes(vec![])],
            )
            .unwrap();
        }
        let (tree, ..) = req(&volumes, &root, cap, "tree", vec![Value::Int(4)]).unwrap();
        let Value::List(parts) = tree else { panic!() };
        assert!(matches!(&parts[0], Value::List(e) if e.len() == 4));
        assert_eq!(parts[1], Value::Bool(true));
        // So is the size of what it lists. Paths stay short enough for any host.
        let name = "n".repeat(100);
        for i in 0..2100 {
            let path = format!("/many/{name}{i}");
            req(
                &volumes,
                &root,
                cap * 100,
                "write",
                vec![s(&path), Value::Bytes(vec![])],
            )
            .unwrap();
        }
        let (tree, ..) = req(&volumes, &root, cap * 100, "tree", vec![Value::Int(4096)]).unwrap();
        assert!(tree.encode().len() < MAX_TREE_BYTES + 4096);
        let Value::List(parts) = tree else { panic!() };
        assert!(matches!(&parts[0], Value::List(e) if e.len() < 2100));
        assert_eq!(parts[1], Value::Bool(true));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn symbolic_links_on_the_host_are_neither_followed_nor_listed() {
        let volumes = Volumes::default();
        let root = temp_root("symlink");
        std::fs::create_dir_all(&root).unwrap();
        std::os::unix::fs::symlink(std::env::temp_dir(), root.join("out")).unwrap();
        let cap = 100 * ENTRY;
        let err = req(
            &volumes,
            &root,
            cap,
            "read",
            vec![s("out/x"), Value::Int(10)],
        )
        .unwrap_err();
        assert_eq!(err.0, "ValueError");
        let (tree, ..) = req(&volumes, &root, cap, "tree", vec![Value::Int(10)]).unwrap();
        assert_eq!(
            tree,
            Value::List(vec![Value::List(vec![]), Value::Bool(false)])
        );
        std::fs::remove_dir_all(root).unwrap();
    }
}
