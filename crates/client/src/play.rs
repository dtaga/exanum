//! Controls and the first-person camera.

use crate::Screen;
use crate::menu::Leave;
use bevy::input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll};
use bevy::prelude::*;
use bevy::window::{CursorGrabMode, CursorOptions, PrimaryWindow};
use lightyear::prelude::{Controlled, Predicted};
use qf_net::{Arena, LocalCmd, MatchInfo, NetPlayer, PlayerInfo, PreviousPos};
use qf_sim::{EYE, FIRE, JUMP, PlayerCmd, Weapon};
use std::f32::consts::{FRAC_PI_2, PI, TAU};

const SENSITIVITY: f32 = 0.0022;

pub fn plugin(app: &mut App) {
    app.init_resource::<Look>()
        .add_systems(OnEnter(Screen::Game), |mut look: ResMut<Look>| *look = Look::default())
        .add_systems(OnExit(Screen::Game), stop_input)
        .add_systems(
            Update,
            (
                hold_mouse.run_if(|| crate::clip::wanted().is_none()),
                control.run_if(in_state(Screen::Game)),
            )
                .chain(),
        )
        .add_systems(FixedLast, |mut look: ResMut<Look>| look.tapped = 0)
        .add_systems(
            PostUpdate,
            (
                (follow, watch_friend).chain().run_if(in_state(Screen::Game)),
                orbit.run_if(in_state(Screen::Menu)),
            )
                .in_set(CameraMoved)
                .before(TransformSystems::Propagate),
        );
}

/// Runs after the camera has its final place for this frame.
#[derive(SystemSet, Clone, Debug, PartialEq, Eq, Hash)]
pub struct CameraMoved;

/// The camera that shows the game.
#[derive(Component)]
pub struct Eyes;

/// The player this client controls.
pub type Mine = (With<Predicted>, With<Controlled>);

/// Where the player looks and what they hold.
#[derive(Resource)]
pub struct Look {
    pub yaw: f32,
    pub pitch: f32,
    weapon: Weapon,
    /// Buttons pressed since the last step, so quick taps are never missed.
    tapped: u8,
    /// Life the view was last turned for.
    life: Option<u8>,
    /// Eye height, smoothed so that stairs do not jolt the view.
    height: Option<f32>,
    pub mouse_held: bool,
}

impl Default for Look {
    fn default() -> Self {
        Self {
            yaw: 0.0,
            pitch: 0.0,
            weapon: Weapon::Shotgun,
            tapped: 0,
            life: None,
            height: None,
            mouse_held: true,
        }
    }
}

fn hold_mouse(
    screen: Res<State<Screen>>,
    mut look: ResMut<Look>,
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    mut window: Query<(&Window, &mut CursorOptions), With<PrimaryWindow>>,
    mut commands: Commands,
) {
    let Ok((window, mut cursor)) = window.single_mut() else { return };
    let playing = *screen.get() == Screen::Game;
    if playing && keys.just_pressed(KeyCode::Escape) {
        if look.mouse_held {
            look.mouse_held = false;
        } else {
            commands.queue(Leave(None));
        }
    } else if playing && mouse.just_pressed(MouseButton::Left) || !window.focused {
        look.mouse_held = window.focused;
    }
    let hold = playing && look.mouse_held;
    let mode = if hold { CursorGrabMode::Locked } else { CursorGrabMode::None };
    if cursor.grab_mode != mode {
        cursor.grab_mode = mode;
        cursor.visible = !hold;
    }
}

#[allow(clippy::too_many_arguments)]
fn control(
    mut look: ResMut<Look>,
    mut cmd: ResMut<LocalCmd>,
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    motion: Res<AccumulatedMouseMotion>,
    scroll: Res<AccumulatedMouseScroll>,
    arena: Res<Arena>,
    me: Query<&NetPlayer, Mine>,
) {
    if let Ok(me) = me.single()
        && look.life != Some(me.0.spawn_count)
    {
        // A new life starts facing the way its spawn point does.
        look.life = Some(me.0.spawn_count);
        look.height = None;
        let near = |s: &&qf_sim::Spawn| s.pos.distance_squared(me.0.pos);
        if let Some(spawn) = arena.spawns.iter().min_by(|a, b| near(a).total_cmp(&near(b))) {
            (look.yaw, look.pitch) = (spawn.yaw, 0.0);
        }
    }
    if !look.mouse_held {
        cmd.0 =
            PlayerCmd { yaw: look.yaw, pitch: look.pitch, weapon: look.weapon as u8, ..default() };
        return;
    }

    look.yaw = (look.yaw - motion.delta.x * SENSITIVITY + PI).rem_euclid(TAU) - PI;
    look.pitch =
        (look.pitch - motion.delta.y * SENSITIVITY).clamp(-FRAC_PI_2 + 0.01, FRAC_PI_2 - 0.01);
    for (key, weapon) in [
        (KeyCode::Digit1, Weapon::Shotgun),
        (KeyCode::Digit2, Weapon::Nailgun),
        (KeyCode::Digit3, Weapon::Rocket),
    ] {
        if keys.just_pressed(key) {
            look.weapon = weapon;
        }
    }
    if scroll.delta.y != 0.0 {
        let step = if scroll.delta.y > 0.0 { 2 } else { 1 };
        look.weapon = Weapon::ALL[(look.weapon as usize + step) % 3];
    }

    let axis = |plus: KeyCode, minus: KeyCode| {
        keys.pressed(plus) as i8 as f32 - keys.pressed(minus) as i8 as f32
    };
    let mut held = 0;
    if keys.pressed(KeyCode::Space) {
        held |= JUMP;
    }
    if mouse.pressed(MouseButton::Left) {
        held |= FIRE;
    }
    if keys.just_pressed(KeyCode::Space) {
        look.tapped |= JUMP;
    }
    if mouse.just_pressed(MouseButton::Left) {
        look.tapped |= FIRE;
    }
    cmd.0 = PlayerCmd {
        forward: axis(KeyCode::KeyW, KeyCode::KeyS),
        right: axis(KeyCode::KeyD, KeyCode::KeyA),
        yaw: look.yaw,
        pitch: look.pitch,
        buttons: held | look.tapped,
        weapon: look.weapon as u8,
    };
}

fn stop_input(mut cmd: ResMut<LocalCmd>) {
    cmd.0 = PlayerCmd::default();
}

fn follow(
    time: Res<Time>,
    fixed: Res<Time<Fixed>>,
    mut look: ResMut<Look>,
    me: Query<(&NetPlayer, &PreviousPos), Mine>,
    mut eyes: Query<&mut Transform, With<Eyes>>,
) {
    let (Ok((me, previous)), Ok(mut eyes)) = (me.single(), eyes.single_mut()) else { return };
    // Draw between the last two steps, unless the player was moved to a spawn point.
    let from = if previous.0.distance(me.0.pos) < 2.0 { previous.0 } else { me.0.pos };
    let mut pos = from.lerp(me.0.pos, fixed.overstep_fraction()) + EYE;
    if !me.0.alive() {
        pos.y -= 1.1;
    }
    let height = look.height.unwrap_or(pos.y);
    let smooth = if me.0.grounded || !me.0.alive() {
        height + (pos.y - height) * (1.0 - (-22.0 * time.delta_secs()).exp())
    } else {
        pos.y
    };
    look.height = Some(smooth.clamp(pos.y - 0.6, pos.y + 1.2));
    pos.y = smooth;
    let roll = if me.0.alive() { 0.0 } else { 0.5 };
    eyes.translation = pos;
    eyes.rotation = Quat::from_euler(EulerRot::YXZ, look.yaw, look.pitch, roll);
}

/// Against the horde the dead watch a friend until the wave is beaten.
#[allow(clippy::too_many_arguments)]
fn watch_friend(
    time: Res<Time>,
    look: Res<Look>,
    arena: Res<Arena>,
    info: Query<&MatchInfo>,
    me: Query<&NetPlayer, Mine>,
    friends: Query<(&NetPlayer, &PlayerInfo), Without<Controlled>>,
    mut eyes: Query<&mut Transform, With<Eyes>>,
    mut dead_for: Local<f32>,
) {
    let (Ok(me), Ok(mut eyes)) = (me.single(), eyes.single_mut()) else { return };
    *dead_for = if me.0.alive() { 0.0 } else { *dead_for + time.delta_secs() };
    if *dead_for < 2.0 || !info.iter().any(|i| i.playing && i.horde.is_some()) {
        return;
    }
    let alive = friends.iter().filter(|(p, _)| p.0.alive() && !p.0.body.is_monster());
    let Some((friend, _)) = alive.min_by_key(|(_, info)| info.id) else { return };
    let turn = Quat::from_euler(EulerRot::YXZ, look.yaw, look.pitch, 0.0);
    let head = friend.0.eye() + Vec3::Y * 0.3;
    let back = turn * Vec3::Z;
    let room = arena.raycast(head, back, 3.5).map_or(3.5, |d| (d - 0.2).max(0.0));
    eyes.translation = head + back * room;
    eyes.rotation = turn;
}

/// Slow flight around the cathedral behind the menu.
fn orbit(time: Res<Time>, mut eyes: Query<&mut Transform, With<Eyes>>) {
    let angle = time.elapsed_secs() * 0.04 + 0.35;
    for mut eyes in &mut eyes {
        let from = Vec3::new(angle.sin() * 31.0, 13.0, angle.cos() * 31.0);
        *eyes = Transform::from_translation(from).looking_at(Vec3::new(0.0, 13.0, 0.0), Vec3::Y);
    }
}
