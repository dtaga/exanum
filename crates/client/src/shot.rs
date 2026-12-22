//! `--shot <folder>`: plays by itself, saves screenshots and exits. For development.

use crate::Screen;
use crate::menu::Start;
use crate::play::{Look, Mine};
use bevy::diagnostic::{DiagnosticsStore, FrameTimeDiagnosticsPlugin};
use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use bevy::time::Real;
use lightyear::prelude::Interpolated;
use qf_net::{Arena, LocalCmd, NetPlayer};
use qf_sim::{FIRE, JUMP, PlayerCmd};
use std::path::PathBuf;

pub fn plugin(app: &mut App) {
    let mut args = std::env::args().skip_while(|a| a != "--shot").skip(1);
    let Some(folder) = args.next() else { return };
    app.insert_resource(Folder(folder.into()))
        .add_plugins(FrameTimeDiagnosticsPlugin::default())
        .add_systems(PostUpdate, script);
}

#[derive(Resource)]
struct Folder(PathBuf);

fn script(
    mut commands: Commands,
    folder: Res<Folder>,
    time: Res<Time<Real>>,
    screen: Res<State<Screen>>,
    arena: Res<Arena>,
    diagnostics: Res<DiagnosticsStore>,
    mut look: ResMut<Look>,
    mut cmd: ResMut<LocalCmd>,
    me: Query<&NetPlayer, Mine>,
    others: Query<&NetPlayer, With<Interpolated>>,
    mut exit: MessageWriter<AppExit>,
    mut done: Local<usize>,
) {
    const TIMES: [f32; 8] = [2.5, 5.0, 6.5, 8.0, 10.0, 12.0, 14.0, 16.0];
    let now = time.elapsed_secs();
    if *done < TIMES.len() && now > TIMES[*done] {
        let path = folder.0.join(format!("shot-{}.png", *done));
        commands.spawn(Screenshot::primary_window()).observe(save_to_disk(path));
        *done += 1;
        if *done == 1 {
            commands.queue(Start::Solo);
        }
        let fps = diagnostics.get(&FrameTimeDiagnosticsPlugin::FPS).and_then(|d| d.average());
        info!("shot {}: {:.0} frames per second", *done, fps.unwrap_or(0.0));
    }
    if now > TIMES[TIMES.len() - 1] + 1.0 {
        exit.write(AppExit::Success);
    }
    if *screen.get() != Screen::Game {
        return;
    }
    look.mouse_held = true;
    let Ok(me) = me.single() else { return };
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
