# Helping out

Bug reports, ideas and pull requests are all welcome. Issues labelled
[`good first issue`](https://github.com/dtaga/gothic-arena/labels/good%20first%20issue)
are small and explain where to begin.

## Reporting a problem

Say what you did, what happened, and which system and graphics card you have.
Start the game from a terminal and add the last lines it printed.

## Changing the game

You need [Rust](https://rustup.rs). On Linux, also the packages listed in
[`build.yml`](.github/workflows/build.yml).

```bash
cargo run --release -p qf-client
```

- **Rules** (weapons, monsters, movement, the level) are in `crates/sim`. They know nothing
  about graphics or the network, and the server and the players' computers run the same code,
  so a rule must give the same result everywhere.
- **What you see and hear** is in `crates/client`.
- Change a rule and you change the game for everyone in a match: raise `PROTOCOL_ID` in
  `crates/net/src/lib.rs`, so that different versions do not meet.
- **Art and sound** come from the scripts in `tools`. Please do not add files from elsewhere,
  or names, logos or characters from other games.

Before you open a pull request:

```bash
cargo fmt
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

Add a test for a new rule. `crates/sim/tests` has many short examples.

By contributing you agree that your work is shared under the [MIT license](LICENSE).
