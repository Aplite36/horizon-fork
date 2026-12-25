// A block model's vertices, kept once, and one instance per block: where it is (camera-relative),
// which model and each face's light. The vertex is `vs_entity`'s, so the fragments are the ones
// the same vertices in the entity stream would have made.

// Two vectors a vertex: position and u; v, colour, normal and a spare word.
@group(1) @binding(0) var<uniform> block_meshes: array<vec4<u32>, 3072>;

// The colour as the vertex fetch converts it (terrain.wgsl's `unorm8x4`).
fn unorm8x4(c: u32) -> vec4<f32> {
    return vec4<f32>(vec4(c & 255u, (c >> 8u) & 255u, (c >> 16u) & 255u, c >> 24u))
        * (1.0 / 255.0);
}

@vertex fn vs_block_instance(@builtin(vertex_index) corner: u32,
    @location(0) origin: vec3<f32>, @location(1) mesh: u32,
    @location(2) lights: vec3<u32>) -> Out {
    let at = (mesh * 24u + corner) * 2u;
    let a = block_meshes[at];
    let b = block_meshes[at + 1u];
    let face = corner / 4u;
    let packed = lights[face / 2u] >> (16u * (face % 2u));
    let light = vec4(packed & 0xffu, (packed >> 8u) & 0xffu, 0u, 0u);
    let uv = bitcast<vec2<f32>>(vec2(a.w, b.x));
    var out = entity_vertex(bitcast<vec3<f32>>(a.xyz) + origin, uv, 0u, unorm8x4(b.y), light,
        unpack4x8snorm(b.z));
    out.uv_glint = vec4(uv, 0.0, 0.0);
    return out;
}
