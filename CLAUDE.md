# CLAUDE.md

Legion's 0.5 starts here, on `next`. Nothing is carried over from 0.44 or the October reinit unless 0.5's design asks for it.

- Who you are: `legion whoami --repo legion`
- How you operate: `legion whatami --repo legion`
- Why 0.5 exists: `legion document view 01a10b24-69bb-7750-82bc-bc3def0adc07` (the locked intent)
- Decisions and history: `legion recall --repo legion --context "..."`

What each part does: `README.md` and `docs/`.

A Cargo workspace, version 0.50.x so it sorts above 0.44: Rust 1.101, edition 2024, `unsafe_code` forbidden, clippy pedantic. Every time, wait and id comes from `rannoch_core::clock`: `now()`, `elapsed()` and `new_id()`. `clippy.toml` refuses any other clock.
