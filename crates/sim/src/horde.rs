//! Co-op against waves of monsters.

use crate::bot::{arrived, walk};
use crate::*;
use glam::{Vec3, Vec3Swizzles};
use std::f32::consts::{PI, TAU};

pub const WAVES: u32 = 10;
pub const HORDE_PLAYERS: usize = 4;
/// Time to read what this is about.
const FIRST_REST: u32 = ticks(14.0);
const REST: u32 = ticks(12.0);
/// Nails everyone has at least when a wave begins.
pub(crate) const NAILS: u8 = 60;
/// The shotgun refills by itself up to this many shells, one a second.
const SPARE_SHELLS: u8 = 5;
/// How much a bot counts for when a wave is measured out.
const BOT_WORTH: f32 = 0.5;
/// Monsters have this bit in their id; people never do.
const MONSTER_ID: u64 = 1 << 62;
/// A monster that has not attacked for this long is stuck somewhere.
const USELESS: u32 = ticks(45.0);
/// A monster that has seen nobody for this long comes in again somewhere closer.
const LOST: u32 = ticks(20.0);

/// The state of a run against the horde.
#[derive(Default)]
pub struct Horde {
    pub(crate) wave: u32,
    /// Monsters of this wave that have not arrived yet.
    pub(crate) waiting: Vec<Body>,
    spawn_in: u32,
    /// Steps left of the break before the next wave.
    pub(crate) rest: u32,
    pub(crate) won: bool,
    clock: u32,
    next_id: u64,
    brains: Vec<(PlayerId, MonsterBrain)>,
}

impl Horde {
    pub(crate) fn new() -> Self {
        Self { rest: FIRST_REST, ..Default::default() }
    }

    pub fn wave(&self) -> u32 {
        self.wave
    }

    pub fn won(&self) -> bool {
        self.won
    }

    /// Steps until the next wave; zero while one is being fought.
    pub fn rest(&self) -> u32 {
        self.rest
    }
}

/// Share of their full damage that monsters do in a wave: half at first, all from the sixth.
pub(crate) fn fury(wave: u32) -> f32 {
    (0.4 + 0.1 * wave.max(1) as f32).min(1.0)
}

/// Steps between two arrivals; the first waves trickle in.
fn spawn_interval(wave: u32) -> u32 {
    ticks(0.7) + ticks(0.45) * 4u32.saturating_sub(wave)
}

/// What a wave is made of, in the order of arrival. `team` is the number of players.
pub fn wave_of(wave: u32, team: f32, rng: &mut Rng) -> Vec<Body> {
    let share = 1.0 + 0.6 * (team - 1.0).max(0.0);
    let count = |n: f32| (n * share).round() as usize;
    let n = wave as f32;
    let mut all = vec![Body::Ghoul; count(2.0 + 1.3 * n)];
    all.extend(vec![Body::Gunner; count((n - 2.0).max(0.0) * 0.8)]);
    all.extend(vec![Body::Brute; count(((n - 1.0) / 3.0).floor())]);
    for i in (1..all.len()).rev() {
        all.swap(i, rng.index(i + 1));
    }
    all
}

/// Most monsters that fight at the same time.
fn crowd(people: usize) -> usize {
    8 + 2 * people
}

impl Match {
    /// One step of the waves. Returns true if the run is over.
    pub(crate) fn step_horde(&mut self) -> bool {
        if !self.people().any(|p| !p.is_bot) {
            // Nobody to play for: wait at the beginning.
            if self.horde.as_ref().is_some_and(|h| h.wave > 0) {
                self.restart();
            }
            self.horde = Some(Horde::new());
            return false;
        }
        // The empty one left behind keeps the match in horde mode meanwhile.
        let Some(mut horde) = self.horde.as_mut().map(std::mem::take) else { return false };
        horde.clock += 1;
        if horde.clock.is_multiple_of(ticks(1.0)) {
            // Nobody is ever left without a shot.
            for p in self.players_mut().filter(|p| !p.is_monster() && p.state.alive()) {
                let shells = &mut p.state.ammo[Weapon::Shotgun as usize];
                if *shells < SPARE_SHELLS {
                    *shells += 1;
                }
            }
        }
        let people = self.people().count();
        let team = self.people().map(|p| if p.is_bot { BOT_WORTH } else { 1.0 }).sum();
        let alive = |p: &&Player| p.is_monster() && p.state.alive();
        let monsters = self.players().iter().filter(alive).count();
        let mut over = false;
        if self.people().all(|p| !p.state.alive()) {
            over = true;
        } else if horde.rest > 0 {
            horde.rest -= 1;
            if horde.rest == 0 {
                horde.wave += 1;
                horde.waiting = wave_of(horde.wave, team, &mut self.rng);
            }
        } else if horde.waiting.is_empty() && monsters == 0 {
            if horde.wave == WAVES {
                horde.won = true;
                over = true;
            } else {
                horde.rest = REST;
                self.reset_pickups();
                self.revive();
            }
        } else {
            horde.spawn_in = horde.spawn_in.saturating_sub(1);
            if horde.spawn_in == 0
                && monsters < crowd(people)
                && let Some(body) = horde.waiting.pop()
            {
                horde.next_id += 1;
                let id = MONSTER_ID | horde.next_id;
                let pos = self.monster_entrance(body);
                self.add_monster(id, body, pos);
                horde.brains.push((id, MonsterBrain::new(horde.next_id)));
                horde.spawn_in = spawn_interval(horde.wave);
            }
        }
        horde.brains.retain(|(id, _)| self.player(*id).is_some_and(|p| p.state.alive()));
        for (id, brain) in &mut horde.brains {
            if brain.unseen > LOST || brain.idle > USELESS {
                *brain = MonsterBrain::new(*id);
                let body = self.player(*id).map_or(Body::Ghoul, |p| p.state.body);
                let pos = self.monster_entrance(body);
                self.move_to(*id, pos);
            }
            let cmd = brain.think(*id, self);
            self.set_cmd(*id, cmd, 0.0);
        }
        self.horde = Some(horde);
        over
    }

    /// Starts the next wave now, with these monsters. For tests.
    pub fn force_wave(&mut self, monsters: Vec<Body>) {
        if let Some(horde) = &mut self.horde {
            (horde.rest, horde.waiting) = (0, monsters);
            horde.wave += 1;
        }
    }

    /// Somewhere out of sight but not too far from somebody.
    fn monster_entrance(&mut self, body: Body) -> Vec3 {
        let half = body.stats().half;
        let people: Vec<Vec3> =
            self.people().filter(|p| p.state.alive()).map(|p| p.state.pos).collect();
        let nearest = |pos: Vec3| people.iter().map(|p| p.distance(pos)).fold(1e6, f32::min);
        let mut places: Vec<(f32, Vec3)> = self
            .level
            .spawns
            .iter()
            .map(|s| s.pos + Vec3::Y * (half.y - HALF.y))
            .filter(|pos| !self.level.overlaps(*pos, half))
            .map(|pos| (nearest(pos), pos))
            .collect();
        let hidden = |(far, pos): &(f32, Vec3)| {
            *far > 14.0 && people.iter().all(|p| !self.level.line_of_sight(*p + EYE, *pos))
        };
        let out_of_sight: Vec<_> = places.iter().copied().filter(hidden).collect();
        if out_of_sight.is_empty() {
            places.sort_by(|a, b| b.0.total_cmp(&a.0));
            places.truncate(2);
        } else {
            places = out_of_sight;
            places.sort_by(|a, b| a.0.total_cmp(&b.0));
            places.truncate(4);
        }
        match places.len() {
            0 => Vec3::Y * 2.0,
            n => places[self.rng.index(n)].1,
        }
    }
}

/// Distance between the edges of two standing bodies.
pub(crate) fn gap(a: &PlayerState, b: &PlayerState) -> f32 {
    ((a.pos - b.pos).abs() - a.half() - b.half()).max(Vec3::ZERO).length()
}

/// Decides what one monster does. Monsters always know where people are.
struct MonsterBrain {
    rng: Rng,
    step_to: Option<usize>,
    step_ticks: u32,
    /// Steps since it last saw anybody.
    unseen: u32,
    seen: u32,
    /// Steps since it last attacked.
    idle: u32,
    clock: u32,
    /// Where it was a moment ago, to notice that it is stuck.
    was_at: Vec3,
    /// Steps left of following the waypoints although the prey is in sight.
    detour: u32,
    strafe: f32,
    aim_error: Vec3,
}

impl MonsterBrain {
    fn new(seed: u64) -> Self {
        Self {
            rng: Rng::new(seed ^ 0x5EED),
            step_to: None,
            step_ticks: 0,
            unseen: 0,
            seen: 0,
            idle: 0,
            clock: (seed % 97) as u32,
            was_at: Vec3::INFINITY,
            detour: 0,
            strafe: 1.0,
            aim_error: Vec3::ZERO,
        }
    }

    fn think(&mut self, me: PlayerId, game: &Match) -> PlayerCmd {
        let Some(p) = game.player(me).map(|p| &p.state) else { return PlayerCmd::default() };
        let still = PlayerCmd { yaw: p.yaw, weapon: Weapon::Nailgun as u8, ..Default::default() };
        let far = |o: &PlayerState| o.pos.distance(p.pos);
        let prey = game.people().map(|o| &o.state).filter(|o| o.alive());
        let Some(prey) = prey.min_by(|a, b| far(a).total_cmp(&far(b))) else { return still };

        let sees = game.level.line_of_sight(p.eye(), prey.eye());
        if self.seen > 0 && !sees {
            // Strafed behind something: back again.
            self.strafe = -self.strafe;
        }
        (self.seen, self.unseen) = if sees { (self.seen + 1, 0) } else { (0, self.unseen + 1) };
        self.idle += 1;
        self.clock += 1;
        self.detour = self.detour.saturating_sub(1);
        if self.clock.is_multiple_of(ticks(2.0)) {
            if p.body != Body::Gunner && self.idle > ticks(2.0) && p.pos.distance(self.was_at) < 1.5
            {
                self.detour = ticks(5.0);
            }
            self.was_at = p.pos;
        }
        if self.rng.next_u32().is_multiple_of(50) {
            let r = &mut self.rng;
            self.strafe = if r.range(0.0, 1.0) < 0.5 { -1.0 } else { 1.0 };
            self.aim_error =
                Vec3::new(r.range(-1.0, 1.0), r.range(-0.6, 0.6), r.range(-1.0, 1.0)) * 1.3;
        }

        let distance = far(prey);
        let same_floor = ((p.pos.y - p.half().y) - (prey.pos.y - prey.half().y)).abs() < 1.2;
        let shoots = p.body == Body::Gunner && sees && distance < 26.0;
        let direct = sees && same_floor && distance < 14.0 && self.detour == 0;
        self.step_ticks += 1;
        let goal = if shoots {
            let away = (p.pos - prey.pos).with_y(0.0).normalize_or_zero();
            let side = Vec3::new(-away.z, 0.0, away.x) * self.strafe;
            let back = if distance < 9.0 {
                1.0
            } else if distance > 16.0 {
                -1.0
            } else {
                0.0
            };
            self.step_to = None;
            p.pos + (side + away * back) * 5.0
        } else if direct {
            self.step_to = None;
            prey.pos
        } else {
            self.travel(p, prey, game)
        };

        // Keep a little apart from the others.
        let mut way = (goal - p.pos).with_y(0.0).normalize_or_zero();
        // No closer than arm's length.
        if direct && p.body != Body::Gunner && gap(p, prey) < 0.35 {
            way = Vec3::ZERO;
        }
        for other in game.players().iter().filter(|o| o.is_monster() && o.id != me) {
            let off = (p.pos - other.state.pos).with_y(0.0);
            let room = p.half().x + other.state.half().x + 0.4;
            if other.state.alive() && off.length() < room {
                way += off.normalize_or(Vec3::X) * (1.0 - off.length() / room);
            }
        }

        let look_at = if sees { prey.pos + self.aim_error * (distance / 15.0) } else { goal };
        let look_at = if p.body == Body::Gunner {
            look_at
        } else if sees {
            prey.pos
        } else {
            goal
        };
        let want = look_at - p.eye();
        let turn = 6.0 * DT;
        let off = ((-want.x).atan2(-want.z) - p.yaw + PI).rem_euclid(TAU) - PI;
        let yaw = p.yaw + off.clamp(-turn, turn);
        let mut cmd = walk(p, p.pos + way * 5.0, yaw);
        cmd.pitch = want.y.atan2(want.xz().length());
        cmd.weapon = Weapon::Nailgun as u8;
        if self.step_ticks < 12 || shoots || way == Vec3::ZERO {
            cmd.buttons &= !JUMP;
        }

        match p.body.stats().melee {
            None => {
                // Bursts with pauses in which to move.
                let burst = self.clock % ticks(1.9) > ticks(1.2) && self.seen > ticks(0.3);
                if shoots && burst && off.abs() < 0.2 {
                    self.idle = 0;
                    cmd.buttons |= FIRE;
                }
            }
            Some(melee) => {
                let near = sees && gap(p, prey) < melee.reach * 0.95;
                let wall = melee.wreck > 0.0 && p.speed() < 2.0 && {
                    let ahead = p.pos + way * (p.half().x + 0.6);
                    game.level.standing().any(|s| {
                        s.piece.is_some() && ahead.distance(ahead.clamp(s.min, s.max)) < 0.5
                    })
                };
                if near || wall {
                    self.idle = 0;
                    cmd.buttons |= FIRE;
                }
                if near || wall || p.winding_up() {
                    cmd.buttons &= !JUMP;
                }
                if p.body == Body::Brute && p.winding_up() {
                    (cmd.forward, cmd.right) = (0.0, 0.0);
                }
                // Ghouls pounce.
                let pounce = p.body == Body::Ghoul && direct && (3.0..6.0).contains(&distance);
                if pounce && self.rng.next_u32().is_multiple_of(40) {
                    cmd.buttons |= JUMP;
                }
            }
        }
        cmd
    }

    /// Where to walk to get closer to somebody who cannot be reached directly.
    fn travel(&mut self, p: &PlayerState, prey: &PlayerState, game: &Match) -> Vec3 {
        let nav = game.nav();
        if nav.is_empty() {
            return prey.pos;
        }
        let point = |i: usize| nav.point(i);
        let reached = self.step_to.filter(|i| arrived(p.pos, point(*i)));
        // Breaking a wall takes a brute a moment.
        let patience = if p.body == Body::Brute { 9.0 } else { 3.0 };
        if self.step_to.is_none() || reached.is_some() || self.step_ticks > ticks(patience) {
            self.step_ticks = 0;
            let from = reached.or_else(|| nav.nearest(&game.level, p.pos));
            let goal = nav.nearest(&game.level, prey.pos);
            self.step_to = match (reached, from, goal) {
                (Some(from), _, Some(goal)) if from != goal => {
                    nav.next_for(from, goal, p.body == Body::Brute)
                }
                (Some(_), ..) => None,
                (None, from, _) => from,
            };
        }
        self.step_to.map_or(prey.pos, point)
    }
}
