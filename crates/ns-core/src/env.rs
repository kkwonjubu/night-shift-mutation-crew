use anyhow::{bail, Context, Result};
use std::{
    env, fs,
    path::{Component, Path, PathBuf},
    process::Command,
};

// Resolve existing ancestors before creating anything, including symlinks.
fn resolved(path: &Path) -> Result<PathBuf> {
    let absolute = if path.is_absolute() {
        path.to_owned()
    } else {
        env::current_dir()?.join(path)
    };
    let mut result = PathBuf::new();
    for component in absolute.components() {
        match component {
            Component::Prefix(_) | Component::RootDir | Component::Normal(_) => {
                result.push(component.as_os_str());
                if result.exists() {
                    result = fs::canonicalize(&result)?;
                }
            }
            Component::CurDir => {}
            Component::ParentDir => {
                result.pop();
            }
        }
    }
    Ok(result)
}
fn repository(path: &Path) -> Option<PathBuf> {
    let o = Command::new("git")
        .args(["rev-parse", "--show-toplevel"])
        .current_dir(path)
        .output()
        .ok()?;
    if !o.status.success() {
        return None;
    }
    fs::canonicalize(String::from_utf8(o.stdout).ok()?.trim()).ok()
}
/// Uses the current directory as the work copy; use `tmp_dir_for_workdir` when it differs.
pub fn tmp_dir(run_id: &str) -> Result<PathBuf> {
    tmp_dir_for_workdir(run_id, &env::current_dir()?)
}
pub fn tmp_dir_for_workdir(run_id: &str, workdir: &Path) -> Result<PathBuf> {
    if run_id.is_empty()
        || Path::new(run_id)
            .components()
            .any(|c| !matches!(c, Component::Normal(_)))
    {
        bail!("invalid run id");
    }
    let root = match env::var_os("NS_TMP_ROOT") {
        Some(v) => PathBuf::from(v),
        None => PathBuf::from(env::var_os("HOME").context("HOME not set")?).join("nightshift/tmp"),
    };
    create_tmp(&root, run_id, workdir)
}
fn create_tmp(root: &Path, run_id: &str, workdir: &Path) -> Result<PathBuf> {
    let target = resolved(&root.join(run_id))?;
    let work = resolved(workdir)?;
    if target.starts_with(&work)
        || repository(workdir).is_some_and(|p| target.starts_with(p))
        || repository(&env::current_dir()?).is_some_and(|p| target.starts_with(p))
    {
        bail!("temporary directory must be outside repository and work copy");
    }
    fs::create_dir_all(&target)?;
    Ok(target)
}
pub fn free_disk_gib(path: &Path) -> Result<f64> {
    let out = Command::new("df").arg("-Pk").arg(path).output()?;
    if !out.status.success() {
        bail!("df failed: {}", String::from_utf8_lossy(&out.stderr));
    }
    let text = std::str::from_utf8(&out.stdout)?;
    let line = text.lines().last().context("empty df output")?;
    let fields: Vec<_> = line.split_whitespace().collect();
    if fields.len() < 6 {
        bail!("invalid df output");
    }
    let available: f64 = fields[fields.len() - 3].parse()?;
    Ok(available / 1024.0 / 1024.0)
}
pub fn ensure_disk(path: &Path, min_gib: f64) -> Result<()> {
    let free = free_disk_gib(path)?;
    if free < min_gib {
        bail!("insufficient disk space: {free:.2} GiB available, {min_gib:.2} required");
    }
    Ok(())
}
pub const DEFAULT_MIN_GIB: f64 = 5.0;
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn creates_external_work_directory_and_checks_disk() {
        let root = tempfile::tempdir().unwrap();
        let workdir = env::current_dir().unwrap();
        let created = create_tmp(root.path(), "run", &workdir).unwrap();
        assert_eq!(created, fs::canonicalize(root.path()).unwrap().join("run"));
        assert!(created.is_dir());
        assert!(free_disk_gib(&created).unwrap() >= 0.0);
        assert!(ensure_disk(&created, 0.0).is_ok());
        assert!(ensure_disk(&created, f64::MAX).is_err());
    }
    #[test]
    fn reject_inside_repo() {
        let t = tempfile::tempdir().unwrap();
        assert!(Command::new("git")
            .args(["init", "-q"])
            .current_dir(t.path())
            .status()
            .unwrap()
            .success());
        assert!(create_tmp(&t.path().join("tmp"), "run", t.path()).is_err());
        assert!(!t.path().join("tmp").exists());
        assert!(tmp_dir_for_workdir(t.path().to_str().unwrap(), t.path()).is_err());
        assert!(resolved(&t.path().join("missing/../inside"))
            .unwrap()
            .starts_with(fs::canonicalize(t.path()).unwrap()));
    }
}
