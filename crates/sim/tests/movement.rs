use glam::{Vec3, vec3};
use qf_sim::*;

fn flat() -> Level {
    Level::from_solids(vec![Solid::new(
        vec3(-500.0, -1.0, -500.0),
        vec3(500.0, 0.0, 500.0),
        Surface::Floor,
    )])
}

fn with_box(min: Vec3, max: Vec3) -> Level {
    let mut solids = flat().solids;
    solids.push(Solid::new(min, max, Surface::Wall));
    Level::from_solids(solids)
}

fn standing() -> PlayerState {
    let mut p = PlayerState::spawn(vec3(0.0, HALF.y + 0.01, 0.0), 0.0);
    let level = flat();
    for _ in 0..8 {
        step_player(&mut p, &PlayerCmd::default(), &level, &[]);
    }
    assert!(p.grounded);
    p
}

fn run(p: &mut PlayerState, cmd: PlayerCmd, level: &Level, ticks: u32) {
    for _ in 0..ticks {
        step_player(p, &cmd, level, &[]);
    }
}

fn forward() -> PlayerCmd {
    PlayerCmd { forward: 1.0, ..Default::default() }
}

#[test]
fn running_reaches_top_speed_and_stops() {
    let (level, mut p) = (flat(), standing());
    run(&mut p, forward(), &level, TICK_HZ);
    assert!((p.speed() - 10.0).abs() < 0.2, "speed {}", p.speed());
    assert!(p.pos.z < -5.0, "yaw 0 must run along -Z");
    run(&mut p, PlayerCmd::default(), &level, TICK_HZ);
    assert!(p.speed() < 0.01, "still sliding at {}", p.speed());
}

#[test]
fn diagonal_running_is_not_faster() {
    let (level, mut p) = (flat(), standing());
    run(&mut p, PlayerCmd { forward: 1.0, right: 1.0, ..Default::default() }, &level, TICK_HZ);
    assert!(p.speed() < 10.2);
}

#[test]
fn jump_height() {
    let (level, mut p) = (flat(), standing());
    let start = p.pos.y;
    let mut apex = start;
    for _ in 0..TICK_HZ {
        step_player(&mut p, &PlayerCmd { buttons: JUMP, ..Default::default() }, &level, &[]);
        apex = apex.max(p.pos.y);
    }
    let h = apex - start;
    assert!((1.3..=1.6).contains(&h), "jump height {h}");
}

#[test]
fn strafe_jumping_gains_speed_but_forward_hopping_does_not() {
    let level = flat();
    let mut plain = standing();
    let mut strafe = standing();
    run(&mut plain, forward(), &level, 64);
    run(&mut strafe, forward(), &level, 64);
    let mut fastest_plain = 0f32;
    for _ in 0..4 * TICK_HZ {
        step_player(
            &mut plain,
            &PlayerCmd { forward: 1.0, buttons: JUMP, ..Default::default() },
            &level,
            &[],
        );
        fastest_plain = fastest_plain.max(plain.speed());
        // Hold right and keep the view turned along the direction of travel.
        let yaw = (-strafe.vel.x).atan2(-strafe.vel.z);
        let cmd = PlayerCmd { right: 1.0, yaw, buttons: JUMP, ..Default::default() };
        step_player(&mut strafe, &cmd, &level, &[]);
    }
    assert!(fastest_plain <= 10.5, "plain hopping reached {fastest_plain}");
    assert!(strafe.speed() > 12.0, "strafe jumping reached {}", strafe.speed());
}

#[test]
fn a_standing_jump_can_be_steered() {
    let (level, mut p) = (flat(), standing());
    step_player(&mut p, &PlayerCmd { buttons: JUMP, ..Default::default() }, &level, &[]);
    run(&mut p, forward(), &level, 30);
    assert!(!p.grounded);
    assert!((4.0..=6.5).contains(&p.speed()), "speed {}", p.speed());
}

#[test]
fn climbs_steps_without_jumping() {
    let level = with_box(vec3(-5.0, 0.0, -30.0), vec3(5.0, 0.5, -4.0));
    let mut p = standing();
    run(&mut p, forward(), &level, TICK_HZ);
    assert!(p.pos.z < -6.0, "stuck at {}", p.pos);
    assert!((p.pos.y - HALF.y - 0.5).abs() < 0.02, "height {}", p.pos.y);
}

#[test]
fn walls_block() {
    let level = with_box(vec3(-50.0, 0.0, -30.0), vec3(50.0, 9.0, -4.0));
    let mut p = standing();
    run(
        &mut p,
        PlayerCmd { forward: 1.0, buttons: JUMP, ..Default::default() },
        &level,
        3 * TICK_HZ,
    );
    assert!(p.pos.z >= -4.0 + HALF.z, "went through the wall: {}", p.pos);
}

#[test]
fn vaults_a_two_metre_ledge_and_keeps_speed() {
    let level = with_box(vec3(-50.0, 0.0, -80.0), vec3(50.0, 2.0, -12.0));
    let mut p = standing();
    run(&mut p, forward(), &level, 64);
    let entry = p.speed();
    let cmd = PlayerCmd { forward: 1.0, buttons: JUMP, ..Default::default() };
    let mut crossed = None;
    for _ in 0..2 * TICK_HZ {
        step_player(&mut p, &cmd, &level, &[]);
        if p.pos.z < -12.5 && p.pos.y > 2.0 + HALF.y - 0.05 {
            crossed = Some(p.speed());
            break;
        }
    }
    let speed = crossed.expect("never got onto the ledge");
    assert!(speed >= entry * 0.9, "entered at {entry}, left at {speed}");
}

#[test]
fn random_input_never_enters_a_solid_and_is_deterministic() {
    for level in [Level::arena(), Level::cathedral()] {
        play_randomly(&level);
    }
}

fn play_randomly(level: &Level) {
    let play = || {
        let mut rng = Rng::new(7);
        let mut p = PlayerState::spawn(level.spawns[0].pos, 0.0);
        let mut cmd = PlayerCmd::default();
        for tick in 0..20_000 {
            if tick % 12 == 0 {
                cmd = PlayerCmd {
                    forward: rng.range(-1.0, 1.0).signum(),
                    right: rng.range(-1.0, 1.0),
                    yaw: rng.range(-3.1, 3.1),
                    pitch: rng.range(-1.5, 1.5),
                    buttons: (rng.next_u32() & 3) as u8,
                    weapon: (rng.next_u32() % 3) as u8,
                };
                p.ammo = [50, 200, 30];
            }
            step_player(&mut p, &cmd, level, &[]);
            assert!(p.pos.is_finite());
            assert!(!level.overlaps(p.pos, HALF), "inside a solid at {} on tick {tick}", p.pos);
            assert!(p.pos.y > -1.0, "fell out of the level at {}", p.pos);
        }
        p
    };
    assert_eq!(play(), play());
}

#[test]
fn bad_input_is_harmless() {
    let (level, mut p) = (flat(), standing());
    let cmd = PlayerCmd {
        forward: f32::NAN,
        right: 1e30,
        yaw: f32::INFINITY,
        pitch: f32::NAN,
        buttons: 255,
        weapon: 200,
    };
    run(&mut p, cmd, &level, 200);
    assert!(p.pos.is_finite() && p.vel.is_finite() && p.yaw.is_finite() && p.pitch.is_finite());
    assert!(p.speed() < 40.0);
}
