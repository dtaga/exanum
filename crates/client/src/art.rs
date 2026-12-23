//! Loads the textures, materials and models that everything is built from.
//!
//! The files are made by the scripts in `tools/`.

use crate::outline;
use bevy::asset::{LoadState, RenderAssetUsages};
use bevy::gltf::{Gltf, GltfMesh};
use bevy::image::{
    CompressedImageFormats, ImageAddressMode, ImageFilterMode, ImageSampler,
    ImageSamplerDescriptor, ImageType,
};
use bevy::light::NotShadowCaster;
use bevy::math::Affine2;
use bevy::prelude::*;
use std::collections::HashMap;
use std::path::PathBuf;

pub fn plugin(app: &mut App) {
    app.add_systems(Startup, load).add_systems(Update, finish.run_if(resource_exists::<Loading>));
}

/// The assets lie next to the program when it is shipped, or in the resources of a Mac
/// app, and in the project before that.
pub fn folder() -> String {
    let program = std::env::current_exe().unwrap_or_default();
    let shipped = ["assets", "../Resources/assets"].map(|f| program.with_file_name(f));
    let folder = shipped
        .into_iter()
        .find(|f| f.is_dir())
        .unwrap_or_else(|| PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/assets")));
    folder.to_string_lossy().into_owned()
}

/// Models by name, each with its meshes and the names of their materials.
#[derive(Resource)]
pub struct Art {
    models: HashMap<String, Vec<(Handle<Mesh>, String)>>,
    /// Around the models of which enemies are made.
    shells: HashMap<String, Handle<Mesh>>,
    materials: HashMap<String, Handle<StandardMaterial>>,
}

impl Art {
    pub fn shell(&self, name: &str) -> Option<Handle<Mesh>> {
        self.shells.get(name).cloned()
    }

    pub fn material(&self, name: &str) -> Handle<StandardMaterial> {
        self.materials.get(name).unwrap_or_else(|| panic!("no material {name}")).clone()
    }

    /// Places a model. `swaps` exchange materials, such as `("neon", "neon_teal")`.
    pub fn spawn(
        &self,
        commands: &mut Commands,
        name: &str,
        at: Transform,
        swaps: &[(&str, &str)],
    ) -> Entity {
        self.spawn_with(commands, name, at, swaps, None)
    }

    /// Like [`Art::spawn`], with a material of its own for the parts called "accent".
    pub fn spawn_with(
        &self,
        commands: &mut Commands,
        name: &str,
        at: Transform,
        swaps: &[(&str, &str)],
        accent: Option<&Handle<StandardMaterial>>,
    ) -> Entity {
        let parts = self.models.get(name).unwrap_or_else(|| panic!("no model {name}"));
        commands
            .spawn((at, Visibility::default()))
            .with_children(|model| {
                for (mesh, material) in parts {
                    let to = swaps.iter().find(|s| s.0 == material).map_or(&**material, |s| s.1);
                    let handle = match accent {
                        Some(accent) if material == "accent" => accent.clone(),
                        _ => self.material(to),
                    };
                    let mut part = model.spawn((Mesh3d(mesh.clone()), MeshMaterial3d(handle)));
                    if GLOWING.iter().any(|g| to.starts_with(g)) {
                        part.insert(NotShadowCaster);
                    }
                }
            })
            .id()
    }
}

/// Materials that give light, so they should not throw shadows.
const GLOWING: [&str; 7] = ["neon", "glow", "lamp", "fire", "bolt", "accent", "beacon"];

/// How the names of models begin which can be enemies.
const ENEMIES: [&str; 4] = ["ghoul", "brute", "figure", "cultist"];

#[derive(Resource)]
struct Loading {
    models: Handle<Gltf>,
    materials: HashMap<String, Handle<StandardMaterial>>,
}

/// Reads a picture and adds smaller versions of it, so that distant surfaces do not shimmer.
fn texture(name: &str, srgb: bool) -> Result<Image, String> {
    let path = PathBuf::from(folder()).join("textures").join(format!("{name}.png"));
    let bytes = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::Repeat,
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        mipmap_filter: ImageFilterMode::Linear,
        anisotropy_clamp: 8,
        ..default()
    });
    let mut image = Image::from_buffer(
        &bytes,
        ImageType::Extension("png"),
        CompressedImageFormats::NONE,
        srgb,
        sampler,
        RenderAssetUsages::RENDER_WORLD,
    )
    .map_err(|e| format!("{}: {e}", path.display()))?;
    let (mut w, mut h) = (image.width() as usize, image.height() as usize);
    let mut data = image.data.take().unwrap_or_default();
    // Averages must be taken of light, not of the stored curve; a square is close enough.
    let open = |v: u8| if srgb { (v as u32).pow(2) } else { v as u32 };
    let close = |sum: u32| if srgb { ((sum / 4) as f32).sqrt() as u8 } else { (sum / 4) as u8 };
    let (mut start, mut levels) = (0, 1);
    while w > 1 && h > 1 {
        let (from, next) = (start, data.len());
        for y in 0..h / 2 {
            for x in 0..w / 2 {
                for c in 0..4 {
                    let at = |dx, dy| open(data[from + ((y * 2 + dy) * w + x * 2 + dx) * 4 + c]);
                    data.push(close(at(0, 0) + at(1, 0) + at(0, 1) + at(1, 1)));
                }
            }
        }
        (start, w, h, levels) = (next, w / 2, h / 2, levels + 1);
    }
    image.data = Some(data);
    image.texture_descriptor.mip_level_count = levels;
    Ok(image)
}

fn load(
    mut commands: Commands,
    server: Res<AssetServer>,
    mut images: ResMut<Assets<Image>>,
    mut store: ResMut<Assets<StandardMaterial>>,
    mut exit: MessageWriter<AppExit>,
) {
    const SURFACES: [&str; 7] = ["stone", "street", "slate", "paving", "iron", "wood", "cloth"];
    let mut names: Vec<_> =
        ["stained", "windows", "puff_fire", "puff_smoke"].map(|n| (n.to_string(), true)).into();
    for s in SURFACES {
        names.extend([
            (format!("{s}_color"), true),
            (format!("{s}_normal"), false),
            (format!("{s}_orm"), false),
        ]);
    }
    let loaded: Vec<_> = std::thread::scope(|scope| {
        let work: Vec<_> =
            names.iter().map(|(name, srgb)| scope.spawn(move || texture(name, *srgb))).collect();
        work.into_iter().map(|w| w.join().expect("reading a texture")).collect()
    });
    let mut textures = HashMap::new();
    for ((name, _), image) in names.into_iter().zip(loaded) {
        match image {
            Ok(image) => textures.insert(name, images.add(image)),
            Err(e) => {
                error!("The game's files are incomplete. {e}");
                exit.write(AppExit::error());
                return;
            }
        };
    }

    let mut materials = HashMap::new();
    let mut add = |name: &str, material: StandardMaterial| {
        materials.insert(name.to_string(), store.add(material));
    };
    // Models and boxes measure texture coordinates in units of four metres.
    let surface = |name: &str, metres: f32, tint: Color| StandardMaterial {
        base_color: tint,
        base_color_texture: Some(textures[&format!("{name}_color")].clone()),
        normal_map_texture: Some(textures[&format!("{name}_normal")].clone()),
        metallic_roughness_texture: Some(textures[&format!("{name}_orm")].clone()),
        occlusion_texture: Some(textures[&format!("{name}_orm")].clone()),
        perceptual_roughness: 1.0,
        metallic: if name == "iron" { 1.0 } else { 0.0 },
        uv_transform: Affine2::from_scale(Vec2::splat(4.0 / metres)),
        ..default()
    };
    let grey = |v: f32| Color::linear_rgb(v, v, v);
    add("stone", surface("stone", 4.0, grey(1.0)));
    // Loose masonry is paler, so that a wall that can fall stands out.
    add("rubble", surface("stone", 2.0, Color::linear_rgb(1.5, 1.3, 1.1)));
    add("street", surface("street", 3.0, grey(1.0)));
    add("slate", surface("slate", 3.0, grey(1.0)));
    add("paving", surface("paving", 4.0, grey(1.0)));
    add("wood", surface("wood", 1.2, grey(1.0)));
    add("iron", surface("iron", 1.0, grey(1.0)));
    add("cloth", surface("cloth", 0.6, Color::linear_rgb(0.75, 0.72, 0.8)));
    add("mantle", surface("cloth", 0.7, Color::linear_rgb(0.38, 0.36, 0.46)));
    add("leather", surface("cloth", 0.2, Color::linear_rgb(0.5, 0.27, 0.15)));
    add("banner", surface("cloth", 1.0, Color::linear_rgb(0.75, 0.06, 0.07)));
    add("far_stone", surface("stone", 14.0, grey(0.5)));
    let metal = |r, g, b, roughness| StandardMaterial {
        base_color: Color::linear_rgb(r, g, b),
        metallic: 1.0,
        perceptual_roughness: roughness,
        ..default()
    };
    add("band", metal(0.05, 0.05, 0.06, 0.5));
    add("trim_metal", metal(0.5, 0.34, 0.16, 0.35));
    add(
        "grip",
        StandardMaterial {
            base_color: Color::linear_rgb(0.045, 0.02, 0.012),
            perceptual_roughness: 0.65,
            ..default()
        },
    );
    add("dark", metal(0.02, 0.02, 0.025, 0.3));
    let glow = |r, g, b| StandardMaterial {
        base_color: Color::BLACK,
        emissive: LinearRgba::rgb(r, g, b),
        ..default()
    };
    add("lamp", glow(9.0, 4.2, 1.3));
    add("beacon", glow(30.0, 1.5, 1.0));
    add("accent", glow(4.0, 4.0, 4.0));
    add("neon_amber", glow(14.0, 5.0, 0.7));
    add("neon_teal", glow(0.6, 9.0, 11.0));
    add("neon_crimson", glow(14.0, 0.5, 1.3));
    add("neon_violet", glow(5.5, 0.9, 14.0));
    add("glow_amber", glow(2.6, 0.9, 0.12));
    add("glow_teal", glow(0.1, 1.5, 2.2));
    add("glow_red", glow(3.2, 0.25, 0.12));
    add("glow_green", glow(0.15, 2.4, 0.7));
    add("fire", glow(30.0, 9.0, 2.0));
    add("bolt", glow(2.0, 14.0, 22.0));
    let glass = |light: f32, base: f32| StandardMaterial {
        base_color: grey(base),
        base_color_texture: Some(textures["stained"].clone()),
        emissive: LinearRgba::rgb(light, light * 0.86, light * 0.7),
        emissive_texture: Some(textures["stained"].clone()),
        perceptual_roughness: 0.12,
        uv_transform: Affine2::from_scale(Vec2::splat(4.0 / 2.6)),
        ..default()
    };
    add("glass", glass(1.9, 0.2));
    add("glass_dark", glass(0.03, 0.18));
    // Breakable panes shine brighter than the windows that are only decoration.
    add("glass_thin", glass(4.5, 0.25));
    add(
        "tower",
        StandardMaterial {
            base_color: Color::linear_rgb(0.03, 0.035, 0.045),
            perceptual_roughness: 0.5,
            emissive: LinearRgba::rgb(2.4, 2.2, 2.0),
            emissive_texture: Some(textures["windows"].clone()),
            uv_transform: Affine2::from_scale(Vec2::new(4.0 / 42.0, 4.0 / 88.0)),
            ..default()
        },
    );
    let puff = |name: &str, r, g, b, alpha_mode| StandardMaterial {
        base_color: Color::linear_rgb(r, g, b),
        base_color_texture: Some(textures[name].clone()),
        unlit: true,
        alpha_mode,
        ..default()
    };
    add("puff_fire", puff("puff_fire", 9.0, 4.5, 2.0, AlphaMode::Add));
    add("puff_smoke", puff("puff_smoke", 0.09, 0.085, 0.09, AlphaMode::Blend));
    commands.insert_resource(Loading { models: server.load("models.glb"), materials });
}

fn finish(
    mut commands: Commands,
    server: Res<AssetServer>,
    mut loading: ResMut<Loading>,
    files: Res<Assets<Gltf>>,
    meshes: Res<Assets<GltfMesh>>,
    mut shapes: ResMut<Assets<Mesh>>,
    mut exit: MessageWriter<AppExit>,
) {
    if let LoadState::Failed(e) = server.load_state(&loading.models) {
        error!("The game's files are incomplete. {e}");
        exit.write(AppExit::error());
        commands.remove_resource::<Loading>();
        return;
    }
    if !server.is_loaded_with_dependencies(&loading.models) {
        return;
    }
    let Some(file) = files.get(&loading.models) else { return };
    let names: HashMap<_, _> =
        file.named_materials.iter().map(|(name, handle)| (handle.id(), name.to_string())).collect();
    let (mut models, mut found) = (HashMap::new(), Vec::new());
    for (name, mesh) in &file.named_meshes {
        let Some(mesh) = meshes.get(mesh) else { continue };
        let parts = mesh.primitives.iter().map(|p| {
            let material = p.material.as_ref().and_then(|m| names.get(&m.id()));
            (p.mesh.clone(), material.cloned().unwrap_or_else(|| "stone".into()))
        });
        if ENEMIES.iter().any(|e| name.starts_with(e)) {
            let parts = mesh.primitives.iter().filter_map(|p| shapes.get(&p.mesh));
            found.push((name.to_string(), outline::shell(parts)));
        }
        models.insert(name.to_string(), parts.collect());
    }
    let shells = found.into_iter().map(|(name, mesh)| (name, shapes.add(mesh))).collect();
    let materials = std::mem::take(&mut loading.materials);
    commands.insert_resource(Art { models, shells, materials });
    commands.remove_resource::<Loading>();
}
