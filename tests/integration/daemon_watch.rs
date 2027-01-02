//! Integration tests: daemon spawn lifecycle and watch config CRUD.

use crate::common::*;

/// Verify `legion daemon-spawn` is idempotent: when a live daemon PID is
/// already recorded, a second spawn detects it and prints "already running"
/// instead of forking a duplicate.
///
/// The test writes the current test-process PID into `daemon.pid` before
/// calling `daemon-spawn`. The test process is guaranteed alive for the
/// duration of the test, so `is_process_alive` will return true and the
/// spawn path is correctly skipped. This isolates the idempotency check
/// from the question of whether a real daemon child would survive startup
/// in a CI environment (port conflicts, missing watch.toml, etc.), which
/// is a separate concern and not what this test is guarding.
///
/// Unix-only: `is_process_alive` uses `kill -0` on Unix and returns `false`
/// unconditionally on Windows (there is no portable equivalent), so this
/// idempotency path cannot be exercised on Windows. The entire daemon
/// auto-spawn feature is Unix-targeted anyway -- `setup-binary.sh` is bash
/// and the log paths (`~/Library/Logs`, `$XDG_STATE_HOME`) are Unix-only.
#[cfg(unix)]
#[test]
fn daemon_auto_spawn_is_idempotent() {
    let data_dir = tempfile::tempdir().unwrap();
    let pid_file = data_dir.path().join("daemon.pid");

    // Pre-populate daemon.pid with this test process's own PID. The test
    // process is definitionally alive while this runs, so is_process_alive
    // will return true when daemon-spawn checks it.
    let test_pid = std::process::id();
    std::fs::write(&pid_file, test_pid.to_string()).unwrap();

    let stderr = run_ok_stderr(legion_cmd(data_dir.path()).args(["daemon-spawn"]));
    assert!(
        stderr.contains("already running"),
        "expected 'already running' message, got: {stderr}"
    );

    // The PID file must be unchanged -- daemon-spawn should not overwrite
    // a live PID with a fresh spawn.
    let after = std::fs::read_to_string(&pid_file).unwrap();
    assert_eq!(
        after.trim(),
        test_pid.to_string(),
        "daemon-spawn must not overwrite a live PID file"
    );
}

/// Verify `legion daemon-spawn` clears a stale PID file (one whose recorded
/// PID is no longer alive) before attempting a fresh spawn. This is the
/// recovery path for the "daemon crashed, left its PID file behind" case.
///
/// The test writes an unlikely-to-be-in-use PID into `daemon.pid`, then
/// invokes `daemon-spawn`. Because the PID is not alive, the function must
/// remove the stale file and proceed to spawn. We do not assert anything
/// about whether the spawned child survives -- that is a separate concern.
/// We only assert that the stale PID was cleared (file was either removed
/// or overwritten with a different PID) and the command exited zero.
///
/// Unix-only for the same reason as `daemon_auto_spawn_is_idempotent`: the
/// feature uses Unix-only process semantics and shell plumbing, and this
/// test shells out via `kill` for cleanup. See the doc comment on that
/// test for the full rationale.
#[cfg(unix)]
#[test]
fn daemon_auto_spawn_clears_stale_pid() {
    let data_dir = tempfile::tempdir().unwrap();
    let pid_file = data_dir.path().join("daemon.pid");

    // Use a free ephemeral port rather than the default 3131. The #599 port
    // preflight now refuses to spawn onto an occupied port, and a dev box
    // commonly already runs a daemon on 3131 -- binding port 0 and dropping the
    // listener hands us a port that is free at this instant so the spawn path
    // (and the stale-pid clearing it exercises) is what gets tested, not the
    // collision guard.
    // Bind 0.0.0.0:0 to mirror the production `port_available` probe exactly.
    let port = std::net::TcpListener::bind(("0.0.0.0", 0))
        .unwrap()
        .local_addr()
        .unwrap()
        .port();

    // Write a stale PID: use 2^31 - 1, the maximum valid POSIX PID, which is
    // almost never a live process on any real system.
    let stale_pid: u32 = (i32::MAX) as u32;
    std::fs::write(&pid_file, stale_pid.to_string()).unwrap();

    run_ok(legion_cmd(data_dir.path()).args(["daemon-spawn", "--port", &port.to_string()]));

    // The stale PID must be gone. Either the file was removed during the
    // stale-cleanup step, or it was overwritten with a new child PID. Either
    // way, the stale value must not still be there.
    if pid_file.exists() {
        let after = std::fs::read_to_string(&pid_file).unwrap();
        assert_ne!(
            after.trim(),
            stale_pid.to_string(),
            "stale PID must be cleared or replaced"
        );

        // Best-effort cleanup: if a real daemon child was spawned, try to
        // kill it so we do not leave orphans behind after the test.
        if let Ok(pid) = after.trim().parse::<i32>() {
            let _ = std::process::Command::new("kill")
                .arg(pid.to_string())
                .output();
        }
    }
}

/// `legion daemon-spawn` onto a port held by a foreign process must fail
/// loud BEFORE forking (#599/#602 port preflight): non-zero exit, an error
/// naming the holder, and no pidfile pointing at a corpse.
///
/// The unit test `daemon::tests::spawn_detached_refuses_when_port_held`
/// pins the function-level contract; this drives the same preflight through
/// the CLI surface so the wiring from `Commands::DaemonSpawn` cannot
/// regress to start-then-die.
#[test]
fn daemon_spawn_preflight_refuses_held_port() {
    let data_dir = tempfile::tempdir().unwrap();

    // Hold a port for the duration of the test -- this is the "foreign
    // process" the preflight must detect. Bind 127.0.0.1, the address the
    // daemon binds by default (#1463).
    let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = listener.local_addr().unwrap().port();

    let (_stdout, stderr) =
        run_fail(legion_cmd(data_dir.path()).args(["daemon-spawn", "--port", &port.to_string()]));
    assert!(
        stderr.contains("already held by"),
        "preflight must name the port holder, got: {stderr}"
    );
    assert!(
        !data_dir.path().join("daemon.pid").exists(),
        "preflight must refuse before forking -- no pidfile may be written"
    );

    drop(listener);
}

// -- legion watch add / remove / list -----------------------------------------

#[test]
fn watch_add_creates_entry() {
    let dir = tempfile::tempdir().unwrap();
    let workdir = tempfile::tempdir().unwrap();

    let stdout = run_ok(legion_cmd(dir.path()).args([
        "watch",
        "add",
        "--name",
        "rafters",
        workdir.path().to_str().unwrap(),
    ]));
    assert!(
        stdout.contains("added:"),
        "expected 'added:' in output: {stdout}"
    );
    assert!(
        stdout.contains("rafters"),
        "expected name in output: {stdout}"
    );
}

#[test]
fn watch_add_derives_name_from_path_basename() {
    let dir = tempfile::tempdir().unwrap();
    let workdir_parent = tempfile::tempdir().unwrap();
    let workdir = workdir_parent.path().join("my-project");
    std::fs::create_dir(&workdir).unwrap();

    let stdout = run_ok(legion_cmd(dir.path()).args(["watch", "add", workdir.to_str().unwrap()]));
    assert!(
        stdout.contains("my-project"),
        "expected derived name 'my-project' in output: {stdout}"
    );

    let listed_stdout = run_ok(legion_cmd(dir.path()).args(["watch", "list"]));
    assert!(
        listed_stdout.contains("my-project"),
        "expected 'my-project' in list output: {listed_stdout}"
    );
}

#[test]
fn watch_add_idempotent() {
    let dir = tempfile::tempdir().unwrap();
    let workdir = tempfile::tempdir().unwrap();

    run_ok(legion_cmd(dir.path()).args([
        "watch",
        "add",
        "--name",
        "rafters",
        workdir.path().to_str().unwrap(),
    ]));

    let stdout = run_ok(legion_cmd(dir.path()).args([
        "watch",
        "add",
        "--name",
        "rafters",
        workdir.path().to_str().unwrap(),
    ]));
    assert!(
        stdout.contains("already present"),
        "expected 'already present' for duplicate: {stdout}"
    );
}

#[test]
fn watch_add_with_agent_flag() {
    let dir = tempfile::tempdir().unwrap();
    let workdir = tempfile::tempdir().unwrap();

    let stdout = run_ok(legion_cmd(dir.path()).args([
        "watch",
        "add",
        "--name",
        "legion",
        "--agent",
        "my-agent",
        workdir.path().to_str().unwrap(),
    ]));
    assert!(
        stdout.contains("my-agent"),
        "expected agent name in output: {stdout}"
    );
}

#[test]
fn watch_list_shows_entries() {
    let dir = tempfile::tempdir().unwrap();
    let workdir = tempfile::tempdir().unwrap();

    // Empty list first.
    let stdout = run_ok(legion_cmd(dir.path()).args(["watch", "list"]));
    assert!(
        stdout.contains("no repos"),
        "empty list should say 'no repos': {stdout}"
    );

    // Add one entry.
    run_ok(legion_cmd(dir.path()).args([
        "watch",
        "add",
        "--name",
        "rafters",
        workdir.path().to_str().unwrap(),
    ]));

    let stdout = run_ok(legion_cmd(dir.path()).args(["watch", "list"]));
    assert!(
        stdout.contains("rafters"),
        "list should show 'rafters': {stdout}"
    );
}

#[test]
fn watch_remove_removes_entry() {
    let dir = tempfile::tempdir().unwrap();
    let workdir = tempfile::tempdir().unwrap();

    run_ok(legion_cmd(dir.path()).args([
        "watch",
        "add",
        "--name",
        "rafters",
        workdir.path().to_str().unwrap(),
    ]));

    let stdout = run_ok(legion_cmd(dir.path()).args(["watch", "remove", "rafters"]));
    assert!(
        stdout.contains("removed:"),
        "expected 'removed:' in output: {stdout}"
    );

    // Verify it is gone from list.
    let list_out = run_ok(legion_cmd(dir.path()).args(["watch", "list"]));
    assert!(
        !list_out.contains("rafters"),
        "entry should be gone after remove: {list_out}"
    );
}

#[test]
fn watch_remove_missing_entry_reports_not_found() {
    let dir = tempfile::tempdir().unwrap();

    let stdout = run_ok(legion_cmd(dir.path()).args(["watch", "remove", "nonexistent"]));
    assert!(
        stdout.contains("not found"),
        "expected 'not found' for unknown name: {stdout}"
    );
}

#[test]
fn watch_add_rejects_nonexistent_workdir() {
    let dir = tempfile::tempdir().unwrap();

    run_fail(legion_cmd(dir.path()).args([
        "watch",
        "add",
        "--name",
        "test",
        "/nonexistent/path/that/does/not/exist",
    ]));
}

/// #996: the interactive-session lock must be claimed on `resume`, not only on
/// cold start.
///
/// The bug this guards: the lock was written from `session-start.sh` under
/// `matcher: "startup"` alone, so a session begun with `claude --resume` never
/// wrote one. Watch could not see the live agent, spawned a duplicate into its
/// working tree, and killing that duplicate only freed the lock for the next
/// poll to spawn another. Two agents committed to one branch minutes apart.
///
/// This asserts wiring rather than behavior on purpose. The dispatch that picks
/// a matcher belongs to Claude Code, not to legion, so there is nothing of ours
/// to exercise -- but the regression is precisely a matcher that stops covering
/// a case, and that is a string in a manifest we own.
#[test]
fn session_lock_hook_fires_on_resume_not_only_startup() {
    let manifest = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("plugin/hooks/hooks.json"),
    )
    .expect("plugin/hooks/hooks.json is readable");

    let group = manifest
        .split("\"matcher\"")
        .find(|chunk| chunk.contains("session-lock.sh"))
        .expect("session-lock.sh must be wired under a SessionStart matcher");

    let matcher = group
        .split('"')
        .nth(1)
        .expect("the matcher value must be a string");

    assert!(
        matcher.contains("resume"),
        "the session lock must be claimed on resume; matcher was {matcher:?}"
    );
    assert!(
        matcher.contains("startup"),
        "and must still be claimed on cold start; matcher was {matcher:?}"
    );
}

/// The lock has exactly one owner. It used to be taken inline by
/// `session-start.sh`; leaving that call behind alongside the dedicated hook
/// would mean two scripts racing to write the same file, and would let someone
/// "fix" a future lock bug in the copy that is not wired for resume.
#[test]
fn session_start_hook_no_longer_claims_the_lock_itself() {
    let script = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("plugin/hooks/session-start.sh"),
    )
    .expect("plugin/hooks/session-start.sh is readable");

    assert!(
        !script.contains("watch session-start"),
        "session-start.sh must delegate the lock to session-lock.sh (#996)"
    );
}

/// Spawn a stand-in session running `script` under bash, with the real
/// session-lock hook and the real binary wired through the environment, feed
/// it the SessionStart JSON, and wait for `<data>/sessions/<repo>.session`.
/// Returns the stand-in child and the pid the lock recorded.
#[cfg(unix)]
fn run_session_lock_hook(
    data_dir: &std::path::Path,
    script: &str,
    env: &[(&str, &str)],
) -> (std::process::Child, u32) {
    use std::io::Write;
    use std::process::{Command, Stdio};

    let manifest = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let repo = "session-lock-pid-probe";
    let mut cmd = Command::new("bash");
    cmd.arg("-c")
        .arg(script)
        .env("LEGION_BIN", env!("CARGO_BIN_EXE_legion"))
        .env("CLAUDE_PLUGIN_ROOT", manifest.join("plugin"))
        .env("LEGION_DATA_DIR", data_dir)
        .env("LEGION_REPO", repo)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    for (k, v) in env {
        cmd.env(k, v);
    }
    let mut child = cmd.spawn().expect("spawn stand-in session");
    {
        let mut stdin = child.stdin.take().expect("stand-in stdin");
        let payload = format!(
            r#"{{"session_id":"t","cwd":"{}"}}"#,
            data_dir.to_string_lossy()
        );
        stdin
            .write_all(payload.as_bytes())
            .expect("write hook stdin");
    }

    let lock = data_dir.join("sessions").join(format!("{repo}.session"));
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    let recorded = loop {
        if let Some(pid) = std::fs::read_to_string(&lock)
            .ok()
            .and_then(|s| s.trim().parse::<u32>().ok())
        {
            break pid;
        }
        if std::time::Instant::now() > deadline {
            let _ = child.kill();
            let _ = child.wait();
            panic!("{} never appeared", lock.display());
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    };
    (child, recorded)
}

/// #1400: where the session runs the hook itself (an exec'd wrapper, macOS
/// today), the lock names `$PPID`, unchanged. The stand-in's own argv does not
/// contain `hooks/session-lock.sh`; the hook path reaches it only through `HOOK`.
#[cfg(unix)]
#[test]
fn session_lock_hook_records_ppid_when_parent_is_the_session() {
    let data_dir = tempfile::tempdir().unwrap();
    let hook = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("plugin/hooks/session-lock.sh")
        .to_string_lossy()
        .into_owned();
    let (mut child, recorded) = run_session_lock_hook(
        data_dir.path(),
        r#"bash "$HOOK"; sleep 30"#,
        &[("HOOK", &hook)],
    );
    let session = child.id();
    let _ = child.kill();
    let _ = child.wait();
    assert_eq!(recorded, session, "the lock must name the hook's parent");
}

/// #1400: where the hook runs under a live `sh -c` wrapper that did not exec
/// (observed on Linux), the lock names the wrapper's parent -- the session --
/// not the wrapper, which exits with the hook. The trailing `:` stops any `sh`
/// build from exec'ing, so the wrapper stays alive on every runner.
#[cfg(unix)]
#[test]
fn session_lock_hook_records_session_not_live_wrapper() {
    let data_dir = tempfile::tempdir().unwrap();
    let (mut child, recorded) = run_session_lock_hook(
        data_dir.path(),
        r#"sh -c "$WRAP"; sleep 30"#,
        &[(
            "WRAP",
            r#"bash "${CLAUDE_PLUGIN_ROOT}/hooks/session-lock.sh"; :"#,
        )],
    );
    let session = child.id();

    // Wait for the wrapper (the stand-in's child naming the hook) to exit.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while std::process::Command::new("pgrep")
        .args(["-P", &session.to_string(), "-f", "hooks/session-lock.sh"])
        .stdout(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
    {
        assert!(
            std::time::Instant::now() < deadline,
            "the wrapper never exited"
        );
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    let alive = std::process::Command::new("kill")
        .args(["-0", &recorded.to_string()])
        .status()
        .is_ok_and(|s| s.success());

    let _ = child.kill();
    let _ = child.wait();
    assert_eq!(
        recorded, session,
        "the lock must name the session, not the sh wrapper"
    );
    assert!(alive, "the recorded pid must outlive the wrapper");
}

/// #1589: an idle session with mail is not nudged when another live session
/// has its name, and the log says so. Only the name can pick a session from the
/// list the courier sees, so it finds two and sends nothing. `waiting` is a
/// status watch does not nudge, but that session still answers to the name.
/// `smugglr`, whose name is its own, is nudged in the same poll; it is last in
/// watch.toml, so its line means the others have been decided.
///
/// The built `legion watch` runs on a temporary data dir. `PATH` holds a stub
/// `claude` and the system tools only, so no real session can be reached.
#[cfg(unix)]
#[test]
fn watch_does_not_claim_to_nudge_a_session_that_shares_its_name() {
    use std::os::unix::fs::PermissionsExt;

    let data_dir = tempfile::tempdir().unwrap();
    let data = data_dir.path();
    let repos = ["legion", "platform", "eavesdrop", "smugglr"];

    std::fs::write(data.join("watch.toml"), "health_threshold_pct = 1000.0\n").unwrap();
    for repo in repos {
        let workdir = data.join(repo);
        std::fs::create_dir(&workdir).unwrap();
        seed_watch_toml(data, &[(repo, &workdir)]);
    }

    let row = |cwd: &str, name: &str, status: &str| {
        serde_json::json!({
            "pid": 424_242, "kind": "interactive", "cwd": data.join(cwd),
            "name": name, "status": status,
        })
    };
    let roster = serde_json::json!([
        row("legion", "Load checkpoint", "idle"),
        row("platform", "Load checkpoint", "idle"),
        row("eavesdrop", "Open agents", "idle"),
        row("elsewhere", "Open agents", "waiting"),
        row("smugglr", "Reconnect sync", "idle"),
    ]);
    std::fs::write(data.join("roster.json"), roster.to_string()).unwrap();
    let bin = data.join("bin");
    std::fs::create_dir(&bin).unwrap();
    let claude = bin.join("claude");
    std::fs::write(
        &claude,
        format!(
            "#!/bin/sh\n[ \"$1\" = agents ] && cat '{}'\nexit 0\n",
            data.join("roster.json").display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&claude, std::fs::Permissions::from_mode(0o755)).unwrap();

    // Each repo's inbox has been read once, then one post arrives; each
    // repo's session lock names this live test process.
    warm_schema(data);
    let pid = std::process::id().to_string();
    for repo in repos {
        run_ok(legion_cmd(data).args(["inbox", "--repo", repo]));
        run_ok(legion_cmd(data).args(["watch", "session-start", "--repo", repo, "--pid", &pid]));
    }
    run_ok(legion_cmd(data).args(["post", "--repo", "rafters", "--text", "new palette"]));

    let log_path = data.join("watch.log");
    let mut watch = legion_cmd(data)
        .arg("watch")
        .env("PATH", format!("{}:/usr/bin:/bin", bin.display()))
        .stdout(std::process::Stdio::null())
        .stderr(std::fs::File::create(&log_path).unwrap())
        .spawn()
        .unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    let mut log = String::new();
    while !log.contains("skipping smugglr: active session") && std::time::Instant::now() < deadline
    {
        std::thread::sleep(std::time::Duration::from_millis(100));
        log = std::fs::read_to_string(&log_path).unwrap();
    }
    let _ = watch.kill();
    let _ = watch.wait();

    assert!(
        log.contains("nudged idle session for smugglr"),
        "a session whose name is its own is nudged:\n{log}"
    );
    for (repo, name) in [
        ("legion", "Load checkpoint"),
        ("platform", "Load checkpoint"),
        ("eavesdrop", "Open agents"),
    ] {
        assert!(
            !log.contains(&format!("nudged idle session for {repo}")),
            "{repo} got no message, so watch must not say it did:\n{log}"
        );
        assert!(
            log.contains(&format!(
                "could not nudge idle session for {repo}: another live session is also named {name:?}"
            )),
            "the log must say why {repo} was not nudged:\n{log}"
        );
    }
}
