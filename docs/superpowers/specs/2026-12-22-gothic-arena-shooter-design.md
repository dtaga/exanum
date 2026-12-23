# Gothic neon arena shooter: design

Status: approved 2026-12-22. All five stages are built. The materials of stage 3 are original instead of CC0 scans, so nothing was downloaded. "Quake Future" is only the folder name; the game needs its own name before any public release.

## Intent

A new-generation Quake, built in Rust: Quake's goth and speed, a Blade Runner look, Assassin's Creed's architecture, and multiplayer.

**What was asked for:** Rust, a new-generation Quake, still Quake goth, a Blade Runner look, as close to the Assassin's Creed look as possible, and multiplayer.

Everything else here is a proposal and can be changed.

## Goals

1. Movement and shooting feel fast, precise and worth mastering.
2. Matches stay responsive and fair at 100 ms round-trip latency.
3. A screenshot reads at once as a gothic neon megacity.
4. One player can always have a good match, using bots.

## Not in the first version

Campaign, accounts, matchmaking, ranked play, public server hosting, level editor, consoles, voice chat.

## What would make it a failure

- It looks good but feels slow or floaty.
- Multiplayer is added late and forces a rewrite.
- It uses Quake, Blade Runner or Assassin's Creed names, characters, logos or assets.

## The world

A rain-soaked gothic megacity at night. Cathedrals have grown into skyscrapers; neon signs are bolted to flying buttresses and holograms of saints flicker over the alleys.

- **Quake:** rust, iron, runes, occult horror, heavy weapons.
- **Blade Runner:** rain, wet reflections, neon through fog, searchlights, steam; amber and teal light.
- **Assassin's Creed:** dense detailed architecture, rooftop routes, landmark spire, hoods and layered cloth.

Characters are hooded or masked. This suits the setting and avoids lifelike faces, which are out of reach.

## The game

### Modes

1. **Deathmatch:** 2 to 8 players, free-for-all, with bots filling empty places. First to 25 kills or 10 minutes.
2. **Horde:** 1 to 4 players in co-op against escalating waves. Built second, on the same server code.

### Movement

Ground acceleration and friction, air control, bunny hopping, rocket jumping, vaulting and ledge grabs. There is no stamina. Vaulting must never slow a skilled player down.

### Weapons

| Weapon | Role | Hit type |
|---|---|---|
| Shotgun | Close-range burst | Instant |
| Nailgun | Sustained mid-range pressure | Projectile |
| Rocket launcher | Splash, area control, rocket jumps | Projectile |

### Horde enemies

- **Cyber-ghoul:** fast melee rusher.
- **Cultist gunner:** masked, keeps its distance.
- **Brute:** slow, armored, breaks walls.

### Level

One cathedral district with streets, interiors, rooftops and a central spire. Health, armor and ammo pickups respawn on timers.

Some stained glass, walls and bridges break to open new routes. These are hand-placed pieces with fixed states, not free-form destruction, so every player sees the same level. They reset each match.

### Interface

Main menu, host, join by address, settings, minimal HUD, scoreboard, death and quick respawn.

## Multiplayer

- **The server decides** hits, damage, pickups, score and broken level pieces. Players send inputs only.
- **Prediction:** a player's own movement responds immediately and is corrected if the server disagrees.
- **Interpolation:** other players move smoothly between server updates.
- **Lag compensation:** instant hits are checked against what the shooter saw, limited to 200 ms.
- **Fixed 64 Hz simulation**, separate from the display frame rate.
- **One code path:** solo play runs a local server, so solo and online never drift apart.
- **Hosting:** a player can host from the game, or run a separate server program without graphics. The first version connects over a local network or by direct address. Playing over the internet may require the host to open a port.

## Approaches

### Engine

| Option | Trade-off |
|---|---|
| **Bevy (proposed)** | Modern lighting and tooling in Rust; its API changes between releases |
| Custom renderer | Full control, but months of work before there is a game |
| Fyrox | Rust engine with an editor; smaller networking ecosystem |

### Networking

| Option | Trade-off |
|---|---|
| **Lightyear (proposed)** | Aimed at this kind of game: prediction and interpolation; more complex to learn |
| bevy_replicon | Simpler replication, but more prediction work left to us |
| Peer-to-peer rollback | Excellent for duels; poor fit for 8 players and a large level |

### Art

| Option | Trade-off |
|---|---|
| **Blender models with CC0 scanned materials (proposed)** | Closest to the look; more work and larger files |
| Fully generated in code | Quick, but looks stylized |
| Ready-made packs | Fast, but less original and with mixed styles and licenses |

## Technical constraints

- Versions checked on 2026-12-22: Bevy 0.20.1, Lightyear 0.31.0 (requires Bevy 0.20), Rust 1.97.1 or newer. Pin them.
- Movement is custom code shared by client and server. General-purpose physics is used only for cosmetic debris.
- Four parts: shared game rules, client, server, and assets. Game rules must run without graphics so they can be tested.
- Target: 60 frames per second or better at 1440p on the M4 Max. macOS first; avoid Mac-only code.
- Every outside asset is listed with its source and license.

## Build order

1. **Feel:** plain test level, movement, three weapons, on the client/server foundation from the first day.
2. **Match:** two or more players, prediction, lag compensation, scoring, bots.
3. **Look:** cathedral district, rain, neon, fog, characters, sound.
4. **Changing arena:** breakable walls, glass and bridges.
5. **Horde:** three enemies and co-op waves.

Each stage ends with something playable. **The first playable version is stages 1 and 2** in a plain level; the city follows in stage 3.

## How we know it works

- Automated tests for movement, damage, splash, pickups, scoring and match flow.
- Automated client/server tests with 100 ms latency and 2% packet loss.
- An 8-player match with bots runs for 10 minutes without a crash or disagreement about the score.
- Each stage is run and looked at, not only tested. Game feel is judged by playing it.

## Before building

- Accept the Xcode license on this Mac: Rust needs Apple's build tools.
- Install Rust with rustup.
- Approve the list of material files and sizes before any are downloaded (stage 3).

## Left to the builder

Exact speeds, damage, timings, level layout, bot behavior and code structure, within the rules above.
