//! `fr_legion_011.feature`.

use std::{env, fs};

use crate::machine::{Machine, default_pa};

#[test]
fn criterion_01a2bdf6_281d_71a1_8120_9c08e5d9ca33_a_person_starts_legion_before_setting_it_up() {
    // Given a machine with no config file
    let machine = Machine::new();

    // When a person starts legion
    let mut run = machine.person(&["start"]);

    // Then they are asked what legion init asks
    run.says("Use defaults? [yes]");
    let other = Machine::new();
    let mut init = other.person(&["init"]);
    init.says("Use defaults? [yes]");
    for shown in ["PA", "Database", "Mesh"] {
        assert!(run.said(shown) && init.said(shown));
    }

    // And there is no database until they have answered
    assert!(!machine.legion().exists());
    assert!(!run.said("Legion is running."));
    run.answer("Use defaults?", "");
    run.says("The database is open.");
    assert!(machine.db().exists());
}

#[test]
fn criterion_01a2bdf6_281d_71a1_8120_9c15657609ff_an_agent_starts_legion_before_anyone_has_set_it_up()
 {
    // Given a machine with no config file, and no person at a terminal
    let machine = Machine::new();

    // When an agent starts legion
    let mut run = machine.agent(&["start"]);

    // Then it stops, asks nothing, and says to run legion init
    assert!(!run.ends());
    assert!(run.said("run `legion init`"), "{}", run.all());
    assert!(!run.said("?"), "{}", run.all());

    // And there is no config file and no database
    assert_eq!(fs::read_dir(machine.home()).unwrap().count(), 0);
}

#[test]
fn criterion_01a2bde5_c8d6_7352_9b34_165c7da4f46b_a_person_edits_the_config_file_by_hand() {
    // Given legion is running on its defaults
    let machine = Machine::with("");
    let mut run = machine.agent(&["start"]);
    run.runs_with(&default_pa(), &machine.db(), "no");

    // When a person writes a name for the PA into the config file and starts legion again
    fs::write(machine.file(), "[legion]\npa = \"jarvis\"\n").unwrap();
    drop(run);
    let mut run = machine.agent(&["start"]);

    // Then the PA has that name, and every other setting still has its default
    run.runs_with("jarvis", &machine.db(), "no");
}

#[test]
fn criterion_01a2bde5_c8d6_7352_9b34_16769c97bfa7_a_builder_adds_settings_to_a_crate() {
    // Given a crate with settings, their defaults and their questions
    // When a builder adds the crate to the program's list
    let machine = Machine::new();
    let mut init = machine.person_with_two_crates("init");

    // Then legion init offers the crate's settings under the crate's own name for them
    init.says("Wake agents no");
    init.answer("Use defaults?", "no");
    init.answer("Change the basics?", "no");
    init.answer("Change the night watch?", "yes");
    init.answer("Wake agents for mail? [no]", "yes");
    assert!(init.ends(), "{}", init.all());

    // And the crate starts with what the person answered
    let mut run = machine.person_with_two_crates("start");
    run.runs_with(&default_pa(), &machine.db(), "no");
    run.says("Wake agents yes");
}

#[test]
fn criterion_01a2be5d_bc12_7180_8774_0a58a512e263_legion_starts_when_its_database_cannot_be_opened()
{
    // Given a config file that lists an agent, and a database that cannot be opened
    let folder = env::temp_dir();
    let machine = Machine::with(&format!(
        "[[agent]]\nname = \"kessel\"\nfolder = '{}'\n",
        folder.display()
    ));
    fs::create_dir(machine.db()).unwrap();

    // When legion starts
    let mut run = machine.agent(&["start"]);

    // Then it says that the database cannot be opened
    run.says(&format!(
        "The database at {} cannot be opened.",
        machine.db().display()
    ));

    // And it is running and names the agent as one it runs
    run.says("Legion is running.");
    run.says("Agent kessel");
    assert!(run.is_running());
}

#[test]
fn criterion_01a2be6f_2ce9_75e1_b888_c12b382249a1_a_person_makes_a_mistake_in_the_config_file() {
    // Given a config file that lists several agents, one of them with no folder
    let folder = env::temp_dir();
    let text = format!(
        "[[agent]]\nname = \"kessel\"\nfolder = '{0}'\n\n[[agent]]\nname = \"smugglr\"\n\n[[agent]]\nname = \"ledger\"\nfolder = '{0}'\n",
        folder.display()
    );
    let machine = Machine::with(&text);

    // When legion starts
    let mut run = machine.agent(&["start"]);

    // Then it stops, and says which line is wrong and that the folder is missing
    assert!(!run.ends());
    assert!(run.said("line 5 of the config file"), "{}", run.all());
    assert!(run.said("missing field `folder`"), "{}", run.all());
    assert!(!run.said("Legion is running."));

    // And the file is as the person left it
    assert_eq!(machine.config(), text);
}

#[test]
fn criterion_01a2be9c_d7f0_7572_b318_2ddf65a6e667_legion_is_started_twice() {
    // Given legion is running
    let machine = Machine::with("");
    let mut first = machine.agent(&["start"]);
    first.says("The database is open.");

    // When legion is started again
    let mut second = machine.agent(&["start"]);

    // Then the second stops and says that legion is already running
    assert!(!second.ends());
    assert!(second.said("legion is already running"), "{}", second.all());

    // And the first is still running
    assert!(first.is_running());
}
