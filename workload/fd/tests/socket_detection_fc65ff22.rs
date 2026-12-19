#![cfg(unix)]

use std::fs;
use std::os::unix::net::UnixListener;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

/// A live Unix domain socket is reported as `--type socket`, not as a file or directory.
#[test]
fn test_type_socket_fc65ff22() {
    struct TempDir(PathBuf);

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    static NEXT_ID: AtomicUsize = AtomicUsize::new(0);

    // Keep the bind path short enough for SUN_LEN even when the absolute
    // workspace path (or TMPDIR) is long.
    let rel_dir = PathBuf::from(format!(
        ".fd-type-socket-test-{}-{}",
        std::process::id(),
        NEXT_ID.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir_all(&rel_dir).expect("failed to create test directory");
    let _guard = TempDir(rel_dir.clone());

    let socket_path = rel_dir.join("s");
    let _listener = UnixListener::bind(&socket_path).expect("failed to bind a Unix domain socket");
    fs::write(rel_dir.join("plain.txt"), b"contents").expect("failed to create file");
    fs::create_dir(rel_dir.join("subdir")).expect("failed to create directory");

    let abs_dir = fs::canonicalize(&rel_dir).expect("canonical test directory");
    let run_fd = |args: &[&str]| -> String {
        let output = Command::new(env!("CARGO_BIN_EXE_fd"))
            .current_dir(&abs_dir)
            .env("LS_COLORS", "")
            .arg("--no-global-ignore-file")
            .args(args)
            .output()
            .expect("failed to run fd");
        assert!(
            output.status.success(),
            "fd {args:?} failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout).expect("fd output is UTF-8")
    };

    assert_eq!(run_fd(&["--type", "socket"]), "s\n");
    assert_eq!(run_fd(&["--type", "f"]), "plain.txt\n");
    assert_eq!(run_fd(&["--type", "d"]), "subdir/\n");
}
