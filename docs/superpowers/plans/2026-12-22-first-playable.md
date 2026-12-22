# First Playable (stages 1 and 2) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A playable networked deathmatch in a plain test level: fast movement, three weapons, bots, 2 to 8 players.

**Architecture:** `qf-sim` holds every game rule as plain Rust, with no engine or network code. The server owns a `Match` from `qf-sim` and copies its player states onto replicated entities; the client runs the same `step_player` to predict its own player. Solo and hosted games start the same server on a background thread and join it over localhost UDP, so there is only one code path.

**Tech Stack:** Rust 2024, Bevy 0.20.1, Lightyear 0.31.0 (UDP, netcode, native inputs), glam (the version Bevy uses), serde.

**Spec:** `docs/superpowers/specs/2026-12-22-gothic-arena-shooter-design.md`

## Global Constraints

- Bevy `=0.20.1`, Lightyear `=0.31.0`, Rust 1.97.1 or newer.
- Fixed 64 Hz simulation. Lag compensation limited to 200 ms.
- 2 to 8 players, bots fill empty places. First to 25 kills or 10 minutes.
- Clients send inputs only. The server decides hits, damage, pickups and score.
- `qf-sim` must not depend on Bevy or Lightyear.
- No Quake, Blade Runner or Assassin's Creed names or assets. No Mac-only code.
- Units: metres, seconds, Y up. Yaw 0 looks along -Z.

## Review Focus

1. Malformed input (NaN angles, oversized move axes): sanitised, never corrupts a match. Task 1.
2. Rocket fired at point-blank against a wall: explodes in front of the wall, not behind it. Task 2.
3. A player leaves mid-match or while dead: removed cleanly, a bot takes the place. Task 3.
4. Two players die on the same tick or kill each other: both scored, no panic. Task 3.
5. Server missing, full or lost: the client returns to the menu with a readable message. Task 6.

## Files

| File | Responsibility |
|---|---|
| `crates/sim/src/level.rs` | Boxes, spawns, pickups, waypoints; sweep and ray tests |
| `crates/sim/src/player.rs` | `PlayerCmd`, `PlayerState`, `step_player` |
| `crates/sim/src/weapons.rs` | Weapon stats, firing, projectiles, splash |
| `crates/sim/src/game.rs` | `Match`: damage, pickups, score, respawn, rewind |
| `crates/sim/src/bot.rs` | Bot decisions, producing a `PlayerCmd` |
| `crates/net/src/lib.rs` | Replicated components, protocol, connection constants |
| `crates/server/src/lib.rs`, `main.rs` | Headless server app; library so clients can host |
| `crates/client/src/*.rs` | Menu, input, prediction, view, effects, HUD |

---

### Task 1: Level collision and movement

**Files:** create `level.rs`, `player.rs`; tests in `crates/sim/tests/movement.rs`.

**Interfaces, produces:**
- `Aabb { min: Vec3, max: Vec3 }`; `Level { solids: Vec<Solid>, spawns, pickups, waypoints }`, `Level::arena()`
- `Level::sweep(&self, from: Vec3, delta: Vec3, half: Vec3) -> Hit { t: f32, normal: Vec3 }`
- `Level::raycast(&self, from: Vec3, dir: Vec3, max: f32) -> Option<f32>`
- `PlayerCmd { forward: f32, right: f32, yaw: f32, pitch: f32, buttons: u8, weapon: u8 }`, `sanitized()`
- `step_player(&mut PlayerState, &PlayerCmd, &Level, &[Target]) -> StepOutput`; `TICK_HZ = 64`, `DT`

- [ ] Write failing tests: running reaches 10 m/s and no more; standing still stops within 1 s; jump apex is 1.3 to 1.6 m; strafe-jumping for 4 s exceeds 12 m/s; holding forward only while hopping stays at or below 10.5 m/s; 0.5 m steps are climbed; a 2 m ledge is climbed and keeps at least 90% of entry speed; players never end inside a solid after 20,000 random ticks; NaN input leaves finite state; identical inputs give identical states.
- [ ] Run `cargo test -p qf-sim`; expect failure.
- [ ] Implement. QuakeWorld acceleration: ground accel 10, friction 6, air wish-speed cap 0.8 m/s; gravity 25; jump 8.5.
- [ ] Run again; expect pass. Commit.

### Task 2: Weapons

**Files:** create `weapons.rs`; tests in `crates/sim/tests/weapons.rs`.

**Interfaces, produces:** `Weapon { Shotgun, Nailgun, Rocket }`, `Weapon::stats()`, `Projectile { id, weapon, pos, vel, age }`, `pellet_dirs(&PlayerState) -> impl Iterator<Item = Vec3>`, `splash(distance: f32) -> f32`. Projectiles live in `PlayerState::shots` so firing and self-knockback are predicted.

| Weapon | Damage | Interval | Speed | Ammo at spawn / max |
|---|---|---|---|---|
| Shotgun | 10 pellets of 7 | 0.8 s | instant | 15 / 50 |
| Nailgun | 11 | 0.1 s | 50 m/s | 0 / 200 |
| Rocket | 100 direct, 100 splash falling to 0 at 4 m | 0.8 s | 28 m/s | 0 / 30 |

- [ ] Write failing tests: fire rate per weapon; no fire without ammo; a rocket jump clears at least 4 m against 1.5 m for a plain jump; a point-blank rocket explodes on the near side of the wall; splash does not pass through walls; pellet spread is identical for identical state.
- [ ] Implement, run, commit.

### Task 3: Match rules

**Files:** create `game.rs`; tests in `crates/sim/tests/game.rs`.

**Interfaces, produces:** `Match::new(Level)`, `add_player(PlayerId, name, is_bot)`, `remove_player(PlayerId)`, `set_cmd(PlayerId, PlayerCmd, rewind_ticks: f32)`, `step() -> Vec<GameEvent>`, `phase()`, `players()`.

- [ ] Write failing tests: shotgun kills and scores; self-kill costs a point; mutual kill scores both; armor absorbs two thirds; pickups respawn; respawn after 1.5 s; match ends at 25 kills and at 10 minutes, then restarts after 10 s; rewinding hits a target where it was; rewind is limited to 200 ms; leaving while dead is safe.
- [ ] Implement, run, commit.

### Task 4: Bots

**Files:** create `bot.rs`; tests in `crates/sim/tests/bots.rs`.

**Interfaces, produces:** `BotBrain::new(seed)`, `think(&mut self, me: PlayerId, game: &Match) -> PlayerCmd`.

- [ ] Write failing tests: a bot visits at least half the waypoints in 90 s; 8 bots play 10 simulated minutes with every state finite, nobody inside a wall, and scores matching kill events; at least 10 kills happen.
- [ ] Implement, run, commit.

### Task 5: Networking and server

**Files:** `crates/net/src/lib.rs`, `crates/server/src/lib.rs`, `main.rs`; tests in `crates/server/tests/online.rs`.

**Interfaces, produces:** `NetPlayer(PlayerState)`, `PlayerInfo`, `MatchInfo`, `ProtocolPlugin`, `ServerConfig { port, max_players: 8, fill_to }`, `build_server(ServerConfig) -> App`, `client_bundle(...)`.

- [ ] Write failing tests with real UDP on localhost: a client connects and gets a player; held-forward input moves it on the server; under 100 ms round trip and 2% loss, the predicted position matches the server to within 0.1 m after stopping; a leaving client is replaced by a bot; two clients agree on scores.
- [ ] Implement, run, commit.

### Task 6: Playable client

**Files:** `crates/client/src/{main,menu,input,predict,view,effects,hud}.rs`.

- [ ] Menu: Solo, Host, Join by address, Quit. Connection failures return here with a message.
- [ ] Mouse look, WASD, space, 1/2/3 and wheel for weapons, Esc releases the mouse, Tab shows scores.
- [ ] First-person weapon, other players, projectiles, tracers, explosions, HUD, scoreboard, kill feed.
- [ ] `--shot <path>` development option: plays for a few seconds, saves a screenshot, exits.
- [ ] Run it, look at the screenshots, fix what looks wrong. Commit.

### Task 7: Whole-game check

- [ ] `cargo test --workspace`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo fmt --check`.
- [ ] 8-player match with bots for 10 minutes on the real server with no crash or score disagreement.
- [ ] README with how to run, controls and hosting. Commit.
