//! Explosions, sparks, tracers and muzzle flashes.

use crate::Screen;
use crate::play::CameraMoved;
use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use lightyear::prelude::Controlled;
use qf_net::{Arena, NetPlayer};
use qf_sim::{Rng, SHOTGUN_RANGE, Weapon, pellet_dirs};

pub fn plugin(app: &mut App) {
    app.insert_resource(Chance(Rng::new(11)))
        .add_systems(Startup, load)
        .add_systems(Update, animate)
        .add_systems(
            PostUpdate,
            show_firing.after(CameraMoved).before(TransformSystems::Propagate),
        )
        .add_systems(OnExit(Screen::Game), clear)
        .add_observer(explode);
}

#[derive(Resource)]
struct Chance(Rng);

/// Something blew up, or a nail hit a wall.
#[derive(Event)]
pub struct Explode {
    pub pos: Vec3,
    pub big: bool,
}

#[derive(Resource)]
struct Kit {
    ball: Handle<Mesh>,
    streak: Handle<Mesh>,
    fire: Handle<StandardMaterial>,
    spark: Handle<StandardMaterial>,
    tracer: Handle<StandardMaterial>,
    smoke: Handle<StandardMaterial>,
}

fn load(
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
    let (fire, spark, tracer) = (glow(40.0, 12.0, 2.0), glow(18.0, 9.0, 2.5), glow(5.0, 3.2, 1.4));
    commands.insert_resource(Kit {
        ball: meshes.add(Sphere::new(1.0)),
        streak: meshes.add(Cuboid::new(1.0, 1.0, 1.0)),
        fire,
        spark,
        tracer,
        smoke: materials.add(StandardMaterial {
            base_color: Color::srgb(0.06, 0.055, 0.06),
            perceptual_roughness: 1.0,
            ..default()
        }),
    });
}

/// A short-lived piece of an effect.
#[derive(Component)]
struct Particle {
    vel: Vec3,
    gravity: f32,
    age: f32,
    life: f32,
    from: Vec3,
    to: Vec3,
    /// Light at the start; fades with age.
    light: f32,
}

fn still(life: f32, from: Vec3, to: Vec3) -> Particle {
    Particle { vel: Vec3::ZERO, gravity: 0.0, age: 0.0, life, from, to, light: 0.0 }
}

fn animate(
    time: Res<Time>,
    mut commands: Commands,
    mut particles: Query<(Entity, &mut Particle, &mut Transform, Option<&mut PointLight>)>,
) {
    let dt = time.delta_secs();
    for (entity, mut p, mut transform, light) in &mut particles {
        p.age += dt;
        if p.age >= p.life {
            commands.entity(entity).despawn();
            continue;
        }
        let t = p.age / p.life;
        p.vel.y -= p.gravity * dt;
        transform.translation += p.vel * dt;
        transform.scale = p.from.lerp(p.to, 1.0 - (1.0 - t) * (1.0 - t));
        if let Some(mut light) = light {
            light.intensity = p.light * (1.0 - t);
        }
    }
}

fn clear(mut commands: Commands, particles: Query<Entity, With<Particle>>) {
    for entity in &particles {
        commands.entity(entity).despawn();
    }
}

fn explode(on: On<Explode>, mut commands: Commands, kit: Res<Kit>, mut chance: ResMut<Chance>) {
    let at = Transform::from_translation(on.pos).with_scale(Vec3::ZERO);
    let rng = &mut chance.0;
    let mut scatter = |speed: f32| {
        Vec3::new(rng.range(-1.0, 1.0), rng.range(-0.4, 1.2), rng.range(-1.0, 1.0)) * speed
    };
    if on.big {
        let light = 4_000_000.0;
        commands.spawn((
            Particle { light, ..still(0.28, Vec3::splat(0.5), Vec3::ZERO) },
            Mesh3d(kit.ball.clone()),
            MeshMaterial3d(kit.fire.clone()),
            NotShadowCaster,
            PointLight {
                color: Color::srgb(1.0, 0.55, 0.2),
                intensity: light,
                range: 22.0,
                ..default()
            },
            at.with_scale(Vec3::splat(0.5)),
        ));
        for _ in 0..12 {
            let life = 0.35 + scatter(0.15).x.abs();
            let size = Vec3::splat(0.26 + scatter(0.1).x);
            commands.spawn((
                Particle { vel: scatter(7.0), ..still(life, size, Vec3::ZERO) },
                Mesh3d(kit.ball.clone()),
                MeshMaterial3d(kit.fire.clone()),
                NotShadowCaster,
                at.with_scale(size),
            ));
        }
        for _ in 0..8 {
            let size = Vec3::splat(0.3);
            commands.spawn((
                Particle { vel: scatter(2.6) + Vec3::Y, ..still(0.9, size, Vec3::ZERO) },
                Mesh3d(kit.ball.clone()),
                MeshMaterial3d(kit.smoke.clone()),
                NotShadowCaster,
                at.with_scale(size),
            ));
        }
    }
    let sparks = if on.big { 18 } else { 3 };
    for _ in 0..sparks {
        let vel = scatter(if on.big { 12.0 } else { 4.0 });
        let size = Vec3::splat(0.03);
        commands.spawn((
            Particle { vel, gravity: 18.0, ..still(0.45, size, Vec3::ZERO) },
            Mesh3d(kit.streak.clone()),
            MeshMaterial3d(kit.spark.clone()),
            NotShadowCaster,
            at.with_scale(size),
        ));
    }
}

/// The last shot already shown for a player.
#[derive(Component)]
struct ShownShot(u16);

fn show_firing(
    mut commands: Commands,
    kit: Res<Kit>,
    arena: Res<Arena>,
    mut players: Query<(Entity, &NetPlayer, Option<&mut ShownShot>, Has<Controlled>)>,
) {
    for (entity, player, shown, mine) in &mut players {
        let p = &player.0;
        let Some(mut shown) = shown else {
            commands.entity(entity).insert(ShownShot(p.shot_count));
            continue;
        };
        // Corrections can step the counter back briefly; only a real advance is a shot.
        let new = p.shot_count.wrapping_sub(shown.0);
        if new == 0 || new > 1000 {
            continue;
        }
        shown.0 = p.shot_count;
        let aim = p.aim();
        let side = aim.cross(Vec3::Y).normalize_or_zero();
        let muzzle = p.eye() + aim * 0.75 + side * 0.17 - Vec3::Y * 0.14;
        let light = 260_000.0;
        let flash = Vec3::splat(if mine { 0.035 } else { 0.12 });
        commands.spawn((
            Particle { light, ..still(0.05, flash, Vec3::ZERO) },
            Mesh3d(kit.ball.clone()),
            MeshMaterial3d(kit.spark.clone()),
            NotShadowCaster,
            PointLight {
                color: Color::srgb(1.0, 0.75, 0.4),
                intensity: light,
                range: 10.0,
                ..default()
            },
            Transform::from_translation(muzzle).with_scale(flash),
        ));
        if p.weapon != Weapon::Shotgun {
            continue;
        }
        for dir in pellet_dirs(p) {
            let wall = arena.raycast(p.eye(), dir, SHOTGUN_RANGE);
            let end = p.eye() + dir * wall.unwrap_or(SHOTGUN_RANGE);
            let path = end - muzzle;
            let size = Vec3::new(0.008, 0.008, path.length());
            commands.spawn((
                Particle { ..still(0.07, size, size * Vec3::new(0.0, 0.0, 1.0)) },
                Mesh3d(kit.streak.clone()),
                MeshMaterial3d(kit.tracer.clone()),
                NotShadowCaster,
                Transform::from_translation(muzzle + path * 0.5)
                    .looking_to(path.normalize_or(Vec3::NEG_Z), Vec3::Y)
                    .with_scale(size),
            ));
            if wall.is_some() {
                commands.trigger(Explode { pos: end - dir * 0.05, big: false });
            }
        }
    }
}
