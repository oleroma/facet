// What every shader shares. Sizes are in pixels, distances in the units of the model, places on the screen are counted
// from the top left.

struct Frame {
    view: mat4x4f,        // from the model to the eye
    world: mat4x4f,       // from the world to the eye
    proj: mat4x4f,
    unproj: mat4x4f,
    to_room: mat4x4f,     // turns directions at the eye into those of the room that lights the model
    to_shadow: mat4x4f,   // from the eye to the shadow picture
    clip: vec4f,          // the section, at the eye; 0 when there is none
    add: vec4f,
    del: vec4f,
    moved: vec4f,
    topo: vec4f,          // and whether to show it
    wire: vec4f,          // and its width
    cap: vec4f,           // and whether there is a section
    key: vec4f,           // where the light comes from, and its strength
    level: vec4f,         // tolerance, range, curve; exaggeration
    show: vec4f,          // 1 to show flat edges, to mark backs, to leave out the changed part, to use flat normals
    light: vec4f,         // of the room, from everywhere; 1 with shadows; how far they are kept from the surface
    kind: vec4u,          // kind of heat map, kind of shading
    screen: vec4f,        // size of this view, and its top left in the picture of the lines
    depth_from: vec4f,    // first and last pixel of this view in the depth picture
    depth_scale: vec4f,   // depth pixels per pixel here; the size of a pixel
    lens: vec4f,          // to turn a depth into the depth of a pixel's width; 1 with perspective
    grid: vec4f,          // middle x, height, middle z, size
    grid_look: vec4f,     // step, fade, opacity; height of the shadow on the ground
    grid_color: vec4f,    // and the opacity of the shadow on the ground
}

struct Draw {
    color: vec4f,
    tint: vec4f,          // and how much of it
    a: vec4f,             // 1 for a ghost, for x-ray, for an even unchanged part; how far it has moved to its new shape
    b: vec4f,             // 1 for the old version; room for markers; how strongly it shows through; 1 for places in the world
    c: vec4f,             // width, how much it grows with the change, size of points
    surface: vec4f,       // roughness, metalness, strength of the normal map, alpha below which it is a hole
    glow: vec4f,          // and 1 when it needs no light
    has: vec4f,           // 1 for each picture: color, normals, roughness and metal, glow
    more: vec4f,          // 1 for a picture of shade
    place: array<vec4f, 10>,
}

@group(0) @binding(0) var<uniform> F: Frame;
@group(1) @binding(0) var<uniform> D: Draw;

const PI = 3.14159265;

// 0 at the tolerance, a clear step just above it, 1 at the largest change.
fn level(d: f32) -> f32 {
    if d <= F.level.x { return 0.0; }
    return 0.3 + 0.7 * pow(clamp((d - F.level.x) / max(F.level.y - F.level.x, 1e-20), 0.0, 1.0), F.level.z);
}
fn hot(c: vec3f, k: f32) -> vec3f {
    return mix(mix(c, vec3f(dot(c, vec3f(0.33))) + 0.25, 0.35 * (1.0 - k)), c * 1.35 + 0.04, k);
}
fn to_srgb(x: vec3f) -> vec3f {
    let c = clamp(x, vec3f(0.0), vec3f(1.0));
    return select(1.055 * pow(c, vec3f(1.0 / 2.4)) - 0.055, c * 12.92, c < vec3f(0.0031308));
}
// A flat noise that the eye does not see as a pattern.
fn grain(p: vec2f) -> f32 { return fract(52.9829189 * fract(dot(p, vec2f(0.06711056, 0.00583715)))); }
fn vec3_hash(p: vec2f) -> f32 {
    var q = fract(vec3f(p.xyx) * 0.1031);
    q += dot(q, q.yzx + 33.33);
    return fract((q.x + q.y) * q.z);
}
