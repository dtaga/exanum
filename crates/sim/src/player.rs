use crate::{
    Body, DT, Impact, Level, Projectile, Target, Weapon, splash_at, splash_push, step_projectiles,
    ticks,
};
use glam::{Quat, Vec2, Vec3, Vec3Swizzles, vec2, vec3};
use serde::{Deserialize, Serialize};
use std::f32::consts::{FRAC_PI_2, PI, TAU};

/// Half the size of a person's collision box. See [`Body`] for the others.
pub const HALF: Vec3 = vec3(0.4, 0.9, 0.4);
/// Eye position of a person above the centre of the box.
pub const EYE: Vec3 = vec3(0.0, 0.7, 0.0);

const GROUND_ACCEL: f32 = 10.0;
const FRICTION: f32 = 6.0;
const STOP_SPEED: f32 = 3.0;
/// Air control works by letting a turn add up to this much speed sideways.
/// Strafe jumping comes from it.
const AIR_SPEED_CAP: f32 = 0.8;
/// Below this speed air movement responds directly, so a standing jump can still
/// reach a ledge. It is far too slow to help a player who is already running.
const AIR_START_SPEED: f32 = 5.0;
const GRAVITY: f32 = 25.0;
const JUMP_SPEED: f32 = 8.5;
const MAX_SPEED: f32 = 38.0;
const STEP_HEIGHT: f32 = 0.55;
/// Highest ledge above the feet that a vault can reach.
const VAULT_HEIGHT: f32 = 1.6;
const VAULT_TICKS: u8 = ticks(0.5) as u8;
/// Gap kept between players and solids so rounding never puts them inside.
const SKIN: f32 = 0.001;

pub const JUMP: u8 = 1;
pub const FIRE: u8 = 2;

pub const MAX_HEALTH: i16 = 100;
pub const MAX_ARMOR: i16 = 100;

/// One step of player input.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PlayerCmd {
    pub forward: f32,
    pub right: f32,
    pub yaw: f32,
    pub pitch: f32,
    pub buttons: u8,
    pub weapon: u8,
}

impl PlayerCmd {
    /// Input arrives over the network, so nothing in it can be trusted.
    pub fn sanitized(self) -> Self {
        let clean = |v: f32| if v.is_finite() { v } else { 0.0 };
        Self {
            forward: clean(self.forward).clamp(-1.0, 1.0),
            right: clean(self.right).clamp(-1.0, 1.0),
            yaw: (clean(self.yaw) + PI).rem_euclid(TAU) - PI,
            pitch: clean(self.pitch).clamp(-FRAC_PI_2, FRAC_PI_2),
            ..self
        }
    }
}

/// Everything needed to simulate and predict one player.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PlayerState {
    pub body: Body,
    /// Centre of the collision box.
    pub pos: Vec3,
    pub vel: Vec3,
    pub yaw: f32,
    pub pitch: f32,
    pub grounded: bool,
    pub vault_ticks: u8,
    pub vault_vel: Vec2,
    pub health: i16,
    pub armor: i16,
    pub ammo: [u8; 3],
    pub weapon: Weapon,
    pub cooldown: u8,
    /// Shots fired so far; also seeds shotgun spread and drives firing effects.
    pub shot_count: u16,
    pub shots: Vec<Projectile>,
    /// Changes on every spawn, so that views can tell a respawn from fast movement.
    pub spawn_count: u8,
}

/// What happened to a player during one step.
#[derive(Clone, Debug, Default)]
pub struct StepOutput {
    pub fired: Option<Weapon>,
    pub impacts: Vec<Impact>,
    /// A blow lands in this step.
    pub strike: bool,
}

impl PlayerState {
    pub fn spawn(pos: Vec3, yaw: f32) -> Self {
        Self {
            pos,
            yaw,
            health: MAX_HEALTH,
            ammo: Weapon::ALL.map(|w| w.stats().start_ammo),
            ..Default::default()
        }
    }

    pub fn monster(body: Body, pos: Vec3) -> Self {
        let stats = body.stats();
        Self {
            body,
            health: stats.health,
            armor: stats.armor,
            ammo: [0, 200, 0],
            weapon: Weapon::Nailgun,
            ..Self::spawn(pos, 0.0)
        }
    }

    /// Half the size of the collision box.
    pub fn half(&self) -> Vec3 {
        self.body.stats().half
    }

    /// Whether a blow has begun that has not landed yet.
    pub fn winding_up(&self) -> bool {
        self.body.stats().melee.is_some_and(|m| self.cooldown > m.interval - m.windup)
    }

    pub fn alive(&self) -> bool {
        self.health > 0
    }

    /// Horizontal speed.
    pub fn speed(&self) -> f32 {
        self.vel.xz().length()
    }

    pub fn eye(&self) -> Vec3 {
        self.pos + Vec3::Y * self.body.stats().eye
    }

    pub fn aim(&self) -> Vec3 {
        Quat::from_rotation_y(self.yaw) * Quat::from_rotation_x(self.pitch) * Vec3::NEG_Z
    }
}

/// Advances one player by one step. The server and predicting clients both run this.
///
/// `targets` are the other players their projectiles can hit. Clients pass none and
/// leave those hits to the server.
pub fn step_player(
    p: &mut PlayerState,
    cmd: &PlayerCmd,
    level: &Level,
    targets: &[Target],
) -> StepOutput {
    let mut out = StepOutput::default();
    if p.alive() {
        let cmd = cmd.sanitized();
        (p.yaw, p.pitch) = (cmd.yaw, cmd.pitch);
        step_movement(p, &cmd, level);
        match p.body.stats().melee {
            Some(melee) => {
                p.cooldown = p.cooldown.saturating_sub(1);
                out.strike = p.cooldown == melee.interval - melee.windup;
                if p.cooldown == 0 && cmd.buttons & FIRE != 0 {
                    p.cooldown = melee.interval;
                    p.shot_count = p.shot_count.wrapping_add(1);
                }
            }
            None => out.fired = step_weapon(p, &cmd),
        }
    }
    out.impacts = step_projectiles(&mut p.shots, level, targets);
    if p.alive() {
        for impact in out.impacts.iter().filter(|i| i.weapon == Weapon::Rocket) {
            let strength = splash_at(level, impact.pos, p.pos, p.half());
            if strength > 0.0 {
                p.vel += splash_push(strength, impact.pos, p.pos);
                p.grounded = false;
            }
        }
    }
    out
}

fn step_weapon(p: &mut PlayerState, cmd: &PlayerCmd) -> Option<Weapon> {
    p.cooldown = p.cooldown.saturating_sub(1);
    if p.cooldown > 0 {
        return None;
    }
    let has_ammo = |w: &Weapon| p.ammo[*w as usize] > 0;
    p.weapon = Weapon::from_index(cmd.weapon)
        .filter(has_ammo)
        .or([Weapon::Nailgun, Weapon::Shotgun, Weapon::Rocket].into_iter().find(has_ammo))
        .unwrap_or(p.weapon);
    if cmd.buttons & FIRE == 0 || p.ammo[p.weapon as usize] == 0 {
        return None;
    }
    let stats = p.weapon.stats();
    p.ammo[p.weapon as usize] -= 1;
    p.cooldown = stats.interval;
    p.shot_count = p.shot_count.wrapping_add(1);
    if stats.speed > 0.0 {
        p.shots.push(Projectile {
            id: p.shot_count,
            weapon: p.weapon,
            // The eye is inside the player's box, so it is never inside a wall.
            pos: p.eye(),
            vel: p.aim() * stats.speed,
            age: 0,
        });
    }
    Some(p.weapon)
}

fn step_movement(p: &mut PlayerState, cmd: &PlayerCmd, level: &Level) {
    let input = vec2(cmd.right, -cmd.forward);
    let input = input / input.length().max(1.0);
    let wish =
        (Quat::from_rotation_y(p.yaw) * vec3(input.x, 0.0, input.y)).xz() * p.body.stats().speed;

    if p.grounded && cmd.buttons & JUMP != 0 {
        // Jumping before friction applies is what lets a chain of hops keep its speed.
        p.vel.y = JUMP_SPEED;
        p.grounded = false;
    }

    if p.vault_ticks > 0 {
        p.vault_ticks -= 1;
        (p.vel.x, p.vel.z) = (p.vault_vel.x, p.vault_vel.y);
    } else if p.grounded {
        let speed = p.speed();
        if speed > 0.0 {
            let drop = speed.max(STOP_SPEED) * FRICTION * DT;
            let scale = (speed - drop).max(0.0) / speed;
            p.vel.x *= scale;
            p.vel.z *= scale;
        }
        accelerate(p, wish, f32::INFINITY);
    } else {
        let slow = p.speed() < AIR_START_SPEED;
        accelerate(p, wish, if slow { AIR_START_SPEED } else { AIR_SPEED_CAP });
    }

    // Half before and half after the move keeps jump height independent of the step length.
    p.vel.y -= GRAVITY * DT * 0.5;
    p.vel = p.vel.clamp_length_max(MAX_SPEED);
    let was_grounded = p.grounded;
    let entry = p.vel.xz();
    let blocked = if was_grounded { move_with_steps(p, level) } else { slide(p, level) };
    p.vel.y -= GRAVITY * DT * 0.5;

    if let Some(normal) = blocked
        && !was_grounded
        && p.vault_ticks == 0
        && wish.dot(normal.xz()) < -0.3 * p.body.stats().speed
        && let Some(height) = ledge_height(p, normal, level)
    {
        p.vel.y = p.vel.y.max((2.0 * GRAVITY * height).sqrt() + 0.6);
        p.vault_ticks = VAULT_TICKS;
        // Keep the speed the player arrived with, and always enough to get onto the ledge.
        let into = -normal.xz();
        p.vault_vel = entry + into * (4.0 - entry.dot(into)).max(0.0);
    }

    settle(p, level, was_grounded);
    if p.grounded {
        p.vault_ticks = 0;
    }
}

fn accelerate(p: &mut PlayerState, wish: Vec2, cap: f32) {
    let wish_speed = wish.length();
    if wish_speed < 1e-4 {
        return;
    }
    let dir = wish / wish_speed;
    let missing = wish_speed.min(cap) - p.vel.xz().dot(dir);
    let add = missing.clamp(0.0, GROUND_ACCEL * wish_speed * DT);
    p.vel.x += dir.x * add;
    p.vel.z += dir.y * add;
}

/// Moves as far as possible and returns the contact, staying `SKIN` away from solids.
fn advance(pos: &mut Vec3, delta: Vec3, half: Vec3, level: &Level) -> Option<crate::Hit> {
    let Some(hit) = level.sweep(*pos, delta, half) else {
        // Rounding could still end a grazing move exactly on a face.
        let next = *pos + delta;
        if !level.overlaps(next, half) {
            *pos = next;
        }
        return None;
    };
    let next = *pos + delta * hit.t + hit.normal * SKIN;
    if !level.overlaps(next, half) {
        *pos = next;
    }
    Some(hit)
}

/// Slides along whatever is in the way. Returns the normal of a wall, if one was hit.
fn slide(p: &mut PlayerState, level: &Level) -> Option<Vec3> {
    let (mut delta, half) = (p.vel * DT, p.half());
    let mut wall = None;
    for _ in 0..3 {
        let Some(hit) = advance(&mut p.pos, delta, half, level) else { break };
        let axis = hit.normal.abs().max_position();
        delta *= 1.0 - hit.t;
        delta[axis] = 0.0;
        p.vel[axis] = 0.0;
        if axis != 1 {
            wall = Some(hit.normal);
        }
    }
    wall
}

/// Ground movement that climbs low steps without slowing down.
fn move_with_steps(p: &mut PlayerState, level: &Level) -> Option<Vec3> {
    let (start, half) = (p.clone_motion(), p.half());
    let wall = slide(p, level)?;
    let flat = (p.pos, p.vel);

    (p.pos, p.vel) = start;
    advance(&mut p.pos, vec3(0.0, STEP_HEIGHT, 0.0), half, level);
    let lift = p.pos.y - start.0.y;
    p.vel.y = 0.0;
    let upper_wall = slide(p, level);
    let landed = advance(&mut p.pos, vec3(0.0, -lift - SKIN, 0.0), half, level);

    let travelled = |to: Vec3| (to - start.0).xz().length_squared();
    if landed.is_some() && travelled(p.pos) > travelled(flat.0) + 1e-6 {
        upper_wall
    } else {
        (p.pos, p.vel) = flat;
        Some(wall)
    }
}

impl PlayerState {
    fn clone_motion(&self) -> (Vec3, Vec3) {
        (self.pos, self.vel)
    }
}

/// Height above the feet of a ledge just past the wall, if a player fits on it.
fn ledge_height(p: &PlayerState, normal: Vec3, level: &Level) -> Option<f32> {
    let rise = VAULT_HEIGHT + SKIN;
    let mut probe = p.pos;
    if advance(&mut probe, vec3(0.0, rise, 0.0), p.half(), level).is_some() {
        return None;
    }
    let over = -normal * 0.3;
    if level.sweep(probe, over, p.half()).is_some() {
        return None;
    }
    probe += over;
    let hit = level.sweep(probe, vec3(0.0, -rise, 0.0), p.half())?;
    Some(rise * (1.0 - hit.t)).filter(|h| *h > 0.0)
}

/// Decides whether the player stands on something, following steps downwards.
fn settle(p: &mut PlayerState, level: &Level, was_grounded: bool) {
    p.grounded = false;
    if p.vel.y > 0.5 {
        return;
    }
    let reach = if was_grounded { STEP_HEIGHT } else { 4.0 * SKIN };
    if let Some(hit) = level.sweep(p.pos, vec3(0.0, -reach, 0.0), p.half())
        && hit.normal.y > 0.0
    {
        p.pos.y += SKIN - reach * hit.t;
        p.vel.y = 0.0;
        p.grounded = true;
    }
}
