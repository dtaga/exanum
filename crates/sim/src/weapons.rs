use crate::{DT, Level, PlayerState, Rng, level::segment_box, ticks};
use glam::{Quat, Vec3};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[repr(u8)]
pub enum Weapon {
    #[default]
    Shotgun = 0,
    Nailgun = 1,
    Rocket = 2,
}

#[derive(Clone, Copy, Debug)]
pub struct WeaponStats {
    pub name: &'static str,
    /// Damage of one pellet, nail or direct rocket hit.
    pub damage: f32,
    /// Steps between shots.
    pub interval: u8,
    /// Projectile speed; zero means the shot lands instantly.
    pub speed: f32,
    pub start_ammo: u8,
    pub max_ammo: u8,
}

const STATS: [WeaponStats; 3] = [
    WeaponStats {
        name: "Shotgun",
        damage: 7.0,
        interval: ticks(0.8) as u8,
        speed: 0.0,
        start_ammo: 15,
        max_ammo: 50,
    },
    WeaponStats {
        name: "Nailgun",
        damage: 11.0,
        interval: ticks(0.1) as u8,
        speed: 50.0,
        start_ammo: 0,
        max_ammo: 200,
    },
    WeaponStats {
        name: "Rocket Launcher",
        damage: 100.0,
        interval: ticks(0.8) as u8,
        speed: 28.0,
        start_ammo: 0,
        max_ammo: 30,
    },
];

impl Weapon {
    pub const ALL: [Weapon; 3] = [Weapon::Shotgun, Weapon::Nailgun, Weapon::Rocket];

    pub fn from_index(index: u8) -> Option<Self> {
        Self::ALL.get(index as usize).copied()
    }

    pub fn stats(self) -> &'static WeaponStats {
        &STATS[self as usize]
    }
}

pub const PELLETS: usize = 10;
pub const SHOTGUN_RANGE: f32 = 60.0;
const SHOTGUN_SPREAD: f32 = 0.07;
pub const SPLASH_RADIUS: f32 = 4.0;
/// Speed added by a full-strength explosion.
pub const SPLASH_PUSH: f32 = 10.0;
const PROJECTILE_LIFE: u16 = ticks(4.0) as u16;
/// Nails and rockets are slightly thicker against players than against walls.
const PROJECTILE_RADIUS: f32 = 0.1;

/// A nail or rocket in flight.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Projectile {
    /// Unique among one player's recent shots.
    pub id: u16,
    pub weapon: Weapon,
    pub pos: Vec3,
    pub vel: Vec3,
    pub age: u16,
}

/// Another player that projectiles can hit.
#[derive(Clone, Copy, Debug)]
pub struct Target {
    pub id: u64,
    pub pos: Vec3,
    /// Half the size of its collision box.
    pub half: Vec3,
}

/// The end of a projectile's flight.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Impact {
    pub weapon: Weapon,
    pub pos: Vec3,
    pub direct: Option<u64>,
    /// The breakable piece of the level it hit.
    pub piece: Option<u8>,
}

/// Directions of the shotgun pellets for the shot the player is about to fire,
/// or has just fired if `shot_count` has not moved on.
pub fn pellet_dirs(player: &PlayerState) -> impl Iterator<Item = Vec3> + use<> {
    let mut rng = Rng::new(player.shot_count as u64 + 1);
    let aim = Quat::from_rotation_y(player.yaw) * Quat::from_rotation_x(player.pitch);
    (0..PELLETS).map(move |_| {
        let angle = rng.range(0.0, std::f32::consts::TAU);
        let radius = rng.range(0.0, 1.0).sqrt() * SHOTGUN_SPREAD;
        (aim * Vec3::new(angle.cos() * radius, angle.sin() * radius, -1.0)).normalize()
    })
}

/// Distance along `dir` at which a ray hits a player standing at `pos`.
pub fn ray_player(from: Vec3, dir: Vec3, max: f32, pos: Vec3, half: Vec3) -> Option<f32> {
    segment_box(from, dir * max, pos - half, pos + half).map(|(t, _)| t * max)
}

/// Strength of an explosion from 1 to 0, by distance to the edge of a player.
pub fn splash(distance: f32) -> f32 {
    (1.0 - distance / SPLASH_RADIUS).clamp(0.0, 1.0)
}

/// Strength of an explosion on a player standing at `player`; walls block it.
pub fn splash_at(level: &Level, explosion: Vec3, player: Vec3, half: Vec3) -> f32 {
    let nearest = explosion.clamp(player - half, player + half);
    let strength = splash(explosion.distance(nearest));
    let visible =
        || level.line_of_sight(explosion, player) || level.line_of_sight(explosion, nearest);
    if strength > 0.0 && visible() { strength } else { 0.0 }
}

/// Velocity an explosion adds to a player standing at `player`.
pub fn splash_push(strength: f32, explosion: Vec3, player: Vec3) -> Vec3 {
    (player - explosion).normalize_or(Vec3::Y) * strength * SPLASH_PUSH
}

/// Moves projectiles by one step, removing and returning those that ended.
pub fn step_projectiles(
    shots: &mut Vec<Projectile>,
    level: &Level,
    targets: &[Target],
) -> Vec<Impact> {
    let mut impacts = Vec::new();
    shots.retain_mut(|shot| {
        let delta = shot.vel * DT;
        let wall = level.sweep(shot.pos, delta, Vec3::ZERO);
        let reach = wall.map_or(1.0, |hit| hit.t);
        let struck = targets
            .iter()
            .filter_map(|target| {
                let half = target.half + Vec3::splat(PROJECTILE_RADIUS);
                let (min, max) = (target.pos - half, target.pos + half);
                // A projectile that starts inside a player hits at once.
                let inside = min.cmplt(shot.pos).all() && max.cmpgt(shot.pos).all();
                let t = if inside { 0.0 } else { segment_box(shot.pos, delta, min, max)?.0 };
                (t <= reach).then_some((t, target.id))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0));
        let end = match (struck, wall) {
            (Some((t, id)), _) => Some((shot.pos + delta * t, Some(id), None)),
            (None, Some(hit)) => {
                Some((shot.pos + delta * hit.t + hit.normal * 0.05, None, hit.piece))
            }
            _ => None,
        };
        if let Some((pos, direct, piece)) = end {
            impacts.push(Impact { weapon: shot.weapon, pos, direct, piece });
            return false;
        }
        shot.pos += delta;
        shot.age += 1;
        shot.age < PROJECTILE_LIFE
    });
    impacts
}
