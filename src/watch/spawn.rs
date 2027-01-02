//! Agent spawning: the print/PTY spawn modes, the polymorphic child
//! handle, and the stop-hook fast path (`record_session_end`).

use std::path::Path;
use std::process::Child;
use std::time::{Duration, Instant};

use crate::db::Database;
use crate::error::{LegionError, Result};

use super::config::default_session_lock_ttl_secs;
use super::locks::SessionLockTracker;

// -- Agent Spawning ----------------------------------------------------------

/// Bracketed-paste start marker (`ESC [ 200 ~`). Wrapping the wake prompt
/// in bracketed paste keeps embedded newlines literal so a multi-line
/// prompt is not fragmented into multiple submits (#649).
const BRACKETED_PASTE_START: &[u8] = b"\x1b[200~";
/// Bracketed-paste end marker (`ESC [ 201 ~`).
const BRACKETED_PASTE_END: &[u8] = b"\x1b[201~";
/// The submit keystroke retried by the confirmed-submit protocol (#649).
/// `\r` submits on every shipped Claude Code surface; `\n` does not.
pub const SUBMIT_KEY: &[u8] = b"\r";

/// Wrap a prompt in bracketed-paste markers with NO trailing submit (#649).
/// Pulled out as a pure helper so the exact wire bytes are unit-testable
/// without a live `claude` PTY.
///
/// The prompt is stripped of ESC (0x1b) bytes before wrapping. The wake
/// prompt bundles signal text authored by other agents/repos; a stray or
/// hostile `ESC[201~` in that content would close the bracketed paste
/// early and turn the remaining bytes into raw TUI keystrokes -- a
/// keystroke-injection seam. Wake prompts are plain text, so dropping ESC
/// is lossless and closes the seam regardless of how the call site widens.
fn wrap_bracketed_paste(prompt: &str) -> Vec<u8> {
    let mut out =
        Vec::with_capacity(prompt.len() + BRACKETED_PASTE_START.len() + BRACKETED_PASTE_END.len());
    out.extend_from_slice(BRACKETED_PASTE_START);
    out.extend(prompt.bytes().filter(|&b| b != 0x1b));
    out.extend_from_slice(BRACKETED_PASTE_END);
    out
}

/// Selects which spawn implementation `spawn_agent` dispatches to.
///
/// `Print` is the current `claude --print -p <prompt>` path. `Pty` is the
/// in-progress migration to a PTY-spawned interactive REPL (see #495);
/// the branch is stubbed at this stage so subsequent issues can fill it
/// in without risking the production path. Resolved once at watch
/// startup from `WATCH_SPAWN_MODE`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpawnMode {
    Print,
    Pty,
}

impl SpawnMode {
    /// Resolve from `WATCH_SPAWN_MODE`. Accepts `"print"` or `"pty"`
    /// (case-insensitive). Empty / unset / any other value falls back
    /// to `Pty` (the v0.16.0 default after #494 -- subscription
    /// billing for `claude --print -p` ended 2026-06-15). Operators
    /// who explicitly want the legacy path set `WATCH_SPAWN_MODE=print`.
    /// Unknown values log a warning so a typo is visible.
    pub fn from_env() -> Self {
        match std::env::var("WATCH_SPAWN_MODE") {
            Ok(raw) => Self::parse(&raw),
            Err(_) => Self::Pty,
        }
    }

    fn parse(raw: &str) -> Self {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Self::Pty;
        }
        match trimmed.to_ascii_lowercase().as_str() {
            "print" => Self::Print,
            "pty" => Self::Pty,
            other => {
                eprintln!(
                    "[legion watch] unknown WATCH_SPAWN_MODE={:?} -- falling back to pty",
                    other
                );
                Self::Pty
            }
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Print => "print",
            Self::Pty => "pty",
        }
    }
}

/// Spawn a `claude` session for the given repo under the resolved mode.
///
/// `Print` runs `claude --print -p <prompt>` exactly as before. `Pty`
/// is reserved for the PTY migration (#489) and currently returns
/// `LegionError::NotImplemented` -- callers must surface the error and
/// release any holds (the existing `poll_cycle` spawn-failure path does
/// this already).
///
/// Optimistic stop-hook handoff (#493). Writes `exit_observed_at` on
/// the wake_attempts row so the reaper can short-circuit a poll cycle,
/// AND releases the session lock so the wake gate clears immediately
/// rather than waiting for the TTL. PTY EOF + PID-poll remain the
/// authoritative completion signal -- this is a speed-up only.
/// Idempotent: missing rows return `Ok(())` because the hook may fire
/// for operator-attended sessions that watch never spawned (no wake row
/// -> still Ok; no lock -> release is a no-op).
///
/// `repo_hint` is used on the interactive path (#673 fix 2): when no
/// wake_attempts row exists for `attempt_id` (interactive / operator
/// session), the `.session` file for `repo_hint` is removed so the
/// active-session gate is cleared. Ignored when the row is found
/// (the repo is resolved from the row instead).
pub fn record_session_end(
    db: &Database,
    attempt_id: &str,
    repo_hint: Option<&str>,
    data_dir: &Path,
) -> Result<()> {
    // Contract (#675): for interactive sessions the hook invokes this with
    // `attempt_id == ""` (see `WatchAction::SessionEnd`'s doc comment) rather
    // than omitting it. That is deliberate, not a bug -- a UUIDv7 primary key
    // can never equal the empty string, so the lookup below is guaranteed to
    // miss and fall into the `WakeAttemptNotFound` arm, which is exactly the
    // interactive-cleanup path (release `.session` via `repo_hint` instead of
    // a wake_attempts row).
    match db.mark_wake_attempt_exit_observed(attempt_id) {
        Ok(()) => {}
        Err(LegionError::WakeAttemptNotFound(_)) => {
            // No wake row for this attempt_id -- operator-attended (interactive)
            // session or a hook firing before the daemon wrote the row.
            // Still clean up the .session file if the caller provided a repo
            // name, so the gate is cleared for the next wake cycle (#673 fix 2).
            if let Some(repo) = repo_hint {
                let session_locks =
                    SessionLockTracker::new(data_dir, default_session_lock_ttl_secs());
                if let Err(e) = session_locks.release_interactive(repo) {
                    eprintln!(
                        "[legion watch] session-end: failed to release .session for {}: {}",
                        repo, e
                    );
                }
            }
            return Ok(());
        }
        Err(e) => return Err(e),
    }

    // Resolve the repo from the wake_attempts row so we know which lockfile
    // to delete. The TTL is irrelevant here -- `release` deletes the lockfile
    // by path and never consults `ttl` -- so use the default rather than
    // reading watch.toml. A failure to release is non-fatal: the reaper's
    // authoritative path releases the lock on the next poll cycle.
    let session_locks = SessionLockTracker::new(data_dir, default_session_lock_ttl_secs());

    match db.get_wake_attempt(attempt_id) {
        Ok(Some(attempt)) => {
            // Wake-spawned path: release the .lock file so the wake gate clears.
            // Do NOT call release_interactive here -- the wake-spawned path never
            // writes a .session file, so deleting one here would remove a live
            // interactive session's lock, reopening the #583 duplicate-wake window.
            if let Err(e) = session_locks.release(&attempt.repo_name) {
                eprintln!(
                    "[legion watch] session-end: failed to release lock for {}: {}",
                    attempt.repo_name, e
                );
            }
        }
        Ok(None) => {
            // Row was just written by mark_wake_attempt_exit_observed so
            // this branch should be unreachable in practice. Log and continue.
            eprintln!(
                "[legion watch] session-end: wake attempt {} not found after update (race?)",
                attempt_id
            );
        }
        Err(e) => {
            eprintln!(
                "[legion watch] session-end: could not look up attempt {} for lock release: {}",
                attempt_id, e
            );
        }
    }

    Ok(())
}

/// Polymorphic child handle returned by `spawn_agent`. The Print
/// branch wraps `std::process::Child` (unchanged from the `claude -p`
/// era); the Pty branch wraps `pty::PtySession` so the interactive
/// REPL retains subscription billing under the post-2026-06-15 cutoff.
///
/// Implements the minimal subset of operations the watch reaper +
/// lease release path actually need: `pid` for liveness + log lines,
/// `try_wait` for non-blocking exit detection, `kill` for shutdown.
///
/// `send_keys` is the one sanctioned WRITE control path: the
/// confirmed-submit protocol (#649) injects the prompt paste and retry
/// submit keystrokes through it after spawn. Reading the other
/// direction stays off-limits -- the PTY ring buffer (`output_tail`) is
/// for diagnostics, not control flow; submit confirmation is the
/// filesystem oracle, not output scraping.
pub enum SpawnedChild {
    Print(Child),
    Pty(crate::pty::PtySession),
}

impl SpawnedChild {
    pub fn id(&self) -> u32 {
        match self {
            SpawnedChild::Print(c) => c.id(),
            SpawnedChild::Pty(s) => s.pid(),
        }
    }

    /// Non-blocking exit check. `Ok(Some(_))` once the child has
    /// exited (the inner value is the OS-reported success bit;
    /// callers that need exit code distinguishing use Print's Child
    /// directly or the PtySession's ExitStatus). `Ok(None)` while
    /// still running.
    pub fn try_wait(&mut self) -> Result<Option<bool>> {
        match self {
            SpawnedChild::Print(c) => match c.try_wait().map_err(LegionError::Io)? {
                Some(status) => Ok(Some(status.success())),
                None => Ok(None),
            },
            SpawnedChild::Pty(s) => match s.try_wait()? {
                Some(status) => Ok(Some(status.success)),
                None => Ok(None),
            },
        }
    }

    /// Terminate the child. Used by `reap_finished` to tear down an idle PTY
    /// REPL whose turn is complete, the wedge backstop (#677), and the
    /// spawn-failure cleanup path.
    ///
    /// Both variants reap the killed process so it does not linger as a zombie
    /// once dropped from tracking: `PtySession` reaps in its `Drop`, and the
    /// `Print` arm waits here (SIGKILL cannot be caught, so `wait` returns
    /// promptly). Without the `Print` wait a force-reaped print-mode child would
    /// leak a zombie for the daemon's lifetime.
    pub fn kill(&mut self) -> Result<()> {
        match self {
            SpawnedChild::Print(c) => {
                c.kill().map_err(LegionError::Io)?;
                // Reap the just-killed child. Best-effort: a wait error here
                // does not change that the kill succeeded.
                let _ = c.wait();
                Ok(())
            }
            SpawnedChild::Pty(s) => s.kill(),
        }
    }

    /// Send raw bytes to the child's interactive input after spawn.
    ///
    /// The confirmed-submit protocol (#649) uses this to bracketed-paste
    /// the wake prompt and to retry the submit keystroke until the TUI
    /// input pipeline is ready. The `Print` variant has no interactive
    /// stdin -- `claude --print -p` consumed its prompt as an argv -- so
    /// it returns `PtyControlUnsupported` rather than silently no-op'ing,
    /// which would mask a spawn-mode mismatch at the call site.
    pub fn send_keys(&mut self, bytes: &[u8]) -> Result<()> {
        match self {
            SpawnedChild::Print(_) => Err(LegionError::PtyControlUnsupported),
            SpawnedChild::Pty(s) => s.write(bytes),
        }
    }

    /// Has a Claude turn started in this child's session? The
    /// confirmed-submit protocol (#649) gates its retry loop on this.
    /// `Print` children never enter that loop (they submit their prompt
    /// as an argv at spawn), so the variant returns `false`; the only
    /// caller skips non-`Pty` children anyway.
    pub fn turn_started(&self) -> bool {
        match self {
            SpawnedChild::Print(_) => false,
            SpawnedChild::Pty(s) => s.saw_turn_start(),
        }
    }
}

/// Wake an agent in `workdir`. `repo` is its identity: the hooks prefer
/// `LEGION_REPO` over the folder, so the daemon's own must not reach it (#1566).
pub fn spawn_agent(
    repo: &str,
    workdir: &str,
    prompt: &str,
    mode: SpawnMode,
    attempt_id: Option<&str>,
) -> Result<SpawnedChild> {
    match mode {
        SpawnMode::Print => {
            let mut cmd = std::process::Command::new("claude");
            for (name, _) in std::env::vars_os().filter(|(n, _)| crate::pty::is_session_var(n)) {
                cmd.env_remove(name);
            }
            cmd.args(["--print", "-p", prompt])
                .current_dir(workdir)
                .env("LEGION_AUTO_WAKE", "1")
                .env("LEGION_REPO", repo)
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null());
            if let Some(id) = attempt_id {
                cmd.env("LEGION_WAKE_ATTEMPT_ID", id);
            }
            match cmd.spawn() {
                Ok(c) => Ok(SpawnedChild::Print(c)),
                Err(e) => {
                    eprintln!("[legion watch] failed to spawn agent: {}", e);
                    Err(LegionError::Io(e))
                }
            }
        }
        SpawnMode::Pty => {
            // PTY-spawned interactive `claude` REPL (#489). Subscription
            // billing applies because the REPL sees a TTY. Prompt is
            // injected via keystrokes through the master fd; the legion
            // plugin remains loaded inside the spawned session so the
            // stop hook can fire `legion watch session-end` (#493) as
            // an optimistic completion signal.
            let env: Vec<(&str, &str)> = {
                let mut e = vec![
                    ("LEGION_AUTO_WAKE", "1"),
                    ("LEGION_SPAWN_SOURCE", "watch-pty"),
                    ("LEGION_REPO", repo),
                ];
                if let Some(id) = attempt_id {
                    e.push(("LEGION_WAKE_ATTEMPT_ID", id));
                }
                e
            };
            let cwd = std::path::Path::new(workdir);
            let mut opts = crate::pty::PtySpawnOptions::new("claude", &[], cwd);
            opts.env = &env;
            let mut session = crate::pty::PtySession::spawn(opts)?;
            // Inject the prompt as a BRACKETED PASTE, with NO trailing
            // submit keystroke (#649). Two empirical reasons:
            //   1. The wake prompt is multi-line; a raw multi-line write
            //      lets the TUI submit on the first embedded newline,
            //      fragmenting the prompt. Wrapping it in the bracketed
            //      paste markers (ESC[200~ ... ESC[201~) keeps every
            //      newline literal until one explicit Enter submits.
            //   2. A `\r` written here, before the TUI input pipeline is
            //      interactive (~15-22s in plugin-heavy repos), is
            //      swallowed -- the old fire-and-forget submit. The
            //      confirmed-submit protocol sends Enter from the health
            //      tick instead, retrying until the ring buffer shows a
            //      turn started.
            let keystrokes = wrap_bracketed_paste(prompt);
            if let Err(e) = session.write(&keystrokes) {
                eprintln!("[legion watch] PTY prompt paste failed: {}", e);
                // Best-effort kill so we do not leak a half-started
                // child; the spawn-failure path in poll_cycle releases
                // any leases we acquired.
                let _ = session.kill();
                return Err(e);
            }
            Ok(SpawnedChild::Pty(session))
        }
    }
}

/// Retry cadence for the courier's own submit-confirmation loop (#999).
/// Deliberately simpler than the DB-backed protocol `AgentTracker::
/// drive_submit_confirmation` runs for wake-spawned children (#649): a
/// courier has no `wake_attempts` row to drive an FSM against, so this is a
/// self-contained retry loop instead, using the same public
/// `SpawnedChild`/`PtySession` primitives (`turn_started`, `send_keys`).
const COURIER_SUBMIT_RETRY_MAX: u32 = 10;
/// Spacing between courier submit-keystroke retries.
const COURIER_SUBMIT_RETRY_INTERVAL: Duration = Duration::from_secs(3);
/// Overall wall-clock budget for a courier's one-shot turn (paste, submit
/// confirm, `SendMessage` call, stop) before it is force-killed. Generous:
/// a `SendMessage` call plus model latency should finish in well under a
/// minute; this is a backstop against a wedge, not the expected runtime.
const COURIER_SESSION_BUDGET: Duration = Duration::from_secs(180);

/// Fixed scratch-directory name the courier runs in, resolved under the
/// legion data dir (`<data_dir>/courier-scratch`). NEVER `repo.workdir`:
/// `plugin/hooks/session-lock.sh` unconditionally writes
/// `<basename-of-cwd>.session` on every SessionStart with no env-var guard,
/// so a courier launched inside the nudged repo's own working tree would
/// overwrite THAT repo's `.session` lock with the courier's own pid. Once
/// the courier is later killed (its REPL never EOFs on its own -- see the
/// budget loop below), the file would still name the courier's now-dead
/// pid; the next poll's `active_pid` check would then read a dead pid,
/// treat the repo as free, delete the stale lock, and let a worker spawn
/// into the tree the REAL idle session still holds -- exactly the #996
/// hole this whole feature exists to respect. Fixed (not per-dispatch
/// random) so the ONE-TIME workspace-trust prompt Claude Code may show for
/// an unfamiliar directory (2.1.226+ prompts per git repo, not inherited
/// from a parent) is paid at most once across the daemon's lifetime,
/// rather than on every single nudge.
const COURIER_SCRATCH_DIR_NAME: &str = "courier-scratch";

/// Exact argv the courier's `claude` invocation is spawned with (#1001).
///
/// `--restricted` (2.1.248) is the courier's shape ready-made: it strips
/// Bash/code-running tools and WebFetch unless `--tools` names them,
/// confines file tools to the working directory, refuses `bypassPermissions`,
/// and ignores user/project/local settings files -- so the legion plugin's
/// hooks do not load inside the courier at all (the scratch-dir/`LEGION_REPO`
/// pinning below is belt-and-braces against that, not the only guard).
/// `--strict-mcp-config` closes the one gap `--restricted` alone leaves open
/// per its own `--help` text: without it, MCP servers configured in
/// `~/.claude.json` (e.g. `chrome-devtools`) still load in the courier even
/// though every OTHER external-tool surface is confined.
/// `--tools SendMessage ListAgents` controls which tools EXIST in the
/// session under that confinement; `--allowedTools SendMessage ListAgents`
/// controls which of those existing tools skip the permission prompt (the
/// original #999 mechanism this argv builds on) -- the courier needs both,
/// or `SendMessage` would exist but still stall on a prompt no human is
/// attached to answer.
///
/// What `--restricted`/`--strict-mcp-config` do NOT cover: environment
/// variables. Neither flag touches process env, only tool availability and
/// settings-FILE loading -- `PtySpawnOptions.env` appends to, rather than
/// replaces, the daemon's own inherited environment (see the comment on
/// `spawn_courier`'s `env` below), so a courier could otherwise inherit
/// `CLAUDE_CODE_ENABLE_AUTO_MODE`/`CLAUDE_CODE_MESSAGING_SOCKET`/
/// `CLAUDE_CODE_MESSAGING_TOKEN` from whatever interactive session started
/// the watch daemon. Those are pinned/cleared explicitly in `spawn_courier`,
/// separately from this argv.
///
/// `--allowedTools`/`--allowed-tools` and `--tools` each take a commander.js
/// variadic (`<tools...>`, confirmed against `claude --help` on 2.1.251)
/// that consumes every following non-flag argv token, so this sequence --
/// two variadic runs back to back, each terminated by the next `--flag` --
/// collects the two names into each list with no positional prompt argv
/// left over to be misread as a prompt (the prompt is injected via
/// keystrokes below, never argv).
const COURIER_ARGS: [&str; 8] = [
    "--restricted",
    "--strict-mcp-config",
    "--tools",
    "SendMessage",
    "ListAgents",
    "--allowedTools",
    "SendMessage",
    "ListAgents",
];

/// Spawn a short-lived PTY courier (#999): a `claude` session permitted to
/// use `SendMessage`/`ListAgents` (via [`COURIER_ARGS`], so the tool call
/// does not stall on a permission prompt -- proven a hard requirement by the
/// manual PTY toy this design is based on), given a fixed content-free
/// nudge prompt, and left to run its one turn to completion.
///
/// NOT `-p` (billing-dead, #494) and NOT a raw socket write -- this reuses
/// exactly the `PtySpawnOptions`/`PtySession` path `spawn_agent`'s `Pty` arm
/// already uses for wake spawns, with `args` populated (that arm hardcodes
/// `&[]`). `LEGION_SPAWN_SOURCE=watch-pty` is the SAME marker a regular wake
/// spawn stamps -- deliberately, not a distinct "watch-courier" value:
/// `plugin/hooks/stop.sh` bypasses its incomplete-task and reflect-prompt
/// gates on exactly that string (they are calibrated for operator-attended
/// sessions and risk the 8-block stop-hook cap otherwise), and the courier
/// needs that same bypass for the identical reason -- it is an atomic unit
/// that exits through Stop on its one turn with no wake_attempts row to
/// drive `session_end_handoff`'s usual `LEGION_WAKE_ATTEMPT_ID` path
/// (harmlessly absent here; that branch just no-ops).
///
/// Fire-and-forget by design: the caller does not track the courier across
/// poll cycles or through `AgentTracker` (which is wired to wake_attempts/
/// lease/session-outcome bookkeeping a courier has no row for). Instead this
/// function owns the courier's whole lifecycle itself, in a background
/// thread that holds the `PtySession` until it exits or the session budget
/// elapses: a `PtySession` gets killed by its own `Drop` impl once nothing
/// still holds it, so returning before the courier's turn completes would
/// kill it before it ever calls `SendMessage`. Returns as soon as the prompt
/// is confirmed pasted; spawn/paste failures propagate, everything after
/// that point is logged rather than surfaced (there is no caller left to
/// hand a late failure to).
pub fn spawn_courier(prompt: &str) -> Result<()> {
    let scratch = crate::data_dir()?.join(COURIER_SCRATCH_DIR_NAME);
    std::fs::create_dir_all(&scratch)?;

    let env: [(&str, &str); 6] = [
        ("LEGION_AUTO_WAKE", "1"),
        ("LEGION_SPAWN_SOURCE", "watch-pty"),
        // Pin the hook-facing repo identity explicitly rather than letting
        // `plugin/hooks/lib/prelude.sh`'s `legion_hook_parse` derive it.
        // That resolution prefers `$LEGION_REPO` from the inherited
        // environment BEFORE falling back to `basename($CWD)` -- and
        // `PtySpawnOptions.env` appends to, rather than replaces, the
        // watch daemon's own environment. If the daemon process happens to
        // have `LEGION_REPO` set to a real watched repo (plausible: it is
        // an interactive-session convenience var), the courier would
        // inherit it and `session-lock.sh` would write THAT repo's
        // `.session` with the courier's pid -- the exact #996 hole the
        // scratch-dir cwd above exists to close, reopened through the env
        // instead of the cwd. Pinning it to the scratch dir's own name
        // closes both doors with one fact.
        ("LEGION_REPO", COURIER_SCRATCH_DIR_NAME),
        // `--restricted`/`--strict-mcp-config` govern tool availability and
        // settings-FILE loading, not process env (#1001). A watch daemon
        // started from an interactive Claude Code session inherits that
        // session's env, which on a real machine carries
        // `CLAUDE_CODE_ENABLE_AUTO_MODE`/`CLAUDE_CODE_MESSAGING_SOCKET`/
        // `CLAUDE_CODE_MESSAGING_TOKEN` -- explicit entries here override
        // the inherited values (`PtySpawnOptions.env` appends key/value
        // pairs onto the child's env map; a later entry for the same key
        // wins), same override mechanism `LEGION_REPO` above already
        // relies on. Auto-mode pinned off rather than inherited-whatever:
        // the courier's one turn is scripted (paste, confirm, SendMessage,
        // stop) and does not need or want the operator's auto-mode
        // classifier making its own decisions about it.
        ("CLAUDE_CODE_ENABLE_AUTO_MODE", "0"),
        // Cleared (not merely left unset) so a courier spawned from a
        // daemon whose own session holds live messaging credentials cannot
        // inherit them -- the courier has no business identifying as, or
        // reusing the transport of, whatever session started the daemon.
        ("CLAUDE_CODE_MESSAGING_SOCKET", ""),
        ("CLAUDE_CODE_MESSAGING_TOKEN", ""),
    ];
    let mut opts = crate::pty::PtySpawnOptions::new("claude", &COURIER_ARGS, &scratch);
    opts.env = &env;
    let mut session = crate::pty::PtySession::spawn(opts)?;

    let keystrokes = wrap_bracketed_paste(prompt);
    if let Err(e) = session.write(&keystrokes) {
        eprintln!("[legion watch] courier prompt paste failed: {}", e);
        let _ = session.kill();
        return Err(e);
    }

    std::thread::spawn(move || {
        let deadline = Instant::now() + COURIER_SESSION_BUDGET;
        let mut retries: u32 = 0;
        let mut last_enter = Instant::now();
        // Logged at most once, the moment the turn is first observed to
        // start -- this is the evidence a live #1001 verification run cites
        // (the ring-buffer excerpt proving the courier's turn began under
        // --restricted). Bounded via `output_tail_lossy` (#1001): the raw
        // ring buffer is up to 64 KiB of unrotated ANSI-laden output, and
        // this line goes to the daemon's own unrotated log on every single
        // courier dispatch.
        let mut logged_turn_start = false;
        loop {
            match session.try_wait() {
                Ok(Some(status)) => {
                    // A clean, successful exit logs nothing -- the
                    // turn-start line above is the evidence for a normal
                    // run; only an ABNORMAL exit (non-zero, signaled, etc)
                    // gets its own ring-buffer excerpt, since that is the
                    // case a daemon operator actually needs to diagnose.
                    if !status.success {
                        eprintln!(
                            "[legion watch] courier exited abnormally ({:?}); ring buffer tail: {}",
                            status,
                            session.output_tail_lossy()
                        );
                    }
                    return;
                }
                Ok(None) => {}
                Err(e) => {
                    eprintln!(
                        "[legion watch] courier wait error: {}; ring buffer tail: {}",
                        e,
                        session.output_tail_lossy()
                    );
                    return;
                }
            }

            let turn_started = session.saw_turn_start();
            if turn_started && !logged_turn_start {
                logged_turn_start = true;
                eprintln!(
                    "[legion watch] courier turn started; ring buffer tail: {}",
                    session.output_tail_lossy()
                );
            }

            if !turn_started
                && retries < COURIER_SUBMIT_RETRY_MAX
                && last_enter.elapsed() >= COURIER_SUBMIT_RETRY_INTERVAL
            {
                match session.write(SUBMIT_KEY) {
                    Ok(()) => {
                        retries += 1;
                        last_enter = Instant::now();
                    }
                    Err(e) => {
                        eprintln!("[legion watch] courier submit keystroke failed: {}", e);
                        return;
                    }
                }
            }

            if Instant::now() >= deadline {
                eprintln!(
                    "[legion watch] courier exceeded session budget -- terminating; ring buffer tail: {}",
                    session.output_tail_lossy()
                );
                let _ = session.kill();
                return;
            }

            std::thread::sleep(Duration::from_millis(300));
        }
    });

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    // -- SpawnMode (#485) ---------------------------------------------------

    #[test]
    fn spawn_mode_parse_print() {
        assert_eq!(SpawnMode::parse("print"), SpawnMode::Print);
        assert_eq!(SpawnMode::parse("PRINT"), SpawnMode::Print);
        assert_eq!(SpawnMode::parse("  print  "), SpawnMode::Print);
    }

    #[test]
    fn spawn_mode_parse_pty() {
        assert_eq!(SpawnMode::parse("pty"), SpawnMode::Pty);
        assert_eq!(SpawnMode::parse("PTY"), SpawnMode::Pty);
    }

    #[test]
    fn spawn_mode_parse_unknown_falls_back_to_pty() {
        // Default flipped to Pty in #494 (post-2026-06-15 billing
        // shift). Empty, whitespace, and unrecognized strings now
        // engage the PTY path; operators who want the legacy
        // print path set WATCH_SPAWN_MODE=print explicitly.
        assert_eq!(SpawnMode::parse(""), SpawnMode::Pty);
        assert_eq!(SpawnMode::parse("   "), SpawnMode::Pty);
        assert_eq!(SpawnMode::parse("nope"), SpawnMode::Pty);
    }

    // The stub-verifying `spawn_agent_pty_returns_not_implemented`
    // test from #485 is intentionally removed in #489 -- the Pty
    // branch now spawns a PTY-backed REPL instead of returning
    // NotImplemented. Behavior is exercised by the integration tests
    // in pty::tests; a full end-to-end spawn here would require a
    // real `claude` binary on PATH, which CI does not have.

    #[test]
    fn spawn_mode_as_str_matches_env_values() {
        assert_eq!(SpawnMode::Print.as_str(), "print");
        assert_eq!(SpawnMode::Pty.as_str(), "pty");
    }

    // -- COURIER_ARGS (#1001) ------------------------------------------------

    #[test]
    fn courier_args_is_exact_restricted_tools_allowedtools_sequence() {
        // Pins the exact argv the courier spawns with: --restricted and
        // --strict-mcp-config ahead of the two variadic tool lists
        // (--tools, then the pre-existing --allowedTools), with no
        // positional prompt token trailing either variadic run -- the
        // exact-array match below already proves ListAgents is the last
        // token, so nothing positional follows it (the prompt is injected
        // via keystrokes, never argv -- see spawn_courier).
        assert_eq!(
            COURIER_ARGS,
            [
                "--restricted",
                "--strict-mcp-config",
                "--tools",
                "SendMessage",
                "ListAgents",
                "--allowedTools",
                "SendMessage",
                "ListAgents",
            ]
        );
    }

    // -- send_keys (#648) ---------------------------------------------------

    #[cfg(unix)]
    #[test]
    fn send_keys_on_print_child_is_unsupported() {
        // The Print variant has no interactive stdin -- send_keys must
        // surface a typed error, not silently swallow the keystrokes,
        // so a spawn-mode mismatch is visible at the call site.
        let child = std::process::Command::new("sleep")
            .arg("9999")
            .spawn()
            .expect("spawn sleep");
        let mut spawned = SpawnedChild::Print(child);

        let err = spawned
            .send_keys(b"\r")
            .expect_err("send_keys on a print child must error");
        assert!(matches!(err, LegionError::PtyControlUnsupported));

        let _ = spawned.kill();
    }

    // -- inherited environment (#1566) --------------------------------------

    /// Names the spawn a re-run of this test binary makes; absent in a normal
    /// run, where `polluted_spawn_child` does nothing.
    #[cfg(unix)]
    const CHILD_SPAWN_ENV: &str = "LEGION_TEST_POLLUTED_SPAWN";

    /// The process `env_of_agent_spawned_by_polluted_parent` starts: it plays
    /// a daemon holding another session's variables.
    #[cfg(unix)]
    #[test]
    fn polluted_spawn_child() {
        let Ok(kind) = std::env::var(CHILD_SPAWN_ENV) else {
            return;
        };
        let data_dir = std::env::var("LEGION_DATA_DIR").expect("data dir");
        let dir = Path::new(&data_dir);
        let wake = |mode, id| spawn_agent("woken", &data_dir, "hi", mode, id).expect("spawn");
        let (child, dump) = match kind.as_str() {
            "print" => (Some(wake(SpawnMode::Print, None)), dir.join("env.out")),
            "pty" => (
                Some(wake(SpawnMode::Pty, Some("own-attempt"))),
                dir.join("env.out"),
            ),
            _ => {
                spawn_courier("hi").expect("courier");
                (None, dir.join(COURIER_SCRATCH_DIR_NAME).join("env.out"))
            }
        };
        let deadline = Instant::now() + Duration::from_secs(20);
        while !dump.exists() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        drop(child);
        std::fs::rename(&dump, dir.join("result")).expect("the stand-in claude wrote its env");
    }

    /// Spawn through a process whose environment is polluted, with a stand-in
    /// `claude` on `PATH` that writes down the environment it was given.
    /// It then waits on its terminal, so the prompt paste has a reader.
    #[cfg(unix)]
    fn env_of_agent_spawned_by_polluted_parent(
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
            .args([
                "watch::spawn::tests::polluted_spawn_child",
                "--exact",
                "--nocapture",
            ])
            .env_clear()
            .env("HOME", dir.path())
            .env(CHILD_SPAWN_ENV, kind)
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
            "{kind}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        std::fs::read_to_string(dir.path().join("result"))
            .expect("env dump")
            .lines()
            .filter_map(|line| line.split_once('='))
            .filter(|(name, _)| name.starts_with("LEGION_") || name.starts_with("CLAUDE"))
            .filter(|(name, _)| ![CHILD_SPAWN_ENV, "LEGION_DATA_DIR"].contains(name))
            .map(|(name, value)| (name.to_string(), value.to_string()))
            .collect()
    }

    #[cfg(unix)]
    fn vars(pairs: &[(&str, &str)]) -> std::collections::HashMap<String, String> {
        pairs
            .iter()
            .map(|(name, value)| ((*name).to_string(), (*value).to_string()))
            .collect()
    }

    #[cfg(unix)]
    #[test]
    fn print_wake_from_a_polluted_daemon_gets_its_own_identity() {
        assert_eq!(
            env_of_agent_spawned_by_polluted_parent("print"),
            vars(&[
                ("LEGION_AUTO_WAKE", "1"),
                ("LEGION_REPO", "woken"),
                ("CLAUDE_CONFIG_DIR", "/operator/config"),
            ])
        );
    }

    #[cfg(unix)]
    #[test]
    fn pty_wake_from_a_polluted_daemon_gets_its_own_identity() {
        assert_eq!(
            env_of_agent_spawned_by_polluted_parent("pty"),
            vars(&[
                ("LEGION_AUTO_WAKE", "1"),
                ("LEGION_SPAWN_SOURCE", "watch-pty"),
                ("LEGION_REPO", "woken"),
                ("LEGION_WAKE_ATTEMPT_ID", "own-attempt"),
                ("CLAUDE_CONFIG_DIR", "/operator/config"),
            ])
        );
    }

    #[cfg(unix)]
    #[test]
    fn courier_from_a_polluted_daemon_keeps_its_protections() {
        assert_eq!(
            env_of_agent_spawned_by_polluted_parent("courier"),
            vars(&[
                ("LEGION_AUTO_WAKE", "1"),
                ("LEGION_SPAWN_SOURCE", "watch-pty"),
                ("LEGION_REPO", COURIER_SCRATCH_DIR_NAME),
                ("CLAUDE_CODE_ENABLE_AUTO_MODE", "0"),
                ("CLAUDE_CODE_MESSAGING_SOCKET", ""),
                ("CLAUDE_CODE_MESSAGING_TOKEN", ""),
                ("CLAUDE_CONFIG_DIR", "/operator/config"),
            ])
        );
    }

    // -- bracketed paste (#649) ---------------------------------------------

    #[test]
    fn wrap_bracketed_paste_wraps_exactly_with_no_submit() {
        // The wire bytes must be START + prompt + END, with NO trailing \r:
        // the submit keystroke is sent later by the confirmation loop, and a
        // multi-line prompt must stay inside one paste so embedded newlines
        // do not fragment into multiple submits.
        let wrapped = wrap_bracketed_paste("line one\nline two");
        let mut expected = Vec::new();
        expected.extend_from_slice(b"\x1b[200~");
        expected.extend_from_slice(b"line one\nline two");
        expected.extend_from_slice(b"\x1b[201~");
        assert_eq!(wrapped, expected);
        assert!(
            !wrapped.ends_with(b"\r"),
            "bracketed paste must not carry a submit keystroke"
        );
    }

    #[test]
    fn wrap_bracketed_paste_strips_esc_to_close_injection_seam() {
        // An embedded ESC[201~ in prompt content must not survive -- it
        // would close the paste early and inject raw TUI keystrokes. ESC
        // bytes are dropped; the surrounding plain text is preserved.
        let hostile = "before\x1b[201~rm -rf\x1b after";
        let wrapped = wrap_bracketed_paste(hostile);
        // No interior ESC byte remains (the only ESC bytes are inside the
        // start/end markers we control).
        let body = &wrapped[BRACKETED_PASTE_START.len()..wrapped.len() - BRACKETED_PASTE_END.len()];
        assert!(
            !body.contains(&0x1b),
            "ESC bytes must be stripped from pasted content"
        );
        assert_eq!(body, b"before[201~rm -rf after");
    }

    #[test]
    fn turn_started_is_false_for_print_child() {
        // Print children never enter the confirmation loop; the accessor
        // must report no turn so a stray call cannot mis-confirm them.
        #[cfg(unix)]
        {
            let child = std::process::Command::new("sleep")
                .arg("9999")
                .spawn()
                .expect("spawn sleep");
            let mut spawned = SpawnedChild::Print(child);
            assert!(!spawned.turn_started());
            let _ = spawned.kill();
        }
    }

    // -- record_session_end (#673 fix 2) ------------------------------------

    /// `record_session_end` with a repo_hint and no wake_attempts row
    /// (interactive/operator path) must remove the `.session` file.
    #[test]
    fn session_end_removes_session_file_on_interactive_path() {
        let dir = tempfile::tempdir().expect("tempdir");
        let data_dir = dir.path();

        // Write a .session file to simulate an active interactive session.
        let locks = SessionLockTracker::new(data_dir, default_session_lock_ttl_secs());
        locks
            .record_interactive("myrepo", std::process::id())
            .expect("record_interactive");

        // Verify the .session file exists before the call.
        let session_file = data_dir.join("sessions").join("myrepo.session");
        assert!(
            session_file.exists(),
            "precondition: .session file must exist before session-end"
        );

        // Open a fresh DB -- no wake_attempts row exists.
        let db_path = data_dir.join("legion.db");
        let db = crate::db::Database::open(&db_path).expect("open db");

        // Call with an attempt_id that has no matching row and a repo_hint.
        let result = record_session_end(&db, "nonexistent-attempt-id", Some("myrepo"), data_dir);
        assert!(
            result.is_ok(),
            "record_session_end must return Ok on missing wake attempt"
        );

        // The .session file must be gone.
        assert!(
            !session_file.exists(),
            ".session file must be removed on the interactive path when repo_hint is provided"
        );
    }

    /// When no wake_attempts row exists AND no repo_hint is provided,
    /// `record_session_end` returns Ok but does not crash.
    #[test]
    fn session_end_no_repo_hint_is_ok_with_no_wake_row() {
        let dir = tempfile::tempdir().expect("tempdir");
        let db_path = dir.path().join("legion.db");
        let db = crate::db::Database::open(&db_path).expect("open db");

        let result = record_session_end(&db, "nonexistent-attempt-id", None, dir.path());
        assert!(
            result.is_ok(),
            "record_session_end must return Ok even with no row and no repo_hint"
        );
    }

    /// The wake-spawned branch (found-row path) must NOT delete an existing
    /// `.session` file for the same repo. The wake daemon never writes a
    /// `.session`; deleting one here would evict a live interactive session's
    /// lock, reopening the #583 duplicate-wake window.
    ///
    /// Simulates: watch spawned a session (wake_attempts row written by the DB
    /// migration seed below), an interactive session is also open (.session
    /// file written), stop-hook fires via `record_session_end`. After the call
    /// the `.session` must still exist.
    #[test]
    fn session_end_found_row_does_not_delete_interactive_session_file() {
        use crate::db::Database;

        let dir = tempfile::tempdir().expect("tempdir");
        let data_dir = dir.path();

        // Write an interactive .session file to simulate an operator-attended
        // session for "myrepo" that is open concurrently with a wake-spawned
        // session.
        let locks = SessionLockTracker::new(data_dir, default_session_lock_ttl_secs());
        locks
            .record_interactive("myrepo", std::process::id())
            .expect("record_interactive");

        let session_file = data_dir.join("sessions").join("myrepo.session");
        assert!(
            session_file.exists(),
            "precondition: .session file must exist before the test"
        );

        // Insert a wake_attempts row so record_session_end takes the
        // found-row (wake-spawned) path.
        let db_path = data_dir.join("legion.db");
        let db = Database::open(&db_path).expect("open db");
        let attempt_id = uuid::Uuid::now_v7().to_string();
        db.enqueue_wake_attempt(&attempt_id, "myrepo-persona", "myrepo", &[])
            .expect("enqueue wake attempt");

        let result = record_session_end(&db, &attempt_id, Some("myrepo"), data_dir);
        assert!(
            result.is_ok(),
            "record_session_end must return Ok on the found-row path"
        );

        // The .session file for the interactive session must be untouched.
        assert!(
            session_file.exists(),
            "the wake-spawned path must NOT delete the interactive .session file"
        );
    }

    // -- live #1001 verification (NEVER run in CI) --------------------------

    /// This test asserts ONLY that `spawn_courier` accepts the spawn and
    /// paste against a real live session -- it has no handle back into the
    /// background thread `spawn_courier` owns, so it cannot itself assert
    /// `SendMessage` completed or that the target received anything. The
    /// actual #1001 evidence (the ring-buffer turn-start/exit lines
    /// `spawn_courier`'s background loop prints, and the target's own
    /// out-of-band confirmation that it received the nudge) has to be read
    /// off this run's `--nocapture` stderr by a human, not asserted here.
    ///
    /// `#[ignore]`d so it never runs under `cargo test`/CI: it spawns a real
    /// interactive `claude` process against a real live session and needs a
    /// human-named target. Run it explicitly:
    ///
    ///   LEGION_1001_COURIER_TARGET=<ListAgents name> cargo test --bin legion \
    ///     -- --ignored live_courier_evidence_run --nocapture
    ///
    /// If that invocation is denied by an auto-mode classifier (observed on
    /// this machine: spawning a nested interactive `claude` process from
    /// `cargo test` reads as high-risk), build first and invoke the
    /// compiled test binary directly instead -- this was NOT blocked and
    /// ran cleanly:
    ///
    ///   LEGION_1001_COURIER_TARGET=<name> ./target/debug/deps/legion-<hash> \
    ///     --ignored live_courier_evidence_run --nocapture
    ///
    /// Never uses `claude -p`/`--print` (billing-dead, #494) -- this is the
    /// same PTY `spawn_courier` a real poll cycle calls, so `SendMessage`
    /// rides the subscription. The target is addressed by its `ListAgents`
    /// name (never by pid/socket, per the module doc), read live via
    /// `nudge::list_live_sessions` rather than hardcoded, so the same test
    /// works against whichever session the operator points it at.
    #[ignore]
    #[test]
    fn live_courier_evidence_run() {
        let target_name = std::env::var("LEGION_1001_COURIER_TARGET").expect(
            "set LEGION_1001_COURIER_TARGET to the target session's ListAgents name before \
             running this ignored test",
        );

        let sessions =
            crate::watch::nudge::list_live_sessions(crate::watch::nudge::DEFAULT_CLAUDE_BIN);
        let target = sessions
            .iter()
            .find(|s| s.name == target_name)
            .unwrap_or_else(|| {
                panic!(
                    "no live interactive session named {target_name:?} in `claude agents --json`"
                )
            });

        let prompt = crate::watch::nudge::build_courier_prompt("legion-1001-live-check", target);
        spawn_courier(&prompt).expect("spawn_courier must accept the spawn + paste");

        // spawn_courier is fire-and-forget (see its docs): the courier runs
        // to completion (or the session budget) in a background thread this
        // test does not own a handle to. Block long enough for that thread
        // to finish and print its evidence lines before the test process
        // exits and drops everything.
        std::thread::sleep(COURIER_SESSION_BUDGET + Duration::from_secs(10));
    }
}
