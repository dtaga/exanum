use crate::*;
use glam::{Vec3, Vec3Swizzles};
use std::collections::VecDeque;
use std::f32::consts::PI;

type Routes = Vec<Vec<Option<usize>>>;

/// Routes between waypoints. Links are found by walking them in the real simulation,
/// so a route never asks for a move that the game does not allow.
#[derive(Clone, Debug, Default)]
pub struct Nav {
    points: Vec<Vec3>,
    links: Vec<Link>,
    /// `next[from][to]`: the neighbour to walk to first.
    next: Routes,
    /// The same for someone who can break through walls on the way.
    next_breaking: Routes,
    walls: u32,
    /// Points that can be walked to. One on a broken bridge hangs in the air.
    usable: Vec<bool>,
}

/// A walk between two waypoints that is possible while some breakable pieces of the
/// level stand and others are gone. Both are one bit per piece.
#[derive(Clone, Copy, Debug)]
struct Link {
    from: usize,
    to: usize,
    standing: u32,
    broken: u32,
}

impl Link {
    fn open(&self, broken: u32) -> bool {
        broken & self.standing == 0 && broken & self.broken == self.broken
    }

    /// Tries the walk, and works out which pieces it depends on.
    fn find(level: &mut Level, from: usize, to: usize) -> Option<Self> {
        let (a, b) = (level.waypoints[from], level.waypoints[to]);
        let (low, high) = (a.min(b) - LINK_MARGIN, a.max(b) + LINK_MARGIN);
        let near: Vec<u32> = (0..level.pieces.len())
            .filter(|i| {
                let piece = &level.pieces[*i];
                piece.min.cmple(high).all() && piece.max.cmpge(low).all()
            })
            .map(|i| 1 << i)
            .collect();
        let all = near.iter().fold(0, |bits, bit| bits | bit);
        let mut walk = |broken: u32| {
            level.broken = broken;
            can_walk(level, a, b)
        };
        let whole = walk(0);
        if all == 0 {
            return whole.then_some(Self { from, to, standing: 0, broken: 0 });
        }
        let mut link = Self { from, to, standing: 0, broken: 0 };
        let gone = walk(all);
        for bit in near {
            if whole && !walk(bit) {
                link.standing |= bit;
            } else if !whole && gone && !walk(all & !bit) {
                link.broken |= bit;
            }
        }
        // Pieces it does not depend on one by one could still matter together.
        let works = if whole { gone || walk(all & !link.standing) } else { walk(link.broken) };
        level.broken = 0;
        ((whole || gone) && works).then_some(link)
    }
}

const LINK_RANGE: f32 = 15.0;
/// How far outside a walk a piece can be and still matter to it.
const LINK_MARGIN: f32 = 2.0;
const ARRIVED: f32 = 1.2;

pub(crate) fn arrived(pos: Vec3, point: Vec3) -> bool {
    pos.xz().distance(point.xz()) < ARRIVED && (pos.y - point.y).abs() < 1.0
}

/// Input that walks towards `goal` whatever direction the view faces.
pub(crate) fn walk(p: &PlayerState, goal: Vec3, yaw: f32) -> PlayerCmd {
    let to = (goal - p.pos).xz().normalize_or_zero();
    let (sin, cos) = yaw.sin_cos();
    // Jump when something is in the way or the goal is above.
    let blocked = p.speed() < 3.0;
    PlayerCmd {
        forward: -to.x * sin - to.y * cos,
        right: to.x * cos - to.y * sin,
        yaw,
        buttons: if blocked { JUMP } else { 0 },
        ..Default::default()
    }
}

fn can_walk(level: &Level, from: Vec3, to: Vec3) -> bool {
    let mut p = PlayerState::spawn(from, 0.0);
    for tick in 0..ticks(3.0) {
        let mut cmd = walk(&p, to, 0.0);
        if tick < 12 {
            cmd.buttons = 0;
        }
        step_player(&mut p, &cmd, level, &[]);
        if p.grounded && arrived(p.pos, to) {
            return true;
        }
    }
    false
}

impl Nav {
    pub fn new(level: &Level) -> Self {
        let points = level.waypoints.clone();
        let n = points.len();
        let workers = std::thread::available_parallelism().map_or(1, |n| n.get());
        let links = std::thread::scope(|scope| {
            let points = &points;
            let work: Vec<_> = (0..n)
                .collect::<Vec<_>>()
                .chunks(n.div_ceil(workers).max(1))
                .map(|starts| {
                    let (starts, mut level) = (starts.to_vec(), level.clone());
                    scope.spawn(move || {
                        let mut links = Vec::new();
                        for from in starts {
                            for to in (0..n).filter(|to| *to != from) {
                                if points[from].distance(points[to]) < LINK_RANGE {
                                    links.extend(Link::find(&mut level, from, to));
                                }
                            }
                        }
                        links
                    })
                })
                .collect();
            work.into_iter().flat_map(|w| w.join().expect("finding routes")).collect()
        });
        let walls = |i: &usize| level.pieces[*i].kind == PieceKind::Wall;
        let walls = (0..level.pieces.len()).filter(walls).fold(0, |bits, i| bits | 1 << i);
        let mut nav = Self { points, links, walls, ..Default::default() };
        nav.refresh(0);
        nav
    }

    /// Finds the routes again after pieces of the level broke or came back.
    pub fn refresh(&mut self, broken: u32) {
        (self.next, self.usable) = self.routes(broken);
        (self.next_breaking, _) = self.routes(broken | self.walls);
    }

    /// The first step from everywhere to everywhere, and which points can be reached.
    fn routes(&self, broken: u32) -> (Routes, Vec<bool>) {
        let n = self.points.len();
        let mut reverse = vec![Vec::new(); n];
        for link in self.links.iter().filter(|l| l.open(broken)) {
            reverse[link.to].push(link.from);
        }
        let mut next = vec![vec![None; n]; n];
        for goal in 0..n {
            next[goal][goal] = Some(goal);
            let mut queue = VecDeque::from([goal]);
            while let Some(at) = queue.pop_front() {
                for &from in &reverse[at] {
                    if next[from][goal].is_none() {
                        next[from][goal] = Some(at);
                        queue.push_back(from);
                    }
                }
            }
        }
        (next, reverse.iter().map(|from| !from.is_empty()).collect())
    }

    pub fn len(&self) -> usize {
        self.points.len()
    }

    pub fn is_empty(&self) -> bool {
        self.points.is_empty()
    }

    pub fn next(&self, from: usize, to: usize) -> Option<usize> {
        *self.next.get(from)?.get(to)?
    }

    /// Like [`Nav::next`]; `breaking` allows routes through walls that can be broken.
    pub fn next_for(&self, from: usize, to: usize, breaking: bool) -> Option<usize> {
        let routes = if breaking { &self.next_breaking } else { &self.next };
        *routes.get(from)?.get(to)?
    }

    pub(crate) fn point(&self, i: usize) -> Vec3 {
        self.points[i]
    }

    pub(crate) fn nearest(&self, level: &Level, pos: Vec3) -> Option<usize> {
        let order = |seen_only: bool| {
            (0..self.points.len())
                .filter(|&i| self.usable[i])
                .filter(|&i| !seen_only || level.line_of_sight(pos, self.points[i]))
                .min_by(|&a, &b| {
                    let far = |i: usize| self.points[i].distance_squared(pos);
                    far(a).total_cmp(&far(b))
                })
        };
        order(true).or_else(|| order(false))
    }
}

const TURN_RATE: f32 = 7.0;
const REACTION: u32 = ticks(0.35);

/// Decides what one bot does. Bots use the same input as players and get no
/// information that a player could not see.
pub struct BotBrain {
    rng: Rng,
    goal: Option<usize>,
    step_to: Option<usize>,
    step_ticks: u32,
    enemy: Option<PlayerId>,
    seen_ticks: u32,
    aim_error: Vec3,
    strafe: f32,
}

impl BotBrain {
    pub fn new(seed: u64) -> Self {
        Self {
            rng: Rng::new(seed),
            goal: None,
            step_to: None,
            step_ticks: 0,
            enemy: None,
            seen_ticks: 0,
            aim_error: Vec3::ZERO,
            strafe: 1.0,
        }
    }

    pub fn think(&mut self, me: PlayerId, game: &Match) -> PlayerCmd {
        let Some(p) = game.player(me).map(|p| &p.state) else { return PlayerCmd::default() };
        if !p.alive() {
            (self.goal, self.step_to, self.enemy) = (None, None, None);
            return PlayerCmd { yaw: p.yaw, ..Default::default() };
        }
        if self.rng.next_u32().is_multiple_of(40) {
            let r = &mut self.rng;
            self.aim_error =
                Vec3::new(r.range(-1.0, 1.0), r.range(-0.6, 0.6), r.range(-1.0, 1.0)) * 0.9;
            self.strafe = if r.range(0.0, 1.0) < 0.5 { -1.0 } else { 1.0 };
        }

        let enemy = self.look_for_enemy(me, p, game);
        let destination = self.travel(p, game);
        let look_at = match enemy {
            Some(target) => self.aim_point(p, target, game),
            None => destination + Vec3::Y * 0.6,
        };
        let want = look_at - p.eye();
        let turn = TURN_RATE * DT;
        let yaw_off = ((-want.x).atan2(-want.z) - p.yaw + PI).rem_euclid(2.0 * PI) - PI;
        let pitch_off = want.y.atan2(want.xz().length()) - p.pitch;
        let yaw = p.yaw + yaw_off.clamp(-turn, turn);

        let mut cmd = walk(p, destination, yaw);
        if self.step_ticks < 12 {
            // Only just set off, so being slow does not mean being blocked.
            cmd.buttons &= !JUMP;
        }
        cmd.pitch = p.pitch + pitch_off.clamp(-turn, turn);
        cmd.weapon = p.weapon as u8;
        if let Some(target) = enemy {
            let distance = target.pos.distance(p.pos);
            cmd.weapon = choose_weapon(p, distance) as u8;
            cmd.right = (cmd.right + self.strafe * 0.8).clamp(-1.0, 1.0);
            if target.body.stats().melee.is_some() && distance < 9.0 {
                // Stay out of reach of claws.
                cmd.forward = -1.0;
            }
            let on_target = yaw_off.abs() < 0.12 && pitch_off.abs() < 0.12;
            // Firing a rocket at something this close would mostly hurt the bot itself.
            let safe = p.weapon != Weapon::Rocket || distance > SPLASH_RADIUS;
            if on_target && safe && self.seen_ticks > REACTION {
                cmd.buttons |= FIRE;
            }
        } else if p.speed() > 8.0 && self.rng.next_u32().is_multiple_of(100) {
            cmd.buttons |= JUMP;
        }
        cmd
    }

    fn look_for_enemy<'a>(
        &mut self,
        me: PlayerId,
        p: &PlayerState,
        game: &'a Match,
    ) -> Option<&'a PlayerState> {
        let visible = game
            .players()
            .iter()
            .filter(|o| game.hostile(me, o) && o.state.alive())
            .filter(|o| {
                let to = (o.state.pos - p.eye()).normalize_or_zero();
                // Bots see ahead of them, and notice anyone very close.
                to.dot(p.aim()) > 0.3 || o.state.pos.distance(p.pos) < 6.0
            })
            .filter(|o| game.level.line_of_sight(p.eye(), o.state.eye()))
            .min_by(|a, b| {
                let far = |o: &Player| o.state.pos.distance_squared(p.pos);
                far(a).total_cmp(&far(b))
            });
        let id = visible.map(|o| o.id);
        self.seen_ticks = if id.is_some() && id == self.enemy { self.seen_ticks + 1 } else { 0 };
        self.enemy = id;
        visible.map(|o| &o.state)
    }

    fn aim_point(&self, p: &PlayerState, target: &PlayerState, game: &Match) -> Vec3 {
        let speed = p.weapon.stats().speed;
        let distance = target.pos.distance(p.eye());
        let lead = if speed > 0.0 { distance / speed } else { 0.0 };
        let mut point = target.pos + target.vel * lead + self.aim_error * (distance / 15.0);
        // Rockets are best aimed at the ground under the target.
        let feet = point - Vec3::Y * (HALF.y - 0.1);
        if p.weapon == Weapon::Rocket && target.grounded && game.level.line_of_sight(p.eye(), feet)
        {
            point = feet;
        }
        point
    }

    /// Where to walk right now, on the way to the current goal.
    fn travel(&mut self, p: &PlayerState, game: &Match) -> Vec3 {
        let nav = game.nav();
        if nav.is_empty() {
            return p.pos;
        }
        self.step_ticks += 1;
        let reached = self.step_to.is_some_and(|i| arrived(p.pos, nav.points[i]));
        let stuck = self.step_ticks > ticks(3.0);
        if reached && self.step_to == self.goal || stuck {
            self.goal = None;
        }
        if reached || stuck || self.step_to.is_none() {
            let from = if reached { self.step_to } else { nav.nearest(&game.level, p.pos) };
            let from = from.unwrap_or(0);
            let goal = *self.goal.get_or_insert_with(|| choose_goal(&mut self.rng, p, game, from));
            // After losing the way, first get back onto the network.
            self.step_to = if reached { nav.next(from, goal) } else { Some(from) };
            if nav.next(from, goal).is_none() {
                // The way there has broken away.
                self.goal = None;
            }
            self.step_ticks = 0;
        }
        self.step_to.map_or(p.pos, |i| nav.points[i])
    }
}

/// A waypoint next to something useful, or anywhere at all, that can be reached now.
fn choose_goal(rng: &mut Rng, p: &PlayerState, game: &Match, from: usize) -> usize {
    let nav = game.nav();
    let useful = |kind| match kind {
        PickupKind::Health => p.health < 60,
        PickupKind::Armor => p.armor < 50,
        PickupKind::Shells => p.ammo[0] < 10,
        PickupKind::Nails => p.ammo[1] < 60,
        PickupKind::Rockets => p.ammo[2] < 5,
    };
    let reachable = |i: &usize| nav.next(from, *i).is_some();
    let item = game
        .level
        .pickups
        .iter()
        .enumerate()
        .filter(|(i, item)| game.pickup_ready(*i) && useful(item.kind))
        .filter_map(|(_, item)| {
            let goal = nav.nearest(&game.level, item.pos).filter(reachable)?;
            Some((item.pos.distance_squared(p.pos), goal))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0));
    match item {
        Some((_, goal)) if rng.range(0.0, 1.0) < 0.6 => goal,
        _ => {
            let anywhere: Vec<usize> = (0..nav.len()).filter(reachable).collect();
            anywhere.get(rng.index(anywhere.len().max(1))).copied().unwrap_or(from)
        }
    }
}

fn choose_weapon(p: &PlayerState, distance: f32) -> Weapon {
    let order = if distance < 5.0 {
        [Weapon::Shotgun, Weapon::Nailgun, Weapon::Rocket]
    } else if distance < 20.0 {
        [Weapon::Rocket, Weapon::Nailgun, Weapon::Shotgun]
    } else {
        [Weapon::Nailgun, Weapon::Rocket, Weapon::Shotgun]
    };
    order.into_iter().find(|w| p.ammo[*w as usize] > 0).unwrap_or(p.weapon)
}
