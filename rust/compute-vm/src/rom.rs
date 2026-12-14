//! The read-only ROM, mounted at `/rom` on every computer: the boot script, the shell and
//! its programs (`programs/`), and the standard library modules (`lib/`). The files live in
//! `rust/compute-vm/rom/` and are embedded at build time.

include!(concat!(env!("OUT_DIR"), "/rom_files.rs"));

/// The contents of the ROM file at `rel` (relative to `/rom`).
pub fn file(rel: &str) -> Option<&'static str> {
    FILES
        .binary_search_by(|(p, _)| (*p).cmp(rel))
        .ok()
        .map(|i| FILES[i].1)
}

pub fn is_file(rel: &str) -> bool {
    file(rel).is_some()
}

/// Whether `rel` is a directory: the ROM root, or a prefix of some file's path.
pub fn is_dir(rel: &str) -> bool {
    rel.is_empty() || FILES.iter().any(|(p, _)| is_under(p, rel))
}

fn is_under(path: &str, dir: &str) -> bool {
    dir.is_empty()
        || (path.len() > dir.len() && path.starts_with(dir) && path.as_bytes()[dir.len()] == b'/')
}

/// The names directly inside directory `rel`, sorted.
pub fn list(rel: &str) -> Vec<String> {
    let skip = if rel.is_empty() { 0 } else { rel.len() + 1 };
    let mut names: Vec<String> = FILES
        .iter()
        .filter(|(p, _)| is_under(p, rel))
        .map(|(p, _)| p[skip..].split('/').next().unwrap().to_string())
        .collect();
    names.sort();
    names.dedup();
    names
}

/// Every file under directory `rel`, with its path relative to `rel`.
pub fn files_under(rel: &str) -> Vec<(String, &'static str)> {
    let skip = if rel.is_empty() { 0 } else { rel.len() + 1 };
    FILES
        .iter()
        .filter(|(p, _)| is_under(p, rel))
        .map(|(p, data)| (p[skip..].to_string(), *data))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sorted_and_listable() {
        assert!(FILES.windows(2).all(|w| w[0].0 < w[1].0));
        assert!(is_file("boot.py"));
        assert!(is_dir("") && !is_dir("boot.py") && !is_file("nope"));
        assert!(list("").contains(&"boot.py".to_string()));
        assert_eq!(files_under("").len(), FILES.len());
    }

    /// `devices._classes` names a class by device type, so that only the classes a program
    /// meets are built. It must name every class with a `_type`, under that type.
    #[test]
    fn the_device_class_table_matches_the_classes() {
        let source = file("lib/devices.py").unwrap();
        let mut types = Vec::new();
        let mut class = "";
        for line in source.lines() {
            if let Some(rest) = line.strip_prefix("class ") {
                class = rest.split(['(', ':']).next().unwrap();
            } else if let Some(t) = line.strip_prefix("    _type = \"") {
                types.push((t.trim_end_matches('"').to_string(), class.to_string()));
            }
        }
        let start = source.find("_classes = {").unwrap() + "_classes = {".len();
        let table = &source[start..start + source[start..].find('}').unwrap()];
        let mut entries: Vec<(String, String)> = table
            .split(',')
            .map(|entry| {
                let mut parts = entry
                    .split(':')
                    .map(|s| s.trim().trim_matches('"').to_string());
                (parts.next().unwrap(), parts.next().unwrap())
            })
            .collect();
        types.sort();
        entries.sort();
        assert_eq!(entries, types);
    }
}
