# The config file

Legion has one config file, in TOML. Legion loads it once, before anything else starts, with `rannoch_settings::load`. A change takes effect at the next restart.

Rannoch's settings and legion's are in the same file. Each crate reads its own section.

```toml
[store]
synchronous = "full"
```

## Rannoch's sections

`[store]`, `[queue]`, `[lane.<name>]`, `[flow]`, `[graph]` and `[events-log]` belong to rannoch. [Its README](https://github.com/runlegion/rannoch/blob/v0.4.3/README.md#the-settings-file) lists their keys and defaults. This page gives only the values legion sets differently, and why.

| Key | Legion's value | Why |
|---|---|---|
| `[store] synchronous` | `"full"` | Rannoch's default, `"normal"`, can lose the latest saves in a power cut. When legion says a memory is saved, it is saved. Each save waits for the disk. |

## Legion's section

`[legion]` is for settings that only legion needs. There are none yet.

## When something is wrong with the file

- **The file does not parse:** legion does not start.
- **The file is missing:** every setting takes rannoch's default, so `synchronous` is `"normal"`.
- **A section is missing, or a value in it cannot be read:** that whole section takes its defaults, and nothing reports it.

Because a mistake can pass unseen, nothing that protects someone is set here. Who may see a memory is never a setting.

## Not decided

- What the file is called, and where it lives.
- How legion makes sure `synchronous` is `"full"` when the file is missing or the section cannot be read.
