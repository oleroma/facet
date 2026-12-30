// Puts the finished picture into the window.
struct Where { rect: vec4f, window: vec2f, encoded: f32, opacity: f32 }
@group(0) @binding(0) var<uniform> W: Where;
@group(0) @binding(1) var picture: texture_2d<f32>;

@vertex
fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
    let p = (W.rect.xy + vec2f(f32(i & 1u), f32(i >> 1u)) * W.rect.zw) / W.window * 2.0 - 1.0;
    return vec4f(p.x, -p.y, 0.0, 1.0);
}
@fragment
fn fs(@builtin(position) at: vec4f) -> @location(0) vec4f {
    let size = vec2i(textureDimensions(picture));
    let c = textureLoad(picture, clamp(vec2i(at.xy - W.rect.xy), vec2i(0), size - 1), 0).rgb;
    let l = select(pow((c + 0.055) / 1.055, vec3f(2.4)), c / 12.92, c <= vec3f(0.04045));
    return vec4f(select(l, c, W.encoded > 0.5) * W.opacity, W.opacity);
}
