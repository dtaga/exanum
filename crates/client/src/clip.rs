//! `--clip <folder>`: plays a few staged scenes of the horde by itself and saves every
//! frame, for `tools/make_clip.sh`. The rules are the real ones; only the places where
//! everybody starts and the inputs are arranged. For development.

use crate::Screen;
use crate::hints::Hint;
use crate::menu::Start;
use crate::play::{Eyes, Look, Mine};
use bevy::camera::{RenderTarget, ShadowLodOrigin};
use bevy::prelude::*;
use bevy::render::render_resource::TextureFormat;
use bevy::render::view::screenshot::{Screenshot, ScreenshotCaptured};
use bevy::time::Real;
use bevy::window::PrimaryWindow;
use lightyear::prelude::Interpolated;
use qf_net::{Arena, LocalCmd, NetPlayer};
use qf_sim::{
    Body, FIRE, JUMP, MAX_ARMOR, MAX_HEALTH, Match, Mode, PlayerCmd, PlayerState, Weapon,
};
use std::f32::consts::{FRAC_PI_2, PI, TAU};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

const FRAMES_PER_SECOND: f32 = 30.0;
/// Seconds to put everybody in place before a scene is filmed.
const PREPARE: f32 = 5.0;

struct Scene {
    seconds: f32,
    /// When the monsters are let go.
    release: f32,
    start: Vec3,
    yaw: f32,
    monsters: &'static [(Body, [f32; 3])],
}

const SCENES: [Scene; 3] = [
    // Through the stained glass into the cathedral, and down on the horde.
    Scene {
        seconds: 5.0,
        release: 2.3,
        start: Vec3::new(-7.5, 0.91, 39.0),
        yaw: 0.0,
        monsters: &[
            (Body::Ghoul, [-1.5, 1.0, 9.0]),
            (Body::Ghoul, [2.0, 1.0, 11.5]),
            (Body::Ghoul, [1.0, 1.0, 4.0]),
            (Body::Gunner, [2.5, 1.0, 0.0]),
            (Body::Brute, [-0.5, 1.31, 6.0]),
        ],
    },
    // Through a wall that can be broken.
    Scene {
        seconds: 3.8,
        release: 0.9,
        start: Vec3::new(16.2, 0.91, 9.3),
        yaw: FRAC_PI_2,
        monsters: &[
            (Body::Ghoul, [0.0, 1.0, 7.5]),
            (Body::Ghoul, [-3.0, 1.0, 10.5]),
            (Body::Brute, [-2.0, 1.31, 8.0]),
        ],
    },
    // A wave in the square.
    Scene {
        seconds: 4.8,
        release: 0.0,
        start: Vec3::new(6.0, 0.91, 32.5),
        yaw: 0.2,
        monsters: &[
            (Body::Ghoul, [0.0, 1.0, 24.0]),
            (Body::Ghoul, [4.0, 1.0, 23.0]),
            (Body::Ghoul, [7.0, 1.0, 24.5]),
            (Body::Gunner, [2.0, 1.0, 21.5]),
            (Body::Brute, [5.0, 1.31, 25.5]),
        ],
    },
];

/// The scene the server prepares or plays: twice its number, and one more once it runs.
static STAGE: AtomicUsize = AtomicUsize::new(usize::MAX);

pub fn wanted() -> Option<PathBuf> {
    std::env::args().skip_while(|a| a != "--clip").nth(1).map(PathBuf::from)
}

pub fn plugin(app: &mut App) {
    let Some(folder) = wanted() else { return };
    app.insert_resource(Film { folder, scene: 0, began: None, frame: 0, taken: 0, picture: None })
        .add_systems(Update, draw_apart)
        .add_systems(Startup, (set_window, |mut c: Commands| c.queue(Start::Solo(Mode::Horde))))
        .add_systems(PostUpdate, (film, perform).chain().run_if(in_state(Screen::Game)));
}

fn set_window(mut window: Single<&mut Window, With<PrimaryWindow>>) {
    window.resolution.set_scale_factor_override(Some(1.0));
    window.resolution.set_physical_resolution(1280, 720);
}

/// Draws to a picture instead of the window, because a covered window is not drawn.
fn draw_apart(
    mut film: ResMut<Film>,
    mut images: ResMut<Assets<Image>>,
    mut cameras: Query<&mut RenderTarget, With<IsDefaultUiCamera>>,
    eyes: Query<Entity, With<Eyes>>,
    mut commands: Commands,
) {
    let Ok(mut target) = cameras.single_mut() else { return };
    if film.picture.is_none() {
        let format = TextureFormat::Rgba8UnormSrgb;
        let picture = images.add(Image::new_target_texture(1280, 720, format, None));
        *target = RenderTarget::Image(picture.clone().into());
        film.picture = Some(picture);
        for eyes in &eyes {
            commands.entity(eyes).insert(ShadowLodOrigin);
        }
    }
}

#[derive(Resource)]
struct Film {
    folder: PathBuf,
    scene: usize,
    /// When this scene began to be prepared.
    began: Option<f32>,
    /// Frames due so far in this scene.
    frame: u32,
    taken: u32,
    picture: Option<Handle<Image>>,
}

impl Film {
    /// Seconds into the scene; negative while it is prepared.
    fn clock(&self, now: f32) -> f32 {
        self.began.map_or(-PREPARE, |b| now - b - PREPARE)
    }
}

/// Runs on the server before every step.
pub fn direct(game: &mut Match) {
    static LAST: AtomicUsize = AtomicUsize::new(usize::MAX);
    let stage = STAGE.load(Ordering::Relaxed);
    let Some(scene) = SCENES.get(stage / 2) else { return };
    let Some(me) = game.people().find(|p| !p.is_bot).map(|p| p.id) else { return };
    let monsters: Vec<u64> =
        game.players().iter().filter(|p| p.is_monster()).map(|p| p.id).collect();
    if LAST.swap(stage, Ordering::Relaxed) != stage && stage.is_multiple_of(2) {
        monsters.iter().for_each(|id| game.remove_player(*id));
        // Late enough in the run for everything to arrive quickly.
        while game.horde().is_some_and(|h| h.wave() < 4) {
            game.force_wave(Vec::new());
        }
        game.force_wave(scene.monsters.iter().map(|(body, _)| *body).collect());
        if let Some(p) = game.player_mut(me) {
            let life = p.state.spawn_count.wrapping_add(1);
            p.state = PlayerState {
                ammo: [25, 150, 20],
                health: MAX_HEALTH,
                armor: MAX_ARMOR,
                weapon: Weapon::Rocket,
                spawn_count: life,
                ..PlayerState::spawn(scene.start, scene.yaw)
            };
        }
        return;
    }
    if stage.is_multiple_of(2) {
        // The last of the list arrives first.
        for (id, (body, pos)) in monsters.iter().zip(scene.monsters.iter().rev()) {
            if let Some(p) = game.player_mut(*id).filter(|p| p.state.body == *body) {
                (p.state.pos, p.state.vel) = (Vec3::from(*pos), Vec3::ZERO);
            }
        }
    }
}

fn film(
    time: Res<Time<Real>>,
    mut film: ResMut<Film>,
    hints: Query<Entity, With<Hint>>,
    me: Query<&NetPlayer, Mine>,
    mut commands: Commands,
    mut exit: MessageWriter<AppExit>,
) {
    let now = time.elapsed_secs();
    if me.is_empty() {
        return;
    }
    // The clip is there to be watched, not read.
    hints.iter().for_each(|e| commands.entity(e).despawn());
    let Some(scene) = SCENES.get(film.scene) else {
        // The last frames are still being saved.
        if film.clock(now) > -PREPARE + 1.5 {
            info!("{} frames", film.taken);
            exit.write(AppExit::Success);
        }
        return;
    };
    if film.began.is_none() {
        film.began = Some(now);
    }
    let clock = film.clock(now);
    STAGE.store(film.scene * 2 + (clock > scene.release) as usize, Ordering::Relaxed);
    if clock > scene.seconds {
        (film.scene, film.began, film.frame) = (film.scene + 1, Some(now), 0);
    } else if clock * FRAMES_PER_SECOND >= film.frame as f32 {
        film.frame = (clock * FRAMES_PER_SECOND) as u32 + 1;
        // Named by the time it shows, so a late frame leaves a gap instead of a jump.
        let path = film.folder.join(format!("{}-{:04}.rgba", film.scene, film.frame));
        film.taken += 1;
        let Some(picture) = film.picture.clone() else { return };
        commands.spawn(Screenshot::image(picture)).observe(move |on: On<ScreenshotCaptured>| {
            match on.image.clone().try_into_dynamic() {
                Ok(image) => {
                    if let Err(e) = std::fs::write(&path, image.to_rgba8().as_raw()) {
                        error!("{}: {e}", path.display());
                    }
                }
                Err(e) => error!("{e}"),
            }
        });
    }
}

#[allow(clippy::too_many_arguments)]
fn perform(
    time: Res<Time<Real>>,
    film: Res<Film>,
    arena: Res<Arena>,
    mut look: ResMut<Look>,
    mut cmd: ResMut<LocalCmd>,
    me: Query<&NetPlayer, Mine>,
    others: Query<&NetPlayer, With<Interpolated>>,
    mut aim: Local<Vec2>,
) {
    let (Ok(me), Some(scene)) = (me.single(), SCENES.get(film.scene)) else { return };
    let (me, t) = (&me.0, film.clock(time.elapsed_secs()));
    look.mouse_held = true;
    let eye = me.eye();
    let prey = others
        .iter()
        .map(|o| &o.0)
        .filter(|o| o.alive() && o.body.is_monster() && arena.line_of_sight(eye, o.eye()))
        .min_by(|a, b| a.pos.distance(eye).total_cmp(&b.pos.distance(eye)));
    let at = |to: Vec3| {
        let to = to - eye;
        Vec2::new((-to.x).atan2(-to.z), to.y.atan2(to.xz().length()))
    };
    let mut held = PlayerCmd { weapon: Weapon::Rocket as u8, ..default() };
    // How quickly the view turns.
    let mut quick = 9.0;
    let mut want = if t < 0.5 { Vec2::new(scene.yaw, 0.0) } else { *aim };
    let fight = |held: &mut PlayerCmd, want: &mut Vec2| {
        let Some(prey) = prey else {
            held.forward = 1.0;
            return;
        };
        let far = prey.pos.distance(eye);
        // Nails up close, where a rocket would hurt.
        held.weapon = if far < 7.5 { Weapon::Nailgun } else { Weapon::Rocket } as u8;
        *want = at(prey.pos + prey.vel * (far / 40.0));
        held.buttons |= FIRE;
        held.forward = if far < 4.5 { -1.0 } else { 0.5 };
        held.right = if (t * 0.8).fract() < 0.5 { 1.0 } else { -1.0 };
    };
    if t > 0.0 {
        match film.scene {
            0 => {
                if me.pos.z > 20.5 {
                    held.forward = 1.0;
                    let window = Vec3::new(-7.5, 7.4, 19.5);
                    if t < 0.75 {
                        want = at(window);
                        held.buttons = if t > 0.25 && t < 0.4 { FIRE } else { 0 };
                    } else if me.grounded && (me.pos.z > 27.4 || me.cooldown > 1) {
                        // Down at the feet for the jump.
                        (want.y, quick) = (-1.35, 14.0);
                    } else if me.grounded {
                        (want.y, quick) = (-1.35, 14.0);
                        held.buttons = JUMP | FIRE;
                    } else {
                        want = Vec2::new(0.0, -0.05);
                    }
                } else if me.pos.z > 13.0 && me.pos.x < -5.0 {
                    // Along the gallery and over its edge.
                    (held.forward, held.right) = (1.0, 0.7);
                    want = prey.map_or(Vec2::new(-0.7, -0.3), |p| at(p.pos));
                    held.buttons = if prey.is_some() && t > 2.6 { FIRE } else { 0 };
                } else {
                    fight(&mut held, &mut want);
                }
            }
            1 => {
                if arena.broken >> 6 & 1 == 0 && me.pos.x > 9.0 {
                    want = at(Vec3::new(9.5, 1.5, 9.3));
                    held.buttons = if t > 0.3 { FIRE } else { 0 };
                } else if me.pos.x > 7.5 {
                    held.forward = 1.0;
                    want = at(Vec3::new(0.0, 1.4, 9.3));
                    held.buttons = if t > 2.3 { FIRE } else { 0 };
                } else {
                    fight(&mut held, &mut want);
                }
            }
            _ => fight(&mut held, &mut want),
        }
    }
    let turn = 1.0 - (-quick * time.delta_secs()).exp();
    let yaw = (want.x - aim.x + PI).rem_euclid(TAU) - PI;
    let off = Vec2::new(yaw, want.y - aim.y);
    *aim += off * if t < 0.0 { 1.0 } else { turn };
    (look.yaw, look.pitch) = (aim.x, aim.y);
    cmd.0 = PlayerCmd { yaw: aim.x, pitch: aim.y, ..held };
}
