//! `--shot <folder>`: clicks through the menu, plays by itself, saves screenshots
//! and exits. For development.

use crate::Screen;
use crate::effects::Explode;
use crate::menu::{Leave, SoloButton, Start};
use crate::play::{CameraMoved, Eyes, Look, Mine};
use bevy::diagnostic::{DiagnosticsStore, FrameTimeDiagnosticsPlugin};
use bevy::input::ButtonState;
use bevy::input::keyboard::{Key, KeyboardInput, NativeKey};
use bevy::input::mouse::MouseButtonInput;
use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use bevy::time::Real;
use bevy::ui::UiGlobalTransform;
use bevy::window::{PrimaryWindow, WindowEvent};
use lightyear::prelude::Interpolated;
use qf_net::{Arena, LocalCmd, MatchInfo, NetPlayer};
use qf_sim::{FIRE, JUMP, PlayerCmd};
use std::path::PathBuf;

pub fn plugin(app: &mut App) {
    let mut args = std::env::args().skip_while(|a| a != "--shot").skip(1);
    let Some(folder) = args.next() else { return };
    app.insert_resource(Folder(folder.into()))
        .add_plugins(FrameTimeDiagnosticsPlugin::default())
        .init_resource::<Fixed>()
        .init_resource::<Damage>()
        .add_systems(RunFixedMainLoop, pretend.in_set(RunFixedMainLoopSystems::BeforeFixedMainLoop))
        .add_systems(PostUpdate, (direct, act))
        .add_systems(PostUpdate, hold_view.after(CameraMoved).before(TransformSystems::Propagate));
}

/// Where the camera stands instead of in the player's head.
#[derive(Resource, Default)]
struct Fixed(Option<View>);

#[derive(Clone, Copy, Debug)]
enum View {
    /// From one point towards another.
    At([f32; 3], [f32; 3]),
    /// In front of the nearest other player.
    Close,
}

fn hold_view(
    fixed: Res<Fixed>,
    mut eyes: Query<&mut Transform, With<Eyes>>,
    others: Query<&NetPlayer, With<Interpolated>>,
    me: Query<&NetPlayer, Mine>,
) {
    let (Some(view), Ok(mut eyes)) = (fixed.0, eyes.single_mut()) else { return };
    let (from, to) = match view {
        View::At(from, to) => (Vec3::from(from), Vec3::from(to)),
        View::Close => {
            let here = me.single().map_or(Vec3::ZERO, |m| m.0.pos);
            let near = |p: &&NetPlayer| p.0.pos.distance_squared(here);
            let others = others.iter().filter(|p| p.0.alive());
            let Some(p) = others.min_by(|a, b| near(a).total_cmp(&near(b))) else { return };
            let front = Quat::from_rotation_y(p.0.yaw + 0.6) * Vec3::NEG_Z;
            (p.0.pos + front * 2.3 + Vec3::Y * 0.5, p.0.pos + Vec3::Y * 0.1)
        }
    };
    *eyes = Transform::from_translation(from).looking_at(to, Vec3::Y);
}

/// Pieces of the level to show as cracked and as broken, whatever the server says.
#[derive(Resource, Default, Clone, Copy)]
struct Damage(Option<(u32, u32)>);

fn pretend(damage: Res<Damage>, mut arena: ResMut<Arena>, mut info: Query<&mut MatchInfo>) {
    let Some(damage) = damage.0 else { return };
    for mut info in &mut info {
        (info.cracked, info.broken) = damage;
        if arena.broken != info.broken {
            arena.0.broken = info.broken;
        }
    }
}

#[derive(Resource)]
struct Folder(PathBuf);

#[derive(Clone, Copy, Debug)]
enum Step {
    Point,
    Press(ButtonState),
    Boom,
    Scores(bool),
    Shot,
    View(Option<View>),
    Key(KeyCode, ButtonState),
    Damage(Option<(u32, u32)>),
    Leave,
    Rejoin,
    Quit,
}

const SCRIPT: &[(f32, Step)] = &[
    (3.0, Step::Shot),
    (3.4, Step::Point),
    (3.42, Step::Press(ButtonState::Pressed)),
    (3.44, Step::Press(ButtonState::Released)),
    (6.0, Step::Shot),
    (7.0, Step::Boom),
    (7.08, Step::Shot),
    (8.5, Step::Shot),
    (9.0, Step::Scores(true)),
    (9.2, Step::Shot),
    (9.4, Step::Scores(false)),
    (9.5, Step::View(Some(View::At([17.0, 1.7, 33.0], [0.0, 10.0, 14.0])))),
    (10.0, Step::Shot),
    (10.1, Step::View(Some(View::At([0.0, 1.7, 17.5], [0.0, 5.5, -19.0])))),
    (10.6, Step::Shot),
    (10.7, Step::View(Some(View::At([4.0, 14.4, 1.0], [30.0, 11.0, -30.0])))),
    (11.2, Step::Shot),
    (11.3, Step::View(Some(View::At([13.5, 1.7, -17.0], [15.0, 4.5, 10.0])))),
    (11.8, Step::Shot),
    (11.9, Step::View(Some(View::At([-19.0, 1.7, 21.0], [-34.0, 2.5, 36.0])))),
    (12.4, Step::Shot),
    (12.5, Step::View(Some(View::Close))),
    (13.0, Step::Shot),
    (13.10, Step::Damage(Some((0, 0)))),
    (13.12, Step::View(Some(View::At([14.5, 3.0, 13.5], [9.5, 4.5, 7.5])))),
    (13.52, Step::Shot),
    (13.57, Step::View(Some(View::At([6.0, 6.7, 2.0], [9.5, 7.0, 6.5])))),
    (13.97, Step::Shot),
    (14.02, Step::View(Some(View::At([25.0, 1.7, 17.0], [27.2, 1.8, 11.0])))),
    (14.42, Step::Shot),
    (14.47, Step::View(Some(View::At([14.0, 1.7, -14.0], [15.0, 5.2, -7.0])))),
    (14.87, Step::Shot),
    (14.92, Step::Damage(Some((u32::MAX, 0)))),
    (14.94, Step::View(Some(View::At([14.5, 3.0, 13.5], [9.5, 4.5, 7.5])))),
    (15.34, Step::Shot),
    (15.39, Step::View(Some(View::At([6.0, 6.7, 2.0], [9.5, 7.0, 6.5])))),
    (15.79, Step::Shot),
    (15.84, Step::View(Some(View::At([25.0, 1.7, 17.0], [27.2, 1.8, 11.0])))),
    (16.24, Step::Shot),
    (16.29, Step::View(Some(View::At([14.0, 1.7, -14.0], [15.0, 5.2, -7.0])))),
    (16.69, Step::Shot),
    (16.76, Step::View(Some(View::At([14.5, 3.0, 13.5], [9.5, 4.5, 7.5])))),
    (16.78, Step::Damage(Some((0, 0)))),
    (17.08, Step::Damage(Some((0, 0x3FFF)))),
    (17.28, Step::Shot),
    (17.98, Step::View(Some(View::At([6.0, 6.7, 2.0], [9.5, 7.0, 6.5])))),
    (18.00, Step::Damage(Some((0, 0)))),
    (18.30, Step::Damage(Some((0, 0x3FFF)))),
    (18.50, Step::Shot),
    (19.20, Step::View(Some(View::At([25.0, 1.7, 17.0], [27.2, 1.8, 11.0])))),
    (19.22, Step::Damage(Some((0, 0)))),
    (19.52, Step::Damage(Some((0, 0x3FFF)))),
    (19.72, Step::Shot),
    (20.42, Step::View(Some(View::At([14.0, 1.7, -14.0], [15.0, 5.2, -7.0])))),
    (20.44, Step::Damage(Some((0, 0)))),
    (20.74, Step::Damage(Some((0, 0x3FFF)))),
    (20.94, Step::Shot),
    (23.14, Step::View(Some(View::At([14.5, 3.0, 13.5], [9.5, 4.5, 7.5])))),
    (23.54, Step::Shot),
    (23.59, Step::View(Some(View::At([6.0, 6.7, 2.0], [9.5, 7.0, 6.5])))),
    (23.99, Step::Shot),
    (24.04, Step::View(Some(View::At([25.0, 1.7, 17.0], [27.2, 1.8, 11.0])))),
    (24.44, Step::Shot),
    (24.49, Step::View(Some(View::At([14.0, 1.7, -14.0], [15.0, 5.2, -7.0])))),
    (24.89, Step::Shot),
    (24.94, Step::View(Some(View::At([27.0, 1.7, 9.0], [27.0, 1.5, -8.0])))),
    (25.34, Step::Shot),
    (25.39, Step::Damage(None)),
    (25.44, Step::View(None)),
    (25.94, Step::Leave),
    (26.74, Step::Shot),
    (26.94, Step::Rejoin),
    (29.44, Step::Shot),
    (29.54, Step::Key(KeyCode::KeyM, ButtonState::Pressed)),
    (29.64, Step::Key(KeyCode::KeyM, ButtonState::Released)),
    (29.74, Step::Key(KeyCode::F3, ButtonState::Pressed)),
    (29.84, Step::Key(KeyCode::F3, ButtonState::Released)),
    (30.84, Step::Shot),
    (30.94, Step::Key(KeyCode::F3, ButtonState::Pressed)),
    (31.04, Step::Key(KeyCode::F3, ButtonState::Released)),
    (32.04, Step::Shot),
    (32.44, Step::Quit),
];

#[allow(clippy::too_many_arguments)]
fn direct(
    mut commands: Commands,
    folder: Res<Folder>,
    time: Res<Time<Real>>,
    diagnostics: Res<DiagnosticsStore>,
    window: Single<(Entity, &Window), With<PrimaryWindow>>,
    solo: Query<&UiGlobalTransform, With<SoloButton>>,
    look: Res<Look>,
    me: Query<&NetPlayer, Mine>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut events: MessageWriter<WindowEvent>,
    mut typed: MessageWriter<KeyboardInput>,
    mut exit: MessageWriter<AppExit>,
    mut fixed: ResMut<Fixed>,
    mut damage: ResMut<Damage>,
    mut next: Local<usize>,
    mut shots: Local<usize>,
) {
    let (window, size) = *window;
    let Some((at, step)) = SCRIPT.get(*next) else { return };
    if time.elapsed_secs() < *at {
        return;
    }
    *next += 1;
    info!("{step:?}, cursor at {:?}", size.cursor_position());
    match *step {
        Step::Point => {
            let Ok(button) = solo.single() else { return };
            let position = button.translation / size.scale_factor();
            info!("pointing at {position}");
            events.write(CursorMoved { window, position, delta: None }.into());
        }
        Step::Press(state) => {
            events.write(MouseButtonInput { button: MouseButton::Left, state, window }.into());
        }
        Step::Boom => {
            if let Ok(me) = me.single() {
                let ahead = Quat::from_rotation_y(look.yaw) * Vec3::new(0.5, 0.0, -7.0);
                commands.trigger(Explode { pos: me.0.eye() + ahead, big: true });
            }
        }
        Step::Scores(true) => keys.press(KeyCode::Tab),
        Step::Scores(false) => keys.release(KeyCode::Tab),
        Step::Shot => {
            let path = folder.0.join(format!("shot-{}.png", *shots));
            commands.spawn(Screenshot::primary_window()).observe(save_to_disk(path));
            let fps = diagnostics.get(&FrameTimeDiagnosticsPlugin::FPS).and_then(|d| d.average());
            info!("shot {}: {:.0} frames per second", *shots, fps.unwrap_or(0.0));
            *shots += 1;
        }
        Step::View(view) => fixed.0 = view,
        Step::Key(key_code, state) => {
            let logical_key = Key::Unidentified(NativeKey::Unidentified);
            let key =
                KeyboardInput { key_code, logical_key, state, text: None, repeat: false, window };
            typed.write(key);
        }
        Step::Damage(pieces) => *damage = Damage(pieces),
        Step::Leave => commands.queue(Leave(Some("The connection to the game was lost.".into()))),
        Step::Rejoin => commands.queue(Start::Solo),
        Step::Quit => {
            exit.write(AppExit::Success);
        }
    }
}

fn act(
    time: Res<Time<Real>>,
    screen: Res<State<Screen>>,
    arena: Res<Arena>,
    mut look: ResMut<Look>,
    mut cmd: ResMut<LocalCmd>,
    me: Query<&NetPlayer, Mine>,
    others: Query<&NetPlayer, With<Interpolated>>,
) {
    if *screen.get() != Screen::Game {
        return;
    }
    look.mouse_held = true;
    let Ok(me) = me.single() else { return };
    let now = time.elapsed_secs();
    let eye = me.0.eye();
    let target = others
        .iter()
        .filter(|o| o.0.alive() && arena.line_of_sight(eye, o.0.eye()))
        .min_by(|a, b| a.0.pos.distance(eye).total_cmp(&b.0.pos.distance(eye)));
    // With nobody around, it shoots at what can be broken.
    let piece = arena
        .pieces
        .iter()
        .enumerate()
        .filter(|(i, _)| arena.broken >> i & 1 == 0)
        .map(|(_, p)| (p.min + p.max) / 2.0)
        .min_by(|a, b| a.distance(eye).total_cmp(&b.distance(eye)));
    let goal = target.map(|t| t.0.pos).or(piece).unwrap_or(Vec3::new(0.0, 4.5, 0.0));
    let to = goal - eye;
    look.yaw = (-to.x).atan2(-to.z);
    look.pitch = to.y.atan2(to.xz().length());
    let hop = now % 2.0 < 0.4;
    cmd.0 = PlayerCmd {
        forward: 1.0,
        right: (now * 1.3).sin(),
        yaw: look.yaw,
        pitch: look.pitch,
        buttons: FIRE | if hop { JUMP } else { 0 },
        weapon: 2,
    };
}
