//! A machine to run legion on, and a run of it, with or without a person at a terminal.

use std::ffi::OsString;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::Duration;
use std::{env, fs, process, thread};

use legion_config::Legion;
use portable_pty::{Child, CommandBuilder, MasterPty, PtySize, native_pty_system};
use tempfile::TempDir;

use crate::two_crates;

/// How long legion has to say what a scenario waits for.
const PATIENCE: Duration = Duration::from_secs(60);

/// How long to wait between looks at whether legion has ended.
const TICK: Duration = Duration::from_millis(50);

/// How long legion has to end, before it counts as one that goes on running.
const GOING: Duration = Duration::from_millis(500);

/// The built program.
const LEGION: &str = env!("CARGO_BIN_EXE_legion");

/// A machine with a home folder of its own.
pub(crate) struct Machine {
    home: TempDir,
}

impl Machine {
    /// One where legion has never been set up.
    pub(crate) fn new() -> Self {
        let home = tempfile::tempdir().unwrap();
        Self { home }
    }

    /// One with a config file that holds `text`.
    pub(crate) fn with(text: &str) -> Self {
        let machine = Self::new();
        fs::create_dir(machine.legion()).unwrap();
        fs::write(machine.file(), text).unwrap();
        machine
    }

    pub(crate) fn home(&self) -> &Path {
        self.home.path()
    }

    /// Legion's folder.
    pub(crate) fn legion(&self) -> PathBuf {
        self.home().join(".legion")
    }

    pub(crate) fn file(&self) -> PathBuf {
        self.legion().join("legion.toml")
    }

    /// What the config file holds.
    pub(crate) fn config(&self) -> String {
        fs::read_to_string(self.file()).unwrap()
    }

    /// The default place of the database.
    pub(crate) fn db(&self) -> PathBuf {
        self.legion().join("legion.db")
    }

    /// Runs `legion` with `args`, and no person at a terminal.
    pub(crate) fn agent(&self, args: &[&str]) -> Run {
        let mut child = process::Command::new(LEGION)
            .args(args)
            .envs(self.env())
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let (send, output) = channel();
        listen(child.stdout.take().unwrap(), send.clone());
        listen(child.stderr.take().unwrap(), send);
        Run::of(Box::new(child), output, None)
    }

    /// Runs `legion` with `args`, and a person at a terminal.
    pub(crate) fn person(&self, args: &[&str]) -> Run {
        let mut command = CommandBuilder::new(LEGION);
        command.args(args);
        self.terminal(command)
    }

    /// Runs `command` of a legion with two crates' settings, and a person at a terminal.
    pub(crate) fn person_with_two_crates(&self, command: &str) -> Run {
        let mut child = CommandBuilder::new(env::current_exe().unwrap());
        child.args([two_crates::TEST, "--exact", "--nocapture"]);
        child.env(two_crates::COMMAND, command);
        self.terminal(child)
    }

    fn terminal(&self, mut command: CommandBuilder) -> Run {
        for (key, value) in self.env() {
            command.env(key, value);
        }
        command.cwd(self.home());
        // Wide, so that no line wraps.
        let size = PtySize {
            rows: 50,
            cols: 1000,
            ..PtySize::default()
        };
        let pty = native_pty_system().openpty(size).unwrap();
        let child = pty.slave.spawn_command(command).unwrap();
        let (send, output) = channel();
        listen(pty.master.try_clone_reader().unwrap(), send);
        let keys = pty.master.take_writer().unwrap();
        Run::of(child, output, Some((keys, pty.master)))
    }

    /// The home folder, as Unix and as Windows name it.
    fn env(&self) -> [(&'static str, OsString); 2] {
        ["HOME", "USERPROFILE"].map(|key| (key, self.home().into()))
    }
}

/// Sends on what `from` gives, until it ends.
fn listen(mut from: impl Read + Send + 'static, send: Sender<Vec<u8>>) {
    thread::spawn(move || {
        let mut bytes = [0; 4096];
        while let Ok(read @ 1..) = from.read(&mut bytes) {
            if send.send(bytes[..read].to_vec()).is_err() {
                return;
            }
        }
    });
}

/// A person's keyboard, and the terminal it belongs to.
type Terminal = (Box<dyn Write + Send>, Box<dyn MasterPty + Send>);

/// One run of legion. Dropping it stops legion.
pub(crate) struct Run {
    child: Box<dyn Child + Send + Sync>,
    output: Receiver<Vec<u8>>,
    terminal: Option<Terminal>,
    seen: Vec<u8>,
    /// How many times Windows asked where the cursor is, and was told.
    told: usize,
}

impl Run {
    fn of(
        child: Box<dyn Child + Send + Sync>,
        output: Receiver<Vec<u8>>,
        terminal: Option<Terminal>,
    ) -> Self {
        Self {
            child,
            output,
            terminal,
            seen: Vec::new(),
            told: 0,
        }
    }

    /// Takes in what legion says next, within `wait`.
    fn hear(&mut self, wait: Duration) -> Result<(), RecvTimeoutError> {
        self.seen.extend(self.output.recv_timeout(wait)?);
        // A Windows terminal asks this first, and shows nothing until it is answered.
        let asked = self.seen.windows(4).filter(|b| b == b"\x1b[6n").count();
        if let Some((keys, _)) = &mut self.terminal {
            for _ in self.told..asked {
                keys.write_all(b"\x1b[1;1R").unwrap();
                keys.flush().unwrap();
            }
        }
        self.told = asked;
        Ok(())
    }

    /// Whether legion has said `text`. Spaces do not count: a Windows terminal moves the cursor
    /// instead.
    pub(crate) fn said(&self, text: &str) -> bool {
        bare(&self.all()).contains(&bare(text))
    }

    /// Waits until legion says `text`.
    #[track_caller]
    pub(crate) fn says(&mut self, text: &str) {
        while !self.said(text) {
            if let Err(e) = self.hear(PATIENCE) {
                panic!("legion did not say {text:?}: {e}\n{}", self.all());
            }
        }
    }

    /// Waits for `question`, then types `answer` and presses Enter.
    #[track_caller]
    pub(crate) fn answer(&mut self, question: &str, answer: &str) {
        self.says(question);
        let (keys, _) = self.terminal.as_mut().unwrap();
        write!(keys, "{answer}\r").unwrap();
        keys.flush().unwrap();
    }

    /// Waits until legion ends, and gives whether it ended well.
    pub(crate) fn ends(&mut self) -> bool {
        let mut left = PATIENCE;
        while self.child.try_wait().unwrap().is_none() {
            // What legion says ends only when legion does.
            if self.hear(TICK) == Err(RecvTimeoutError::Disconnected) {
                break;
            }
            left = left.saturating_sub(TICK);
            assert!(!left.is_zero(), "legion did not end\n{}", self.all());
        }
        let well = self.child.wait().unwrap().success();
        // A Windows terminal ends when it is let go.
        self.terminal = None;
        while self.hear(PATIENCE).is_ok() {}
        well
    }

    /// Whether legion goes on running, once it has had time to end.
    pub(crate) fn is_running(&mut self) -> bool {
        loop {
            match self.hear(GOING) {
                Ok(()) => {}
                Err(RecvTimeoutError::Timeout) => return self.child.try_wait().unwrap().is_none(),
                // What legion says ends only when legion does.
                Err(RecvTimeoutError::Disconnected) => return false,
            }
        }
    }

    /// Everything legion said.
    pub(crate) fn all(&self) -> String {
        plain(&String::from_utf8_lossy(&self.seen))
    }

    /// Waits until legion runs with these settings and has opened its database.
    #[track_caller]
    pub(crate) fn runs_with(&mut self, pa: &str, db: &Path, mesh: &str) {
        self.says("The database is open.");
        // What legion init showed, in the same run, comes before this line.
        let all = self.all();
        let (_, running) = all.split_once("Legion is running.").unwrap();
        for setting in [
            format!("PA {pa}"),
            format!("Database {}", db.display()),
            format!("Mesh {mesh}"),
        ] {
            assert!(bare(running).contains(&bare(&setting)), "{setting}\n{all}");
        }
        assert!(self.is_running());
    }
}

impl Drop for Run {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// The PA's default name.
pub(crate) fn default_pa() -> String {
    Legion::default().pa
}

/// `text` without its spaces and line ends.
fn bare(text: &str) -> String {
    text.split_whitespace().collect()
}

/// `text` without what only tells a terminal what to do.
fn plain(text: &str) -> String {
    let mut plain = String::new();
    let mut chars = text.chars();
    while let Some(char) = chars.next() {
        if char != '\x1b' {
            plain.push(char);
            continue;
        }
        match chars.next() {
            // A command ends with a letter or one of a few signs.
            Some('[') => drop(chars.find(|c| ('@'..='~').contains(c))),
            // The window's title ends with a bell.
            Some(']') => drop(chars.find(|c| *c == '\x07')),
            _ => {}
        }
    }
    plain
}
