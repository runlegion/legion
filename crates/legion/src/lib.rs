//! What the `legion` program does: `legion start` and `legion init`.

use std::ffi::OsString;
use std::fs::{self, File, TryLockError};
use std::io::{self, IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread;

use clap::{Arg, ArgMatches, Command};
use legion_config::{Change, Config, Legion, Part, Settings, Value};
use rannoch_core::Rannoch;
use rannoch_store::Store;

/// Why legion stopped.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// There is no config file, and no person to ask.
    #[error("legion has not been set up on this machine: run `legion init` first")]
    NotSetUp,
    /// Another legion runs on this machine.
    #[error("legion is already running")]
    Running,
    /// The config could not be gathered, checked or written.
    #[error(transparent)]
    Config(#[from] legion_config::Error),
    /// The config file could not be loaded.
    #[error(transparent)]
    Settings(#[from] rannoch_settings::Error),
    /// Rannoch refused to start.
    #[error(transparent)]
    Rannoch(#[from] rannoch_core::Error),
    /// The terminal or a file failed.
    #[error(transparent)]
    Io(#[from] io::Error),
}

/// Runs the command in `args`, the program's name first, with the settings that `parts` bring.
/// `start` runs until it is stopped.
///
/// # Errors
///
/// When legion cannot start, or cannot be set up.
pub fn run(parts: &[Part], args: impl IntoIterator<Item = OsString>) -> Result<(), Error> {
    // Nothing is loaded yet, so the flags are there whatever the config file holds.
    let matches = command(&Config::gather(parts)?).get_matches_from(args);
    let file = legion_config::file();
    let set_up = file.try_exists()?;
    if set_up {
        load(&file, parts)?;
    }
    if let Some(flags) = matches.subcommand_matches("init") {
        return init(parts, &file, Some(flags));
    }
    if !set_up {
        if !io::stdin().is_terminal() {
            return Err(Error::NotSetUp);
        }
        init(parts, &file, None)?;
        load(&file, parts)?;
    }
    start(parts, &file)
}

/// The commands. `init` has one flag for each question in `config`.
fn command(config: &Config) -> Command {
    let questions = config.groups().iter().flat_map(|group| &group.questions);
    let flags = questions.map(|question| {
        let flag = Arg::new(question.key.clone())
            .long(question.key.clone())
            .help(question.ask.clone());
        match question.now {
            Value::Text(_) => flag,
            Value::Path(_) => flag.value_name("path"),
            Value::YesNo(_) => flag.value_parser(["yes", "no"]),
        }
    });
    Command::new("legion")
        .about("How a team remembers, and where its agents live")
        .subcommand_required(true)
        .arg_required_else_help(true)
        .subcommand(Command::new("start").about("Start legion, until it is stopped"))
        .subcommand(
            Command::new("init")
                .about("Set legion up. With a flag, or no terminal, it asks nothing")
                .args(flags),
        )
}

/// Checks the config file, then loads it.
fn load(file: &Path, parts: &[Part]) -> Result<(), Error> {
    legion_config::check(file, parts)?;
    Ok(rannoch_settings::load(file)?)
}

/// Sets legion up from `flags`, or by asking when there are none and a person is there.
fn init(parts: &[Part], file: &Path, flags: Option<&ArgMatches>) -> Result<(), Error> {
    let config = Config::gather(parts)?;
    let flags = flags.filter(|flags| flags.args_present());
    let mut changes = flags.map_or(Ok(Vec::new()), |flags| passed(&config, flags))?;

    let mut out = io::stdout();
    let db = moved(&changes).unwrap_or_else(|| Legion::read().db);
    if db.try_exists()? {
        writeln!(
            out,
            "Found a database at {}. It will be kept.",
            db.display()
        )?;
    } else {
        writeln!(
            out,
            "No database at {}. Legion will make one.",
            db.display()
        )?;
    }
    if flags.is_none() && io::stdin().is_terminal() {
        changes = legion_init::ask(&config, &mut io::stdin().lock(), &mut out)?;
    }
    // Only a new place gets its folder. One that was there before and is gone may be a drive that
    // is not plugged in.
    if let Some(folder) = moved(&changes).as_deref().and_then(Path::parent) {
        fs::create_dir_all(folder)?;
    }
    Ok(config.write(file, &changes)?)
}

/// The settings that `flags` change.
fn passed(config: &Config, flags: &ArgMatches) -> io::Result<Vec<Change>> {
    let mut changes = Vec::new();
    for group in config.groups() {
        for question in &group.questions {
            let Some(typed) = flags.get_one::<String>(&question.key) else {
                continue;
            };
            let to = match question.now {
                Value::Text(_) => Value::Text(typed.clone()),
                Value::Path(_) => Value::Path(legion_init::full(typed)?),
                Value::YesNo(_) => Value::YesNo(typed == "yes"),
            };
            if to != question.now {
                changes.push(Change {
                    section: group.section,
                    key: question.key.clone(),
                    to,
                });
            }
        }
    }
    Ok(changes)
}

/// The new place for the database, when `changes` give it one.
fn moved(changes: &[Change]) -> Option<PathBuf> {
    changes.iter().find_map(|change| match &change.to {
        Value::Path(db) if change.section == Legion::SECTION && change.key == "db" => {
            Some(db.into())
        }
        _ => None,
    })
}

/// Starts legion from the config loaded from `file`, then opens the database.
fn start(parts: &[Part], file: &Path) -> Result<(), Error> {
    // Held for as long as legion runs. The system lets go of it however legion ends.
    let lock = File::create(file.with_extension("lock"))?;
    lock.try_lock().map_err(|e| match e {
        TryLockError::WouldBlock => Error::Running,
        TryLockError::Error(e) => Error::Io(e),
    })?;
    let mut out = io::stdout();
    writeln!(out, "Legion is running.")?;
    legion_init::show(&Config::gather(parts)?, &mut out)?;
    for agent in legion_config::agents() {
        writeln!(out, "{:<12}{}", "Agent", agent.name)?;
    }

    let db = Legion::read().db;
    let store = Store::new(db.clone(), rannoch_core::migrator());
    // Held for as long as legion runs: it keeps the store.
    let _rannoch = match Rannoch::<u16, String>::open(rannoch_core::Config {
        store: Some(Arc::new(store)),
        ..rannoch_core::Config::default()
    }) {
        Ok(rannoch) => {
            writeln!(out, "The database is open.")?;
            Some(rannoch)
        }
        Err(rannoch_core::Error::Store) => {
            eprintln!("The database at {} cannot be opened.", db.display());
            None
        }
        Err(e) => return Err(e.into()),
    };
    loop {
        thread::park();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the flags `typed` after `legion init` change.
    fn flags(typed: &[&str]) -> Vec<Change> {
        let config = Config::gather(&[Part::of::<Legion>()]).unwrap();
        let args = ["legion", "init"].iter().chain(typed);
        let matches = command(&config).try_get_matches_from(args).unwrap();
        passed(&config, matches.subcommand_matches("init").unwrap()).unwrap()
    }

    fn change(key: &str, to: Value) -> Change {
        Change {
            section: "legion",
            key: key.into(),
            to,
        }
    }

    #[test]
    fn a_yes_or_no_flag_is_a_yes_or_a_no() {
        let yes = change("mesh", Value::YesNo(true));
        assert_eq!(flags(&["--mesh", "yes"]), [yes]);
        assert_eq!(flags(&["--mesh", "no"]), []);
    }

    #[test]
    fn a_path_flag_is_a_full_path_and_the_database_is_looked_for_there() {
        let full = std::env::current_dir().unwrap().join("team.db");
        let changes = flags(&["--db", "team.db"]);
        let db = change("db", Value::Path(full.display().to_string()));
        assert_eq!(changes, [db]);
        assert_eq!(moved(&changes), Some(full));
    }
}
