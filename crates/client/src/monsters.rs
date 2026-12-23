//! The horde: how its monsters look, move and fall apart.

use crate::art::Art;
use crate::audio::Play;
use crate::breakage::Scatter;
use crate::effects::{Dust, Explode};
use crate::outline::{Outline, line};
use crate::play::CameraMoved;
use bevy::prelude::*;
use lightyear::prelude::Interpolated;
use qf_net::NetPlayer;
use qf_sim::Body;

pub fn plugin(app: &mut App) {
    app.add_systems(Update, dress.run_if(resource_exists::<Art>))
        .add_systems(PostUpdate, animate.after(CameraMoved).before(TransformSystems::Propagate));
}

#[derive(Component)]
struct Beast {
    legs: [Entity; 2],
    arms: Option<[Entity; 2]>,
    /// Metres walked, which move the legs.
    stride: f32,
    alive: bool,
    blows: u16,
    /// How far the arms are raised, from 0 to 1, or swung through, below 0.
    raised: f32,
}

/// Models and joints of one kind of monster.
struct Shape {
    parts: &'static [&'static str],
    leg: &'static str,
    hip: Vec3,
    arm: Option<(&'static str, Vec3)>,
    glow: LinearRgba,
    light: f32,
}

fn shape(body: Body) -> Shape {
    match body {
        Body::Ghoul => Shape {
            parts: &["ghoul_body"],
            leg: "ghoul_leg",
            hip: Vec3::new(0.09, -0.06, 0.08),
            arm: Some(("ghoul_arm", Vec3::new(0.22, 0.42, -0.12))),
            glow: LinearRgba::rgb(3.0, 13.0, 1.2),
            light: 30_000.0,
        },
        Body::Brute => Shape {
            parts: &["brute_body"],
            leg: "brute_leg",
            hip: Vec3::new(0.24, -0.4, 0.0),
            arm: Some(("brute_arm", Vec3::new(0.72, 0.66, -0.04))),
            glow: LinearRgba::rgb(30.0, 7.0, 1.0),
            light: 260_000.0,
        },
        Body::Human | Body::Gunner => Shape {
            parts: &["figure_body", "figure_coat", "cultist_mask"],
            leg: "figure_leg",
            hip: Vec3::new(0.1, -0.03, 0.0),
            arm: None,
            glow: LinearRgba::rgb(16.0, 0.7, 0.5),
            light: 60_000.0,
        },
    }
}

fn dress(
    mut commands: Commands,
    art: Res<Art>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut outlines: ResMut<Assets<Outline>>,
    mut accents: Local<[Option<(Handle<StandardMaterial>, Handle<Outline>)>; 4]>,
    monsters: Query<(Entity, &NetPlayer), (With<Interpolated>, Without<Beast>)>,
) {
    for (entity, monster) in &monsters {
        let body = monster.0.body;
        if !body.is_monster() {
            continue;
        }
        let shape = shape(body);
        let (accent, outline) = accents[body as usize].get_or_insert_with(|| {
            let accent = materials.add(StandardMaterial {
                base_color: Color::BLACK,
                emissive: shape.glow,
                ..default()
            });
            (accent, outlines.add(Outline::new(shape.glow)))
        });
        let swaps = [("mantle", "banner"), ("glow", "glow_red")];
        let mut spawn = |name: &str, at: Vec3| {
            let at = Transform::from_translation(at);
            let part = art.spawn_with(&mut commands, name, at, &swaps, Some(accent));
            if let Some(shell) = art.shell(name) {
                commands.entity(part).with_child(line(shell, outline));
            }
            part
        };
        let mut parts: Vec<Entity> = shape.parts.iter().map(|n| spawn(n, Vec3::ZERO)).collect();
        let mirror = |v: Vec3, i: usize| if i == 0 { v * Vec3::new(-1.0, 1.0, 1.0) } else { v };
        let legs = [0, 1].map(|i| spawn(shape.leg, mirror(shape.hip, i)));
        let arms = shape.arm.map(|(name, at)| [0, 1].map(|i| spawn(name, mirror(at, i))));
        if body == Body::Gunner {
            parts.push(spawn("nailgun", Vec3::new(0.16, 0.18, -0.22)));
        }
        parts.extend(legs);
        parts.extend(arms.into_iter().flatten());
        let light = PointLight {
            color: Color::from(shape.glow * (1.0 / shape.glow.max_channel())),
            intensity: shape.light,
            range: 6.0,
            ..default()
        };
        parts.push(commands.spawn((light, Transform::from_xyz(0.0, 0.3, -1.1))).id());
        if monster.0.alive() {
            commands.trigger(Dust(monster.0.pos));
            match body {
                Body::Ghoul => commands.trigger(Play::at("screech", monster.0.pos, 0.35)),
                Body::Brute => commands.trigger(Play::at("roar", monster.0.pos, 1.0)),
                _ => {}
            }
        }
        commands
            .entity(entity)
            .insert((
                Beast {
                    legs,
                    arms,
                    stride: 0.0,
                    alive: monster.0.alive(),
                    blows: monster.0.shot_count,
                    raised: 0.0,
                },
                Transform::from_translation(monster.0.pos),
                Visibility::default(),
            ))
            .add_children(&parts);
    }
}

trait MaxChannel {
    fn max_channel(&self) -> f32;
}

impl MaxChannel for LinearRgba {
    fn max_channel(&self) -> f32 {
        self.red.max(self.green).max(self.blue)
    }
}

fn animate(
    time: Res<Time>,
    mut commands: Commands,
    mut monsters: Query<(&NetPlayer, &mut Beast, &mut Transform, &mut Visibility)>,
    mut parts: Query<&mut Transform, Without<Beast>>,
) {
    let dt = time.delta_secs();
    for (monster, mut beast, mut transform, mut visibility) in &mut monsters {
        let p = &monster.0;
        if beast.alive && !p.alive() {
            // It bursts into scrap.
            let big = p.body == Body::Brute;
            commands.trigger(Scatter { pos: p.pos, count: if big { 34 } else { 12 } });
            commands.trigger(Dust(p.pos));
            commands.trigger(Explode { pos: p.pos, big });
            commands.trigger(Play::at("wreckage", p.pos, if big { 1.0 } else { 0.6 }));
        }
        beast.alive = p.alive();
        let shown = if p.alive() { Visibility::Visible } else { Visibility::Hidden };
        visibility.set_if_neq(shown);

        let facing = Quat::from_rotation_y(p.yaw);
        let local = facing.inverse() * p.vel;
        let lean = (local * 0.012).clamp_length_max(0.2);
        transform.translation = p.pos;
        transform.rotation =
            facing * Quat::from_rotation_x(lean.z) * Quat::from_rotation_z(-lean.x);

        beast.stride += p.speed() * dt;
        let heavy = p.body == Body::Brute;
        let pace = beast.stride * if heavy { 1.5 } else { 1.9 };
        let effort = (p.speed() / p.body.stats().speed).min(1.0);
        if heavy {
            // It sways and stamps.
            transform.translation.y += pace.sin().abs() * 0.07 * effort;
            transform.rotate_local_z(pace.cos() * 0.05 * effort);
        }
        for (i, leg) in beast.legs.into_iter().enumerate() {
            let Ok((mut leg, side)) = parts.get_mut(leg).map(|l| (l, 1.0 - 2.0 * i as f32)) else {
                continue;
            };
            let swing =
                if p.grounded { pace.sin() * side * 0.7 * effort } else { side * 0.45 + 0.1 };
            let along = Vec3::new(local.x, 0.0, local.z).normalize_or(Vec3::NEG_Z);
            leg.rotation = Quat::from_axis_angle(Vec3::new(-along.z, 0.0, along.x), swing);
        }

        let Some(arms) = beast.arms else { continue };
        if beast.blows != p.shot_count {
            beast.blows = p.shot_count;
            let (sound, volume) = if heavy { ("roar", 0.7) } else { ("swipe", 0.7) };
            commands.trigger(Play::at(sound, p.pos, volume));
        }
        // Up while winding up, down through the blow, then back to rest.
        let (goal, speed) = if p.winding_up() {
            (1.0, 9.0)
        } else if p.cooldown > 0 && beast.raised > -0.3 {
            (-0.45, 22.0)
        } else {
            (0.0, 4.0)
        };
        beast.raised += (goal - beast.raised) * (1.0 - (-speed * dt).exp());
        for (i, arm) in arms.into_iter().enumerate() {
            let Ok(mut arm) = parts.get_mut(arm) else { continue };
            let side = 1.0 - 2.0 * i as f32;
            // Ghouls run with their claws forward.
            let rest = if heavy { 0.15 } else { 0.75 };
            let swing = -pace.sin() * side * 0.3 * effort;
            let lift = rest + swing + beast.raised * if heavy { 2.7 } else { 1.7 };
            arm.rotation = Quat::from_rotation_z(-side * 0.12) * Quat::from_rotation_x(lift);
        }
    }
}
