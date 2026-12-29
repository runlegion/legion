# legion

Legion is how a team remembers, and where its agents live. A team is its members, agents and people alike. What one member learns, every member can use at the moment it matters, and the team can tell whether it helped.

An agent today starts each session knowing nothing, and has to remember to ask. Legion 0.5 is built so that it does not have to: what the team knows reaches the agent before it acts, and can still be traced to who said it, and corrected.

## Status

This is the `next` branch, the home of 0.5. It is being designed. The `legion` program here sets itself up and starts, and does nothing more yet. The released version is on `main`.

## What it is built on

Legion is an app on [rannoch](https://github.com/runlegion/rannoch), at v0.4.3. Rannoch does the work that any app of this kind needs, and legion uses it as it is:

| Need | Rannoch's |
|---|---|
| Time, waiting, and ids | `rannoch_core::clock` |
| The store, and its history | `rannoch-store`, `rannoch-events` |
| Doing work in order, with retries | `rannoch-queue`, `rannoch-flow` |
| Walking what is joined | `rannoch-graph` |
| The settings file | `rannoch-settings` |

Legion adds what only legion knows: what the team's knowledge is made of, what joins it, and who may see it.

## Crates

| Crate | What it does |
|---|---|
| `legion` | The program: `legion start` and `legion init` |
| `legion-config` | The config file, made of sections that each crate brings |
| `legion-init` | Asks a person for the settings |

## Docs

- [The config file](docs/config.md)

## Working on it

Rust 1.101, from `rust-toolchain.toml`. Every time and id comes from rannoch's clock, and `clippy.toml` refuses any other.

## License

MIT
