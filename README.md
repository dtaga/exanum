# Gothic Arena (working title)

A fast, networked arena shooter in Rust: rocket jumps, strafe jumping and vaulting,
heading towards a rain-soaked gothic megacity. This is the first playable version, in a
plain test level.

## Play

```bash
cargo run --release -p qf-client
```

The first build takes a few minutes. Choose **Play solo with bots** to start at once.

| Control | Action |
|---|---|
| W A S D, mouse | Move, look |
| Space (hold) | Jump, and keep hopping |
| Left mouse | Fire |
| 1 2 3, wheel | Shotgun, nailgun, rocket launcher |
| Tab | Scores |
| Esc | Release the mouse; again to leave |

**Go faster:** in the air, let go of W, hold A or D and turn smoothly the same way.
**Go higher:** jump, look down and fire a rocket. It costs health.
**Vault:** jump at a ledge while running and keep going forward.

First to 25 kills or ten minutes. Bots fill empty places.

## Play with others

Choose **Host a game** and hold Tab to see the address to share. On the same network that
is all. Over the internet, forward UDP port 27960 on your router to the host.

A dedicated server, with an optional port and number of players including bots:

```bash
cargo run --release -p qf-server -- 27960 8
```

There are no accounts or passwords: anyone who can reach the address can join.

## Code

| Folder | Contents |
|---|---|
| `crates/sim` | Every game rule, with no engine or network code |
| `crates/net` | What travels over the network, and client prediction |
| `crates/server` | The authoritative server, as a program and a library |
| `crates/client` | Menu, controls, drawing, effects |

```bash
cargo test --workspace
```

`qf-client --shot <folder>` plays by itself for 20 seconds and saves screenshots.

Design and plan: [`docs/superpowers`](docs/superpowers).
