# The config file

Legion has one config file, `.legion/legion.toml` in your home folder. It is all legion needs to start: the database is opened after. With no config file, `legion start` runs `legion init` first, and starts once it has been answered. With no person at a terminal it stops, and says to run `legion init`.

The file is loaded once, with `rannoch_settings::load`. A change takes effect at the next restart.

One legion runs at a time. A second `legion start` stops and says that legion is already running.

Rannoch's settings and legion's are in the same file. Each crate reads its own section.

```toml
[legion]
db = "/Users/you/legion/legion.db"
pa = "edi"
mesh = false

[store]
synchronous = "full"

[[agent]]
name = "kessel"
folder = "/Users/you/projects/kessel"
```

## Rannoch's sections

`[store]`, `[queue]`, `[lane.<name>]`, `[flow]`, `[graph]` and `[events-log]` belong to rannoch. [Its README](https://github.com/runlegion/rannoch/blob/v0.4.3/README.md#the-settings-file) lists their keys and defaults. This page gives only the values legion sets differently, and why.

| Key | Legion's value | Why |
|---|---|---|
| `[store] synchronous` | `"full"` | Rannoch's default, `"normal"`, can lose the latest saves in a power cut. When legion says a memory is saved, it is saved. Each save waits for the disk. |

## Legion's section

| Key | What it is | Default |
|---|---|---|
| `db` | Where the database file is, as a full path. | `.legion/legion.db` in your home folder |
| `pa` | The name of the team's PA, the agent that connects and prunes the record and brings conflicts to the operators. | The machine's name |
| `mesh` | Whether this machine shares the team's memory with the team's other machines: `true` or `false`. | `false` |

## Agents

Each `[[agent]]` is an agent this machine runs: its `name`, and the `folder` it works in, as a full path. An entry needs both.

## Defaults

Anything left out, or left blank, takes the default in the code: legion's for `[legion]`, rannoch's for its own sections. Who may see a memory is never a setting.

## Checking it

Legion checks the file before it starts. A wrong value, a path that is not a full one, a misspelled setting or section, an agent with no name or folder, or a file that is not valid TOML stops it, and it says which line is wrong:

```
line 5 of the config file, in `agent`: missing field `folder`
```

What is inside rannoch's own sections is not checked. One with a value that cannot be read takes all of its defaults, and nothing reports it.

## Setting it up

`legion init` says whether there is already a database where it would go, shows the settings people care about, and asks one question:

```
No database at /Users/you/.legion/legion.db. Legion will make one.
PA          puck
Database    /Users/you/.legion/legion.db
Mesh        no
Use defaults? [yes]
```

Enter takes them. A person who says no is asked, crate by crate, which settings to change. Once anything has been changed, the question is "Keep these?" instead.

Only a changed setting is written, so one that nobody changed follows the default in the code when that improves. The rest of the file is left alone, comments and line ends included. When the file does not say how the store saves, `synchronous = "full"` is written.

A database that is already there is used as it is, and never overwritten. When the folder it goes in does not exist, `legion init` makes it. `legion start` never does: if the folder is gone, perhaps with a drive that is not plugged in, it says that the database cannot be opened.

An agent passes the settings it wants, with one flag for each question, and is asked nothing:

```
legion init --pa jarvis --mesh yes
```

`legion init --help` lists the flags. With no person at a terminal, a setting with no flag is left as it is.

`legion init` checks the file first, as `legion start` does. One with a mistake in it has to be put right by hand.

## Adding settings to a crate

Each crate brings its own section. No other crate reads it.

1. Write a type for the settings, and give it `Default`, `Serialize` and `Deserialize` with `#[serde(default, deny_unknown_fields)]`, so that a misspelled setting is caught.
2. Write a `questions.toml` beside the code:

   ```toml
   name = "watch"

   [[question]]
   key = "wake"
   show = "Wake agents"
   ask = "Should legion wake agents when they have mail?"
   ```

   `name` is what a person calls these settings. `show` puts one in the summary, so give it only to a setting that people care about. `path = true` marks a path. The kind of question comes from the setting: text, or yes and no.
3. Implement `legion_config::Settings`: the section's name and the questions. The crate then reads its settings with `read()`.
4. Add `Part::of::<TheType>()` to the program's list, `PARTS` in `crates/legion/src/main.rs`.

Two crates with the same section, or a question that fits no setting, are refused when the parts are gathered.
