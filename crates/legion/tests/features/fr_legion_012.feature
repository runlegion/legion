# Generated from FR-LEGION-012 (revision 7). Do not hand-edit.
Feature: A person or an agent sets legion up with legion init

  @criterion-01a2bde5-ca31-7533-909e-e699fd4649fa
  Scenario: A person takes the defaults
    Given a machine where legion has never been set up
    When a person runs legion init and presses Enter
    Then they were shown the PA's name, where the database goes and whether memory is shared, and asked only whether to use the defaults
    And legion starts on the defaults, with a store that saves in full
    And the config file holds none of the defaults they were shown

  @criterion-01a2bde5-ca31-7533-909e-e6a3b8d1b4cd
  Scenario: A person chooses their own settings
    Given a machine where legion has never been set up, and two crates with settings
    When a person runs legion init, does not take the defaults, chooses to change one crate's settings, and names the PA
    Then they are asked nothing about the other crate's settings
    And legion starts with the PA under that name
    And every setting they did not change has its default

  @criterion-01a2bde5-ca31-7533-909e-e6b290875c02
  Scenario: A person changes one setting later
    Given a config file in which a person named the PA, set one of rannoch's settings and wrote a comment
    When they run legion init, do not keep what is shown, and answer only where the database goes
    Then they were shown the PA's name as they had set it, and asked whether to keep what was shown
    And legion starts with the database in the new place
    And everything else in the file, the comment included, is as it was

  @criterion-01a2bde5-ca31-7533-909e-e6c3556788c1
  Scenario: A person leaves halfway
    Given a config file
    When a person runs legion init, changes the PA's name, and leaves before the last question
    Then the config file is as it was

  @criterion-01a2bde5-ca31-7533-909e-e6ded8b11fb2
  Scenario: An agent sets legion up
    Given a machine where legion has never been set up, and no person at a terminal
    When an agent runs legion init and passes a name for the PA
    Then it finishes without asking anything
    And legion starts with the PA under that name
    And every other setting has its default

  @criterion-01a2bdf7-3695-77c3-b4ea-4f1f8a6f3e60
  Scenario: A person sets legion up again after losing the config file
    Given a machine where legion has a database at the default place, and its config file is gone
    When a person starts legion and takes the defaults
    Then they were told that a database was found and will be kept
    And legion starts with that database, and everything in it is as it was

  @criterion-01a2be9c-d937-7d13-bac5-e054ef1c6824
  Scenario: The database goes in a folder that does not exist
    Given a machine where legion has never been set up
    When an agent runs legion init and passes a place for the database in a folder that does not exist
    Then legion starts with its database in that place
