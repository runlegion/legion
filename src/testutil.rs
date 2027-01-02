use crate::db::Database;
use crate::search::SearchIndex;

/// Create a Database and SearchIndex backed by a single temporary directory.
///
/// Returns both handles and the TempDir. The TempDir must outlive the
/// handles to keep the underlying files accessible.
pub fn test_storage() -> (Database, SearchIndex, tempfile::TempDir) {
    let dir = tempfile::tempdir().expect("failed to create tempdir");
    let db = Database::open(&dir.path().join("test.db")).expect("failed to open database");
    let index = SearchIndex::open(&dir.path().join("index")).expect("failed to open search index");
    (db, index, dir)
}

/// Set in a re-run of this test binary that plays a polluted parent (#1566);
/// its value is the kind of spawn to make.
#[cfg(unix)]
const POLLUTED_CHILD_ENV: &str = "LEGION_TEST_POLLUTED_SPAWN";

/// The kind of spawn to make and the directory to work in, when this process
/// is the re-run [`env_under_polluted_parent`] started; `None` in a normal run.
#[cfg(unix)]
pub fn polluted_child() -> Option<(String, std::path::PathBuf)> {
    let kind = std::env::var(POLLUTED_CHILD_ENV).ok()?;
    let dir = std::env::var_os("LEGION_DATA_DIR").expect("data dir");
    Some((kind, dir.into()))
}

/// Wait for the stand-in `claude`, run in `ran_in`, to write its environment
/// down, and keep that for [`env_under_polluted_parent`] to read.
#[cfg(unix)]
pub fn keep_env_dump(ran_in: &std::path::Path, dir: &std::path::Path) {
    let dump = ran_in.join("env.out");
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while !dump.exists() && std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    std::fs::rename(&dump, dir.join("result")).expect("the stand-in wrote its env");
}

/// Re-run the test `child_test` in a process whose environment holds another
/// session's variables, and return the `LEGION_*` and `CLAUDE*` variables that
/// reached what it spawned. That is a stand-in `claude`, on `PATH` and in the
/// working directory, which writes down its environment and then waits on its
/// terminal, so a prompt paste has a reader.
#[cfg(unix)]
pub fn env_under_polluted_parent(
    child_test: &str,
    kind: &str,
) -> std::collections::HashMap<String, String> {
    use std::os::unix::fs::PermissionsExt;

    let dir = tempfile::tempdir().expect("tempdir");
    let claude = dir.path().join("claude");
    std::fs::write(
        &claude,
        "#!/bin/sh\nenv > env.part && mv env.part env.out\nexec cat >/dev/null\n",
    )
    .expect("write claude");
    std::fs::set_permissions(&claude, std::fs::Permissions::from_mode(0o755)).expect("chmod");

    let out = std::process::Command::new(std::env::current_exe().expect("exe"))
        .args([child_test, "--exact", "--nocapture"])
        .current_dir(dir.path())
        .env_clear()
        .env("HOME", dir.path())
        .env(POLLUTED_CHILD_ENV, kind)
        .env("PATH", format!("{}:/usr/bin:/bin", dir.path().display()))
        .env("LEGION_DATA_DIR", dir.path())
        .env("LEGION_REPO", "edi")
        .env("LEGION_SELF_HEAL", "0")
        .env("LEGION_WAKE_ATTEMPT_ID", "another-attempt")
        .env("LEGION_SPAWN_SOURCE", "another-source")
        .env("LEGION_SKIP_STOP_BLOCK", "1")
        .env("LEGION_BYPASS_GREP", "1")
        .env("CLAUDECODE", "1")
        .env("CLAUDE_CODE_SESSION_ID", "another-session")
        .env("CLAUDE_CODE_ENABLE_AUTO_MODE", "1")
        .env("CLAUDE_CODE_MESSAGING_SOCKET", "/another/socket")
        .env("CLAUDE_CODE_MESSAGING_TOKEN", "another-token")
        .env("CLAUDE_CONFIG_DIR", "/operator/config")
        .output()
        .expect("run child");
    assert!(
        out.status.success(),
        "{child_test} {kind}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    std::fs::read_to_string(dir.path().join("result"))
        .expect("env dump")
        .lines()
        .filter_map(|line| line.split_once('='))
        .filter(|(name, _)| name.starts_with("LEGION_") || name.starts_with("CLAUDE"))
        .filter(|(name, _)| ![POLLUTED_CHILD_ENV, "LEGION_DATA_DIR"].contains(name))
        .map(|(name, value)| (name.to_string(), value.to_string()))
        .collect()
}

/// The variables a test expects [`env_under_polluted_parent`] to return.
#[cfg(unix)]
pub fn vars(pairs: &[(&str, &str)]) -> std::collections::HashMap<String, String> {
    pairs
        .iter()
        .map(|(name, value)| ((*name).to_string(), (*value).to_string()))
        .collect()
}
