//! `fr_legion_012.feature`.

use std::fs;
use std::path::Path;

use rannoch_store::{Opened, Store};

use crate::machine::{Machine, default_pa};

#[test]
fn criterion_01a2bde5_ca31_7533_909e_e699fd4649fa_a_person_takes_the_defaults() {
    // Given a machine where legion has never been set up
    let machine = Machine::new();

    // When a person runs legion init and presses Enter
    let mut init = machine.person(&["init"]);
    init.answer("Use defaults? [yes]", "");

    // Then they were shown the PA's name, where the database goes and whether memory is shared,
    // and asked only whether to use the defaults
    assert!(init.ends(), "{}", init.all());
    assert!(init.said(&format!("PA {}", default_pa())));
    assert!(init.said(&format!("Database {}", machine.db().display())));
    assert!(init.said("Mesh no"));
    assert_eq!(init.all().matches('?').count(), 1, "{}", init.all());

    // And legion starts on the defaults, with a store that saves in full
    let mut run = machine.agent(&["start"]);
    run.runs_with(&default_pa(), &machine.db(), "no");
    assert_eq!(synchronous(&machine), FULL);

    // And the config file holds none of the defaults they were shown
    assert_eq!(machine.config(), "[store]\nsynchronous = \"full\"\n");
}

/// `SQLite`'s number for a commit that waits for the disk.
const FULL: i64 = 2;

/// How rannoch's store saves with this machine's config file. Each connection has its own, so
/// it cannot be read from the running legion. This is the one test that loads the settings here:
/// a process loads them once.
fn synchronous(machine: &Machine) -> i64 {
    rannoch_settings::load(&machine.file()).unwrap();
    let _store = Store::new(machine.db(), rannoch_core::migrator());
    Store::connection()
        .unwrap()
        .query_row("PRAGMA synchronous", [], |row| row.get(0))
        .unwrap()
}

#[test]
fn criterion_01a2bde5_ca31_7533_909e_e6a3b8d1b4cd_a_person_chooses_their_own_settings() {
    // Given a machine where legion has never been set up, and two crates with settings
    let machine = Machine::new();

    // When a person runs legion init, does not take the defaults, chooses to change one crate's
    // settings, and names the PA
    let mut init = machine.person_with_two_crates("init");
    init.answer("Use defaults?", "no");
    init.answer("Change the basics?", "yes");
    init.answer("What should your PA be called?", "jarvis");
    init.answer("Where should the database go?", "");
    init.answer("Share memory with other machines on your team?", "");
    init.answer("Change the night watch?", "");

    // Then they are asked nothing about the other crate's settings
    assert!(init.ends(), "{}", init.all());
    assert!(!init.said("Wake agents for mail?"), "{}", init.all());

    // And legion starts with the PA under that name, and every setting they did not change has
    // its default
    let mut run = machine.person_with_two_crates("start");
    run.runs_with("jarvis", &machine.db(), "no");
    run.says("Wake agents no");
}

#[test]
fn criterion_01a2bde5_ca31_7533_909e_e6b290875c02_a_person_changes_one_setting_later() {
    // Given a config file in which a person named the PA, set one of rannoch's settings and
    // wrote a comment
    let before =
        "# ours\n[legion]\npa = \"jarvis\" # for now\n\n[store]\nsynchronous = \"normal\"\n";
    let machine = Machine::with(before);
    let db = machine.home().join("team.db");

    // When they run legion init, do not keep what is shown, and answer only where the database
    // goes
    let mut init = machine.person(&["init"]);
    init.says("PA jarvis");
    init.answer("Keep these? [yes]", "no");
    init.answer("What should your PA be called? [jarvis]", "");
    init.answer("Where should the database go?", &db.display().to_string());
    init.answer("Share memory with other machines on your team?", "");

    // Then they were shown the PA's name as they had set it, and asked whether to keep what was
    // shown
    assert!(init.ends(), "{}", init.all());

    // And legion starts with the database in the new place
    let mut run = machine.agent(&["start"]);
    run.runs_with("jarvis", &db, "no");
    assert!(db.exists() && !machine.db().exists());

    // And everything else in the file, the comment included, is as it was
    let after = machine.config();
    let (new, rest): (Vec<_>, Vec<_>) = after
        .split_inclusive('\n')
        .partition(|line| line.starts_with("db = "));
    assert_eq!(new.len(), 1, "{after}");
    assert_eq!(rest.concat(), before);
}

#[test]
fn criterion_01a2bde5_ca31_7533_909e_e6c3556788c1_a_person_leaves_halfway() {
    // Given a config file
    let before = "# ours\n[legion]\npa = \"friday\"\n";
    let machine = Machine::with(before);

    // When a person runs legion init, changes the PA's name, and leaves before the last question
    let mut init = machine.person(&["init"]);
    init.answer("Keep these?", "no");
    init.answer("What should your PA be called?", "jarvis");
    init.says("Where should the database go?");
    drop(init);

    // Then the config file is as it was
    assert_eq!(machine.config(), before);
}

#[test]
fn criterion_01a2bde5_ca31_7533_909e_e6ded8b11fb2_an_agent_sets_legion_up() {
    // Given a machine where legion has never been set up, and no person at a terminal
    let machine = Machine::new();

    // When an agent runs legion init and passes a name for the PA
    let mut init = machine.agent(&["init", "--pa", "jarvis"]);

    // Then it finishes without asking anything
    assert!(init.ends(), "{}", init.all());
    assert!(!init.said("?"), "{}", init.all());

    // And legion starts with the PA under that name, and every other setting has its default
    let mut run = machine.agent(&["start"]);
    run.runs_with("jarvis", &machine.db(), "no");
}

#[test]
fn criterion_01a2bdf7_3695_77c3_b4ea_4f1f8a6f3e60_a_person_sets_legion_up_again_after_losing_the_config_file()
 {
    // Given a machine where legion has a database at the default place, and its config file is
    // gone
    let machine = Machine::with("");
    machine.agent(&["start"]).says("The database is open.");
    let keep = "CREATE TABLE kept (note TEXT); INSERT INTO kept VALUES ('buy milk')";
    note(&machine.db(), keep);
    fs::remove_file(machine.file()).unwrap();

    // When a person starts legion and takes the defaults
    let mut run = machine.person(&["start"]);
    run.answer("Use defaults?", "");

    // Then they were told that a database was found and will be kept
    run.says(&format!(
        "Found a database at {}. It will be kept.",
        machine.db().display()
    ));

    // And legion starts with that database, and everything in it is as it was
    run.runs_with(&default_pa(), &machine.db(), "no");
    drop(run);
    assert_eq!(note(&machine.db(), ""), "buy milk");
}

/// Runs `sql` on the legion database at `db`, then gives the note kept in it.
fn note(db: &Path, sql: &str) -> String {
    let Opened::Ready(conn) = rannoch_store::open(db, &rannoch_core::migrator()).unwrap() else {
        panic!("this is not a database that legion has opened");
    };
    conn.execute_batch(sql).unwrap();
    conn.query_row("SELECT note FROM kept", [], |row| row.get(0))
        .unwrap()
}

#[test]
fn criterion_01a2be9c_d937_7d13_bac5_e054ef1c6824_the_database_goes_in_a_folder_that_does_not_exist()
 {
    // Given a machine where legion has never been set up
    let machine = Machine::new();

    // When an agent runs legion init and passes a place for the database in a folder that does
    // not exist, the second time for a place that is already set
    let db = machine.home().join("team").join("memory").join("team.db");
    for _ in 0..2 {
        let mut init = machine.agent(&["init", "--db", db.to_str().unwrap()]);
        assert!(init.ends(), "{}", init.all());
        fs::remove_dir(db.parent().unwrap()).unwrap();
    }
    let mut init = machine.agent(&["init"]);
    assert!(init.ends(), "{}", init.all());

    // Then legion starts with its database in that place
    let mut run = machine.agent(&["start"]);
    run.runs_with(&default_pa(), &db, "no");
    assert!(db.exists());
}
