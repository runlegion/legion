# The config file

Legion has one config file, in TOML. Legion loads it once, before anything else starts, with `rannoch_settings::load`. A change takes effect at the next restart.

Rannoch's settings and legion's are in the same file. Each crate reads its own section.

```toml
[legion]
db = "/Users/you/legion/legion.db"
pa = "edi"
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

| Key | What it is | When it is missing |
|---|---|---|
| `db` | Where the database file is, as a full path. | Legion does not start. |
| `pa` | The name of the team's PA, the agent that connects and prunes the record and brings conflicts to the operators. | Legion does not start. |
| `mesh` | Whether this machine shares the team's memory with the team's other machines: `true` or `false`. | `false` |

`db` has no default on purpose. If legion guessed a path, a typo would open a new, empty database, and the team's memory would look lost.

## When something is wrong with the file

- **The file does not parse:** legion does not start.
- **The file is missing, or `[legion]` is missing or cannot be read:** legion has no `db`, so it does not start, and says so.
- **One of rannoch's sections is missing, or a value in it cannot be read:** that whole section takes rannoch's defaults, and nothing reports it.

Because a mistake can pass unseen in rannoch's sections, and a setting is easy to change, nothing that protects someone is set here. Who may see a memory is never a setting.

## Not decided

- What the file is called, and where it lives. It has to be a fixed place, because the file is what says where the database is.
- How legion makes sure `synchronous` is `"full"` when `[store]` is missing or cannot be read.
