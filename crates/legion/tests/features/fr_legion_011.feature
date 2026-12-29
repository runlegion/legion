# Generated from FR-LEGION-011 (revision 15). Do not hand-edit.
Feature: Legion's settings are one file, and every setting has a default

  @criterion-01a2bdf6-281d-71a1-8120-9c08e5d9ca33
  Scenario: A person starts legion before setting it up
    Given a machine with no config file
    When a person starts legion
    Then they are asked what legion init asks
    And there is no database until they have answered

  @criterion-01a2bdf6-281d-71a1-8120-9c15657609ff
  Scenario: An agent starts legion before anyone has set it up
    Given a machine with no config file, and no person at a terminal
    When an agent starts legion
    Then it stops, asks nothing, and says to run legion init
    And there is no config file and no database

  @criterion-01a2bde5-c8d6-7352-9b34-165c7da4f46b
  Scenario: A person edits the config file by hand
    Given legion is running on its defaults
    When a person writes a name for the PA into the config file and starts legion again
    Then the PA has that name
    And every other setting still has its default

  @criterion-01a2bde5-c8d6-7352-9b34-16769c97bfa7
  Scenario: A builder adds settings to a crate
    Given a crate with settings, their defaults and their questions
    When a builder adds the crate to the program's list
    Then legion init offers the crate's settings under the crate's own name for them
    And the crate starts with what the person answered

  @criterion-01a2be5d-bc12-7180-8774-0a58a512e263
  Scenario: Legion starts when its database cannot be opened
    Given a config file that lists an agent, and a database that cannot be opened
    When legion starts
    Then it is running and names the agent as one it runs
    And it says that the database cannot be opened

  @criterion-01a2be6f-2ce9-75e1-b888-c12b382249a1
  Scenario: A person makes a mistake in the config file
    Given a config file that lists several agents, one of them with no folder
    When legion starts
    Then it stops, and says which line is wrong and that the folder is missing
    And the file is as the person left it

  @criterion-01a2be9c-d7f0-7572-b318-2ddf65a6e667
  Scenario: Legion is started twice
    Given legion is running
    When legion is started again
    Then the second stops and says that legion is already running
    And the first is still running
