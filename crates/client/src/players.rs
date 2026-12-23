//! Other players, everyone's shots, and the weapon in the player's hands.

use crate::Screen;
use crate::art::Art;
use crate::effects::Explode;
use crate::outline::{Outline, line};
use crate::play::{CameraMoved, Eyes, Look, Mine};
use bevy::prelude::*;
use lightyear::prelude::{Controlled, Interpolated};
use qf_net::{Arena, MatchInfo, NetPlayer, PlayerInfo};
use qf_sim::{DT, Weapon};
use std::collections::HashMap;

pub fn plugin(app: &mut App) {
    app.init_resource::<Shots>()
        .add_systems(
            Update,
            (
                make_weapons.run_if(resource_added::<Art>),
                dress_players.run_if(resource_exists::<Art>),
            ),
        )
        .add_systems(
            PostUpdate,
            (place_players, place_shots.run_if(resource_exists::<Art>), hold_weapon)
                .after(CameraMoved)
                .before(TransformSystems::Propagate),
        );
}

fn weapon_look(weapon: Weapon) -> (&'static str, &'static str) {
    match weapon {
        Weapon::Shotgun => ("shotgun", "glow_amber"),
        Weapon::Nailgun => ("nailgun", "glow_teal"),
        Weapon::Rocket => ("launcher", "glow_red"),
    }
}

#[derive(Component)]
struct Dressed {
    legs: [Entity; 2],
    guns: [Entity; 3],
    /// Metres run, which move the legs.
    stride: f32,
}

/// Where a leg joins the body.
fn hip(i: usize) -> Vec3 {
    Vec3::new(if i == 0 { -0.1 } else { 0.1 }, -0.03, 0.0)
}

/// A hooded figure with glowing eyes, belt and strap in the player's own colour.
fn dress_players(
    mut commands: Commands,
    art: Res<Art>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut outlines: ResMut<Assets<Outline>>,
    info: Query<&MatchInfo>,
    players: Query<
        (Entity, &PlayerInfo),
        (With<Interpolated>, Without<Controlled>, Without<Dressed>),
    >,
) {
    let Some(horde) = info.iter().next().map(|i| i.horde.is_some()) else { return };
    for (entity, info) in &players {
        let hue = (info.id.wrapping_mul(0x9E37_79B9) >> 7) % 360;
        // Friends are blue or violet, because the horde is green and red.
        let hue = if horde { 185 + hue % 95 } else { hue };
        let bright = Color::hsl(hue as f32, 0.95, 0.55).to_linear();
        let accent = materials.add(StandardMaterial {
            base_color: Color::BLACK,
            emissive: bright * 9.0,
            ..default()
        });
        let none = Transform::default();
        let mut parts = Vec::new();
        for name in ["figure_body", "figure_coat"] {
            parts.push(art.spawn_with(&mut commands, name, none, &[], Some(&accent)));
        }
        let legs = [0, 1].map(|i| {
            art.spawn(&mut commands, "figure_leg", Transform::from_translation(hip(i)), &[])
        });
        let guns = Weapon::ALL.map(|weapon| {
            let (name, glow) = weapon_look(weapon);
            let at = Transform::from_xyz(0.16, 0.18, -0.22);
            art.spawn(&mut commands, name, at, &[("glow", glow)])
        });
        if !horde {
            let outline = outlines.add(Outline::new(bright));
            let names = ["figure_body", "figure_coat", "figure_leg", "figure_leg"];
            for (part, name) in parts.iter().chain(&legs).zip(names) {
                if let Some(shell) = art.shell(name) {
                    commands.entity(*part).with_child(line(shell, &outline));
                }
            }
        }
        // A faint aura so that nobody disappears in the shadows.
        let aura = commands
            .spawn((
                PointLight { color: bright.into(), intensity: 40_000.0, range: 4.0, ..default() },
                Transform::from_xyz(0.0, 0.4, -0.9),
            ))
            .id();
        parts.extend(legs);
        parts.extend(guns);
        parts.push(aura);
        commands
            .entity(entity)
            .insert((
                Dressed { legs, guns, stride: 0.0 },
                Transform::default(),
                Visibility::default(),
            ))
            .add_children(&parts);
    }
}

fn place_players(
    time: Res<Time>,
    mut players: Query<(&NetPlayer, &mut Transform, &mut Visibility, &mut Dressed)>,
    mut parts: Query<(&mut Transform, &mut Visibility), Without<Dressed>>,
) {
    for (player, mut transform, mut visibility, mut dressed) in &mut players {
        transform.translation = player.0.pos;
        // Lean into the run a little.
        let forward = Quat::from_rotation_y(player.0.yaw);
        let local = forward.inverse() * player.0.vel;
        let lean = (local * 0.012).clamp_length_max(0.22);
        transform.rotation =
            forward * Quat::from_rotation_x(lean.z) * Quat::from_rotation_z(-lean.x);
        let shown = if player.0.alive() { Visibility::Visible } else { Visibility::Hidden };
        visibility.set_if_neq(shown);

        dressed.stride += player.0.speed() * time.delta_secs();
        let effort = (player.0.speed() / 9.0).min(1.0);
        for (i, leg) in dressed.legs.into_iter().enumerate() {
            let Ok((mut leg, _)) = parts.get_mut(leg) else { continue };
            let side = if i == 0 { 1.0 } else { -1.0 };
            let swing = if player.0.grounded {
                (dressed.stride * 1.9).sin() * side * 0.75 * effort
            } else {
                // In the air one knee comes up and the other trails.
                side * 0.45 + 0.1
            };
            let along = Vec3::new(local.x, 0.0, local.z).normalize_or(Vec3::NEG_Z);
            leg.rotation = Quat::from_axis_angle(Vec3::new(-along.z, 0.0, along.x), swing);
        }
        for (gun, weapon) in dressed.guns.into_iter().zip(Weapon::ALL) {
            let Ok((mut gun, mut visibility)) = parts.get_mut(gun) else { continue };
            gun.rotation = Quat::from_rotation_x(player.0.pitch);
            let held = weapon == player.0.weapon;
            visibility.set_if_neq(if held { Visibility::Inherited } else { Visibility::Hidden });
        }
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
    art: Res<Art>,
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
                let (name, glow) = match shot.weapon {
                    Weapon::Rocket => ("rocket", "fire"),
                    _ => ("nail", "bolt"),
                };
                let entity = art.spawn(&mut commands, name, turned, &[("glow", glow)]);
                let mut spawned = commands.entity(entity);
                if shot.weapon == Weapon::Rocket {
                    spawned.insert(PointLight {
                        color: Color::srgb(1.0, 0.5, 0.2),
                        intensity: 250_000.0,
                        range: 12.0,
                        ..default()
                    });
                }
                ShotView { entity, pos, vel: shot.vel, weapon: shot.weapon }
            });
            view.pos = pos;
            if let Ok(mut transform) = transforms.get_mut(view.entity) {
                *transform = turned;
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

/// The three weapons, attached to the camera.
fn make_weapons(mut commands: Commands, eyes: Single<Entity, With<Eyes>>, art: Res<Art>) {
    for weapon in Weapon::ALL {
        let (name, glow) = weapon_look(weapon);
        let gun = art.spawn(&mut commands, name, Transform::default(), &[("glow", glow)]);
        commands.entity(gun).insert((InHands(weapon), Visibility::Hidden, ChildOf(*eyes)));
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
        transform.translation = Vec3::new(0.14 + sway.0.x, low + sway.0.y, -0.36 + kick);
        transform.scale = Vec3::splat(0.72);
        transform.rotation = Quat::from_rotation_x(kick * 1.6);
    }
}
