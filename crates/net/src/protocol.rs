use bevy::ecs::entity::{EntityMapper, MapEntities};
use bevy::prelude::*;
use lightyear::prelude::input::native;
use lightyear::prelude::*;
use qf_sim::{PlayerCmd, PlayerState, Projectile, Weapon};
use serde::{Deserialize, Serialize};

/// The full simulated state of a player or monster. Monsters have no [`PlayerInfo`].
#[derive(Component, Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct NetPlayer(pub PlayerState);

/// What the scoreboard shows about a player.
#[derive(Component, Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PlayerInfo {
    pub id: u64,
    pub name: String,
    pub is_bot: bool,
    pub kills: i32,
    pub deaths: u32,
}

/// State of the match. Exactly one entity has this.
#[derive(Component, Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct MatchInfo {
    /// False during the break between matches, when everyone is frozen.
    pub playing: bool,
    pub seconds_left: u16,
    /// One bit per pickup in the level: set when it can be taken.
    pub pickups: u32,
    /// One bit per breakable piece: set when it is gone.
    pub broken: u32,
    /// One bit per breakable piece: set when it is badly damaged or gone.
    pub cracked: u32,
    /// Present when playing against the horde.
    pub horde: Option<HordeInfo>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct HordeInfo {
    /// Zero before the first wave.
    pub wave: u8,
    /// Monsters of this wave still to be beaten. While it is zero,
    /// [`MatchInfo::seconds_left`] counts down to the next wave.
    pub monsters: u16,
    pub won: bool,
}

/// One step of input. Mirrors [`PlayerCmd`], which cannot depend on the engine.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, Reflect)]
pub struct Input {
    pub forward: f32,
    pub right: f32,
    pub yaw: f32,
    pub pitch: f32,
    pub buttons: u8,
    pub weapon: u8,
}

impl MapEntities for Input {
    fn map_entities<M: EntityMapper>(&mut self, _: &mut M) {}
}

impl From<PlayerCmd> for Input {
    fn from(c: PlayerCmd) -> Self {
        let PlayerCmd { forward, right, yaw, pitch, buttons, weapon } = c;
        Self { forward, right, yaw, pitch, buttons, weapon }
    }
}

impl From<&Input> for PlayerCmd {
    fn from(i: &Input) -> Self {
        let &Input { forward, right, yaw, pitch, buttons, weapon } = i;
        Self { forward, right, yaw, pitch, buttons, weapon }
    }
}

/// Sent once by a client after connecting.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Hello {
    pub name: String,
}

/// Things that happened, for sounds and on-screen feedback.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Notice {
    /// The receiver hurt somebody.
    Hit {
        amount: u16,
    },
    /// The receiver was hurt.
    Hurt {
        amount: u16,
        from: Option<Vec3>,
    },
    Kill {
        killer: Option<String>,
        victim: String,
        weapon: Option<Weapon>,
    },
    Pickup {
        text: String,
    },
    /// A rocket hit a player here.
    Explosion {
        pos: Vec3,
    },
}

/// Reliable, ordered channel for [`Hello`] and [`Notice`].
pub struct Events;

/// Must be added after Lightyear's client or server plugins.
pub struct ProtocolPlugin;

impl Plugin for ProtocolPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(native::InputPlugin::<Input> {
            config: lightyear::input::prelude::InputConfig {
                // Tells the server how far in the past each client sees other players.
                lag_compensation: true,
                ..default()
            },
        });
        app.component::<NetPlayer>()
            .replicate()
            .predict()
            .with_rollback_condition(differs)
            .add_interpolation_with(interpolate);
        app.component::<PlayerInfo>().replicate();
        app.component::<MatchInfo>().replicate();

        app.add_channel::<Events>(ChannelSettings {
            mode: ChannelMode::OrderedReliable(ReliableSettings::default()),
            ..default()
        })
        .add_direction(NetworkDirection::Bidirectional);
        app.register_message::<Hello>().add_direction(NetworkDirection::ClientToServer);
        app.register_message::<Notice>().add_direction(NetworkDirection::ServerToClient);
    }
}

/// Whether the server disagrees with a prediction enough to replay it.
fn differs(server: &NetPlayer, predicted: &NetPlayer) -> bool {
    let (a, b) = (&server.0, &predicted.0);
    let apart = |x: Vec3, y: Vec3, limit: f32| x.distance_squared(y) > limit * limit;
    apart(a.pos, b.pos, 0.005)
        || apart(a.vel, b.vel, 0.02)
        || (a.health, a.armor, a.ammo, a.weapon) != (b.health, b.armor, b.ammo, b.weapon)
        || (a.cooldown, a.shot_count, a.spawn_count, a.grounded)
            != (b.cooldown, b.shot_count, b.spawn_count, b.grounded)
        || a.shots.len() != b.shots.len()
        || a.shots.iter().zip(&b.shots).any(|(x, y)| x.id != y.id || apart(x.pos, y.pos, 0.05))
}

/// Blends two received states of another player.
fn interpolate(from: NetPlayer, to: NetPlayer, t: f32) -> NetPlayer {
    let (from, to) = (from.0, to.0);
    if from.spawn_count != to.spawn_count || !from.alive() {
        // Respawned: appear at the new place instead of gliding there.
        return NetPlayer(if t < 1.0 { from } else { to });
    }
    let turn = (to.yaw - from.yaw + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU)
        - std::f32::consts::PI;
    let shots = from
        .shots
        .iter()
        .map(|a| match to.shots.iter().find(|b| b.id == a.id) {
            Some(b) => Projectile { pos: a.pos.lerp(b.pos, t), ..*a },
            None => *a,
        })
        .collect();
    NetPlayer(PlayerState {
        pos: from.pos.lerp(to.pos, t),
        vel: from.vel.lerp(to.vel, t),
        yaw: from.yaw + turn * t,
        pitch: from.pitch + (to.pitch - from.pitch) * t,
        shots,
        ..from
    })
}
