//! How the breakable pieces of the level look whole, damaged and gone, and the debris
//! they leave. Debris is only for show: it is not in the simulation.

use crate::Screen;
use crate::art::Art;
use crate::audio::Play;
use crate::city::box_mesh;
use crate::effects::Dust;
use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use qf_net::{Arena, MatchInfo};
use qf_sim::{Piece, PieceKind, Rng};
use std::f32::consts::FRAC_PI_4;

pub fn plugin(app: &mut App) {
    app.add_systems(
        Update,
        (
            build.run_if(resource_added::<Art>),
            (show, fall).chain().run_if(resource_exists::<Rubble>),
        ),
    )
    .add_systems(OnExit(Screen::Game), clear)
    .add_observer(scatter);
}

/// Something of iron falls to pieces here.
#[derive(Event)]
pub struct Scatter {
    pub pos: Vec3,
    pub count: usize,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Condition {
    Whole,
    Cracked,
    Gone,
}

/// One look of a breakable piece.
#[derive(Component)]
struct Look {
    piece: usize,
    when: Condition,
}

/// A box that a piece is made of.
#[derive(Clone, Copy)]
struct Chunk {
    lo: Vec3,
    hi: Vec3,
    material: &'static str,
}

impl Chunk {
    fn mid(&self) -> Vec3 {
        (self.lo + self.hi) / 2.0
    }

    fn mesh(&self, turn: Quat, shift: Vec3) -> Mesh {
        let mut mesh = box_mesh(self.lo, self.hi, true);
        mesh.merge(&box_mesh(self.lo, self.hi, false)).expect("boxes have the same attributes");
        mesh.translated_by(-self.mid()).rotated_by(turn).translated_by(self.mid() + shift)
    }
}

/// Coordinates on a wall or window: along it, up, and through it, from its lower corner.
struct Frame {
    origin: Vec3,
    size: Vec3,
    along_x: bool,
}

impl Frame {
    fn new(piece: &Piece) -> Self {
        let size = piece.max - piece.min;
        let along_x = size.x > size.z;
        let size = if along_x { size } else { Vec3::new(size.z, size.y, size.x) };
        Self { origin: piece.min, size, along_x }
    }

    fn vector(&self, v: Vec3) -> Vec3 {
        if self.along_x { v } else { Vec3::new(v.z, v.y, v.x) }
    }

    fn chunk(&self, lo: [f32; 3], hi: [f32; 3], material: &'static str) -> Chunk {
        let (lo, hi) = (self.vector(lo.into()), self.vector(hi.into()));
        Chunk { lo: self.origin + lo, hi: self.origin + hi, material }
    }
}

const PANES: [usize; 2] = [4, 7];

/// What a whole piece is built from. These chunks also become the debris.
fn chunks(piece: &Piece) -> Vec<Chunk> {
    let frame = Frame::new(piece);
    let [w, h, d] = frame.size.to_array();
    let mut chunks = Vec::new();
    match piece.kind {
        PieceKind::Glass => {
            let (pw, ph) = (w / PANES[0] as f32, h / PANES[1] as f32);
            for i in 0..PANES[0] * PANES[1] {
                let (x, y) = ((i % PANES[0]) as f32 * pw, (i / PANES[0]) as f32 * ph);
                let (lo, hi) = ([x, y, d / 2.0 - 0.03], [x + pw, y + ph, d / 2.0 + 0.03]);
                chunks.push(frame.chunk(lo, hi, "glass_thin"));
            }
        }
        PieceKind::Wall => {
            let (rows, bw) = (6, w / 4.0);
            for row in 0..rows {
                let y = h * row as f32 / rows as f32;
                let mut x = if row % 2 == 0 { 0.0 } else { -bw / 2.0 };
                while x < w - 0.01 {
                    let (lo, hi) = (x.max(0.0) + 0.012, (x + bw).min(w) - 0.012);
                    let top = y + h / rows as f32 - 0.024;
                    chunks.push(frame.chunk([lo, y, 0.09], [hi, top, d - 0.09], "rubble"));
                    x += bw;
                }
            }
        }
        PieceKind::Bridge => {
            let (min, max) = (piece.min, piece.max);
            let planks = 14;
            let step = (max.x - min.x) / planks as f32;
            for i in 0..planks {
                let x = min.x + step * i as f32;
                chunks.push(Chunk {
                    lo: Vec3::new(x + 0.015, max.y - 0.12, min.z),
                    hi: Vec3::new(x + step - 0.015, max.y, max.z),
                    material: "wood",
                });
            }
            for z in [min.z + 0.3, max.z - 0.55] {
                chunks.push(Chunk {
                    lo: Vec3::new(min.x, min.y, z),
                    hi: Vec3::new(max.x, max.y - 0.13, z + 0.25),
                    material: "wood",
                });
            }
        }
    }
    chunks
}

fn wobble(rng: &mut Rng, amount: f32) -> Vec3 {
    Vec3::new(rng.range(-1.0, 1.0), rng.range(-1.0, 1.0), rng.range(-1.0, 1.0)) * amount
}

/// The chunks of a standing piece, shaken out of place by damage.
fn standing(piece: &Piece, cracked: bool, rng: &mut Rng) -> Vec<(Mesh, &'static str)> {
    let frame = Frame::new(piece);
    let (turn, shift, lost) = match (piece.kind, cracked) {
        (PieceKind::Glass, false) => (0.0, 0.0, 0.0),
        (PieceKind::Glass, true) => (0.12, 0.02, 0.25),
        (PieceKind::Wall, false) => (0.012, 0.02, 0.0),
        (PieceKind::Wall, true) => (0.07, 0.07, 0.16),
        (PieceKind::Bridge, false) => (0.008, 0.006, 0.0),
        (PieceKind::Bridge, true) => (0.07, 0.05, 0.22),
    };
    let mut meshes = Vec::new();
    for chunk in chunks(piece) {
        let spin = Quat::from_scaled_axis(wobble(rng, turn));
        let shift = wobble(rng, shift);
        // Long beams stay where they are.
        let beam = piece.kind == PieceKind::Bridge && chunk.hi.x - chunk.lo.x > 1.0;
        if beam {
            meshes.push((chunk.mesh(Quat::IDENTITY, Vec3::ZERO), chunk.material));
        } else if rng.range(0.0, 1.0) >= lost {
            meshes.push((chunk.mesh(spin, shift), chunk.material));
        }
    }
    if piece.kind == PieceKind::Wall {
        // A cross daubed in glowing paint on both sides says that it can be broken.
        let [w, h, d] = frame.size.to_array();
        for z in [0.045, d - 0.045] {
            for (lean, long) in [(0.7, 0.95), (-0.82, 0.8)] {
                let (x, y) = (w / 2.0 + rng.range(-0.08, 0.08), h * 0.55);
                let lo = [x - long, y - 0.045, z - 0.012];
                let stroke = frame.chunk(lo, [x + long, y + 0.045, z + 0.012], "glow_red");
                let turn = Quat::from_axis_angle(frame.vector(Vec3::Z), lean);
                meshes.push((stroke.mesh(turn, Vec3::ZERO), "glow_red"));
            }
        }
    }
    if piece.kind == PieceKind::Glass {
        // Lead between the panes and an iron frame around them.
        let [w, h, d] = frame.size.to_array();
        let mid = d / 2.0;
        for i in 0..=PANES[0] {
            let (x, r) =
                (w * i as f32 / PANES[0] as f32, if i % PANES[0] == 0 { 0.07 } else { 0.022 });
            meshes.push((
                frame
                    .chunk([x - r, 0.0, mid - 0.06], [x + r, h, mid + 0.06], "band")
                    .mesh(Quat::IDENTITY, Vec3::ZERO),
                "band",
            ));
        }
        for i in 0..=PANES[1] {
            let (y, r) =
                (h * i as f32 / PANES[1] as f32, if i % PANES[1] == 0 { 0.07 } else { 0.022 });
            meshes.push((
                frame
                    .chunk([0.0, y - r, mid - 0.055], [w, y + r, mid + 0.055], "band")
                    .mesh(Quat::IDENTITY, Vec3::ZERO),
                "band",
            ));
        }
    }
    meshes
}

/// What stays around the hole.
fn remains(piece: &Piece, rng: &mut Rng) -> Vec<(Mesh, &'static str)> {
    let frame = Frame::new(piece);
    let [w, h, d] = frame.size.to_array();
    let mut meshes = Vec::new();
    match piece.kind {
        PieceKind::Glass => {
            let mut tooth = |x: f32, y: f32| {
                let r = rng.range(0.08, 0.2);
                let mid = d / 2.0;
                let lo = [x - r, y - r, mid - 0.02];
                let chunk = frame.chunk(lo, [x + r, y + r, mid + 0.02], "glass_thin");
                let axis = frame.vector(Vec3::Z);
                let turn = Quat::from_axis_angle(axis, FRAC_PI_4 + rng.range(-0.4, 0.4));
                meshes.push((chunk.mesh(turn, Vec3::ZERO), "glass_thin"));
            };
            for i in 0..9 {
                let x = w * (i as f32 + 0.5) / 9.0;
                tooth(x, 0.0);
                tooth(x, h);
            }
            for i in 0..16 {
                let y = h * (i as f32 + 0.5) / 16.0;
                tooth(0.0, y);
                tooth(w, y);
            }
        }
        PieceKind::Wall => {
            for row in 0..6 {
                let (y, top) = (h * row as f32 / 6.0, h * (row + 1) as f32 / 6.0 - 0.02);
                let (a, b) = (rng.range(0.04, 0.3), rng.range(0.04, 0.3));
                for (lo, hi) in [(0.0, a), (w - b, w)] {
                    let chunk = frame.chunk([lo, y, 0.12], [hi, top, d - 0.12], "rubble");
                    let turn = Quat::from_scaled_axis(wobble(rng, 0.04));
                    meshes.push((chunk.mesh(turn, Vec3::ZERO), "rubble"));
                }
            }
            for _ in 0..16 {
                let r = rng.range(0.06, 0.15);
                let (x, z) = (rng.range(0.1, w - 0.1), rng.range(-0.8, d + 0.8));
                let chunk = frame.chunk([x - r, -0.05, z - r], [x + r, r * 1.3, z + r], "rubble");
                let turn = Quat::from_scaled_axis(wobble(rng, 0.7));
                meshes.push((chunk.mesh(turn, Vec3::ZERO), "rubble"));
            }
        }
        PieceKind::Bridge => {
            let (min, max) = (piece.min, piece.max);
            for z in [0.3, 0.9, 1.6, 2.2, 2.6] {
                for side in [0.0, 1.0] {
                    let long = rng.range(0.25, 0.85);
                    let x = min.x + (max.x - min.x - long) * side;
                    let chunk = Chunk {
                        lo: Vec3::new(x, max.y - 0.2, min.z + z),
                        hi: Vec3::new(x + long, max.y - 0.04, min.z + z + 0.16),
                        material: "wood",
                    };
                    let turn = Quat::from_scaled_axis(wobble(rng, 0.16));
                    meshes.push((chunk.mesh(turn, Vec3::ZERO), "wood"));
                }
            }
        }
    }
    meshes
}

/// One mesh for each kind of debris, a metre or less across.
#[derive(Resource)]
struct Rubble([Handle<Mesh>; 3]);

fn build(
    mut commands: Commands,
    arena: Res<Arena>,
    art: Res<Art>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    for (i, piece) in arena.pieces.iter().enumerate() {
        // Both halves of the district look alike.
        let mut rng = Rng::new(40 + i as u64 / 2);
        for (when, parts) in [
            (Condition::Whole, standing(piece, false, &mut rng)),
            (Condition::Cracked, standing(piece, true, &mut rng)),
            (Condition::Gone, remains(piece, &mut rng)),
        ] {
            let mut merged: Vec<(Mesh, &str)> = Vec::new();
            for (mesh, material) in parts {
                match merged.iter_mut().find(|m| m.1 == material) {
                    Some((all, _)) => all.merge(&mesh).expect("all are made of boxes"),
                    None => merged.push((mesh, material)),
                }
            }
            for (mesh, material) in merged {
                commands.spawn((
                    Look { piece: i, when },
                    Mesh3d(meshes.add(mesh)),
                    MeshMaterial3d(art.material(material)),
                    if when == Condition::Whole { Visibility::Visible } else { Visibility::Hidden },
                ));
            }
        }
    }
    let sizes = [Vec3::new(0.26, 0.3, 0.03), Vec3::new(0.5, 0.38, 0.42), Vec3::new(0.42, 0.1, 1.3)];
    commands.insert_resource(Rubble(sizes.map(|size| {
        let chunk = Chunk { lo: -size / 2.0, hi: size / 2.0, material: "" };
        meshes.add(chunk.mesh(Quat::IDENTITY, Vec3::ZERO))
    })));
}

fn show(
    mut commands: Commands,
    arena: Res<Arena>,
    art: Res<Art>,
    rubble: Res<Rubble>,
    info: Query<&MatchInfo>,
    mut looks: Query<(&Look, &mut Visibility)>,
    mut last: Local<Option<u32>>,
) {
    let info = info.iter().next();
    let cracked = info.map_or(0, |i| i.cracked);
    for (look, mut visibility) in &mut looks {
        let bit = 1 << look.piece;
        let now = if arena.broken & bit != 0 {
            Condition::Gone
        } else if cracked & bit != 0 {
            Condition::Cracked
        } else {
            Condition::Whole
        };
        let wanted = if look.when == now { Visibility::Visible } else { Visibility::Hidden };
        visibility.set_if_neq(wanted);
    }

    // What was already broken on joining does not break again.
    let Some(info) = info else {
        *last = None;
        return;
    };
    let Some(before) = *last else {
        *last = (info.broken == arena.broken).then_some(arena.broken);
        return;
    };
    *last = Some(arena.broken);
    for (i, piece) in arena.pieces.iter().enumerate() {
        if (arena.broken & !before) >> i & 1 == 0 {
            continue;
        }
        info!("piece {i} broke: {:?}", piece.kind);
        let mut rng = Rng::new(arena.broken as u64);
        let (kind, copies, speed, sound) = match piece.kind {
            PieceKind::Glass => (0, 3, 4.5, "glass"),
            PieceKind::Wall => (1, 2, 4.0, "crumble"),
            PieceKind::Bridge => (2, 2, 2.0, "splinter"),
        };
        let mid = (piece.min + piece.max) / 2.0;
        commands.trigger(Play::at(sound, mid, 1.0));
        if piece.kind != PieceKind::Glass {
            for _ in 0..7 {
                let at = Vec3::new(rng.range(0.0, 1.0), rng.range(0.0, 1.0), rng.range(0.0, 1.0));
                commands.trigger(Dust(piece.min + (piece.max - piece.min) * at));
            }
        }
        for chunk in chunks(piece) {
            for _ in 0..copies {
                let at = Vec3::new(rng.range(0.1, 0.9), rng.range(0.1, 0.9), rng.range(0.1, 0.9));
                let size = rng.range(0.35, 1.0);
                commands.spawn((
                    Debris {
                        vel: wobble(&mut rng, speed) + Vec3::Y * speed * 0.3,
                        spin: wobble(&mut rng, 9.0),
                        age: 0.0,
                        life: rng.range(4.0, 7.0),
                        size,
                    },
                    Mesh3d(rubble.0[kind].clone()),
                    MeshMaterial3d(art.material(chunk.material)),
                    NotShadowCaster,
                    Transform::from_translation(chunk.lo + (chunk.hi - chunk.lo) * at)
                        .with_rotation(Quat::from_scaled_axis(wobble(&mut rng, 3.0)))
                        .with_scale(Vec3::splat(size)),
                ));
            }
        }
    }
}

fn scatter(
    on: On<Scatter>,
    mut commands: Commands,
    rubble: Option<Res<Rubble>>,
    art: Option<Res<Art>>,
) {
    let (Some(rubble), Some(art)) = (rubble, art) else { return };
    let mut rng = Rng::new((on.pos.x * 977.0 + on.pos.z * 131.0).to_bits() as u64);
    for i in 0..on.count {
        let size = rng.range(0.25, 0.6);
        commands.spawn((
            Debris {
                vel: wobble(&mut rng, 5.0) + Vec3::Y * 4.0,
                spin: wobble(&mut rng, 12.0),
                age: 0.0,
                life: rng.range(2.5, 5.0),
                size,
            },
            Mesh3d(rubble.0[1 + i % 2].clone()),
            MeshMaterial3d(art.material(if i % 3 == 0 { "leather" } else { "iron" })),
            NotShadowCaster,
            Transform::from_translation(on.pos + wobble(&mut rng, 0.3))
                .with_scale(Vec3::splat(size)),
        ));
    }
}

#[derive(Component)]
struct Debris {
    vel: Vec3,
    spin: Vec3,
    age: f32,
    life: f32,
    size: f32,
}

fn fall(
    time: Res<Time>,
    mut commands: Commands,
    arena: Res<Arena>,
    mut debris: Query<(Entity, &mut Debris, &mut Transform)>,
) {
    let dt = time.delta_secs().min(0.05);
    for (entity, mut d, mut transform) in &mut debris {
        d.age += dt;
        if d.age > d.life {
            commands.entity(entity).despawn();
            continue;
        }
        transform.scale = Vec3::splat(d.size * ((d.life - d.age) / 0.6).min(1.0));
        if d.vel == Vec3::ZERO {
            continue;
        }
        d.vel.y -= 20.0 * dt;
        let step = d.vel * dt;
        let radius = Vec3::splat(0.05);
        match arena.sweep(transform.translation, step, radius) {
            None => transform.translation += step,
            Some(hit) => {
                transform.translation += step * hit.t + hit.normal * 0.002;
                let into = d.vel.dot(hit.normal);
                d.vel = (d.vel - hit.normal * into * 1.35) * 0.6;
                d.spin *= 0.5;
                if hit.normal.y > 0.0 && d.vel.length() < 0.9 {
                    d.vel = Vec3::ZERO;
                }
            }
        }
        transform.rotate(Quat::from_scaled_axis(d.spin * dt));
    }
}

fn clear(mut commands: Commands, debris: Query<Entity, With<Debris>>) {
    for entity in &debris {
        commands.entity(entity).despawn();
    }
}
