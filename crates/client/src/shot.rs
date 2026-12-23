//! `--shot <folder>`: clicks through the menu, plays by itself, saves screenshots
//! and exits. For development.

use crate::Screen;
use crate::effects::Explode;
use crate::menu::{Leave, SoloButton, Start};
use crate::play::{CameraMoved, Eyes, Look, Mine};
use bevy::anti_alias::smaa::Smaa;
use bevy::diagnostic::{DiagnosticsStore, FrameTimeDiagnosticsPlugin};
use bevy::input::ButtonState;
use bevy::input::keyboard::{Key, KeyboardInput, NativeKey};
use bevy::input::mouse::MouseButtonInput;
use bevy::light::VolumetricFog;
use bevy::pbr::ScreenSpaceReflections;
use bevy::post_process::bloom::Bloom;
use bevy::prelude::*;
use bevy::render::render_resource::PipelineCache;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use bevy::render::{Render, RenderApp};
use bevy::time::Real;
use bevy::ui::UiGlobalTransform;
use bevy::window::{PrimaryWindow, WindowEvent};
use lightyear::prelude::Interpolated;
use qf_net::{Arena, LocalCmd, MatchInfo, NetPlayer};
use qf_sim::{Body, FIRE, JUMP, Mode, PlayerCmd, PlayerState};
use std::f32::consts::PI;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

fn option(name: &str) -> bool {
    std::env::args().any(|a| a == name)
}

pub fn plugin(app: &mut App) {
    let mut args = std::env::args().skip_while(|a| a != "--shot").skip(1);
    let Some(folder) = args.next() else { return };
    if option("--smoke") {
        app.add_systems(Startup, |mut window: Single<&mut Window, With<PrimaryWindow>>| {
            window.resolution.set(480.0, 270.0);
        })
        // Before the script looks at the clock: one frame can take several seconds.
        .add_systems(PreUpdate, wait_for_drawing);
        if let Some(render) = app.get_sub_app_mut(RenderApp) {
            render.add_systems(Render, count_shaders);
        }
    }
    app.add_systems(PostStartup, go_without);
    app.insert_resource(Folder(folder.into()))
        .add_plugins(FrameTimeDiagnosticsPlugin::default())
        .init_resource::<Fixed>()
        .init_resource::<Waited>()
        .init_resource::<Damage>()
        .add_systems(RunFixedMainLoop, pretend.in_set(RunFixedMainLoopSystems::BeforeFixedMainLoop))
        .add_systems(PostUpdate, (direct, act))
        .add_systems(PostUpdate, hold_view.after(CameraMoved).before(TransformSystems::Propagate));
}

/// `--without ssr,fog,smaa,bloom,shadows` switches effects off, to find out which one a
/// driver has trouble with.
fn go_without(
    eyes: Single<Entity, With<Eyes>>,
    mut lights: Query<&mut DirectionalLight>,
    mut commands: Commands,
) {
    let Some(list) = std::env::args().skip_while(|a| a != "--without").nth(1) else { return };
    let mut eyes = commands.entity(*eyes);
    for effect in list.split(',') {
        info!("without {effect}");
        match effect {
            "ssr" => drop(eyes.remove::<ScreenSpaceReflections>()),
            "fog" => drop(eyes.remove::<VolumetricFog>()),
            "smaa" => drop(eyes.remove::<Smaa>()),
            "bloom" => drop(eyes.remove::<Bloom>()),
            "shadows" => lights.iter_mut().for_each(|mut l| l.shadow_maps_enabled = false),
            _ => warn!("no such effect"),
        }
    }
}

/// Shaders that are not ready yet.
static SHADERS: AtomicUsize = AtomicUsize::new(0);
/// The longest `--smoke` may take, in seconds.
const PATIENCE: f32 = 420.0;

/// Seconds spent waiting for shaders and pictures. The script stands still meanwhile:
/// without a graphics card, and with few processor cores, shaders take minutes, and
/// pictures are saved by the same threads.
#[derive(Resource, Default)]
struct Waited(f32);

fn count_shaders(cache: Option<Res<PipelineCache>>) {
    if let Some(cache) = cache {
        SHADERS.store(cache.waiting_pipelines().count(), Ordering::Relaxed);
    }
}

fn wait_for_drawing(
    time: Res<Time<Real>>,
    pictures: Query<(), With<Screenshot>>,
    mut waited: ResMut<Waited>,
    mut frames: Local<u32>,
    mut told: Local<f32>,
    mut exit: MessageWriter<AppExit>,
) {
    let (shaders, pictures) = (SHADERS.load(Ordering::Relaxed), pictures.iter().count());
    // It takes a few frames to find out which shaders are needed.
    let busy = shaders + pictures > 0 || *frames < 30;
    // Otherwise at most a second at a time, so that no step is skipped over.
    let counts = if busy { 0.0 } else { time.delta_secs().min(1.0) };
    waited.0 += time.delta_secs() - counts;
    *frames += 1;
    let now = time.elapsed_secs();
    if now - *told >= 5.0 {
        *told = now;
        info!("{now:.0} s, frame {}: waiting for {shaders} shaders, {pictures} pictures", *frames);
    }
    if now > PATIENCE {
        error!("gave up waiting for {shaders} shaders and {pictures} pictures");
        exit.write(AppExit::error());
    }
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
            // A monster if there is one.
            let monsters = others.iter().any(|p| p.0.body.is_monster() && p.0.alive());
            let others = others.iter().filter(|p| p.0.alive() && p.0.body.is_monster() == monsters);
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
    Horde,
    /// Stands one monster of each kind in the street.
    Lineup,
    /// Fills the street with as many monsters as four players ever face at once.
    Crowd,
    /// Takes the posed monsters away.
    Dismiss,
    Quit,
}

#[derive(Component)]
struct Posed;

/// With `--smoke` after the folder: does the game start, draw and play at all? Small and
/// short, because the machines that test every change have no graphics card.
const SMOKE_SCRIPT: &[(f32, Step)] = &[
    (3.0, Step::Shot),
    (6.0, Step::Horde),
    (16.0, Step::Shot),
    (24.0, Step::Shot),
    (32.0, Step::Shot),
    (33.0, Step::Quit),
];

/// With `--horde-only` after the folder: just the horde.
const HORDE_SCRIPT: &[(f32, Step)] = &[
    (2.0, Step::Horde),
    (4.0, Step::Lineup),
    (4.1, Step::View(Some(View::At([0.3, 1.5, 29.3], [-0.2, 1.0, 24.5])))),
    (5.0, Step::Shot),
    (5.1, Step::View(Some(View::At([4.6, 1.6, 27.5], [0.0, 1.1, 24.5])))),
    (5.6, Step::Shot),
    (5.7, Step::Dismiss),
    (5.71, Step::Crowd),
    (5.72, Step::View(Some(View::At([0.3, 3.0, 31.0], [-0.2, 1.0, 22.0])))),
    (8.7, Step::Shot),
    (8.8, Step::Dismiss),
    (8.81, Step::View(None)),
    (21.0, Step::Shot),
    (23.0, Step::Shot),
    (24.0, Step::View(Some(View::Close))),
    (24.5, Step::Shot),
    (26.0, Step::Shot),
    (26.1, Step::View(None)),
    (29.0, Step::Shot),
    (33.0, Step::Shot),
    (38.0, Step::Shot),
    (43.0, Step::Shot),
    (48.0, Step::Shot),
    (53.0, Step::Shot),
    (58.0, Step::Shot),
    (58.1, Step::View(Some(View::Close))),
    (58.6, Step::Shot),
    (59.0, Step::Quit),
];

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
    (mut commands, posed): (Commands, Query<Entity, With<Posed>>),
    folder: Res<Folder>,
    (time, waited): (Res<Time<Real>>, Res<Waited>),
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
    let script = match () {
        _ if option("--smoke") => SMOKE_SCRIPT,
        _ if option("--horde-only") => HORDE_SCRIPT,
        _ => SCRIPT,
    };
    let Some((at, step)) = script.get(*next) else { return };
    if time.elapsed_secs() - waited.0 < *at {
        return;
    }
    *next += 1;
    info!("{step:?}, cursor at {:?}", size.cursor_position());
    // The first picture is of the menu; after that it has to be playing.
    if option("--smoke") && *shots > 0 && !matches!(step, Step::Horde) && me.is_empty() {
        error!("not in the match");
        exit.write(AppExit::error());
        *next = script.len();
        return;
    }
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
        Step::Rejoin => commands.queue(Start::Solo(Mode::Deathmatch)),
        Step::Lineup => {
            for (i, body) in [Body::Ghoul, Body::Gunner, Body::Brute].into_iter().enumerate() {
                let pos = Vec3::new(-2.4 + 2.1 * i as f32, body.stats().half.y, 24.5);
                let state = PlayerState { yaw: PI, ..PlayerState::monster(body, pos) };
                let raised = PlayerState { cooldown: 100, grounded: true, ..state.clone() };
                let state = if i == 2 { raised } else { PlayerState { grounded: true, ..state } };
                commands.spawn((NetPlayer(state), Interpolated, Posed));
            }
        }
        Step::Crowd => {
            for i in 0..16 {
                let body = [Body::Ghoul, Body::Gunner, Body::Ghoul, Body::Brute][i % 4];
                let (x, z) = (-4.5 + 3.0 * (i % 4) as f32, 26.0 - 2.5 * (i / 4) as f32);
                let pos = Vec3::new(x, body.stats().half.y, z);
                let state = PlayerState { yaw: PI, ..PlayerState::monster(body, pos) };
                let state = PlayerState { grounded: true, ..state };
                commands.spawn((NetPlayer(state), Interpolated, Posed));
            }
        }
        Step::Dismiss => posed.iter().for_each(|e| commands.entity(e).despawn()),
        Step::Horde => commands.queue(Start::Solo(Mode::Horde)),
        Step::Quit => {
            exit.write(AppExit::Success);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn act(
    time: Res<Time<Real>>,
    screen: Res<State<Screen>>,
    arena: Res<Arena>,
    mut look: ResMut<Look>,
    mut cmd: ResMut<LocalCmd>,
    me: Query<&NetPlayer, Mine>,
    others: Query<&NetPlayer, With<Interpolated>>,
    info: Query<&MatchInfo>,
) {
    if *screen.get() != Screen::Game {
        return;
    }
    look.mouse_held = true;
    // With `--idle` it stands still, to see what dying looks like.
    if option("--idle") {
        return;
    }
    let Ok(me) = me.single() else { return };
    let now = time.elapsed_secs();
    let eye = me.0.eye();
    let target = others
        .iter()
        .filter(|o| info.iter().all(|i| i.horde.is_none()) || o.0.body.is_monster())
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
