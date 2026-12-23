// A glowing line around an enemy. Only the back of a slightly larger copy is drawn, so
// all that shows is what sticks out behind the enemy itself.
import bevy_pbr::render::{
    forward_io::{Vertex, decompress_vertex},
    mesh_functions::{get_world_from_local, mesh_normal_local_to_world, mesh_position_local_to_world},
    mesh_view_bindings::view,
    view_transformations::position_world_to_clip,
};

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> color: vec4<f32>;

const BEHIND: f32 = 0.4;

@vertex
fn vertex(packed: Vertex) -> @builtin(position) vec4<f32> {
    let v = decompress_vertex(packed, packed.instance_index);
    let from_local = get_world_from_local(packed.instance_index);
    let at = mesh_position_local_to_world(from_local, vec4<f32>(v.position, 1.0)).xyz;
    let out = mesh_normal_local_to_world(v.normal, packed.instance_index);
    // Equally wide on the screen at every distance, so far enemies stand out as well.
    let width = clamp(distance(at, view.world_position) * color.a, 0.008, 0.3);
    let edge = at + out * width;
    // Moved straight back, which changes nothing but what covers it: limbs and folds in
    // front of the body get no lines of their own.
    return position_world_to_clip(edge + normalize(edge - view.world_position) * BEHIND);
}

@fragment
fn fragment() -> @location(0) vec4<f32> {
    return vec4<f32>(color.rgb, 1.0);
}
