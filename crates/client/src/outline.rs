//! A glowing line around enemies, because the city is dark and full of lights.
//!
//! Walls hide it like the enemy itself. Friends have none: whoever glows can be shot.

use bevy::asset::RenderAssetUsages;
use bevy::light::{NotShadowCaster, NotShadowReceiver};
use bevy::mesh::{Indices, MeshVertexBufferLayoutRef, PrimitiveTopology, VertexAttributeValues};
use bevy::pbr::{MaterialPipeline, MaterialPipelineKey};
use bevy::prelude::*;
use bevy::render::render_resource::{
    AsBindGroup, Face, RenderPipelineDescriptor, SpecializedMeshPipelineError,
};
use bevy::shader::ShaderRef;
use std::collections::HashMap;

pub fn plugin(app: &mut App) {
    app.add_plugins(MaterialPlugin::<Outline>::default());
}

/// Width of the line for every metre of distance.
const WIDTH: f32 = 0.0032;
/// Bright enough to bloom into an aura.
const LIGHT: f32 = 5.0;

/// How bright every colour has to look at least; white is 1.
const SEEN: f32 = 0.3;

#[derive(Asset, TypePath, AsBindGroup, Clone)]
pub struct Outline {
    /// The last number is the width.
    #[uniform(0)]
    color: Vec4,
}

impl Outline {
    pub fn new(color: LinearRgba) -> Self {
        let color = Vec3::new(color.red, color.green, color.blue);
        let color = color / color.max_element().max(0.01);
        // Blue and violet look dark to the eye: mix in white until they are as easy to see.
        let seen = color.dot(Vec3::new(0.2126, 0.7152, 0.0722));
        let white = ((SEEN - seen) / (1.0 - seen).max(0.01)).max(0.0);
        Self { color: (color.lerp(Vec3::ONE, white) * LIGHT).extend(WIDTH) }
    }
}

impl Material for Outline {
    fn vertex_shader() -> ShaderRef {
        "outline.wesl".into()
    }

    fn fragment_shader() -> ShaderRef {
        "outline.wesl".into()
    }

    fn alpha_mode(&self) -> AlphaMode {
        // Drawn after everything solid; it is not see-through.
        AlphaMode::Blend
    }

    fn enable_prepass() -> bool {
        false
    }

    fn enable_shadows() -> bool {
        false
    }

    fn specialize(
        _: &MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _: &MeshVertexBufferLayoutRef,
        _: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        descriptor.primitive.cull_mode = Some(Face::Front);
        Ok(())
    }
}

/// What to spawn inside a part of the enemy.
pub fn line(shell: Handle<Mesh>, material: &Handle<Outline>) -> impl Bundle {
    (Mesh3d(shell), MeshMaterial3d(material.clone()), NotShadowCaster, NotShadowReceiver)
}

/// Joins the meshes of a model into one whose normals are shared by all corners at the same
/// place, so that it does not tear open at the edges when it grows.
pub fn shell<'a>(parts: impl Iterator<Item = &'a Mesh>) -> Mesh {
    let (mut points, mut normals, mut indices) = (Vec::new(), Vec::new(), Vec::new());
    for part in parts {
        let (
            Some(VertexAttributeValues::Float32x3(at)),
            Some(VertexAttributeValues::Float32x3(out)),
            Some(corners),
        ) = (
            part.attribute(Mesh::ATTRIBUTE_POSITION),
            part.attribute(Mesh::ATTRIBUTE_NORMAL),
            part.indices(),
        )
        else {
            warn!("a model without normals gets no outline");
            continue;
        };
        let start = points.len() as u32;
        points.extend_from_slice(at);
        normals.extend(out.iter().map(|n| Vec3::from(*n)));
        indices.extend(corners.iter().map(|i| start + i as u32));
    }
    // To a tenth of a millimetre.
    let place = |p: &[f32; 3]| p.map(|v| (v * 10_000.0).round() as i32);
    let mut sums: HashMap<[i32; 3], Vec<Vec3>> = HashMap::new();
    for (p, n) in points.iter().zip(&normals) {
        let sides = sums.entry(place(p)).or_default();
        // Each direction counts once, however many triangles share it.
        if !sides.iter().any(|s| s.dot(*n) > 0.99) {
            sides.push(*n);
        }
    }
    let smooth: Vec<[f32; 3]> = points
        .iter()
        .zip(&normals)
        .map(|(p, n)| sums[&place(p)].iter().sum::<Vec3>().normalize_or(*n).into())
        .collect();
    Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD)
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, points)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, smooth)
        .with_inserted_indices(Indices::U32(indices))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_colour_is_easy_to_see() {
        for hue in 0..360 {
            let color = Outline::new(Color::hsl(hue as f32, 0.95, 0.55).to_linear()).color;
            let seen = color.truncate().dot(Vec3::new(0.2126, 0.7152, 0.0722)) / LIGHT;
            assert!(seen > SEEN - 0.001, "hue {hue} looks {seen}");
        }
    }

    #[test]
    fn a_shell_has_no_gaps_at_the_corners() {
        let cube = Cuboid::new(2.0, 2.0, 2.0).mesh().build();
        let shell = shell([&cube].into_iter());
        let read = |id| match shell.attribute(id) {
            Some(VertexAttributeValues::Float32x3(v)) => v.clone(),
            _ => panic!("missing"),
        };
        let (at, out) = (read(Mesh::ATTRIBUTE_POSITION), read(Mesh::ATTRIBUTE_NORMAL));
        assert_eq!(at.len(), 24);
        for (p, n) in at.iter().zip(&out) {
            // Straight out through the corner, whichever side it belongs to.
            assert!(Vec3::from(*n).dot(Vec3::from(*p).normalize()) > 0.999, "{p:?} goes {n:?}");
        }
        assert_eq!(shell.indices().unwrap().len(), 36);
    }
}
