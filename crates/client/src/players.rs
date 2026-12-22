//! Other players, everyone's shots, and the weapon in the player's hands.

use crate::Screen;
use crate::effects::Explode;
use crate::play::{CameraMoved, Eyes, Look, Mine};
use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use lightyear::prelude::{Controlled, Interpolated};
use qf_net::{Arena, MatchInfo, NetPlayer, PlayerInfo};
use qf_sim::{DT, Weapon};
use std::collections::HashMap;

pub fn plugin(app: &mut App) {
    app.init_resource::<Shots>()
        .add_systems(Startup, (load_looks, make_weapons).chain())
        .add_systems(Update, dress_players)
        .add_systems(
            PostUpdate,
            (place_players, place_shots, hold_weapon)
                .after(CameraMoved)
                .before(TransformSystems::Propagate),
        );
}

#[derive(Resource)]
struct Looks {
    robe: Handle<Mesh>,
    hood: Handle<Mesh>,
    face: Handle<Mesh>,
    eyes: Handle<Mesh>,
    gun: Handle<Mesh>,
    cloth: Handle<StandardMaterial>,
    dark: Handle<StandardMaterial>,
    nail: (Handle<Mesh>, Handle<StandardMaterial>),
    rocket: (Handle<Mesh>, Handle<StandardMaterial>),
}

fn load_looks(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let mut glow = |r, g, b| {
        materials.add(StandardMaterial {
            base_color: Color::BLACK,
            emissive: LinearRgba::rgb(r, g, b),
            ..default()
        })
    };
    let (nail, rocket) = (glow(2.0, 14.0, 22.0), glow(30.0, 9.0, 2.0));
    commands.insert_resource(Looks {
        robe: meshes.add(ConicalFrustum { radius_top: 0.24, radius_bottom: 0.42, height: 1.35 }),
        hood: meshes.add(Cone::new(0.27, 0.5)),
        face: meshes.add(Sphere::new(0.19)),
        eyes: meshes.add(Cuboid::new(0.28, 0.07, 0.08)),
        gun: meshes.add(Cuboid::new(0.09, 0.12, 0.8)),
        cloth: materials.add(StandardMaterial {
            base_color: Color::srgb(0.3, 0.28, 0.32),
            perceptual_roughness: 0.95,
            ..default()
        }),
        dark: materials.add(StandardMaterial {
            base_color: Color::srgb(0.05, 0.05, 0.06),
            metallic: 0.7,
            perceptual_roughness: 0.35,
            ..default()
        }),
        nail: (meshes.add(Cuboid::new(0.035, 0.035, 0.6)), nail),
        rocket: (meshes.add(Capsule3d::new(0.08, 0.3)), rocket),
    });
}

#[derive(Component)]
struct Dressed;

/// A hooded figure with glowing eyes and a sash in the player's own colour.
fn dress_players(
    mut commands: Commands,
    looks: Res<Looks>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    players: Query<
        (Entity, &PlayerInfo),
        (With<Interpolated>, Without<Controlled>, Without<Dressed>),
    >,
) {
    for (entity, info) in &players {
        let hue = (info.id.wrapping_mul(0x9E37_79B9) >> 7) % 360;
        let bright = Color::hsl(hue as f32, 0.95, 0.55).to_linear();
        let glow = materials.add(StandardMaterial {
            base_color: Color::BLACK,
            emissive: bright * 16.0,
            ..default()
        });
        let sash = materials.add(StandardMaterial {
            base_color: bright.into(),
            emissive: bright * 5.0,
            ..default()
        });
        let cloth = MeshMaterial3d(looks.cloth.clone());
        commands.entity(entity).insert((Dressed, Transform::default(), Visibility::default()));
        commands.entity(entity).with_children(|body| {
            body.spawn((
                Mesh3d(looks.robe.clone()),
                cloth.clone(),
                Transform::from_xyz(0.0, -0.225, 0.0),
            ));
            body.spawn((
                Mesh3d(looks.hood.clone()),
                cloth.clone(),
                Transform::from_xyz(0.0, 0.68, 0.03),
            ));
            body.spawn((Mesh3d(looks.face.clone()), cloth, Transform::from_xyz(0.0, 0.55, 0.0)));
            body.spawn((
                Mesh3d(looks.eyes.clone()),
                MeshMaterial3d(glow),
                Transform::from_xyz(0.0, 0.58, -0.18),
            ));
            body.spawn((
                Mesh3d(meshes.add(Torus::new(0.29, 0.37))),
                MeshMaterial3d(sash),
                Transform::from_xyz(0.0, 0.05, 0.0),
            ));
            // A faint aura so that nobody disappears in the shadows.
            body.spawn((
                PointLight { color: bright.into(), intensity: 45_000.0, range: 4.0, ..default() },
                Transform::from_xyz(0.0, 0.3, -0.9),
            ));
            body.spawn((
                Mesh3d(looks.gun.clone()),
                MeshMaterial3d(looks.dark.clone()),
                Transform::from_xyz(0.32, 0.2, -0.35),
            ));
        });
    }
}

fn place_players(mut players: Query<(&NetPlayer, &mut Transform, &mut Visibility), With<Dressed>>) {
    for (player, mut transform, mut visibility) in &mut players {
        transform.translation = player.0.pos;
        // Lean into the run a little.
        let forward = Quat::from_rotation_y(player.0.yaw);
        let lean = (forward.inverse() * player.0.vel * 0.012).clamp_length_max(0.22);
        transform.rotation =
            forward * Quat::from_rotation_x(lean.z) * Quat::from_rotation_z(-lean.x);
        let shown = if player.0.alive() { Visibility::Visible } else { Visibility::Hidden };
        visibility.set_if_neq(shown);
    }
}

struct ShotView {
    entity: Entity,
    pos: Vec3,
    vel: Vec3,
    weapon: Weapon,
}

/// What is drawn for every shot in flight, by owner and shot number.
#[derive(Resource, Default)]
struct Shots(HashMap<(Entity, u16), ShotView>);

#[allow(clippy::too_many_arguments)]
fn place_shots(
    mut commands: Commands,
    looks: Res<Looks>,
    arena: Res<Arena>,
    fixed: Res<Time<Fixed>>,
    screen: Res<State<Screen>>,
    info: Query<&MatchInfo>,
    players: Query<(Entity, &NetPlayer, Has<Controlled>)>,
    mut shots: ResMut<Shots>,
    mut transforms: Query<&mut Transform, Without<NetPlayer>>,
) {
    let mut seen = Vec::new();
    for (owner, player, mine) in &players {
        for shot in &player.0.shots {
            let mut pos = shot.pos;
            if mine {
                // Draw between steps, and start at the barrel instead of the eye.
                pos -= shot.vel * DT * (1.0 - fixed.overstep_fraction());
            }
            let flown = shot.age as f32 * DT;
            let side = shot.vel.cross(Vec3::Y).normalize_or_zero();
            pos += (side * 0.2 - Vec3::Y * 0.18) * (1.0 - flown / 0.2).max(0.0);
            let key = (owner, shot.id);
            seen.push(key);
            let turned = Transform::from_translation(pos).looking_to(shot.vel, Vec3::X);
            let view = shots.0.entry(key).or_insert_with(|| {
                let (mesh, material) = match shot.weapon {
                    Weapon::Rocket => looks.rocket.clone(),
                    _ => looks.nail.clone(),
                };
                let mut spawned = commands.spawn((
                    Mesh3d(mesh),
                    MeshMaterial3d(material),
                    NotShadowCaster,
                    turned,
                ));
                if shot.weapon == Weapon::Rocket {
                    spawned.insert(PointLight {
                        color: Color::srgb(1.0, 0.5, 0.2),
                        intensity: 250_000.0,
                        range: 12.0,
                        ..default()
                    });
                }
                ShotView { entity: spawned.id(), pos, vel: shot.vel, weapon: shot.weapon }
            });
            view.pos = pos;
            if let Ok(mut transform) = transforms.get_mut(view.entity) {
                *transform = turned;
                if shot.weapon == Weapon::Rocket {
                    transform.rotate_local_x(std::f32::consts::FRAC_PI_2);
                }
            }
        }
    }
    let playing = *screen.get() == Screen::Game && info.iter().any(|i| i.playing);
    shots.0.retain(|key, view| {
        if seen.contains(key) {
            return true;
        }
        commands.entity(view.entity).despawn();
        // It ended either at a wall, which can be worked out here, or in a player,
        // which the server announces.
        let ahead = view.vel.normalize_or_zero();
        let reach = view.vel.length() * 0.1;
        if playing && let Some(distance) = arena.raycast(view.pos, ahead, reach) {
            let pos = view.pos + ahead * (distance - 0.05);
            commands.trigger(Explode { pos, big: view.weapon == Weapon::Rocket });
        }
        false
    });
}

#[derive(Component)]
struct InHands(Weapon);

/// Three weapons of black iron and glowing tubes, attached to the camera.
fn make_weapons(
    mut commands: Commands,
    eyes: Single<Entity, With<Eyes>>,
    looks: Res<Looks>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let mut glow = |r, g, b| {
        materials.add(StandardMaterial {
            base_color: Color::BLACK,
            emissive: LinearRgba::rgb(r, g, b),
            ..default()
        })
    };
    let (amber, teal, red) = (glow(1.6, 0.5, 0.05), glow(0.05, 0.9, 1.3), glow(1.8, 0.12, 0.05));
    let iron = looks.dark.clone();
    let mut block = |x, y, z| meshes.add(Cuboid::new(x, y, z));
    type Part = (Handle<Mesh>, Handle<StandardMaterial>, Vec3);
    let at = Vec3::new;
    let shotgun: Vec<Part> = vec![
        (block(0.035, 0.035, 0.42), iron.clone(), at(-0.02, 0.0, -0.1)),
        (block(0.035, 0.035, 0.42), iron.clone(), at(0.02, 0.0, -0.1)),
        (block(0.07, 0.05, 0.16), iron.clone(), at(0.0, -0.035, 0.02)),
        (block(0.05, 0.07, 0.16), iron.clone(), at(0.0, -0.05, 0.16)),
        (block(0.012, 0.012, 0.26), amber, at(0.0, 0.024, -0.08)),
    ];
    let nailgun: Vec<Part> = vec![
        (block(0.1, 0.055, 0.2), iron.clone(), at(0.0, -0.01, 0.06)),
        (block(0.022, 0.022, 0.34), iron.clone(), at(-0.032, 0.012, -0.16)),
        (block(0.022, 0.022, 0.34), iron.clone(), at(0.032, 0.012, -0.16)),
        (block(0.022, 0.022, 0.3), iron.clone(), at(0.0, -0.018, -0.15)),
        (block(0.075, 0.012, 0.012), teal.clone(), at(0.0, 0.028, -0.02)),
        (block(0.075, 0.012, 0.012), teal.clone(), at(0.0, 0.028, 0.03)),
        (block(0.075, 0.012, 0.012), teal, at(0.0, 0.028, 0.08)),
    ];
    let launcher: Vec<Part> = vec![
        (block(0.11, 0.11, 0.42), iron.clone(), at(0.0, 0.0, -0.08)),
        (block(0.135, 0.135, 0.05), iron.clone(), at(0.0, 0.0, -0.28)),
        (block(0.06, 0.1, 0.12), iron, at(0.0, -0.09, 0.1)),
        (block(0.012, 0.03, 0.3), red.clone(), at(-0.06, 0.02, -0.06)),
        (block(0.07, 0.012, 0.012), red, at(0.0, 0.062, 0.05)),
    ];
    for (weapon, parts) in
        [(Weapon::Shotgun, shotgun), (Weapon::Nailgun, nailgun), (Weapon::Rocket, launcher)]
    {
        commands
            .spawn((InHands(weapon), Transform::default(), Visibility::Hidden, ChildOf(*eyes)))
            .with_children(|gun| {
                for (mesh, material, pos) in parts {
                    gun.spawn((
                        Mesh3d(mesh),
                        MeshMaterial3d(material),
                        NotShadowCaster,
                        Transform::from_translation(pos),
                    ));
                }
            });
    }
}

fn hold_weapon(
    time: Res<Time>,
    look: Res<Look>,
    screen: Res<State<Screen>>,
    me: Query<&NetPlayer, Mine>,
    mut guns: Query<(&InHands, &mut Transform, &mut Visibility)>,
    mut sway: Local<(Vec2, f32)>,
) {
    let me = me.single().ok().filter(|p| p.0.alive() && *screen.get() == Screen::Game);
    for (gun, mut transform, mut visibility) in &mut guns {
        let Some(me) = me.filter(|p| p.0.weapon == gun.0) else {
            visibility.set_if_neq(Visibility::Hidden);
            continue;
        };
        visibility.set_if_neq(Visibility::Inherited);
        let interval = gun.0.stats().interval as f32;
        let kick = (me.0.cooldown as f32 / interval).powi(3);
        let kick = kick * if gun.0 == Weapon::Nailgun { 0.02 } else { 0.09 };
        if me.0.grounded {
            sway.1 += me.0.speed() * time.delta_secs() * 0.9;
        }
        let amount = if me.0.grounded { (me.0.speed() / 10.0).min(1.0) } else { 0.0 };
        let bob = Vec2::new(sway.1.sin() * 0.008, (sway.1 * 2.0).sin() * 0.005) * amount;
        let ease = 1.0 - (-14.0 * time.delta_secs()).exp();
        let current = sway.0;
        sway.0 += (bob - current) * ease;
        let low = -0.125 - look.pitch * 0.02;
        transform.translation = Vec3::new(0.14 + sway.0.x, low + sway.0.y, -0.34 + kick);
        transform.scale = Vec3::splat(0.72);
        transform.rotation = Quat::from_rotation_x(kick * 1.6);
    }
}
