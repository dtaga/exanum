//! The camera, its picture, the moon and the pickups.

use crate::art::Art;
use crate::play::Eyes;
use bevy::anti_alias::smaa::Smaa;
use bevy::audio::SpatialListener;
use bevy::camera::{Hdr, RenderTarget};
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::light::{
    CascadeShadowConfigBuilder, FogVolume, GlobalAmbientLight, VolumetricFog, VolumetricLight,
};
use bevy::pbr::{DefaultOpaqueRendererMethod, ScreenSpaceReflections};
use bevy::post_process::bloom::Bloom;
use bevy::prelude::*;
use bevy::render::render_resource::TextureFormat;
use bevy::render::view::{ColorGrading, ColorGradingGlobal};
use bevy::window::PrimaryWindow;
use qf_net::{Arena, MatchInfo};
use qf_sim::PickupKind;

/// What distance fades into; the sky has the same colour at the horizon.
pub const HAZE: [f32; 3] = [0.034, 0.045, 0.062];

pub fn plugin(app: &mut App) {
    app.insert_resource(ClearColor(Color::BLACK))
        // Reflections on the wet street need this way of drawing.
        .insert_resource(DefaultOpaqueRendererMethod::deferred())
        .insert_resource(GlobalAmbientLight {
            color: Color::srgb(0.55, 0.68, 0.9),
            brightness: 120.0,
            ..default()
        })
        .insert_resource(Detail(0.7))
        .add_systems(Startup, camera_and_moon)
        .add_systems(
            Update,
            (fit_picture, place_pickups.run_if(resource_added::<Art>), show_pickups),
        );
}

/// Size of the drawn picture compared with the window. The picture is stretched to fit;
/// text is always sharp. Rain, fog and reflections cost time for every point drawn.
#[derive(Resource)]
struct Detail(f32);

fn fit_picture(
    keys: Res<ButtonInput<KeyCode>>,
    window: Query<&Window, With<PrimaryWindow>>,
    mut detail: ResMut<Detail>,
    mut images: ResMut<Assets<Image>>,
    mut nodes: Query<&mut ImageNode, With<Picture>>,
    mut cameras: Query<&mut RenderTarget, With<Eyes>>,
    mut drawn: Local<UVec2>,
) {
    if keys.just_pressed(KeyCode::F3) {
        detail.0 = match detail.0 {
            d if d < 0.6 => 0.7,
            d if d < 0.9 => 1.0,
            _ => 0.5,
        };
        info!("picture detail {}", detail.0);
    }
    let Ok(window) = window.single() else { return };
    let size = (window.physical_size().as_vec2() * detail.0).as_uvec2().max(UVec2::splat(16));
    if size == *drawn {
        return;
    }
    *drawn = size;
    let image = Image::new_target_texture(size.x, size.y, TextureFormat::Bgra8UnormSrgb, None);
    let image = images.add(image);
    for mut node in &mut nodes {
        node.image = image.clone();
    }
    for mut target in &mut cameras {
        *target = RenderTarget::Image(image.clone().into());
    }
}

/// Shows what the camera sees, behind the text.
#[derive(Component)]
struct Picture;

fn camera_and_moon(mut commands: Commands) {
    commands.spawn((Camera2d, Msaa::Off, IsDefaultUiCamera));
    commands.spawn((
        Picture,
        ImageNode::default(),
        Node {
            position_type: PositionType::Absolute,
            width: percent(100),
            height: percent(100),
            ..default()
        },
        GlobalZIndex(-1),
        Pickable::IGNORE,
    ));
    let [r, g, b] = HAZE;
    commands.spawn((
        Eyes,
        Camera3d::default(),
        Hdr,
        Msaa::Off,
        Smaa::default(),
        ScreenSpaceReflections::default(),
        SpatialListener::new(0.3),
        Projection::Perspective(PerspectiveProjection {
            fov: 74f32.to_radians(),
            near: 0.05,
            far: 600.0,
            ..default()
        }),
        Tonemapping::TonyMcMapface,
        Bloom::NATURAL,
        DistanceFog {
            color: Color::linear_rgb(r, g, b),
            falloff: FogFalloff::ExponentialSquared { density: 0.0065 },
            ..default()
        },
        VolumetricFog { ambient_intensity: 0.0, step_count: 14, ..default() },
        ColorGrading {
            global: ColorGradingGlobal { exposure: 0.3, post_saturation: 1.1, ..default() },
            ..default()
        },
        Transform::default(),
        Visibility::default(),
    ));
    // Steep enough to fall through the hole in the cathedral roof.
    commands.spawn((
        DirectionalLight {
            color: Color::srgb(0.6, 0.76, 1.0),
            illuminance: 2600.0,
            shadow_maps_enabled: true,
            ..default()
        },
        CascadeShadowConfigBuilder { num_cascades: 3, maximum_distance: 80.0, ..default() }.build(),
        VolumetricLight,
        Transform::from_xyz(9.0, 30.0, 13.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));
    commands.spawn((
        FogVolume {
            density_factor: 0.05,
            absorption: 0.1,
            fog_color: Color::srgb(0.7, 0.82, 1.0),
            ..default()
        },
        Transform::from_xyz(0.0, 14.0, 0.0).with_scale(Vec3::new(84.0, 30.0, 84.0)),
    ));
}

#[derive(Component)]
struct PickupView(usize);

fn place_pickups(mut commands: Commands, arena: Res<Arena>, art: Res<Art>) {
    for (i, pickup) in arena.pickups.iter().enumerate() {
        let (name, glow, color) = match pickup.kind {
            PickupKind::Health => ("pickup_health", "glow_green", Color::srgb(0.2, 1.0, 0.45)),
            PickupKind::Armor => ("pickup_armor", "glow_amber", Color::srgb(1.0, 0.7, 0.2)),
            PickupKind::Shells => ("pickup_shells", "glow_amber", Color::srgb(1.0, 0.5, 0.2)),
            PickupKind::Nails => ("pickup_nails", "glow_teal", Color::srgb(0.2, 0.8, 1.0)),
            PickupKind::Rockets => ("pickup_rockets", "glow_red", Color::srgb(1.0, 0.25, 0.2)),
        };
        let at = Transform::from_translation(pickup.pos).with_scale(Vec3::splat(1.15));
        let entity = art.spawn(&mut commands, name, at, &[("glow", glow)]);
        commands.entity(entity).insert(PickupView(i)).with_child(PointLight {
            color,
            intensity: 16_000.0,
            range: 3.5,
            ..default()
        });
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
