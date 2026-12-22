//! The level, its lighting and its pickups.

use crate::play::Eyes;
use bevy::asset::RenderAssetUsages;
use bevy::camera::Hdr;
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor};
use bevy::light::GlobalAmbientLight;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::post_process::bloom::Bloom;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use qf_net::{Arena, MatchInfo};
use qf_sim::{PickupKind, Rng, Solid, Surface};

pub fn plugin(app: &mut App) {
    app.insert_resource(ClearColor(Color::srgb(0.012, 0.018, 0.03)))
        .insert_resource(GlobalAmbientLight {
            color: Color::srgb(0.55, 0.68, 0.9),
            brightness: 620.0,
            ..default()
        })
        .add_systems(Startup, (camera_and_lights, build_level, place_pickups))
        .add_systems(Update, show_pickups);
}

fn camera_and_lights(mut commands: Commands) {
    commands.spawn((
        Eyes,
        Camera3d::default(),
        Hdr,
        Projection::Perspective(PerspectiveProjection {
            fov: 74f32.to_radians(),
            near: 0.05,
            ..default()
        }),
        Tonemapping::TonyMcMapface,
        Bloom::NATURAL,
        DistanceFog {
            color: Color::srgb(0.02, 0.035, 0.055),
            falloff: FogFalloff::ExponentialSquared { density: 0.011 },
            ..default()
        },
        Transform::default(),
        Visibility::default(),
    ));
    commands.spawn((
        DirectionalLight {
            color: Color::srgb(0.6, 0.75, 1.0),
            illuminance: 3200.0,
            shadow_maps_enabled: true,
            ..default()
        },
        Transform::from_xyz(14.0, 30.0, 9.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));
    let amber = Color::srgb(1.0, 0.5, 0.15);
    let teal = Color::srgb(0.1, 0.85, 0.9);
    for (x, y, z, color) in [
        (26.0, 7.0, 0.0, amber),
        (-26.0, 7.0, 0.0, teal),
        (0.0, 3.5, 24.0, teal),
        (0.0, 3.5, -24.0, amber),
        (0.0, 8.0, 3.0, amber),
        (0.0, 8.0, -3.0, teal),
    ] {
        commands.spawn((
            PointLight { color, intensity: 900_000.0, range: 26.0, ..default() },
            Transform::from_xyz(x, y, z),
        ));
    }
}

/// A box whose texture repeats every two metres, so distances are easy to judge.
fn box_mesh(solid: &Solid) -> Mesh {
    let (lo, hi) = (solid.min, solid.max);
    let (mut positions, mut normals, mut uvs, mut indices) = (vec![], vec![], vec![], vec![]);
    for axis in 0..3 {
        let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
        for side in [-1.0f32, 1.0] {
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
                let uv = match axis {
                    0 => Vec2::new(p.z, -p.y),
                    1 => Vec2::new(p.x, p.z),
                    _ => Vec2::new(p.x, -p.y),
                };
                uvs.push((uv / 2.0).to_array());
            }
            let order = if side > 0.0 { [0, 1, 2, 0, 2, 3] } else { [0, 2, 1, 0, 3, 2] };
            indices.extend(order.map(|i| base + i));
        }
    }
    Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uvs)
        .with_inserted_indices(Indices::U32(indices))
}

/// Worn stone slabs with dark joints.
fn slab_texture() -> Image {
    const SIZE: usize = 128;
    let mut rng = Rng::new(3);
    let mut data = Vec::with_capacity(SIZE * SIZE * 4);
    for y in 0..SIZE {
        for x in 0..SIZE {
            let row = y / 64;
            let shifted = (x + row * 32) % 64;
            let joint = shifted < 2 || y % 64 < 2;
            let base = if joint { 70.0 } else { 205.0 + 18.0 * ((x + row * 32) / 64 % 2) as f32 };
            let value = (base + rng.range(-16.0, 16.0)).clamp(0.0, 255.0) as u8;
            data.extend([value, value, value, 255]);
        }
    }
    let size = Extent3d { width: SIZE as u32, height: SIZE as u32, depth_or_array_layers: 1 };
    let mut image = Image::new(
        size,
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    );
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::Repeat,
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        ..default()
    });
    image
}

fn build_level(
    mut commands: Commands,
    arena: Res<Arena>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
) {
    let texture = images.add(slab_texture());
    let mut stone = |r, g, b, roughness| {
        materials.add(StandardMaterial {
            base_color: Color::srgb(r, g, b),
            base_color_texture: Some(texture.clone()),
            perceptual_roughness: roughness,
            reflectance: 0.35,
            ..default()
        })
    };
    let floor = stone(0.26, 0.28, 0.32, 0.5);
    let wall = stone(0.3, 0.3, 0.35, 0.85);
    let platform = stone(0.42, 0.4, 0.4, 0.75);
    let trim = stone(0.36, 0.27, 0.22, 0.6);
    for solid in &arena.solids {
        let material = match solid.surface {
            Surface::Floor => &floor,
            Surface::Wall => &wall,
            Surface::Platform => &platform,
            Surface::Trim => &trim,
        };
        commands.spawn((Mesh3d(meshes.add(box_mesh(solid))), MeshMaterial3d(material.clone())));
    }
}

#[derive(Component)]
struct PickupView(usize);

fn place_pickups(
    mut commands: Commands,
    arena: Res<Arena>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    for (i, pickup) in arena.pickups.iter().enumerate() {
        let (mesh, color) = match pickup.kind {
            PickupKind::Health => {
                (Mesh::from(Capsule3d::new(0.15, 0.3)), LinearRgba::rgb(0.2, 3.0, 0.8))
            }
            PickupKind::Armor => {
                (Mesh::from(Torus::new(0.14, 0.34)), LinearRgba::rgb(3.5, 2.0, 0.2))
            }
            PickupKind::Shells => {
                (Mesh::from(Cuboid::new(0.45, 0.3, 0.3)), LinearRgba::rgb(3.0, 0.7, 0.2))
            }
            PickupKind::Nails => {
                (Mesh::from(Cuboid::new(0.22, 0.5, 0.22)), LinearRgba::rgb(0.2, 1.8, 3.2))
            }
            PickupKind::Rockets => {
                (Mesh::from(Cone::new(0.2, 0.6)), LinearRgba::rgb(4.0, 0.3, 0.25))
            }
        };
        let material = StandardMaterial {
            base_color: Color::srgb(0.1, 0.1, 0.1),
            emissive: color,
            ..default()
        };
        commands.spawn((
            PickupView(i),
            Mesh3d(meshes.add(mesh)),
            MeshMaterial3d(materials.add(material)),
            Transform::from_translation(pickup.pos),
        ));
    }
}

fn show_pickups(
    time: Res<Time>,
    arena: Res<Arena>,
    info: Query<&MatchInfo>,
    mut views: Query<(&PickupView, &mut Transform, &mut Visibility)>,
) {
    let ready = info.iter().next().map_or(u32::MAX, |i| i.pickups);
    let t = time.elapsed_secs();
    for (view, mut transform, mut visibility) in &mut views {
        let shown = ready >> view.0 & 1 == 1;
        visibility.set_if_neq(if shown { Visibility::Visible } else { Visibility::Hidden });
        let bob = Vec3::Y * (t * 2.0 + view.0 as f32).sin() * 0.08;
        transform.translation = arena.pickups[view.0].pos + bob;
        transform.rotation = Quat::from_rotation_y(t * 1.5);
    }
}
