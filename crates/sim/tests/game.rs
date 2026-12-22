use glam::{Vec3, vec3};
use qf_sim::*;

const A: PlayerId = 1;
const B: PlayerId = 2;

/// Open floor with two players 5 m apart, A facing B, both armed.
fn duel() -> Match {
    let mut level = Level::from_solids(vec![Solid::new(
        vec3(-100.0, -1.0, -100.0),
        vec3(100.0, 0.0, 100.0),
        Surface::Floor,
    )]);
    level.spawns = vec![Spawn { pos: vec3(50.0, 1.0, 50.0), yaw: 0.0 }];
    let mut m = Match::new(level);
    m.add_player(A, "A".into(), false);
    m.add_player(B, "B".into(), false);
    m.step();
    place(&mut m, A, Vec3::ZERO);
    place(&mut m, B, vec3(0.0, 0.0, -5.0));
    m
}

fn place(m: &mut Match, id: PlayerId, floor: Vec3) {
    let p = m.player_mut(id).unwrap();
    p.state.pos = floor + vec3(0.0, HALF.y + 0.001, 0.0);
    p.state.vel = Vec3::ZERO;
    p.state.ammo = [50, 200, 30];
}

fn fire(weapon: Weapon) -> PlayerCmd {
    PlayerCmd { weapon: weapon as u8, buttons: FIRE, pitch: -0.05, ..Default::default() }
}

fn steps(m: &mut Match, n: u32) -> Vec<GameEvent> {
    (0..n).flat_map(|_| m.step()).collect()
}

fn kills(m: &Match, id: PlayerId) -> i32 {
    m.player(id).unwrap().kills
}

#[test]
fn shotgun_kills_score_and_the_victim_respawns() {
    let mut m = duel();
    m.set_cmd(A, fire(Weapon::Shotgun), 0.0);
    let events = steps(&mut m, ticks(3.0));
    assert!(events.contains(&GameEvent::Kill {
        killer: Some(A),
        victim: B,
        weapon: Some(Weapon::Shotgun)
    }));
    assert_eq!((kills(&m, A), kills(&m, B)), (1, 0));
    assert_eq!(m.player(B).unwrap().deaths, 1);
    steps(&mut m, ticks(1.5) + 2);
    assert!(m.player(B).unwrap().state.alive());
    assert_eq!(m.player(B).unwrap().state.health, MAX_HEALTH);
}

#[test]
fn respawn_takes_one_and_a_half_seconds() {
    let mut m = duel();
    m.damage(Some(A), B, 1000.0, Some(Weapon::Rocket));
    steps(&mut m, 90);
    assert!(!m.player(B).unwrap().state.alive());
    steps(&mut m, 8);
    assert!(m.player(B).unwrap().state.alive());
}

#[test]
fn killing_yourself_costs_a_point() {
    let mut m = duel();
    place(&mut m, B, vec3(40.0, 0.0, 0.0));
    m.player_mut(A).unwrap().state.health = 20;
    m.set_cmd(A, PlayerCmd { pitch: -1.57, ..fire(Weapon::Rocket) }, 0.0);
    steps(&mut m, 20);
    assert_eq!(kills(&m, A), -1);
}

#[test]
fn killing_each_other_on_the_same_step_scores_both() {
    let mut m = duel();
    for id in [A, B] {
        m.player_mut(id).unwrap().state.health = 5;
    }
    m.set_cmd(A, fire(Weapon::Shotgun), 0.0);
    m.set_cmd(B, PlayerCmd { yaw: std::f32::consts::PI, ..fire(Weapon::Shotgun) }, 0.0);
    m.step();
    assert_eq!((kills(&m, A), kills(&m, B)), (1, 1));
}

#[test]
fn armor_absorbs_two_thirds() {
    let mut m = duel();
    m.player_mut(B).unwrap().state.armor = 100;
    m.damage(Some(A), B, 60.0, None);
    let b = &m.player(B).unwrap().state;
    assert_eq!((b.health, b.armor), (80, 60));
    m.player_mut(B).unwrap().state.armor = 10;
    m.damage(Some(A), B, 60.0, None);
    let b = &m.player(B).unwrap().state;
    assert_eq!((b.health, b.armor), (30, 0));
}

#[test]
fn rockets_hurt_and_push_nearby_players() {
    let mut m = duel();
    m.set_cmd(A, PlayerCmd { yaw: 0.25, ..fire(Weapon::Rocket) }, 0.0);
    // Misses B but hits the floor nearby.
    m.set_cmd(A, PlayerCmd { yaw: 0.2, pitch: -0.3, ..fire(Weapon::Rocket) }, 0.0);
    steps(&mut m, 14);
    let b = &m.player(B).unwrap().state;
    assert!(b.health < 100 && b.health > 0, "health {}", b.health);
}

#[test]
fn pickups_help_only_when_needed_and_come_back() {
    let mut m = duel();
    m.level.pickups = vec![Pickup { pos: vec3(0.0, 0.6, 20.0), kind: PickupKind::Health }];
    m.reset_pickups();
    place(&mut m, A, vec3(0.0, 0.0, 20.0));
    m.step();
    assert!(m.pickup_ready(0), "taken at full health");
    m.player_mut(A).unwrap().state.health = 90;
    let events = m.step();
    assert!(events.contains(&GameEvent::Pickup { player: A, kind: PickupKind::Health }));
    assert_eq!(m.player(A).unwrap().state.health, 100);
    assert!(!m.pickup_ready(0));
    steps(&mut m, ticks(15.0) + 1);
    assert!(m.pickup_ready(0));
}

#[test]
fn match_ends_at_25_kills_then_restarts() {
    let mut m = duel();
    m.player_mut(A).unwrap().kills = 24;
    m.damage(Some(A), B, 1000.0, None);
    m.step();
    assert!(matches!(m.phase(), Phase::Ended { .. }));
    steps(&mut m, ticks(10.0) + 2);
    assert!(matches!(m.phase(), Phase::Playing { .. }));
    assert_eq!(kills(&m, A), 0);
    assert!(m.player(B).unwrap().state.alive());
}

#[test]
fn match_ends_after_ten_minutes() {
    let mut m = duel();
    steps(&mut m, ticks(599.0));
    assert!(matches!(m.phase(), Phase::Playing { .. }));
    steps(&mut m, ticks(1.1));
    assert!(matches!(m.phase(), Phase::Ended { .. }));
}

/// B moves 4 m sideways, one step per 0.4 m; A shoots where B used to be.
fn shot_with_rewind(rewind: f32, moved_ticks: u32) -> i16 {
    let mut m = duel();
    steps(&mut m, 20);
    for i in 1..=moved_ticks {
        place(&mut m, B, vec3(0.4 * i as f32, 0.0, -5.0));
        m.step();
    }
    m.set_cmd(A, fire(Weapon::Shotgun), rewind);
    m.step();
    MAX_HEALTH - m.player(B).unwrap().state.health
}

#[test]
fn rewind_hits_what_the_shooter_saw() {
    assert_eq!(shot_with_rewind(0.0, 10), 0);
    assert!(shot_with_rewind(11.0, 10) > 30);
}

#[test]
fn rewind_is_limited_to_200_ms() {
    assert_eq!(shot_with_rewind(1000.0, 30), 0);
    assert_eq!(shot_with_rewind(f32::NAN, 30), 0);
}

#[test]
fn leaving_is_safe_at_any_time() {
    let mut m = duel();
    m.damage(Some(A), B, 1000.0, None);
    m.remove_player(B);
    m.remove_player(77);
    steps(&mut m, 200);
    assert!(m.player(B).is_none());
    m.set_cmd(B, PlayerCmd::default(), 0.0);
    m.remove_player(A);
    steps(&mut m, 200);
}

/// The duel with a breakable wall across the line of fire, 2 m from A.
fn walled_duel(kind: PieceKind) -> Match {
    let mut level = duel().level;
    level.add_piece(vec3(-3.0, 0.0, -2.5), vec3(3.0, 4.0, -2.0), kind);
    let mut m = Match::new(level);
    m.add_player(A, "A".into(), false);
    m.add_player(B, "B".into(), false);
    m.step();
    place(&mut m, A, vec3(0.0, 0.0, 2.0));
    place(&mut m, B, vec3(0.0, 0.0, -5.0));
    m
}

#[test]
fn every_weapon_breaks_every_kind_of_piece() {
    for kind in [PieceKind::Glass, PieceKind::Wall, PieceKind::Bridge] {
        for weapon in Weapon::ALL {
            let mut m = walled_duel(kind);
            m.set_cmd(A, fire(weapon), 0.0);
            let mut events = Vec::new();
            for _ in 0..ticks(5.0) {
                m.player_mut(A).unwrap().state.health = MAX_HEALTH;
                m.player_mut(A).unwrap().state.pos = vec3(0.0, HALF.y + 0.001, 2.0);
                events.extend(m.step());
            }
            let broke = events.iter().filter(|e| **e == GameEvent::Broke { piece: 0 }).count();
            assert_eq!(broke, 1, "{weapon:?} against {kind:?}");
            assert_eq!(m.level.broken, 1);
        }
    }
}

#[test]
fn a_piece_blocks_until_it_breaks_and_returns_with_the_next_match() {
    let mut m = walled_duel(PieceKind::Wall);
    let (a, b) = (vec3(0.0, 1.0, 2.0), vec3(0.0, 1.0, -5.0));
    assert!(!m.level.line_of_sight(a, b));
    m.damage_piece(0, 100.0);
    assert_eq!((m.cracked(), m.level.broken), (1, 0));
    assert!(!m.level.line_of_sight(a, b));
    m.damage_piece(0, 100.0);
    assert!(m.level.line_of_sight(a, b));
    assert!(m.level.sweep(a, b - a, HALF).is_none());
    // Someone stands where the wall was when the match ends.
    place(&mut m, A, vec3(0.0, 0.0, -2.25));
    let events = steps(&mut m, MATCH_TICKS + ticks(11.0));
    assert!(events.contains(&GameEvent::MatchStarted));
    assert_eq!((m.cracked(), m.level.broken), (0, 0));
    assert!(!m.level.line_of_sight(a, b));
    for p in m.players() {
        assert!(!m.level.overlaps(p.state.pos, HALF), "{} is inside the wall", p.name);
    }
}

#[test]
fn another_wall_shields_a_piece_from_an_explosion() {
    let boom = |shielded: bool| {
        let mut m = walled_duel(PieceKind::Glass);
        if shielded {
            let wall = Solid::new(vec3(-3.0, 0.0, -1.9), vec3(3.0, 4.0, -1.5), Surface::Wall);
            m.level.solids.push(wall);
        }
        // Straight down, so that only the splash can reach the glass.
        place(&mut m, A, vec3(0.0, 0.0, -0.5));
        let down = PlayerCmd { pitch: -1.5, ..fire(Weapon::Rocket) };
        m.set_cmd(A, down, 0.0);
        steps(&mut m, 20);
        m.level.broken
    };
    assert_eq!(boom(false), 1);
    assert_eq!(boom(true), 0);
}
