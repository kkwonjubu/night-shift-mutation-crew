//! Remove the files tests leave behind in a cargo-mutants copy of the sources.
//!
//! cargo-mutants makes one copy of the sources per job and restores only the file it mutated
//! between two mutants, so a test that writes into the package directory changes what every
//! later test in that copy sees. `ns measure` hands this module an empty directory in
//! `NS_SWEEP_DIR`: the first guard run in a copy records the copy's files, and every later run
//! deletes the files that are not in that record.

use anyhow::{ensure, Context, Result};
use std::{
    collections::HashSet,
    ffi::{OsStr, OsString},
    fs,
    io::{ErrorKind, Write},
    os::unix::ffi::OsStrExt,
    path::{Path, PathBuf},
};

/// The variable naming the guard's own state directory; `ns measure` sets it.
pub const DIR_VARIABLE: &str = "NS_SWEEP_DIR";
/// The file inside that directory that lists each removed file, one line each.
pub const REMOVED_LOG: &str = "removed.log";
const COPY_PREFIX: &[u8] = b"cargo-mutants-";
const TARGET: &[u8] = b"target";
const OUTPUT_PREFIX: &[u8] = b"mutants.out";

/// True for the guard's own state variable, which the program it starts must not see.
pub fn is_variable(name: &OsStr) -> bool {
    name == OsStr::new(DIR_VARIABLE)
}

/// The nearest ancestor of `start`, `start` included, that is a cargo-mutants copy.
pub fn find_root(start: &Path) -> Option<PathBuf> {
    start
        .ancestors()
        .find(|dir| {
            dir.file_name()
                .is_some_and(|name| name.as_bytes().starts_with(COPY_PREFIX))
        })
        .map(Path::to_path_buf)
}

/// How many files the guard removed, as the state directory's log records them.
pub fn removed_files(dir: &Path) -> Result<usize> {
    let log = dir.join(REMOVED_LOG);
    match fs::read(&log) {
        Ok(bytes) => Ok(bytes.iter().filter(|byte| **byte == b'\n').count()),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(0),
        Err(error) => Err(error).with_context(|| format!("reading {}", log.display())),
    }
}

/// The sweep one guard run performs, when a copy and a state directory both apply.
pub struct Sweep {
    root: PathBuf,
    state: PathBuf,
    log: PathBuf,
}

impl Sweep {
    /// The sweep for the current directory, or `None` without `NS_SWEEP_DIR` or a copy.
    pub fn discover() -> Result<Option<Self>> {
        let Some(dir) = std::env::var_os(DIR_VARIABLE) else {
            return Ok(None);
        };
        let Ok(current) = std::env::current_dir() else {
            return Ok(None);
        };
        let Some(root) = find_root(&current) else {
            return Ok(None);
        };
        let Some(name) = root.file_name().map(OsStr::to_owned) else {
            return Ok(None);
        };
        let dir = PathBuf::from(dir);
        Ok(Some(Self {
            state: dir.join(name),
            log: dir.join(REMOVED_LOG),
            root,
        }))
    }

    /// Record the copy's files the first time, and delete what is not recorded every other time.
    pub fn before(&self) -> Result<()> {
        if self.state.exists() {
            return self.remove_unlisted();
        }
        self.record()
    }

    /// Delete the files the program left behind.
    pub fn after(&self) -> Result<()> {
        self.remove_unlisted()
    }

    fn record(&self) -> Result<()> {
        let mut bytes = Vec::new();
        for relative in list_files(&self.root)? {
            let path = relative.as_os_str().as_bytes();
            bytes.extend_from_slice(&(path.len() as u64).to_le_bytes());
            bytes.extend_from_slice(path);
        }
        let temp = self.temporary_path();
        fs::write(&temp, bytes).with_context(|| format!("writing {}", temp.display()))?;
        fs::rename(&temp, &self.state)
            .with_context(|| format!("renaming {} to {}", temp.display(), self.state.display()))
    }

    fn remove_unlisted(&self) -> Result<()> {
        let listed: HashSet<PathBuf> = read_list(&self.state)?.into_iter().collect();
        for relative in list_files(&self.root)? {
            if listed.contains(&relative) {
                continue;
            }
            remove_file(&self.root, &relative, &self.log)?;
        }
        Ok(())
    }

    /// The state file's sibling that is written first, so a killed guard leaves no half list.
    fn temporary_path(&self) -> PathBuf {
        let mut name: OsString = self.state.clone().into_os_string();
        name.push(format!(".{}.tmp", std::process::id()));
        PathBuf::from(name)
    }
}

/// Remove one unlisted file; directories and other kinds of entry stay in place.
fn remove_file(root: &Path, relative: &Path, log: &Path) -> Result<()> {
    let path = root.join(relative);
    let kind = fs::symlink_metadata(&path)
        .with_context(|| format!("reading {}", path.display()))?
        .file_type();
    if !(kind.is_file() || kind.is_symlink()) {
        return Ok(());
    }
    fs::remove_file(&path).with_context(|| format!("removing {}", path.display()))?;
    append_log(log, relative)
}

/// One line per removed file, with line breaks escaped so a file name cannot split a line.
fn append_log(log: &Path, relative: &Path) -> Result<()> {
    let mut line = Vec::new();
    for &byte in relative.as_os_str().as_bytes() {
        match byte {
            b'\n' => line.extend_from_slice(b"\\n"),
            b'\r' => line.extend_from_slice(b"\\r"),
            b'\\' => line.extend_from_slice(b"\\\\"),
            _ => line.push(byte),
        }
    }
    line.push(b'\n');
    let mut file = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(log)
        .with_context(|| format!("opening {}", log.display()))?;
    file.write_all(&line)
        .with_context(|| format!("writing {}", log.display()))
}

/// Every regular file and symbolic link inside `root`, as paths relative to it.
fn list_files(root: &Path) -> Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    let mut pending = vec![root.to_path_buf()];
    while let Some(dir) = pending.pop() {
        for entry in fs::read_dir(&dir).with_context(|| format!("reading {}", dir.display()))? {
            let entry = entry.with_context(|| format!("reading {}", dir.display()))?;
            let path = entry.path();
            let kind = entry
                .file_type()
                .with_context(|| format!("reading {}", path.display()))?;
            if kind.is_dir() {
                if !is_skipped(root, &dir, &path) {
                    pending.push(path);
                }
            } else if kind.is_file() || kind.is_symlink() {
                files.push(relative(root, &path)?);
            }
        }
    }
    files.sort();
    Ok(files)
}

fn relative(root: &Path, path: &Path) -> Result<PathBuf> {
    path.strip_prefix(root)
        .map(Path::to_path_buf)
        .with_context(|| format!("{} is not inside {}", path.display(), root.display()))
}

/// The root's `target` and `mutants.out*` directories belong to cargo-mutants.
fn is_skipped(root: &Path, dir: &Path, path: &Path) -> bool {
    if dir != root {
        return false;
    }
    let Some(name) = path.file_name() else {
        return false;
    };
    let name = name.as_bytes();
    name == TARGET || name.starts_with(OUTPUT_PREFIX)
}

/// Read back a recorded list; each entry is its length in eight little-endian bytes then its
/// path bytes, so names that are not UTF-8 or that hold line breaks survive unchanged.
fn read_list(state: &Path) -> Result<Vec<PathBuf>> {
    let bytes = fs::read(state).with_context(|| format!("reading {}", state.display()))?;
    let mut files = Vec::new();
    let mut rest = &bytes[..];
    while !rest.is_empty() {
        ensure!(
            rest.len() >= 8,
            "truncated file list in {}",
            state.display()
        );
        let mut length = [0u8; 8];
        length.copy_from_slice(&rest[..8]);
        let length = u64::from_le_bytes(length) as usize;
        ensure!(
            rest.len() >= 8 + length,
            "truncated file list in {}",
            state.display()
        );
        files.push(PathBuf::from(OsStr::from_bytes(&rest[8..8 + length])));
        rest = &rest[8 + length..];
    }
    Ok(files)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_nearest_copy_around_a_directory() {
        let root = Path::new("/tmp/cargo-mutants-xh-abc.tmp");
        assert_eq!(find_root(&root.join("crates/ns")), Some(root.to_path_buf()));
        assert_eq!(find_root(root), Some(root.to_path_buf()));
        assert_eq!(find_root(Path::new("/tmp/ns-work/copy")), None);
    }

    #[test]
    fn skips_the_copy_target_and_output_directories() {
        let root = Path::new("/tmp/copy");
        assert!(is_skipped(root, root, &root.join("target")));
        assert!(is_skipped(root, root, &root.join("mutants.out.old")));
        assert!(!is_skipped(root, root, &root.join("src")));
        assert!(!is_skipped(
            root,
            &root.join("src"),
            &root.join("src/target")
        ));
    }

    #[test]
    fn reads_back_a_recorded_list() {
        let dir = std::env::temp_dir().join(format!("ns-sweep-unit-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let state = dir.join("copy");
        let expected = [b"a.txt".as_slice(), b"src/b\nc.rs".as_slice()];
        let mut record = Vec::new();
        for path in expected {
            record.extend_from_slice(&(path.len() as u64).to_le_bytes());
            record.extend_from_slice(path);
        }
        fs::write(&state, record).unwrap();
        let files = read_list(&state).unwrap();
        assert_eq!(files.len(), expected.len());
        for (file, raw) in files.iter().zip(expected) {
            assert_eq!(file, &PathBuf::from(OsStr::from_bytes(raw)));
        }
        assert_eq!(removed_files(&dir).unwrap(), 0);
        fs::remove_dir_all(dir).unwrap();
    }
}
