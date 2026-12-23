//! Sound effects, rain and music.

use crate::Screen;
use crate::play::Eyes;
use bevy::audio::{SpatialScale, Volume};
use bevy::prelude::*;
use lightyear::prelude::Controlled;
use qf_net::{Arena, MatchInfo, NetPlayer};
use std::collections::HashMap;

pub fn plugin(app: &mut App) {
    app.insert_resource(MusicOn(true))
        .add_systems(Startup, load)
        .add_systems(Update, (follow_players, start_of_match).run_if(in_state(Screen::Game)))
        .add_systems(Update, balance)
        .add_observer(play);
}

/// Plays a sound, either somewhere in the world or in the player's own ears.
#[derive(Event)]
pub struct Play {
    name: &'static str,
    at: Option<Vec3>,
    volume: f32,
}

impl Play {
    pub fn at(name: &'static str, pos: Vec3, volume: f32) -> Self {
        Self { name, at: Some(pos), volume }
    }

    pub fn here(name: &'static str, volume: f32) -> Self {
        Self { name, at: None, volume }
    }
}

const NAMES: [&str; 23] = [
    "shotgun",
    "nailgun",
    "launch",
    "explosion",
    "impact",
    "step0",
    "step1",
    "step2",
    "jump",
    "land",
    "pickup",
    "hit",
    "hurt",
    "death",
    "bell",
    "glass",
    "crumble",
    "splinter",
    "screech",
    "swipe",
    "roar",
    "wreckage",
    "horn",
];

#[derive(Resource)]
struct Sounds {
    files: HashMap<&'static str, Handle<AudioSource>>,
    /// When each was last started.
    last: HashMap<&'static str, f32>,
}

#[derive(Component)]
enum Bed {
    Rain,
    Music,
}

#[derive(Resource)]
struct MusicOn(bool);

fn load(mut commands: Commands, server: Res<AssetServer>) {
    let file = |name: &str| server.load(format!("sounds/{name}.wav"));
    commands.insert_resource(Sounds {
        files: NAMES.iter().map(|n| (*n, file(n))).collect(),
        last: HashMap::new(),
    });
    let quiet = PlaybackSettings::LOOP.with_volume(Volume::Linear(0.0));
    commands.spawn((Bed::Rain, AudioPlayer::new(file("loop_rain")), quiet));
    commands.spawn((Bed::Music, AudioPlayer::new(file("loop_music")), quiet));
    // Two of the signs hum.
    for s in [-1.0, 1.0] {
        commands.spawn((
            AudioPlayer::new(file("loop_neon")),
            PlaybackSettings::LOOP
                .with_volume(Volume::Linear(0.12))
                .with_spatial(true)
                .with_spatial_scale(SpatialScale::new(0.4)),
            Transform::from_xyz(24.6 * s, 4.0, 23.6 * s),
        ));
    }
}

fn play(on: On<Play>, mut commands: Commands, time: Res<Time>, sounds: Option<ResMut<Sounds>>) {
    let Some(mut sounds) = sounds else { return };
    // Eight pellets that land together should make one sound.
    let now = time.elapsed_secs();
    if on.at.is_some() && on.name == "impact" {
        if now - sounds.last.get(on.name).copied().unwrap_or(-1.0) < 0.04 {
            return;
        }
        sounds.last.insert(on.name, now);
    }
    let Some(file) = sounds.files.get(on.name) else { return };
    // A slightly different pitch every time keeps repeated sounds from droning.
    let speed = 0.94 + (now * 977.0).fract() * 0.12;
    let settings =
        PlaybackSettings::DESPAWN.with_volume(Volume::Linear(on.volume)).with_speed(speed);
    let mut sound = commands.spawn(AudioPlayer::new(file.clone()));
    match on.at {
        None => sound.insert(settings),
        // At this scale a sound is at full strength within eight metres.
        Some(pos) => sound.insert((
            settings.with_spatial(true).with_spatial_scale(SpatialScale::new(0.12)),
            Transform::from_translation(pos),
        )),
    };
}

#[derive(Clone, Copy)]
struct Heard {
    walked: f32,
    grounded: bool,
    alive: bool,
    falling: f32,
}

/// Footsteps, jumps, landings and deaths follow from what can be seen of a player.
fn follow_players(
    mut commands: Commands,
    time: Res<Time>,
    players: Query<(Entity, &NetPlayer, Has<Controlled>)>,
    mut heard: Local<HashMap<Entity, Heard>>,
) {
    heard.retain(|entity, _| players.contains(*entity));
    for (entity, player, mine) in &players {
        let p = &player.0;
        let now = Heard { walked: 0.0, grounded: p.grounded, alive: p.alive(), falling: -p.vel.y };
        let Some(before) = heard.insert(entity, now) else { continue };
        let mut sound = |name, volume: f32| {
            let feet = p.pos - Vec3::Y * 0.8;
            commands.trigger(if mine {
                Play::here(name, volume * 0.6)
            } else {
                Play::at(name, feet, volume)
            });
        };
        if before.alive && !now.alive && !p.body.is_monster() {
            sound("death", 0.8);
        }
        if !now.alive || !before.alive {
            continue;
        }
        if before.grounded && !now.grounded && p.vel.y > 2.0 {
            sound("jump", 0.35);
        } else if !before.grounded && now.grounded && before.falling > 4.0 {
            sound("land", (before.falling / 16.0).min(0.8));
        }
        let mut walked = before.walked;
        if p.grounded {
            walked += p.speed() * time.delta_secs();
        }
        if walked > 2.6 {
            walked = 0.0;
            let step = (time.elapsed_secs() * 311.0) as usize % 3;
            sound(["step0", "step1", "step2"][step], 0.4);
        }
        heard.insert(entity, Heard { walked, ..now });
    }
}

fn start_of_match(
    mut commands: Commands,
    info: Query<&MatchInfo>,
    mut was_playing: Local<bool>,
    mut fighting: Local<bool>,
) {
    // A horn for every wave, a bell when it is beaten.
    let horde = info.iter().next().filter(|i| i.playing).and_then(|i| i.horde);
    let wave = horde.is_some_and(|h| h.monsters > 0);
    if wave != *fighting && horde.is_some() {
        commands.trigger(if wave { Play::here("horn", 0.6) } else { Play::here("bell", 0.4) });
    }
    *fighting = wave;
    let playing = info.iter().next().is_some_and(|i| i.playing);
    if playing != *was_playing {
        commands.trigger(Play::here("bell", 0.5));
    }
    *was_playing = playing;
}

/// Rain is muffled under a roof. M turns the music off and on.
#[allow(clippy::too_many_arguments)]
fn balance(
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    screen: Res<State<Screen>>,
    arena: Res<Arena>,
    eyes: Query<&Transform, With<Eyes>>,
    mut music: ResMut<MusicOn>,
    mut beds: Query<(&Bed, &mut AudioSink)>,
    mut level: Local<[f32; 2]>,
) {
    let playing = *screen.get() == Screen::Game;
    // In the menu the letter may be part of a name.
    if playing && keys.just_pressed(KeyCode::KeyM) {
        music.0 = !music.0;
        info!("music {}", if music.0 { "on" } else { "off" });
    }
    let covered = eyes.iter().any(|e| arena.raycast(e.translation, Vec3::Y, 40.0).is_some());
    let ease = 1.0 - (-2.5 * time.delta_secs()).exp();
    for (bed, mut sink) in &mut beds {
        let (i, goal) = match bed {
            Bed::Rain => (0, if covered { 0.12 } else { 0.32 }),
            Bed::Music => (
                1,
                if !music.0 {
                    0.0
                } else if playing {
                    0.22
                } else {
                    0.4
                },
            ),
        };
        level[i] += (goal - level[i]) * ease;
        sink.set_volume(Volume::Linear(level[i]));
    }
}
