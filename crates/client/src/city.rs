//! Dresses the plain boxes of the level as a gothic city under neon.
//!
//! Nothing here can be bumped into: pieces either cover a box of the level closely or
//! hang out of reach.

use crate::art::Art;
use bevy::asset::RenderAssetUsages;
use bevy::light::NotShadowCaster;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use qf_net::Arena;
use qf_sim::{Rng, Solid, Surface};
use std::f32::consts::{FRAC_PI_2, PI};

pub fn plugin(app: &mut App) {
    app.add_systems(
        Update,
        ((build_boxes, build_city, build_skyline).run_if(resource_added::<Art>), fly, flicker),
    );
}

/// The top of a box, or its other sides, with texture coordinates in units of four metres.
pub fn box_mesh(lo: Vec3, hi: Vec3, top: bool) -> Mesh {
    let (mut positions, mut normals, mut uvs, mut tangents) = (vec![], vec![], vec![], vec![]);
    let mut indices = vec![];
    for axis in 0..3 {
        let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
        for side in [-1.0f32, 1.0] {
            if (axis == 1 && side > 0.0) != top {
                continue;
            }
            let base = positions.len() as u32;
            for (a, b) in [(0, 0), (1, 0), (1, 1), (0, 1)] {
                let mut p = Vec3::ZERO;
                p[axis] = if side > 0.0 { hi[axis] } else { lo[axis] };
                p[u] = if a == 1 { hi[u] } else { lo[u] };
                p[v] = if b == 1 { hi[v] } else { lo[v] };
                let mut n = Vec3::ZERO;
                n[axis] = side;
                positions.push(p.to_array());
                normals.push(n.to_array());
                // The picture's right, and which way its up goes from there.
                let (uv, right) = match axis {
                    0 => (Vec2::new(-p.z * side, -p.y), Vec3::NEG_Z * side),
                    1 => (Vec2::new(p.x, p.z * side), Vec3::X),
                    _ => (Vec2::new(p.x * side, -p.y), Vec3::X * side),
                };
                uvs.push((uv / 4.0).to_array());
                tangents.push([right.x, right.y, right.z, 1.0]);
            }
            let order = if side > 0.0 { [0, 1, 2, 0, 2, 3] } else { [0, 2, 1, 0, 3, 2] };
            indices.extend(order.map(|i| base + i));
        }
    }
    Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD)
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uvs)
        .with_inserted_attribute(Mesh::ATTRIBUTE_TANGENT, tangents)
        .with_inserted_indices(Indices::U32(indices))
}

fn spawn_box(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    art: &Art,
    lo: Vec3,
    hi: Vec3,
    [top, sides]: [&str; 2],
) {
    for (is_top, material) in [(true, top), (false, sides)] {
        commands.spawn((
            Mesh3d(meshes.add(box_mesh(lo, hi, is_top))),
            MeshMaterial3d(art.material(material)),
        ));
    }
}

fn build_boxes(
    mut commands: Commands,
    arena: Res<Arena>,
    art: Res<Art>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    for &Solid { min, max, surface, piece } in &arena.solids {
        if piece.is_some() {
            // Drawn with its different states in `breakage`.
            continue;
        }
        let size = max - min;
        let look = match surface {
            // The houses around the district stand here instead.
            Surface::Boundary => continue,
            Surface::Pillar if size.y > 4.0 => {
                let name = if size.y > 6.0 { "pillar_tall" } else { "pillar_low" };
                let foot = Vec3::new((min.x + max.x) / 2.0, min.y, (min.z + max.z) / 2.0);
                art.spawn(&mut commands, name, Transform::from_translation(foot), &[]);
                continue;
            }
            Surface::Floor => ["street", "stone"],
            Surface::Roof | Surface::House => ["slate", "stone"],
            Surface::Crate => ["wood", "wood"],
            Surface::Wall | Surface::Pillar | Surface::Trim => ["stone", "stone"],
            Surface::Platform | Surface::Stairs | Surface::Bridge => ["paving", "stone"],
        };
        spawn_box(&mut commands, &mut meshes, &art, min, max, look);
        // Iron bands hold the crates together.
        if surface == Surface::Crate {
            let out = Vec3::new(0.025, 0.012, 0.025);
            for at in [0.12, 0.82] {
                let y = min.y + size.y * at;
                let lo = Vec3::new(min.x, y, min.z) - out;
                let hi = Vec3::new(max.x, y + 0.1, max.z) + out;
                spawn_box(&mut commands, &mut meshes, &art, lo, hi, ["band", "band"]);
            }
        }
        // A cornice under the edge of every roof.
        if surface == Surface::House {
            for (h, out) in [(0.16, 0.2), (0.34, 0.1)] {
                let lo = Vec3::new(min.x - out, max.y - h - 0.02, min.z - out);
                let hi = Vec3::new(max.x + out, max.y - h + 0.14, max.z + out);
                spawn_box(&mut commands, &mut meshes, &art, lo, hi, ["stone", "stone"]);
            }
        }
    }
}

/// The colours of one half of the district, so that players know where they are.
struct Half {
    turned: bool,
    neon: &'static str,
    trim: &'static str,
    light: Color,
    second: Color,
}

const HALVES: [Half; 2] = [
    Half {
        turned: false,
        neon: "neon_amber",
        trim: "neon_teal",
        light: Color::srgb(1.0, 0.52, 0.15),
        second: Color::srgb(0.1, 0.85, 1.0),
    },
    Half {
        turned: true,
        neon: "neon_crimson",
        trim: "neon_violet",
        light: Color::srgb(1.0, 0.12, 0.25),
        second: Color::srgb(0.55, 0.2, 1.0),
    },
];

/// Light that wavers, as a failing neon tube does.
#[derive(Component)]
struct Flicker(f32);

const EAST: f32 = FRAC_PI_2;
const WEST: f32 = -FRAC_PI_2;
const SOUTH: f32 = 0.0;
const NORTH: f32 = PI;

fn build_city(mut commands: Commands, art: Res<Art>, mut meshes: ResMut<Assets<Mesh>>) {
    let commands = &mut commands;
    // Large worn slabs in the nave.
    let (lo, hi) = (Vec3::new(-9.0, -0.1, -20.0), Vec3::new(9.0, 0.012, 20.0));
    spawn_box(commands, &mut meshes, &art, lo, hi, ["paving", "stone"]);

    for half in &HALVES {
        let around = Quat::from_rotation_y(if half.turned { PI } else { 0.0 });
        let at = |x: f32, y: f32, z: f32, yaw: f32| Transform {
            translation: around * Vec3::new(x, y, z),
            rotation: around * Quat::from_rotation_y(yaw),
            ..default()
        };
        let colors = [("neon", half.neon), ("trim_neon", half.trim)];
        let dark = [("glass", "glass_dark")];
        let mut piece = |name: &str, x: f32, y: f32, z: f32, yaw: f32| {
            art.spawn(commands, name, at(x, y, z, yaw), &colors)
        };

        // The cathedral's front: door, rose window in the gable, tall windows, towers.
        piece("portal", 0.0, 0.0, 20.0, SOUTH);
        piece("portal", 0.0, 0.0, 19.0, NORTH);
        piece("rose", 0.0, 15.4, 20.0, SOUTH);
        piece("rose", 0.0, 15.4, 19.0, NORTH);
        // Its counterpart on the left is real glass that can be broken.
        piece("window_tall", 7.5, 5.6, 20.0, SOUTH);
        for x in [-6.3, 6.3] {
            piece("statue", x, 0.0, 20.75, NORTH);
        }
        for x in [-8.0, 8.0] {
            for (dx, dz, yaw) in
                [(0.0, 2.0, SOUTH), (0.0, -2.0, NORTH), (2.0, 0.0, EAST), (-2.0, 0.0, WEST)]
            {
                piece("window_tall", x + dx, 16.6, 18.0 + dz, yaw);
            }
            for (dx, dz) in [(-1.75, -1.75), (1.75, -1.75), (-1.75, 1.75), (1.75, 1.75)] {
                piece("pinnacle", x + dx, 25.0, 18.0 + dz, SOUTH);
            }
        }
        for x in [-8.0, 8.0] {
            let spire = at(x, 21.0, 18.0, SOUTH).with_scale(Vec3::new(4.3, 4.0, 4.3));
            art.spawn(commands, "pinnacle", spire, &[]);
        }
        let mut piece = |name: &str, x: f32, y: f32, z: f32, yaw: f32| {
            art.spawn(commands, name, at(x, y, z, yaw), &colors)
        };
        for x in [-3.6, 3.6] {
            piece("pinnacle", x, 18.5, 19.5, SOUTH);
        }
        for (x, yaw) in [(6.0, EAST - 0.8), (10.0, EAST), (-10.0, WEST)] {
            piece("gargoyle", x, 11.7, if x == 6.0 { 20.2 } else { 17.0 }, yaw.min(EAST));
        }

        // Its long side.
        piece("portal_small", 10.0, 0.0, 0.0, EAST);
        piece("portal_small", 9.0, 0.0, 0.0, WEST);
        piece("portal_gallery", 10.0, 5.0, -7.5, EAST);
        for z in [11.0, 15.5, -17.0] {
            piece("window_tall", 10.0, 5.6, z, EAST);
            piece("window_tall", 9.0, 5.6, z, WEST);
        }
        for z in [8.75, 13.25, -11.0, -15.0] {
            piece("gargoyle", 10.0, 11.7, z, EAST);
        }
        for z in [-14.0, -7.0, 7.0, 14.0] {
            piece("rib", 0.0, 0.0, z, SOUTH);
        }

        // Houses. Dark windows make the lit ones look inhabited.
        let mut rng = Rng::new(9);
        let mut windows = |name: &str, x: f32, y: f32, z: f32, yaw: f32| {
            let swaps = if rng.range(0.0, 1.0) < 0.45 { &dark[..] } else { &[] };
            art.spawn(commands, name, at(x, y, z, yaw), swaps);
        };
        for z in [-11.0, -4.6, -2.4] {
            windows("window_small", 20.0, 1.5, z, WEST);
        }
        for x in [21.4, 23.6] {
            windows("window_small", x, 1.7, 12.0, SOUTH);
            windows("window_small", x, 1.7, -12.0, NORTH);
        }
        for x in [32.0, 35.0, 38.0] {
            windows("window_tall", x, 2.0, 12.0, SOUTH);
            windows("window_tall", x, 2.0, -12.0, NORTH);
        }
        for z in [-10.0, -7.0, -4.0, 3.0, 5.0, 10.5] {
            windows("window_small", 30.0, 6.0, z, WEST);
        }
        for x in [25.6, 28.2, 30.8, 33.4, 36.0, 38.6] {
            windows("window_small", x, 1.2, 24.0, NORTH);
            windows("window_small", x, 4.0, 24.0, NORTH);
        }
        for z in [25.6, 28.2, 38.4] {
            windows("window_small", 24.0, 1.2, z, WEST);
            windows("window_small", 24.0, 4.0, z, WEST);
        }

        // The houses that close off the district.
        for i in 0..12 {
            let along = -38.5 + 7.0 * i as f32;
            let name = if i % 2 == 0 { "facade_a" } else { "facade_b" };
            let other = if i % 2 == 0 { "facade_b" } else { "facade_a" };
            windows(name, along, 0.0, 40.0, NORTH);
            windows(other, 40.0, 0.0, along, WEST);
        }

        let mut piece = |name: &str, x: f32, y: f32, z: f32, yaw: f32| {
            art.spawn(commands, name, at(x, y, z, yaw), &colors)
        };
        // Signs, with the light they throw on the street.
        for (name, x, y, z, yaw) in [
            ("sign_0", 24.6, 7.9, 23.6, NORTH),
            ("sign_1", 39.4, 7.0, 17.5, WEST),
            ("sign_2", 30.0, 9.0, -11.0, WEST),
            ("sign_wide", 32.0, 8.4, 23.9, NORTH),
            ("sign_wide", -14.0, 6.6, 39.5, NORTH),
            ("sign_1", 10.5, 6.4, 39.4, NORTH),
            ("sign_2", -31.5, 6.2, 39.4, NORTH),
            ("sign_0", 39.4, 8.4, -18.0, WEST),
            ("emblem_eye", 0.0, 12.6, 39.5, NORTH),
            ("emblem_arch", 27.0, 3.3, -12.1, NORTH),
            ("emblem_arch", 39.4, 11.2, 0.0, WEST),
            ("banner", -4.4, 9.6, 6.1, NORTH),
            ("banner", 4.4, 9.6, 6.1, NORTH),
            ("banner", -4.4, 9.6, 13.1, NORTH),
            ("banner", 4.4, 9.6, 13.1, NORTH),
            ("banner", 20.0, 4.6, -10.0, WEST),
            ("cable", 15.0, 7.4, 14.0, SOUTH),
            ("cable", 15.0, 8.2, 5.0, SOUTH),
            ("cable", 15.0, 7.6, -13.0, SOUTH),
            ("cable", 0.0, 9.0, 27.0, EAST + 0.4),
            ("lantern", 3.9, 3.3, 20.0, SOUTH),
            ("lantern", -3.9, 3.3, 20.0, SOUTH),
            ("lantern", 10.0, 3.0, 4.4, EAST),
            ("lantern", 10.0, 3.0, -4.4, EAST),
            ("lantern", 20.0, 3.4, -5.6, WEST),
            ("lantern", 24.0, 3.6, 37.0, WEST),
            ("lantern", 30.0, 7.6, 1.6, WEST),
            // In the tunnel under the terrace.
            ("lantern", 28.5, 2.2, 0.0, WEST),
            ("lantern", 25.5, 2.2, 6.0, EAST),
            ("lantern", 25.5, 2.2, -6.0, EAST),
            ("brazier", 8.2, 0.0, 5.2, SOUTH),
            ("brazier", -8.2, 0.0, 10.2, SOUTH),
        ] {
            piece(name, x, y, z, yaw);
        }
        piece("statue", 0.0, 2.6, 30.0, NORTH);

        let warm = Color::srgb(1.0, 0.6, 0.26);
        for (x, y, z, color, strength, range) in [
            // Signs.
            (24.0, 9.5, 22.4, half.light, 1_900_000.0, 18.0),
            (37.8, 9.0, 17.5, half.second, 1_900_000.0, 18.0),
            (28.6, 11.0, -11.0, half.light, 1_200_000.0, 15.0),
            (32.0, 6.6, 21.6, half.second, 1_600_000.0, 16.0),
            (-14.0, 5.4, 37.2, half.light, 2_500_000.0, 20.0),
            (10.5, 8.0, 37.4, half.second, 2_500_000.0, 20.0),
            (-31.5, 7.0, 37.2, half.light, 800_000.0, 14.0),
            (0.0, 11.5, 37.0, half.light, 1_900_000.0, 24.0),
            (25.0, 3.2, -13.6, half.second, 1_000_000.0, 13.0),
            // Lanterns and fires.
            (3.9, 3.2, 21.2, warm, 260_000.0, 10.0),
            (-3.9, 3.2, 21.2, warm, 260_000.0, 10.0),
            (11.0, 2.9, 4.4, warm, 220_000.0, 9.0),
            (11.0, 2.9, -4.4, warm, 220_000.0, 9.0),
            (18.8, 3.3, -5.6, warm, 220_000.0, 9.0),
            (22.8, 3.5, 37.0, warm, 220_000.0, 9.0),
            (8.0, 1.6, 5.2, warm, 180_000.0, 9.0),
            (-8.0, 1.6, 10.2, warm, 180_000.0, 9.0),
            (-32.0, 3.6, 30.0, warm, 320_000.0, 13.0),
            (27.0, 2.2, 0.0, half.light, 350_000.0, 11.0),
            // Coloured light falling through the windows.
            (0.0, 9.0, 11.0, half.light, 1_300_000.0, 19.0),
            (7.0, 8.2, -14.0, half.second, 300_000.0, 11.0),
            (0.0, 15.4, 22.4, warm, 520_000.0, 13.0),
        ] {
            commands.spawn((
                PointLight { color, intensity: strength, range, ..default() },
                at(x, y, z, 0.0),
            ));
        }
        commands.spawn((
            PointLight { color: half.light, intensity: 1_400_000.0, range: 14.0, ..default() },
            Flicker(1_400_000.0),
            at(15.0, 7.0, 26.0, 0.0),
        ));
    }
}

/// Lights that cross the sky between the towers.
#[derive(Component)]
struct Craft {
    from: Vec3,
    to: Vec3,
    speed: f32,
    offset: f32,
}

fn build_skyline(mut commands: Commands, art: Res<Art>, mut meshes: ResMut<Assets<Mesh>>) {
    let mut rng = Rng::new(21);
    for ring in 0..2 {
        let count = [15, 20][ring];
        for i in 0..count {
            let angle = (i as f32 + rng.range(-0.3, 0.3)) / count as f32 * PI * 2.0;
            let far = [92.0, 168.0][ring] + rng.range(-8.0, 14.0);
            let name = ["tower_0", "tower_1", "tower_2"][(i * 7 + ring) % 3];
            let at = Transform::from_xyz(angle.sin() * far, -4.0, angle.cos() * far)
                .with_rotation(Quat::from_rotation_y(angle + rng.range(-0.4, 0.4)))
                .with_scale(Vec3::new(1.0, rng.range(0.62, 1.25), 1.0));
            art.spawn(&mut commands, name, at, &[]);
        }
    }
    let hull = meshes.add(Cuboid::new(1.1, 0.35, 2.6));
    for i in 0..36 {
        let lane = i % 4;
        let turn = Quat::from_rotation_y(lane as f32 * 0.8 + 0.3);
        let height = 44.0 + lane as f32 * 13.0 + rng.range(-1.5, 1.5);
        let aside = [58.0, -66.0, 74.0, -60.0][lane];
        let toward = if i % 8 < 4 { 1.0 } else { -1.0 };
        let end = |s: f32| turn * Vec3::new(aside + toward * 3.0, height, s * toward * 260.0);
        let glow = ["neon_amber", "beacon", "neon_teal"][i % 3];
        commands.spawn((
            Craft {
                from: end(-1.0),
                to: end(1.0),
                speed: rng.range(16.0, 24.0),
                offset: rng.range(0.0, 520.0),
            },
            Mesh3d(hull.clone()),
            MeshMaterial3d(art.material(glow)),
            NotShadowCaster,
            Transform::default().looking_to(end(1.0) - end(-1.0), Vec3::Y),
        ));
    }
}

fn fly(time: Res<Time>, mut craft: Query<(&Craft, &mut Transform)>) {
    for (craft, mut transform) in &mut craft {
        let length = craft.from.distance(craft.to);
        let along = (time.elapsed_secs() * craft.speed + craft.offset) % length;
        transform.translation = craft.from.lerp(craft.to, along / length);
    }
}

fn flicker(time: Res<Time>, mut lights: Query<(&Flicker, &mut PointLight)>) {
    let t = time.elapsed_secs();
    let wave = (t * 23.0).sin() * (t * 7.3).sin() + (t * 1.7).sin();
    for (flicker, mut light) in &mut lights {
        light.intensity = flicker.0 * if wave > 1.15 { 0.35 } else { 1.0 };
    }
}
