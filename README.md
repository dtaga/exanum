# Exanum

A fast, networked arena shooter in Rust: rocket jumps, strafe jumping and vaulting,
set in the cathedral district of a rain-soaked gothic megacity. Inspired by Quake.

**[Download for Mac, Windows or Linux](#download)** · Website: [exanum.com](https://exanum.com)

![Rocket-jumping through a stained-glass window, blasting through a wall and fighting the horde](docs/images/gameplay.webp)

*Filmed in the game, with staged starts and scripted moves.*

![The cathedral square at night in the rain, lit by stained glass and neon](docs/images/cathedral.jpg)

| | |
|---|---|
| ![A street with glowing stained-glass windows and a neon arch](docs/images/street.jpg) | ![A stone wall bursting into rubble](docs/images/breaking-wall.jpg) |
| The neon streets | Walls marked with a red cross can be broken |

![A cyber-ghoul, a cultist gunner and a brute standing in the street](docs/images/horde.jpg)

*The three enemies of the horde, posed for the picture: cyber-ghoul, cultist gunner and brute.*

## Download

| System | Download | How to start |
|---|---|---|
| Mac (12 or newer) | [exanum-mac.zip](https://github.com/dtaga/exanum/releases/latest/download/exanum-mac.zip) | Unzip and open **Exanum** |
| Windows (64-bit) | [exanum-windows.zip](https://github.com/dtaga/exanum/releases/latest/download/exanum-windows.zip) | Unzip everything, then run `exanum.exe` |
| Linux (64-bit, Vulkan) | [exanum-linux.tar.gz](https://github.com/dtaga/exanum/releases/latest/download/exanum-linux.tar.gz) | Unpack, then run `./exanum` |

This is an early version and is not signed, so your computer will warn you the first time.
On a Mac, try to open it once, then choose **Open Anyway** in System Settings > Privacy & Security.
On Windows, choose **More info**, then **Run anyway**.

The Windows and Linux versions have hardly been played yet: please
[report what goes wrong](https://github.com/dtaga/exanum/issues). What Linux needs is in the
[release notes](https://github.com/dtaga/exanum/releases/latest).

Or build it yourself with [Rust](https://rustup.rs), which takes a few minutes the first time:

```bash
cargo run --release -p qf-client
```

## Play

Choose **Play with bots** for a
deathmatch, or **Play with a bot** to face the horde.

| Control | Action |
|---|---|
| W A S D, mouse | Move, look |
| Space (hold) | Jump, and keep hopping |
| Left mouse | Fire |
| 1 2 3, wheel | Shotgun, nailgun, rocket launcher |
| Tab | Scores |
| M | Music off and on |
| F3 | Picture detail: 70%, 100% or 50% of the window |
| Esc | Release the mouse; again to leave |

**Go faster:** in the air, let go of W, hold A or D and turn smoothly the same way.
**Go higher:** jump, look down and fire a rocket. It costs health.
**Vault:** jump at a ledge while running and keep going forward.

**Break through:** walls daubed with a glowing red cross, the wooden middle of the two
gallery bridges, and the bright square-paned windows can be shot to pieces. Two or three
close shotgun blasts or a couple of rockets bring down a wall. The tunnels under the
terraces hide armor and are sealed until somebody does. All of it returns with the next match.

### Deathmatch

First to 25 kills or ten minutes. Bots fill empty places.

### Horde

One to four players together against ten waves, which grow with the number of players.
You cannot hurt each other. Whoever dies watches a friend and returns when the wave is
beaten. If everyone is down, the run starts again from the first wave.

| Enemy | |
|---|---|
| Cyber-ghoul (green) | Claws at you up close. You are faster: move back and shoot |
| Cultist gunner (red halo) | Keeps its distance and fires bursts of nails |
| Brute (furnace) | Slow and armored; its slam throws you, and walls do not stop it |

The first waves are gentle: monsters do half damage at first and full damage from wave six.
Arrows around the crosshair point at enemies out of view, red when one is close.

The shotgun slowly refills to five shells, so you are never unarmed.
Between waves you have twelve seconds, full health and fresh pickups.

## Play with others

Choose **Host** under either kind of match and hold Tab to see the address to share. On the same network that
is all. Over the internet, forward UDP port 27960 on your router to the host.

A dedicated server, with an optional port and number of players including bots:

```bash
cargo run --release -p qf-server -- 27960 8
```

With `horde` at the end, as in `-- 27960 2 horde`, it serves the horde for up to four.

There are no accounts or passwords: anyone who can reach the address can join.

## Art and sound

Everything is original and made by scripts; nothing was downloaded. Change a script, then
run it with [Blender](https://www.blender.org) to rebuild its files:

```bash
blender -b --python tools/make_models.py
```

`make_textures.py` and `make_sounds.py` work the same way. To give the game to someone, put
`crates/client/assets` next to the program as a folder called `assets`.

The amber and teal half of the district faces the crimson and violet half, so colour tells
you where you are.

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

`qf-client --shot <folder>` plays by itself for half a minute and saves screenshots;
add `--horde-only` for the horde, and `--idle` to stand still and die.
`tools/make_clip.sh <empty folder>` films the clip at the top of this page.

Breakable pieces are listed in `Level::cathedral` (`crates/sim/src/level.rs`), at most 32.
Bots learn the routes through them by themselves, from the waypoints on either side.

Want to help? See [CONTRIBUTING.md](CONTRIBUTING.md).

Design and plan: [`docs/superpowers`](docs/superpowers).
