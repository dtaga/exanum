use glam::{Vec3, vec3};
use qf_sim::*;
use std::f32::consts::FRAC_PI_2;

fn level(extra: Option<Solid>) -> Level {
    let mut solids =
        vec![Solid::new(vec3(-200.0, -1.0, -200.0), vec3(200.0, 0.0, 200.0), Surface::Floor)];
    solids.extend(extra);
    Level::from_solids(solids)
}

fn armed(weapon: Weapon) -> (PlayerState, PlayerCmd) {
    let mut p = PlayerState::spawn(vec3(0.0, HALF.y + 0.01, 0.0), 0.0);
    p.ammo = [50, 200, 30];
    p.weapon = weapon;
    (p, PlayerCmd { weapon: weapon as u8, buttons: FIRE, ..Default::default() })
}

#[test]
fn fire_rates() {
    for (weapon, shots) in [(Weapon::Shotgun, 5), (Weapon::Nailgun, 40), (Weapon::Rocket, 5)] {
        let (mut p, cmd) = armed(weapon);
        let level = level(None);
        let fired = (0..4 * TICK_HZ)
            .filter(|_| step_player(&mut p, &cmd, &level, &[]).fired.is_some())
            .count() as i32;
        assert!((fired - shots).abs() <= 3, "{weapon:?} fired {fired}, expected about {shots}");
    }
}

#[test]
fn empty_weapon_falls_back_and_empty_player_cannot_fire() {
    let (mut p, cmd) = armed(Weapon::Rocket);
    p.ammo = [1, 0, 0];
    let level = level(None);
    let fired: Vec<_> =
        (0..200).filter_map(|_| step_player(&mut p, &cmd, &level, &[]).fired).collect();
    assert_eq!(fired, vec![Weapon::Shotgun]);
}

fn apex(rocket: bool) -> f32 {
    let (mut p, mut cmd) = armed(Weapon::Rocket);
    let level = level(None);
    for _ in 0..5 {
        step_player(&mut p, &PlayerCmd { weapon: 2, ..Default::default() }, &level, &[]);
    }
    let start = p.pos.y;
    cmd.pitch = -FRAC_PI_2;
    cmd.buttons = if rocket { JUMP | FIRE } else { JUMP };
    let mut top = start;
    for tick in 0..100 {
        step_player(&mut p, &cmd, &level, &[]);
        cmd.buttons = if tick < 2 { cmd.buttons } else { 0 };
        top = top.max(p.pos.y);
    }
    top - start
}

#[test]
fn rocket_jump_goes_much_higher() {
    let (plain, rocket) = (apex(false), apex(true));
    assert!(plain < 1.6, "plain {plain}");
    assert!(rocket > 4.0, "rocket jump {rocket}");
}

#[test]
fn point_blank_rocket_explodes_in_front_of_the_wall() {
    let wall = Solid::new(vec3(-5.0, 0.0, -2.0), vec3(5.0, 5.0, -0.41), Surface::Wall);
    let level = level(Some(wall));
    let (mut p, cmd) = armed(Weapon::Rocket);
    let impact = (0..10)
        .find_map(|_| step_player(&mut p, &cmd, &level, &[]).impacts.pop())
        .expect("no explosion");
    assert!(impact.pos.z > -0.41, "exploded behind the wall at {}", impact.pos);
}

#[test]
fn projectiles_hit_targets() {
    for weapon in [Weapon::Nailgun, Weapon::Rocket] {
        let (mut p, cmd) = armed(weapon);
        let level = level(None);
        let target = Target { id: 9, pos: vec3(0.0, HALF.y, -10.0), half: HALF };
        let hit = (0..64)
            .find_map(|_| step_player(&mut p, &cmd, &level, &[target]).impacts.pop())
            .expect("missed");
        assert_eq!(hit.direct, Some(9));
        assert!((hit.pos.z + 9.6).abs() < 0.3, "hit at {}", hit.pos);
    }
}

#[test]
fn splash_falls_off_and_is_blocked_by_walls() {
    assert_eq!(splash(0.0), 1.0);
    assert!((splash(2.0) - 0.5).abs() < 1e-5);
    assert_eq!(splash(4.0), 0.0);
    assert_eq!(splash(9.0), 0.0);
    let wall = Solid::new(vec3(-5.0, 0.0, -2.0), vec3(5.0, 5.0, -1.5), Surface::Wall);
    let level = level(Some(wall));
    let player = vec3(0.0, HALF.y, 0.0);
    assert_eq!(splash_at(&level, vec3(0.0, 1.0, -2.5), player, HALF), 0.0);
    assert!(splash_at(&level, vec3(0.0, 1.0, -1.4), player, HALF) > 0.5);
}

#[test]
fn pellets_repeat_for_the_same_state_and_change_between_shots() {
    let (mut p, _) = armed(Weapon::Shotgun);
    let a: Vec<Vec3> = pellet_dirs(&p).collect();
    assert_eq!(a.len(), 10);
    assert_eq!(a, pellet_dirs(&p).collect::<Vec<_>>());
    assert!(a.iter().all(|d| d.is_normalized() && d.z < -0.98));
    p.shot_count += 1;
    assert_ne!(a, pellet_dirs(&p).collect::<Vec<_>>());
}
