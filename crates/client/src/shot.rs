//! `--shot <folder>`: clicks through the menu, plays by itself, saves screenshots
//! and exits. For development.

use crate::Screen;
use crate::effects::Explode;
use crate::menu::{Leave, SoloButton, Start};
use crate::play::{Look, Mine};
use bevy::diagnostic::{DiagnosticsStore, FrameTimeDiagnosticsPlugin};
use bevy::input::ButtonState;
use bevy::input::mouse::MouseButtonInput;
use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use bevy::time::Real;
use bevy::ui::UiGlobalTransform;
use bevy::window::{PrimaryWindow, WindowEvent};
use lightyear::prelude::Interpolated;
use qf_net::{Arena, LocalCmd, NetPlayer};
use qf_sim::{FIRE, JUMP, PlayerCmd};
use std::path::PathBuf;

pub fn plugin(app: &mut App) {
    let mut args = std::env::args().skip_while(|a| a != "--shot").skip(1);
    let Some(folder) = args.next() else { return };
    app.insert_resource(Folder(folder.into()))
        .add_plugins(FrameTimeDiagnosticsPlugin::default())
        .add_systems(PostUpdate, (direct, act));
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
    Leave,
    Rejoin,
    Quit,
}

const SCRIPT: [(f32, Step); 19] = [
    (2.0, Step::Shot),
    (2.4, Step::Point),
    (2.42, Step::Press(ButtonState::Pressed)),
    (2.44, Step::Press(ButtonState::Released)),
    (5.0, Step::Shot),
    (6.5, Step::Shot),
    (8.0, Step::Boom),
    (8.08, Step::Shot),
    (9.5, Step::Shot),
    (11.0, Step::Shot),
    (12.0, Step::Scores(true)),
    (12.2, Step::Shot),
    (12.4, Step::Scores(false)),
    (13.0, Step::Leave),
    (14.0, Step::Shot),
    (14.2, Step::Rejoin),
    (17.0, Step::Shot),
    (18.0, Step::Shot),
    (19.0, Step::Quit),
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
    mut exit: MessageWriter<AppExit>,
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
    let goal = target.map_or(Vec3::new(0.0, 4.5, 0.0), |t| t.0.pos);
    let to = goal - eye;
    look.yaw = (-to.x).atan2(-to.z);
    look.pitch = to.y.atan2(to.xz().length());
    let hop = now % 2.0 < 0.4;
    cmd.0 = PlayerCmd {
        forward: 1.0,
        right: (now * 1.3).sin(),
        yaw: look.yaw,
        pitch: look.pitch,
        buttons: if target.is_some() { FIRE } else { 0 } | if hop { JUMP } else { 0 },
        weapon: 2,
    };
}
