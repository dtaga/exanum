//! The night sky over the city, and the rain.

use crate::play::Eyes;
use crate::world::HAZE;
use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::NoFrustumCulling;
use bevy::light::{GeneratedEnvironmentMapLight, NotShadowCaster, NotShadowReceiver, Skybox};
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use bevy::render::render_resource::{
    AsBindGroup, Extent3d, TextureDimension, TextureFormat, TextureViewDescriptor,
    TextureViewDimension,
};
use bevy::shader::ShaderRef;
use qf_net::Arena;
use qf_sim::{Level, Rng};

pub fn plugin(app: &mut App) {
    app.add_plugins(MaterialPlugin::<Rain>::default())
        .add_systems(PostStartup, make_sky)
        .add_systems(Startup, make_rain)
        .add_systems(Update, update_roofs);
}

fn hash(x: i32, y: i32) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x9E37_79B1) ^ (y as u32).wrapping_mul(0x85EB_CA77);
    h = (h ^ (h >> 15)).wrapping_mul(0x2C1B_3C6D);
    h = (h ^ (h >> 12)).wrapping_mul(0x297A_2D39);
    (h ^ (h >> 15)) as f32 / u32::MAX as f32
}

fn noise(p: Vec2) -> f32 {
    let (cell, f) = (p.floor(), p - p.floor());
    let f = f * f * (Vec2::splat(3.0) - 2.0 * f);
    let (x, y) = (cell.x as i32, cell.y as i32);
    let low = hash(x, y).lerp(hash(x + 1, y), f.x);
    let high = hash(x, y + 1).lerp(hash(x + 1, y + 1), f.x);
    low.lerp(high, f.y)
}

/// Low clouds, lit from below by the city.
fn sky_color(dir: Vec3) -> Vec3 {
    let haze = Vec3::from(HAZE);
    if dir.y <= 0.0 {
        return haze * (1.0 + dir.y * 0.7);
    }
    let on_clouds = Vec2::new(dir.x, dir.z) / (dir.y + 0.16) * 2.2;
    let mut cloud = 0.0;
    for octave in 0..5 {
        let scale = 2f32.powi(octave);
        cloud += noise(on_clouds * scale + Vec2::splat(octave as f32 * 17.0)) / scale;
    }
    let cloud = ((cloud / 1.94 - 0.36) * 2.6).clamp(0.0, 1.0);
    let around = dir.x.atan2(dir.z);
    let amber = ((around - 0.8).cos() * 0.5 + 0.5).powi(3);
    let violet = ((around - 3.6).cos() * 0.5 + 0.5).powi(3);
    let glow = Vec3::new(0.16, 0.062, 0.022) * amber + Vec3::new(0.07, 0.022, 0.11) * violet;
    let night = Vec3::new(0.008, 0.012, 0.022);
    let lit = Vec3::new(0.045, 0.058, 0.08) + glow * (1.0 - dir.y).powi(2);
    let above = night.lerp(lit, cloud);
    haze.lerp(above, (dir.y * 4.5).clamp(0.0, 1.0)) + glow * (1.0 - dir.y).powi(9) * 0.35
}

fn make_sky(
    mut commands: Commands,
    mut images: ResMut<Assets<Image>>,
    eyes: Single<Entity, With<Eyes>>,
) {
    const SIZE: u32 = 256;
    let mut data = Vec::with_capacity((SIZE * SIZE * 6 * 8) as usize);
    for face in 0..6 {
        for y in 0..SIZE {
            for x in 0..SIZE {
                let u = (x as f32 + 0.5) / SIZE as f32 * 2.0 - 1.0;
                let v = (y as f32 + 0.5) / SIZE as f32 * 2.0 - 1.0;
                let dir = match face {
                    0 => Vec3::new(1.0, -v, -u),
                    1 => Vec3::new(-1.0, -v, u),
                    2 => Vec3::new(u, 1.0, v),
                    3 => Vec3::new(u, -1.0, -v),
                    4 => Vec3::new(u, -v, 1.0),
                    _ => Vec3::new(-u, -v, -1.0),
                };
                let color = sky_color(dir.normalize());
                for value in [color.x, color.y, color.z, 1.0] {
                    data.extend(half_float(value).to_le_bytes());
                }
            }
        }
    }
    let size = Extent3d { width: SIZE, height: SIZE, depth_or_array_layers: 6 };
    let mut image = Image::new(
        size,
        TextureDimension::D2,
        data,
        TextureFormat::Rgba16Float,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.texture_view_descriptor =
        Some(TextureViewDescriptor { dimension: Some(TextureViewDimension::Cube), ..default() });
    let image = images.add(image);
    // The camera's exposure turns 1000 into white.
    commands.entity(*eyes).insert((
        Skybox { image: Some(image.clone()), brightness: 1000.0, ..default() },
        GeneratedEnvironmentMapLight { environment_map: image, intensity: 1400.0, ..default() },
    ));
}

/// A number from 0 to 1 as a 16-bit float.
fn half_float(value: f32) -> u16 {
    if value < 6.2e-5 {
        return 0;
    }
    let bits = value.to_bits();
    (((bits >> 23) as i32 - 112) as u16) << 10 | (bits >> 13 & 0x3FF) as u16
}

#[derive(Asset, TypePath, AsBindGroup, Clone)]
struct Rain {
    #[texture(0, sample_type = "float", filterable = false, visibility(vertex))]
    roofs: Handle<Image>,
}

impl Material for Rain {
    fn vertex_shader() -> ShaderRef {
        "rain.wesl".into()
    }

    fn fragment_shader() -> ShaderRef {
        "rain.wesl".into()
    }

    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Blend
    }

    fn enable_prepass() -> bool {
        false
    }

    fn enable_shadows() -> bool {
        false
    }

    fn specialize(
        _: &bevy::pbr::MaterialPipeline,
        descriptor: &mut bevy::render::render_resource::RenderPipelineDescriptor,
        _: &bevy::mesh::MeshVertexBufferLayoutRef,
        _: bevy::pbr::MaterialPipelineKey<Self>,
    ) -> Result<(), bevy::render::render_resource::SpecializedMeshPipelineError> {
        descriptor.primitive.cull_mode = None;
        Ok(())
    }
}

/// The height of the highest thing under every spot, which is where rain stops.
fn roof_map(level: &Level) -> Image {
    // Four cells to the metre over the 84 metres of the district.
    const CELLS: usize = 336;
    let mut heights = vec![0f32; CELLS * CELLS];
    for solid in level.standing() {
        let cell = |v: f32| (((v + 42.0) * 4.0).round().max(0.0) as usize).min(CELLS);
        for z in cell(solid.min.z)..cell(solid.max.z) {
            for x in cell(solid.min.x)..cell(solid.max.x) {
                let h = &mut heights[z * CELLS + x];
                *h = h.max(solid.max.y);
            }
        }
    }
    Image::new(
        Extent3d { width: CELLS as u32, height: CELLS as u32, depth_or_array_layers: 1 },
        TextureDimension::D2,
        heights.iter().flat_map(|h| h.to_le_bytes()).collect(),
        TextureFormat::R32Float,
        RenderAssetUsages::RENDER_WORLD,
    )
}

/// Rain falls through a bridge that is no longer there.
fn update_roofs(
    arena: Res<Arena>,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<Rain>>,
    mut known: Local<u32>,
) {
    if arena.broken == *known {
        return;
    }
    *known = arena.broken;
    let roofs = images.add(roof_map(&arena));
    for (_, rain) in materials.iter_mut() {
        rain.roofs = roofs.clone();
    }
}

fn make_rain(
    mut commands: Commands,
    arena: Res<Arena>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<Rain>>,
) {
    let roofs = images.add(roof_map(&arena));

    // Each drop is four corners that share a random seed; the shader does the rest.
    let mut rng = Rng::new(4);
    let (mut seeds, mut kinds, mut corners, mut indices) = (vec![], vec![], vec![], vec![]);
    for i in 0..9000u32 {
        let ring = i >= 7000;
        let seed = [rng.range(0.0, 1.0), rng.range(0.0, 1.0), rng.range(0.0, 1.0)];
        let low = if ring { -1.0 } else { 0.0 };
        for corner in [[-1.0, low], [1.0, low], [1.0, 1.0], [-1.0, 1.0]] {
            seeds.push(seed);
            kinds.push([if ring { 1.0 } else { 0.0 }, 0.0, 0.0]);
            corners.push(corner);
        }
        indices.extend([0, 1, 2, 0, 2, 3].map(|k| i * 4 + k));
    }
    let mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD)
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, seeds)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, kinds)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, corners)
        .with_inserted_indices(Indices::U32(indices));
    commands.spawn((
        Mesh3d(meshes.add(mesh)),
        MeshMaterial3d(materials.add(Rain { roofs })),
        NoFrustumCulling,
        NotShadowCaster,
        NotShadowReceiver,
    ));
}

#[cfg(test)]
mod tests {
    use super::{half_float, sky_color};
    use bevy::prelude::Vec3;

    #[test]
    fn half_floats() {
        assert_eq!(half_float(0.0), 0);
        assert_eq!(half_float(1.0), 0x3C00);
        assert_eq!(half_float(0.5), 0x3800);
        assert_eq!(half_float(0.75), 0x3A00);
    }

    #[test]
    fn the_sky_is_dark_and_never_negative() {
        for i in 0..500 {
            let a = i as f32;
            let dir = Vec3::new(a.sin(), (a * 0.37).cos(), (a * 1.3).cos()).normalize();
            let c = sky_color(dir);
            assert!(c.min_element() >= 0.0 && c.max_element() < 0.5, "{dir} gives {c}");
        }
    }
}
