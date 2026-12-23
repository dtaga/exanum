use glam::{Vec3, vec3};
use qf_sim::*;
use std::collections::HashMap;

const A: PlayerId = 1;
const B: PlayerId = 2;
const M: PlayerId = 99;

struct Run {
    m: Match,
    bots: HashMap<PlayerId, BotBrain>,
}

impl Run {
    /// Computer players that count as people, so that the waves come.
    fn new(people: u64, seed: u64) -> Self {
        let mut m = Match::with_mode(Level::cathedral(), Mode::Horde);
        let mut bots = HashMap::new();
        for id in 1..=people {
            m.add_player(id, format!("P{id}"), false);
            bots.insert(id, BotBrain::new(id + seed * 100));
        }
        Self { m, bots }
    }

    fn step(&mut self) -> Vec<GameEvent> {
        for (id, brain) in &mut self.bots {
            let cmd = brain.think(*id, &self.m);
            self.m.set_cmd(*id, cmd, 0.0);
        }
        self.m.step()
    }
}

/// Open floor with a piece of wall at z -3, A at the origin, and a monster.
fn yard(body: Body, at: Vec3, wall: bool) -> Match {
    let floor = Solid::new(vec3(-60.0, -1.0, -60.0), vec3(60.0, 0.0, 60.0), Surface::Floor);
    let mut level = Level::from_solids(vec![floor]);
    level.spawns = vec![Spawn { pos: vec3(0.0, HALF.y + 0.01, 0.0), yaw: 0.0 }];
    if wall {
        level.add_piece(vec3(-4.0, 0.0, -3.5), vec3(4.0, 3.0, -2.5), PieceKind::Wall);
    }
    let mut m = Match::with_mode(level, Mode::Horde);
    m.add_player(A, "A".into(), false);
    m.add_monster(M, body, at + Vec3::Y * (body.stats().half.y + 0.01));
    m
}

fn health(m: &Match, id: PlayerId) -> i16 {
    m.player(id).unwrap().state.health
}

#[test]
fn waves_grow_and_scale_with_the_team() {
    let mut rng = Rng::new(3);
    let mut size = |wave, people: u32| wave_of(wave, people as f32, &mut rng).len();
    for wave in 1..WAVES {
        assert!(size(wave + 1, 1) > size(wave, 1), "wave {wave}");
        assert!(size(wave, 4) > size(wave, 1), "wave {wave}");
    }
    let first = wave_of(1, 1.0, &mut rng);
    assert!(first.iter().all(|b| *b == Body::Ghoul), "{first:?}");
    let last = wave_of(WAVES, 1.0, &mut rng);
    for body in [Body::Ghoul, Body::Gunner, Body::Brute] {
        assert!(last.contains(&body), "no {body:?} in the last wave");
    }
}

#[test]
fn a_blow_lands_after_the_windup_and_can_be_dodged() {
    let blow = |dodge: bool| {
        let mut m = yard(Body::Ghoul, vec3(0.0, 0.0, -1.5), false);
        let strike = PlayerCmd { yaw: std::f32::consts::PI, buttons: FIRE, ..Default::default() };
        m.set_cmd(M, strike, 0.0);
        m.step();
        assert_eq!(health(&m, A), 100, "no time to react");
        if dodge {
            m.player_mut(A).unwrap().state.pos.z += 4.0;
        }
        for _ in 0..ticks(0.4) {
            m.step();
        }
        health(&m, A)
    };
    // The first wave does half damage.
    assert_eq!(blow(false), 94);
    assert_eq!(blow(true), 100);
}

#[test]
fn a_brute_breaks_a_wall() {
    let mut m = yard(Body::Brute, vec3(0.0, 0.0, -5.0), true);
    assert!(!m.level.overlaps(m.player(M).unwrap().state.pos, Body::Brute.stats().half));
    let strike = PlayerCmd { yaw: std::f32::consts::PI, buttons: FIRE, ..Default::default() };
    m.set_cmd(M, strike, 0.0);
    let events: Vec<_> = (0..ticks(3.0)).flat_map(|_| m.step()).collect();
    assert!(events.contains(&GameEvent::Broke { piece: 0 }));
    assert_eq!(health(&m, A), 100, "hit through the wall");
}

#[test]
fn friends_cannot_hurt_each_other_but_monsters_can_be_hurt() {
    for weapon in Weapon::ALL {
        let mut m = yard(Body::Gunner, vec3(0.0, 0.0, -12.0), false);
        m.add_player(B, "B".into(), false);
        m.player_mut(B).unwrap().state.pos = vec3(0.0, HALF.y + 0.01, -6.0);
        m.player_mut(A).unwrap().state.ammo = [50, 200, 30];
        let fire =
            PlayerCmd { weapon: weapon as u8, buttons: FIRE, pitch: -0.02, ..Default::default() };
        m.set_cmd(A, fire, 0.0);
        for _ in 0..ticks(1.0) {
            m.step();
        }
        assert_eq!(health(&m, B), 100, "{weapon:?} hurt a friend");
        assert!(m.player(M).is_none_or(|p| p.state.health < 60), "{weapon:?} did not pass");
    }
}

#[test]
fn the_run_ends_when_everyone_is_down_and_starts_over() {
    let mut run = Run::new(2, 0);
    for _ in 0..ticks(16.0) {
        run.m.step();
    }
    assert_eq!(run.m.horde().unwrap().wave(), 1);
    run.m.damage_piece(0, 1000.0);
    run.m.damage(None, A, 9999.0, None);
    run.m.step();
    assert!(matches!(run.m.phase(), Phase::Playing { .. }), "one is still standing");
    assert!(!run.m.player(A).unwrap().state.alive(), "back too early");
    run.m.damage(None, B, 9999.0, None);
    run.m.step();
    assert!(matches!(run.m.phase(), Phase::Ended { .. }));
    assert!(!run.m.horde().unwrap().won());
    for _ in 0..ticks(10.0) + 1 {
        run.m.step();
    }
    assert_eq!((run.m.horde().unwrap().wave(), run.m.level.broken), (0, 0));
    assert!(run.m.players().iter().all(|p| !p.is_monster() && p.state.alive()));
}

#[test]
fn the_dead_return_when_a_wave_is_beaten_and_the_last_wave_wins() {
    let mut run = Run::new(2, 0);
    let mut waves_won = 0;
    for _ in 0..ticks(900.0) {
        for id in [A, B] {
            // Both stand still and cannot die, except that A falls in every wave.
            run.m.player_mut(id).unwrap().state.armor = 9999;
        }
        let monsters: Vec<_> =
            run.m.players().iter().filter(|p| p.is_monster()).map(|p| p.id).collect();
        if !monsters.is_empty() && run.m.player(A).unwrap().state.alive() {
            run.m.player_mut(A).unwrap().state.armor = 0;
            run.m.damage(None, A, 9999.0, None);
        }
        for id in monsters {
            run.m.damage(Some(B), id, 9999.0, None);
        }
        let events = run.m.step();
        let horde = run.m.horde().unwrap();
        if horde.wave() > 0 && horde.rest() == ticks(12.0) {
            waves_won += 1;
            assert!(run.m.player(A).unwrap().state.alive(), "still dead after the wave");
        }
        if events.contains(&GameEvent::MatchEnded) {
            assert!(run.m.horde().unwrap().won());
            assert_eq!(waves_won, WAVES - 1);
            return;
        }
    }
    panic!("the run never ended, wave {}", run.m.horde().unwrap().wave());
}

#[test]
fn nothing_happens_without_people() {
    let mut m = Match::with_mode(Level::cathedral(), Mode::Horde);
    m.add_player(A, "Bot".into(), true);
    for _ in 0..ticks(30.0) {
        m.step();
    }
    assert!(m.players().iter().all(|p| !p.is_monster()));
}

/// Monsters have to find people wherever they stand, with everything still whole.
#[test]
fn monsters_reach_people_everywhere() {
    let level = Level::cathedral();
    for body in [Body::Ghoul, Body::Brute] {
        for (i, spot) in level.spawns.iter().enumerate() {
            let mut m = Match::with_mode(level.clone(), Mode::Horde);
            m.add_player(A, "A".into(), false);
            let mut nearest = f32::INFINITY;
            // Long enough for a few monsters of the first wave.
            m.force_wave(vec![body; 4]);
            for _ in 0..ticks(60.0) {
                let p = &mut m.player_mut(A).unwrap().state;
                (p.pos, p.vel, p.health, p.armor) = (spot.pos, Vec3::ZERO, 100, 0);
                m.step();
                for p in m.players().iter().filter(|p| p.is_monster()) {
                    let half = body.stats().half;
                    assert!(!m.level.overlaps(p.state.pos, half), "{body:?} in a wall");
                    nearest = nearest.min(p.state.pos.distance(spot.pos));
                }
                if nearest < 2.6 {
                    break;
                }
            }
            assert!(nearest < 2.6, "{body:?} came only within {nearest} of spawn {i} {}", spot.pos);
        }
    }
}

/// Whole runs with computer players. Prints how far they get.
#[test]
fn runs_stay_consistent() {
    std::thread::scope(|scope| {
        for people in [1, 2, 4] {
            for seed in 0..4 {
                scope.spawn(move || {
                    let mut run = Run::new(people, seed);
                    let (mut broke, mut most) = (0, 0);
                    for tick in 0..ticks(900.0) {
                        let events = run.step();
                        broke += events.iter().filter(|e| matches!(e, GameEvent::Broke { .. })).count();
                        most = most.max(run.m.players().len());
                        for p in run.m.players() {
                            assert!(p.state.pos.is_finite() && p.state.vel.is_finite());
                            assert!(
                                !run.m.level.overlaps(p.state.pos, p.state.half()),
                                "{} in a wall at {}", p.name, p.state.pos
                            );
                        }
                        if events.contains(&GameEvent::MatchEnded) {
                            let kills: i32 = run.m.people().map(|p| p.kills).sum();
                            let horde = run.m.horde().unwrap();
                            println!(
                                "{people} people, seed {seed}: wave {}, won {}, {kills} kills, {:.0} s, {broke} broken, up to {most} at once",
                                horde.wave(), horde.won(), tick as f32 / 64.0
                            );
                            return;
                        }
                    }
                    println!("{people} people, seed {seed}: wave {} after 15 minutes", run.m.horde().unwrap().wave());
                });
            }
        }
    });
}

/// Someone who stands still must keep being hit, wherever that is.
#[test]
fn monsters_do_not_stop_attacking() {
    let level = Level::cathedral();
    let mut quiet = Vec::new();
    for body in [Body::Ghoul, Body::Gunner, Body::Brute] {
        for (i, spot) in level.spawns.iter().enumerate() {
            let mut m = Match::with_mode(level.clone(), Mode::Horde);
            m.add_player(A, "A".into(), false);
            let p = &mut m.player_mut(A).unwrap().state;
            p.pos = spot.pos;
            m.force_wave(vec![body]);
            let (mut last, mut hits) = (0, 0);
            for tick in 0..ticks(90.0) {
                m.player_mut(A).unwrap().state.health = 1000;
                m.step();
                if health(&m, A) < 1000 {
                    (last, hits) = (tick, hits + 1);
                }
                // A gunner that loses its prey comes in again elsewhere after a while.
                let patience = match body {
                    _ if hits == 0 => 75.0,
                    Body::Gunner => 40.0,
                    _ => 10.0,
                };
                if tick - last > ticks(patience) {
                    let at = m.player(A).unwrap().state.pos;
                    let all = m.players().iter().filter(|p| p.is_monster());
                    let monsters: Vec<_> = all.map(|p| (p.state.pos, p.state.vel)).collect();
                    quiet.push(format!("{body:?}, spawn {i}: {hits} hits, {at}, {monsters:?}"));
                    break;
                }
            }
        }
    }
    assert!(quiet.is_empty(), "{quiet:#?}");
}

#[test]
fn the_first_wave_is_gentle() {
    // One person with a bot at their side, who does nothing but stand there.
    let mut m = Match::with_mode(Level::cathedral(), Mode::Horde);
    m.add_player(A, "A".into(), false);
    m.add_player(B, "Bot".into(), true);
    assert!(m.player(A).unwrap().state.ammo[Weapon::Nailgun as usize] >= 60);
    let mut arrived = 0;
    let mut most = 0;
    let mut wave_began = None;
    for tick in 0..ticks(40.0) {
        m.step();
        most = most.max(m.monsters_left());
        if most > 0 {
            wave_began.get_or_insert(tick);
        }
        arrived = arrived.max(m.players().iter().filter(|p| p.is_monster()).count());
        if wave_began.is_some_and(|t| tick < t + ticks(10.0)) {
            assert!(m.player(A).unwrap().state.alive(), "dead within ten seconds");
        }
    }
    assert!(wave_began.unwrap() >= ticks(13.0), "no time to read");
    assert_eq!((most, arrived), (4, 4));
    let ghoul = Body::Ghoul.stats().speed;
    assert!(ghoul < Body::Human.stats().speed, "ghouls cannot be outrun");
}

#[test]
fn the_shotgun_refills_a_little() {
    let mut m = yard(Body::Gunner, vec3(0.0, 0.0, -50.0), false);
    m.player_mut(A).unwrap().state.ammo = [0; 3];
    for _ in 0..ticks(10.0) {
        m.step();
    }
    assert_eq!(m.player(A).unwrap().state.ammo, [5, 0, 0]);
}
