use crate::*;
use glam::Vec3;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;

/// The kinds of match.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Deathmatch,
    /// Everyone together against waves of monsters.
    Horde,
}

pub type PlayerId = u64;

pub const KILL_LIMIT: i32 = 25;
pub const MATCH_TICKS: u32 = ticks(600.0);
const INTERMISSION_TICKS: u32 = ticks(10.0);
const RESPAWN_TICKS: u32 = ticks(1.5);
/// Furthest a shot can look back to where its target was: 200 ms.
pub const MAX_REWIND: f32 = 0.2 * TICK_HZ as f32;
/// How much of their own splash damage a player takes.
const SELF_DAMAGE: f32 = 0.5;
const PICKUP_REACH: f32 = 1.3;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Phase {
    Playing { ticks_left: u32 },
    Ended { ticks_left: u32 },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum GameEvent {
    Damage {
        attacker: Option<PlayerId>,
        victim: PlayerId,
        amount: f32,
    },
    Kill {
        killer: Option<PlayerId>,
        victim: PlayerId,
        weapon: Option<Weapon>,
    },
    Pickup {
        player: PlayerId,
        kind: PickupKind,
    },
    /// A rocket hit a player. Clients work out explosions against walls themselves.
    Explosion {
        pos: Vec3,
    },
    /// A breakable piece of the level gave way.
    Broke {
        piece: usize,
    },
    MatchEnded,
    MatchStarted,
}

#[derive(Clone, Debug)]
pub struct Player {
    pub id: PlayerId,
    pub name: String,
    pub is_bot: bool,
    pub state: PlayerState,
    pub kills: i32,
    pub deaths: u32,
    cmd: PlayerCmd,
    rewind: f32,
    respawn_in: u32,
    /// Recent positions, newest first, for judging shots as the shooter saw them.
    history: VecDeque<Vec3>,
}

impl Player {
    pub fn is_monster(&self) -> bool {
        self.state.body.is_monster()
    }

    fn past_pos(&self, rewind: f32) -> Vec3 {
        // Entry 0 is the end of the previous step, which is one step ago.
        let back = (rewind - 1.0).max(0.0);
        let at = |i: usize| self.history.get(i).or(self.history.back()).copied();
        match (at(back as usize), at(back as usize + 1)) {
            (Some(newer), Some(older)) if rewind > 0.0 => newer.lerp(older, back.fract()),
            _ => self.state.pos,
        }
    }
}

struct Hurt {
    attacker: Option<PlayerId>,
    victim: PlayerId,
    amount: f32,
    weapon: Option<Weapon>,
}

/// The authoritative state of a running match. Monsters are players too, but only
/// [`Match::people`] have a score.
pub struct Match {
    pub level: Level,
    nav: Nav,
    players: Vec<Player>,
    /// Steps until each pickup returns; zero means it is there.
    pickup_timers: Vec<u32>,
    /// What each breakable piece can still take.
    piece_health: Vec<f32>,
    phase: Phase,
    pub(crate) rng: Rng,
    /// Present in horde mode.
    pub(crate) horde: Option<Horde>,
    events: Vec<GameEvent>,
}

impl Match {
    pub fn new(level: Level) -> Self {
        Self::with_mode(level, Mode::Deathmatch)
    }

    pub fn with_mode(level: Level, mode: Mode) -> Self {
        Self {
            horde: (mode == Mode::Horde).then(Horde::new),
            nav: Nav::new(&level),
            pickup_timers: vec![0; level.pickups.len()],
            piece_health: level.pieces.iter().map(Piece::health).collect(),
            level,
            players: Vec::new(),
            phase: Phase::Playing { ticks_left: MATCH_TICKS },
            rng: Rng::new(1),
            events: Vec::new(),
        }
    }

    pub fn nav(&self) -> &Nav {
        &self.nav
    }

    pub fn phase(&self) -> Phase {
        self.phase
    }

    pub fn players(&self) -> &[Player] {
        &self.players
    }

    /// Everyone who is not a monster.
    pub fn people(&self) -> impl Iterator<Item = &Player> {
        self.players.iter().filter(|p| !p.is_monster())
    }

    pub(crate) fn players_mut(&mut self) -> impl Iterator<Item = &mut Player> {
        self.players.iter_mut()
    }

    pub fn horde(&self) -> Option<&Horde> {
        self.horde.as_ref()
    }

    /// Monsters of the current wave that are still to be beaten.
    pub fn monsters_left(&self) -> usize {
        let here = self.players.iter().filter(|p| p.is_monster() && p.state.alive()).count();
        here + self.horde.as_ref().map_or(0, |h| h.waiting.len())
    }

    /// Whether two players can hurt each other.
    pub fn hostile(&self, me: PlayerId, other: &Player) -> bool {
        let monster = |id| self.player(id).is_some_and(Player::is_monster);
        me != other.id && (self.horde.is_none() || monster(me) != other.is_monster())
    }

    pub fn player(&self, id: PlayerId) -> Option<&Player> {
        self.players.iter().find(|p| p.id == id)
    }

    pub fn player_mut(&mut self, id: PlayerId) -> Option<&mut Player> {
        self.players.iter_mut().find(|p| p.id == id)
    }

    pub fn pickup_ready(&self, index: usize) -> bool {
        self.pickup_timers.get(index) == Some(&0)
    }

    pub fn reset_pickups(&mut self) {
        self.pickup_timers = vec![0; self.level.pickups.len()];
    }

    /// One bit per breakable piece that has lost at least half its health.
    pub fn cracked(&self) -> u32 {
        let half_gone = |i: &usize| self.piece_health[*i] <= self.level.pieces[*i].health() / 2.0;
        (0..self.piece_health.len()).filter(half_gone).fold(0, |bits, i| bits | 1 << i)
    }

    /// Damages a breakable piece, which disappears when it has no health left.
    pub fn damage_piece(&mut self, piece: usize, amount: f32) {
        let Some(health) = self.piece_health.get_mut(piece).filter(|h| **h > 0.0) else { return };
        *health = (*health - amount).max(0.0);
        if *health == 0.0 {
            self.level.broken |= 1 << piece;
            self.nav.refresh(self.level.broken);
            self.events.push(GameEvent::Broke { piece });
        }
    }

    pub(crate) fn repair_level(&mut self) {
        self.piece_health = self.level.pieces.iter().map(Piece::health).collect();
        self.level.broken = 0;
        self.nav.refresh(0);
    }

    pub fn add_player(&mut self, id: PlayerId, name: String, is_bot: bool) {
        self.remove_player(id);
        let spawn = self.choose_spawn();
        self.push_player(id, name, is_bot, self.newcomer(spawn));
    }

    /// Someone who has just come in. The horde calls for more than a shotgun.
    fn newcomer(&self, spawn: Spawn) -> PlayerState {
        let mut p = PlayerState::spawn(spawn.pos, spawn.yaw);
        if self.horde.is_some() {
            p.ammo[Weapon::Nailgun as usize] = crate::horde::NAILS;
        }
        p
    }

    /// Scales what this player does to others.
    fn fury(&self, player: &Player) -> f32 {
        match &self.horde {
            Some(horde) if player.is_monster() => crate::horde::fury(horde.wave),
            _ => 1.0,
        }
    }

    pub fn add_monster(&mut self, id: PlayerId, body: Body, pos: Vec3) {
        let name = body.stats().name.to_string();
        self.push_player(id, name, true, PlayerState::monster(body, pos));
    }

    fn push_player(&mut self, id: PlayerId, name: String, is_bot: bool, state: PlayerState) {
        self.players.push(Player {
            id,
            name,
            is_bot,
            cmd: PlayerCmd { yaw: state.yaw, ..Default::default() },
            state,
            kills: 0,
            deaths: 0,
            rewind: 0.0,
            respawn_in: 0,
            history: VecDeque::new(),
        });
    }

    pub(crate) fn clear_monsters(&mut self) {
        self.players.retain(|p| !p.is_monster());
    }

    /// Puts someone elsewhere at once.
    pub(crate) fn move_to(&mut self, id: PlayerId, pos: Vec3) {
        if let Some(p) = self.player_mut(id) {
            (p.state.pos, p.state.vel) = (pos, Vec3::ZERO);
            p.state.spawn_count = p.state.spawn_count.wrapping_add(1);
            p.history.clear();
        }
    }

    /// After a wave: the dead return, the hurt are healed and nobody is out of shells.
    pub(crate) fn revive(&mut self) {
        for i in 0..self.players.len() {
            if self.players[i].is_monster() {
                continue;
            }
            if !self.players[i].state.alive() {
                self.respawn(i);
            }
            let p = &mut self.players[i].state;
            p.health = MAX_HEALTH;
            let shells = &mut p.ammo[Weapon::Shotgun as usize];
            *shells = (*shells).max(Weapon::Shotgun.stats().start_ammo);
            let nails = &mut p.ammo[Weapon::Nailgun as usize];
            *nails = (*nails).max(crate::horde::NAILS);
        }
    }

    pub fn remove_player(&mut self, id: PlayerId) {
        self.players.retain(|p| p.id != id);
    }

    /// Sets the input a player holds until it is replaced. `rewind` is how many steps
    /// behind the server that player sees everyone else.
    pub fn set_cmd(&mut self, id: PlayerId, cmd: PlayerCmd, rewind: f32) {
        if let Some(p) = self.player_mut(id) {
            p.cmd = cmd.sanitized();
            p.rewind = if rewind.is_finite() { rewind.clamp(0.0, MAX_REWIND) } else { 0.0 };
        }
    }

    /// Advances the match by one step.
    pub fn step(&mut self) -> Vec<GameEvent> {
        match &mut self.phase {
            Phase::Playing { .. } if self.horde.is_some() => {
                if self.step_horde() {
                    self.end();
                } else {
                    self.step_playing();
                }
            }
            Phase::Playing { ticks_left } => {
                *ticks_left = ticks_left.saturating_sub(1);
                if *ticks_left == 0 {
                    self.end();
                } else {
                    self.step_playing();
                }
            }
            Phase::Ended { ticks_left } => {
                *ticks_left = ticks_left.saturating_sub(1);
                if *ticks_left == 0 {
                    self.restart();
                }
            }
        }
        std::mem::take(&mut self.events)
    }

    fn end(&mut self) {
        self.phase = Phase::Ended { ticks_left: INTERMISSION_TICKS };
        self.events.push(GameEvent::MatchEnded);
    }

    pub(crate) fn restart(&mut self) {
        self.phase = Phase::Playing { ticks_left: MATCH_TICKS };
        self.reset_pickups();
        // Everyone respawns below, so nobody can be standing where a wall returns.
        self.repair_level();
        self.clear_monsters();
        self.horde = self.horde.is_some().then(Horde::new);
        for i in 0..self.players.len() {
            self.players[i].state.shots.clear();
            self.players[i].kills = 0;
            self.players[i].deaths = 0;
            self.respawn(i);
        }
        self.events.push(GameEvent::MatchStarted);
    }

    fn step_playing(&mut self) {
        // A dead monster stays a moment, so that everyone hears of its death.
        self.players.retain(|p| !p.is_monster() || p.state.alive() || p.respawn_in > 0);
        for i in 0..self.players.len() {
            if self.players[i].is_monster() {
                self.players[i].respawn_in = self.players[i].respawn_in.saturating_sub(1);
                // They never run out.
                self.players[i].state.ammo[Weapon::Nailgun as usize] = 200;
            } else if !self.players[i].state.alive() && self.horde.is_none() {
                self.players[i].respawn_in = self.players[i].respawn_in.saturating_sub(1);
                if self.players[i].respawn_in == 0 {
                    self.respawn(i);
                }
            }
        }

        // Everyone moves and fires before any damage lands, so order never decides a duel.
        let mut hurts = Vec::new();
        let mut pushes: Vec<(usize, Vec3)> = Vec::new();
        let mut cracks: Vec<(usize, f32)> = Vec::new();
        for i in 0..self.players.len() {
            let targets: Vec<Target> = self
                .players
                .iter()
                .filter(|p| p.state.alive() && self.hostile(self.players[i].id, p))
                .map(|p| Target { id: p.id, pos: p.state.pos, half: p.state.half() })
                .collect();
            let shooter = &mut self.players[i];
            let cmd = shooter.cmd;
            let out = step_player(&mut shooter.state, &cmd, &self.level, &targets);
            if out.fired == Some(Weapon::Shotgun) {
                self.fire_shotgun(i, &mut hurts, &mut cracks);
            }
            if out.strike {
                self.strike(i, &mut hurts, &mut pushes, &mut cracks);
            }
            for impact in &out.impacts {
                if impact.weapon == Weapon::Rocket && impact.direct.is_some() {
                    self.events.push(GameEvent::Explosion { pos: impact.pos });
                }
                self.resolve_impact(i, impact, &mut hurts, &mut pushes);
                self.crack(impact, &mut cracks);
            }
        }
        for (i, push) in pushes {
            self.players[i].state.vel += push;
            self.players[i].state.grounded = false;
        }
        for hurt in hurts {
            self.damage(hurt.attacker, hurt.victim, hurt.amount, hurt.weapon);
        }
        for (piece, amount) in cracks {
            self.damage_piece(piece, amount);
        }
        for i in 0..self.players.len() {
            let p = &self.players[i];
            if p.state.alive() && p.state.pos.y < -20.0 {
                self.damage(None, p.id, 10_000.0, None);
            }
        }

        self.step_pickups();
        for p in &mut self.players {
            p.history.push_front(p.state.pos);
            p.history.truncate(MAX_REWIND as usize + 2);
        }
        if self.horde.is_none() && self.players.iter().any(|p| p.kills >= KILL_LIMIT) {
            self.end();
        }
    }

    fn fire_shotgun(&self, shooter: usize, hurts: &mut Vec<Hurt>, cracks: &mut Vec<(usize, f32)>) {
        let me = &self.players[shooter];
        let eye = me.state.eye();
        let targets: Vec<(PlayerId, Vec3, Vec3)> = self
            .players
            .iter()
            .filter(|p| self.hostile(me.id, p) && p.state.alive())
            .map(|p| (p.id, p.past_pos(me.rewind), p.state.half()))
            .collect();
        let mut totals: Vec<(PlayerId, f32)> = Vec::new();
        for dir in pellet_dirs(&me.state) {
            let wall = self.level.sweep(eye, dir * SHOTGUN_RANGE, Vec3::ZERO);
            let reach = wall.map_or(SHOTGUN_RANGE, |hit| hit.t * SHOTGUN_RANGE);
            let hit = targets
                .iter()
                .filter_map(|(id, pos, half)| {
                    Some((ray_player(eye, dir, reach, *pos, *half)?, *id))
                })
                .min_by(|a, b| a.0.total_cmp(&b.0));
            if let Some((_, id)) = hit {
                let damage = Weapon::Shotgun.stats().damage;
                match totals.iter_mut().find(|(victim, _)| *victim == id) {
                    Some((_, total)) => *total += damage,
                    None => totals.push((id, damage)),
                }
            } else if let Some(piece) = wall.and_then(|hit| hit.piece) {
                cracks.push((piece as usize, Weapon::Shotgun.stats().damage));
            }
        }
        hurts.extend(totals.into_iter().map(|(victim, amount)| Hurt {
            attacker: Some(me.id),
            victim,
            amount,
            weapon: Some(Weapon::Shotgun),
        }));
    }

    fn resolve_impact(
        &self,
        shooter: usize,
        impact: &Impact,
        hurts: &mut Vec<Hurt>,
        pushes: &mut Vec<(usize, Vec3)>,
    ) {
        let attacker = self.players[shooter].id;
        let me = &self.players[shooter];
        let scale = me.state.body.stats().weapon_damage * self.fury(me);
        let base = impact.weapon.stats().damage * scale;
        let mut hurt = |victim, amount| {
            hurts.push(Hurt {
                attacker: Some(attacker),
                victim,
                amount,
                weapon: Some(impact.weapon),
            });
        };
        if let Some(victim) = impact.direct {
            hurt(victim, base);
        }
        if impact.weapon != Weapon::Rocket {
            return;
        }
        for (i, p) in self.players.iter().enumerate().filter(|(_, p)| p.state.alive()) {
            let strength = splash_at(&self.level, impact.pos, p.state.pos, p.state.half());
            if strength <= 0.0 {
                continue;
            }
            if i == shooter {
                // The push on the shooter already happened inside `step_player`.
                hurt(p.id, base * strength * SELF_DAMAGE);
                continue;
            }
            if !self.hostile(attacker, p) {
                continue;
            }
            pushes.push((i, splash_push(strength, impact.pos, p.state.pos)));
            if impact.direct != Some(p.id) {
                hurt(p.id, base * strength);
            }
        }
    }

    /// A blow with claws or fists at everything in front.
    fn strike(
        &self,
        attacker: usize,
        hurts: &mut Vec<Hurt>,
        pushes: &mut Vec<(usize, Vec3)>,
        cracks: &mut Vec<(usize, f32)>,
    ) {
        let me = &self.players[attacker];
        let Some(melee) = me.state.body.stats().melee else { return };
        let ahead = (me.state.aim() * Vec3::new(1.0, 0.0, 1.0)).normalize_or_zero();
        for (i, p) in self.players.iter().enumerate() {
            let to = ((p.state.pos - me.state.pos) * Vec3::new(1.0, 0.0, 1.0)).normalize_or(ahead);
            if p.state.alive()
                && self.hostile(me.id, p)
                && crate::horde::gap(&me.state, &p.state) < melee.reach
                // Up against each other there is no in front.
                && (to.dot(ahead) > 0.2 || crate::horde::gap(&me.state, &p.state) < 0.1)
                && self.level.line_of_sight(me.state.eye(), p.state.eye())
            {
                let (attacker, victim) = (Some(me.id), p.id);
                hurts.push(Hurt {
                    attacker,
                    victim,
                    amount: melee.damage * self.fury(me),
                    weapon: None,
                });
                pushes.push((i, (to + Vec3::Y * 0.35) * melee.push));
            }
        }
        if melee.wreck > 0.0 {
            for (i, piece) in self.level.pieces.iter().enumerate() {
                let nearest = me.state.pos.clamp(piece.min, piece.max);
                let off = (nearest - me.state.pos).abs() - me.state.half();
                if off.max(Vec3::ZERO).length() < melee.reach {
                    cracks.push((i, melee.wreck));
                }
            }
        }
    }

    /// What an impact does to the breakable pieces of the level.
    fn crack(&self, impact: &Impact, cracks: &mut Vec<(usize, f32)>) {
        let base = impact.weapon.stats().damage;
        if impact.weapon != Weapon::Rocket {
            cracks.extend(impact.piece.map(|piece| (piece as usize, base)));
            return;
        }
        for (i, piece) in self.level.pieces.iter().enumerate() {
            let nearest = impact.pos.clamp(piece.min, piece.max);
            let strength = splash(impact.pos.distance(nearest));
            if strength <= 0.0 {
                continue;
            }
            // Other walls shield it; the piece itself is what the line should meet.
            let path = nearest - impact.pos;
            let hit = self.level.sweep(impact.pos, path * 1.01, Vec3::ZERO);
            if hit.is_none_or(|hit| hit.piece == Some(i as u8)) {
                cracks.push((i, base * strength));
            }
        }
    }

    /// Hurts a player, crediting `attacker` if it kills them.
    pub fn damage(
        &mut self,
        attacker: Option<PlayerId>,
        victim: PlayerId,
        amount: f32,
        weapon: Option<Weapon>,
    ) {
        let Some(p) = self.player_mut(victim).filter(|p| p.state.alive()) else { return };
        let absorbed = ((amount * 2.0 / 3.0).round() as i16).min(p.state.armor);
        p.state.armor -= absorbed;
        p.state.health = (p.state.health - (amount.round() as i16 - absorbed)).max(0);
        let died = !p.state.alive();
        if died {
            p.deaths += 1;
            p.respawn_in = RESPAWN_TICKS;
            p.state.vel = Vec3::ZERO;
        }
        self.events.push(GameEvent::Damage { attacker, victim, amount });
        if !died {
            return;
        }
        self.events.push(GameEvent::Kill { killer: attacker, victim, weapon });
        match attacker.filter(|a| *a != victim) {
            Some(killer) => {
                if let Some(p) = self.player_mut(killer) {
                    p.kills += 1;
                }
            }
            None => self.player_mut(victim).expect("victim exists").kills -= 1,
        }
    }

    fn step_pickups(&mut self) {
        for (i, pickup) in self.level.pickups.iter().enumerate() {
            let timer = &mut self.pickup_timers[i];
            if *timer > 0 {
                *timer -= 1;
                continue;
            }
            let taker = self.players.iter_mut().find_map(|p| {
                let taken = p.state.alive()
                    && p.state.pos.distance(pickup.pos) < PICKUP_REACH
                    && give(&mut p.state, pickup.kind);
                taken.then_some(p.id)
            });
            if let Some(player) = taker {
                *timer = match pickup.kind {
                    PickupKind::Armor => ticks(25.0),
                    _ => ticks(15.0),
                };
                self.events.push(GameEvent::Pickup { player, kind: pickup.kind });
            }
        }
    }

    fn respawn(&mut self, index: usize) {
        let spawn = self.choose_spawn();
        let new = self.newcomer(spawn);
        let p = &mut self.players[index];
        let old = std::mem::take(&mut p.state);
        p.state = PlayerState {
            // Shots already in the air stay dangerous after their owner dies.
            shots: old.shots,
            shot_count: old.shot_count,
            spawn_count: old.spawn_count.wrapping_add(1),
            ..new
        };
        p.history.clear();
    }

    /// Picks one of the three spawns furthest from living players.
    /// Against the horde it is one near a friend instead, away from monsters.
    fn choose_spawn(&mut self) -> Spawn {
        if self.horde.is_some() && !self.level.spawns.is_empty() {
            let nearest = |spawn: &Spawn, monsters: bool| {
                self.players
                    .iter()
                    .filter(|p| p.state.alive() && p.is_monster() == monsters)
                    .map(|p| p.state.pos.distance(spawn.pos))
                    .fold(f32::INFINITY, f32::min)
            };
            let first = self.rng.clone().index(self.level.spawns.len());
            let safe = |s: &&Spawn| nearest(s, true) > 12.0;
            let near = |s: &&Spawn| nearest(s, false);
            let chosen =
                self.level.spawns.iter().filter(safe).min_by(|a, b| near(a).total_cmp(&near(b)));
            let friends = self.people().any(|p| p.state.alive());
            let spawn = chosen.filter(|_| friends).copied().unwrap_or(self.level.spawns[first]);
            self.rng.next_u32();
            return spawn;
        }
        let mut spawns: Vec<(f32, Spawn)> = self
            .level
            .spawns
            .iter()
            .map(|spawn| {
                let nearest = self
                    .players
                    .iter()
                    .filter(|p| p.state.alive())
                    .map(|p| p.state.pos.distance(spawn.pos))
                    .fold(f32::INFINITY, f32::min);
                (nearest, *spawn)
            })
            .collect();
        spawns.sort_by(|a, b| b.0.total_cmp(&a.0));
        spawns.truncate(3);
        match spawns.len() {
            0 => Spawn { pos: Vec3::Y, yaw: 0.0 },
            n => spawns[self.rng.index(n)].1,
        }
    }
}

/// Applies a pickup, or returns false if the player has no use for it.
fn give(p: &mut PlayerState, kind: PickupKind) -> bool {
    let mut ammo = |weapon: Weapon, amount: u8| {
        let (have, max) = (&mut p.ammo[weapon as usize], weapon.stats().max_ammo);
        let wanted = *have < max;
        *have = have.saturating_add(amount).min(max);
        wanted
    };
    match kind {
        PickupKind::Shells => ammo(Weapon::Shotgun, 10),
        PickupKind::Nails => ammo(Weapon::Nailgun, 60),
        PickupKind::Rockets => ammo(Weapon::Rocket, 6),
        PickupKind::Health => {
            let wanted = p.health < MAX_HEALTH;
            p.health = (p.health + 25).min(MAX_HEALTH);
            wanted
        }
        PickupKind::Armor => {
            let wanted = p.armor < MAX_ARMOR;
            p.armor = (p.armor + 50).min(MAX_ARMOR);
            wanted
        }
    }
}
