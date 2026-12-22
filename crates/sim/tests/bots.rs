use qf_sim::*;
use std::collections::{HashMap, HashSet};

struct Bots(HashMap<PlayerId, BotBrain>);

fn arena(count: u64) -> (Match, Bots) {
    let mut m = Match::new(Level::cathedral());
    let mut bots = Bots(HashMap::new());
    for id in 1..=count {
        m.add_player(id, format!("Bot {id}"), true);
        bots.0.insert(id, BotBrain::new(id));
    }
    (m, bots)
}

fn step(m: &mut Match, bots: &mut Bots) -> Vec<GameEvent> {
    for (id, brain) in &mut bots.0 {
        let cmd = brain.think(*id, m);
        m.set_cmd(*id, cmd, 0.0);
    }
    m.step()
}

fn missing_routes(level: &Level, nav: &Nav, skip: impl Fn(glam::Vec3) -> bool) -> Vec<String> {
    let points: Vec<usize> = (0..nav.len()).filter(|i| !skip(level.waypoints[*i])).collect();
    let mut missing = Vec::new();
    for &from in &points {
        for &to in &points {
            if nav.next(from, to).is_none() {
                missing.push(format!("{} to {}", level.waypoints[from], level.waypoints[to]));
            }
        }
    }
    missing
}

/// The tunnels under the terraces are sealed until a wall breaks.
fn in_tunnel(p: glam::Vec3) -> bool {
    (25.5..28.5).contains(&p.x.abs()) && p.z.abs() < 12.0 && p.y < 3.2
}

#[test]
fn every_waypoint_can_be_reached() {
    for level in [Level::arena(), Level::cathedral()] {
        let missing = missing_routes(&level, &Nav::new(&level), in_tunnel);
        assert!(missing.is_empty(), "{} missing: {missing:#?}", missing.len());
    }
}

#[test]
fn routes_exist_whatever_is_broken() {
    let mut level = Level::cathedral();
    let mut nav = Nav::new(&level);
    let all = (1u32 << level.pieces.len()) - 1;
    nav.refresh(all);
    level.broken = all;
    // A point in the middle of a broken bridge has nothing under it.
    let in_air = |level: &Level, p| level.sweep(p, glam::Vec3::NEG_Y * 0.1, HALF).is_none();
    let missing = missing_routes(&level, &nav, |p| in_air(&level, p));
    assert!(missing.is_empty(), "all broken, {} missing: {missing:#?}", missing.len());
    let mut rng = Rng::new(7);
    for _ in 0..200 {
        let broken = rng.next_u32() & all;
        nav.refresh(broken);
        level.broken = broken;
        let missing = missing_routes(&level, &nav, |p| in_tunnel(p) || in_air(&level, p));
        assert!(missing.is_empty(), "{broken:b}, {} missing: {missing:#?}", missing.len());
    }
}

#[test]
fn breaking_a_piece_opens_a_shorter_route() {
    let level = Level::cathedral();
    let mut nav = Nav::new(&level);
    let at = |x: f32, y: f32, z: f32| {
        let far = |i: &usize| level.waypoints[*i].distance(glam::vec3(x, y + 0.9, z));
        (0..nav.len()).min_by(|a, b| far(a).total_cmp(&far(b))).unwrap()
    };
    let pairs = [
        (at(7.5, 0.0, 9.3), at(12.0, 0.0, 9.3)),
        (at(7.5, 5.0, 6.5), at(12.5, 0.0, 6.5)),
        (at(27.0, 0.0, 14.0), at(27.0, 0.0, 8.0)),
    ];
    for (from, to) in pairs {
        assert_ne!(nav.next(from, to), Some(to), "open while whole");
    }
    nav.refresh((1 << level.pieces.len()) - 1);
    for (from, to) in pairs {
        assert_eq!(
            nav.next(from, to),
            Some(to),
            "{} to {}",
            level.waypoints[from],
            level.waypoints[to]
        );
    }
}

#[test]
fn nothing_is_placed_inside_a_wall() {
    let level = Level::cathedral();
    for p in level.waypoints.iter().chain(level.spawns.iter().map(|s| &s.pos)) {
        assert!(!level.overlaps(*p, HALF), "blocked at {p}");
        assert!(level.sweep(*p, glam::Vec3::NEG_Y * 0.1, HALF).is_some(), "floating at {p}");
    }
    for p in &level.pickups {
        assert!(!level.overlaps(p.pos, glam::Vec3::splat(0.3)), "pickup blocked at {}", p.pos);
    }
    assert!(level.pickups.len() <= 32, "the network message has 32 pickup bits");
}

#[test]
fn a_lone_bot_explores() {
    let (mut m, mut bots) = arena(1);
    let mut seen = HashSet::new();
    for _ in 0..ticks(90.0) {
        step(&mut m, &mut bots);
        let pos = m.player(1).unwrap().state.pos;
        seen.extend(
            (0..m.level.waypoints.len()).filter(|i| m.level.waypoints[*i].distance(pos) < 2.0),
        );
    }
    assert!(seen.len() * 3 >= m.level.waypoints.len(), "visited only {}", seen.len());
}

/// Ten simulated minutes with a full server.
#[test]
fn eight_bots_play_a_consistent_match() {
    let (mut m, mut bots) = arena(8);
    let mut score: HashMap<PlayerId, i32> = HashMap::new();
    let (mut kills, mut matches, mut broke) = (0, 0, 0);
    for tick in 0..ticks(600.0) {
        for event in step(&mut m, &mut bots) {
            match event {
                GameEvent::Kill { killer: Some(k), victim, .. } if k != victim => {
                    kills += 1;
                    *score.entry(k).or_default() += 1;
                }
                GameEvent::Kill { victim, .. } => *score.entry(victim).or_default() -= 1,
                GameEvent::MatchStarted => score.clear(),
                GameEvent::MatchEnded => matches += 1,
                GameEvent::Broke { .. } => broke += 1,
                _ => {}
            }
        }
        for p in m.players() {
            assert!(p.state.pos.is_finite() && p.state.vel.is_finite());
            assert!(!m.level.overlaps(p.state.pos, HALF), "{} in a wall, tick {tick}", p.name);
            assert_eq!(p.kills, score.get(&p.id).copied().unwrap_or(0), "score of {}", p.name);
        }
    }
    println!("{kills} kills, {matches} matches finished, {broke} pieces broken");
    assert!(kills >= 10, "only {kills} kills in ten minutes");
}
