// The depth in each pixel, without samples.
@group(0) @binding(0) var one: texture_depth_2d;

@vertex
fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
    let uv = vec2f(f32((i << 1u) & 2u), f32(i & 2u));
    return vec4f(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, 0.0, 1.0);
}
@fragment
fn fs(@builtin(position) at: vec4f) -> @location(0) vec4f { return vec4f(textureLoad(one, vec2i(at.xy), 0), 0.0, 0.0, 1.0); }
