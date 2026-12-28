# The config file

Legion has one config file, in TOML. Legion loads it once, before anything else starts, with `rannoch_settings::load`. A change takes effect at the next restart.

Rannoch's settings and legion's are in the same file. Each crate reads its own section.

```toml
[legion]
db = "/Users/you/legion/legion.db"
pa = "edi"    # the name this team's PA chose
mesh = false

[store]
synchronous = "full"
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
| `pa` | The name of the team's PA, the agent that connects and prunes the record and brings conflicts to the operators. | Not decided |
| `mesh` | Whether this machine shares the team's memory with the team's other machines: `true` or `false`. | `false` |

## Defaults

Anything left out takes the default in the code: legion's for `[legion]`, rannoch's for its own sections. With no file at all, everything does.

A section with a value that cannot be read, such as `mesh = "yes"`, takes all of its defaults, and nothing reports it. A file that is not valid TOML stops legion from starting.

Who may see a memory is never a setting.

## Not decided

- What the file is called, and where it lives. It has to be a fixed place, because the file is what says where the database is.
- What the PA is called before it has chosen a name. The machine's name is one idea.
