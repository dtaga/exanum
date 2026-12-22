// Rain around the camera: streaks that fall until they meet a roof or the ground,
// and rings where drops land.
import bevy_pbr::render::{
    forward_io::{Vertex, decompress_vertex},
    mesh_view_bindings::{globals, view},
    view_transformations::position_world_to_clip,
};

// The height of whatever is highest at each place of the level.
@group(constants::MATERIAL_BIND_GROUP) @binding(0) var roofs: texture_2d<f32>;

const FALL: vec3<f32> = vec3<f32>(1.4, -19.0, 0.8);
const SPACE: vec3<f32> = vec3<f32>(30.0, 18.0, 30.0);

struct Drop {
    @builtin(position) position: vec4<f32>,
    @location(0) corner: vec2<f32>,
    @location(1) ring: f32,
    @location(2) strength: f32,
}

fn roof(p: vec2<f32>) -> f32 {
    let size = vec2<f32>(textureDimensions(roofs));
    let cell = clamp((p / 84.0 + 0.5) * size, vec2<f32>(0.0), size - 1.0);
    return textureLoad(roofs, vec2<i32>(cell), 0).x;
}

fn chance(p: vec2<f32>) -> vec2<f32> {
    let q = vec2<f32>(dot(p, vec2<f32>(127.1, 311.7)), dot(p, vec2<f32>(269.5, 183.3)));
    return fract(sin(q) * 43758.547);
}

@vertex
fn vertex(packed: Vertex) -> Drop {
    let v = decompress_vertex(packed, packed.instance_index);
    let seed = v.position;
    let eye = view.world_position;
    var out: Drop;
    out.corner = v.uv;
    out.ring = v.normal.x;
    var p: vec3<f32>;
    if v.normal.x < 0.5 {
        let q = (seed * SPACE + FALL * globals.time - eye) / SPACE;
        p = eye + (fract(q) - 0.5) * SPACE;
        let away = distance(p, eye);
        out.strength = smoothstep(0.6, 2.5, away) * smoothstep(15.0, 9.0, away);
        if p.y < roof(p.xz) {
            out.strength = 0.0;
        }
        let along = normalize(FALL);
        let side = normalize(cross(along, p - eye));
        p += side * v.uv.x * (0.0025 + away * 0.0006) - along * v.uv.y * (0.35 + seed.x * 0.3);
    } else {
        let beat = globals.time * 2.4 + seed.y * 13.0;
        let place = chance(seed.xz * 91.0 + floor(beat) * 0.137);
        let flat_space = SPACE.xz * 0.8;
        let xz = eye.xz + (fract(place - eye.xz / flat_space) - 0.5) * flat_space;
        let size = 0.012 + 0.05 * fract(beat);
        let height = roof(xz);
        p = vec3<f32>(xz.x + v.uv.x * size, height + 0.025, xz.y + v.uv.y * size);
        out.strength = (1.0 - fract(beat)) * smoothstep(12.0, 6.0, distance(p, eye));
        if height > 40.0 {
            out.strength = 0.0;
        }
    }
    out.position = position_world_to_clip(p);
    if out.strength <= 0.0 {
        out.position = vec4<f32>(3.0, 3.0, 0.5, 1.0);
    }
    return out;
}

@fragment
fn fragment(in: Drop) -> @location(0) vec4<f32> {
    var alpha = (1.0 - abs(in.corner.x)) * in.corner.y * 0.22;
    if in.ring > 0.5 {
        let r = length(in.corner);
        alpha = smoothstep(0.55, 0.85, r) * smoothstep(1.0, 0.9, r) * 0.24;
    }
    return vec4<f32>(0.42, 0.5, 0.6, alpha * in.strength);
}
