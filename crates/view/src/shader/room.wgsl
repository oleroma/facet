// Photo-studio style light rooms, built from soft panels instead of image files, and their blurred pictures.
struct Panel { at: vec4f, size: vec4f, light: vec4f }
struct Room { top: vec4f, middle: vec4f, low: vec4f, panels: array<Panel, 4> }
struct Step { right: vec4f, up: vec4f, out: vec4f, look: vec4f }   // the side of the cube; roughness, size, 1 for the soft picture

@group(0) @binding(0) var<uniform> R: Room;
@group(0) @binding(1) var<uniform> S: Step;
@group(1) @binding(0) var sharp: texture_cube<f32>;
@group(1) @binding(1) var smooth_sampler: sampler;

const PI = 3.14159265;

struct Spot { @builtin(position) at: vec4f, @location(0) p: vec2f }

@vertex
fn vs(@builtin(vertex_index) i: u32) -> Spot {
    let p = vec2f(f32((i << 1u) & 2u), f32(i & 2u)) * 2.0 - 1.0;
    return Spot(vec4f(p.x, -p.y, 0.0, 1.0), p);
}
fn direction(p: vec2f) -> vec3f { return normalize(S.out.xyz + S.right.xyz * p.x + S.up.xyz * p.y); }

fn room(d: vec3f) -> vec3f {
    var c = mix(R.middle.rgb, R.low.rgb, pow(max(-d.y, 0.0), 0.45));
    if d.y > 0.0 { c = mix(R.middle.rgb, R.top.rgb, pow(d.y, 0.6)); }
    c *= R.top.w;
    var nearest = 1e9;
    for (var i = 0; i < 4; i++) {
        let panel = R.panels[i];
        if panel.light.w < 0.5 { continue; }
        // A panel faces the middle of the room, where the model is.
        let z = -normalize(panel.at.xyz);
        let slope = dot(d, z);
        if slope >= 0.0 { continue; }
        let t = dot(panel.at.xyz, z) / slope;
        let x = normalize(cross(vec3f(0.0, 1.0, 0.0), z + vec3f(0.0, 0.0, 0.0001)));
        let o = d * t - panel.at.xyz;
        if t < nearest && abs(dot(o, x)) < panel.size.x * 0.5 && abs(dot(o, cross(z, x))) < panel.size.y * 0.5 {
            nearest = t;
            c = panel.light.rgb;
        }
    }
    return c;
}

@fragment
fn fs_sharp(s: Spot) -> @location(0) vec4f {
    var sum = vec3f(0.0);
    for (var i = 0; i < 16; i++) {
        let o = (vec2f(f32(i % 4), f32(i / 4)) + 0.5) / 4.0 - 0.5;
        sum += room(direction(s.p + o * 2.0 / S.look.y));
    }
    return vec4f(sum / 16.0, 1.0);
}

@fragment
fn fs_half(s: Spot) -> @location(0) vec4f {
    // Four samples between pixels give the average of the sixteen around them.
    var sum = vec3f(0.0);
    for (var i = 0; i < 4; i++) {
        let o = vec2f(f32(i % 2), f32(i / 2)) - 0.5;
        sum += textureSampleLevel(sharp, smooth_sampler, direction(s.p + o / S.look.y), 0.0).rgb;
    }
    return vec4f(sum / 4.0, 1.0);
}

fn spread(i: u32) -> vec2f {
    var b = i;
    b = (b << 16u) | (b >> 16u);
    b = ((b & 0x55555555u) << 1u) | ((b & 0xAAAAAAAAu) >> 1u);
    b = ((b & 0x33333333u) << 2u) | ((b & 0xCCCCCCCCu) >> 2u);
    b = ((b & 0x0F0F0F0Fu) << 4u) | ((b & 0xF0F0F0F0u) >> 4u);
    b = ((b & 0x00FF00FFu) << 8u) | ((b & 0xFF00FF00u) >> 8u);
    return vec2f((f32(i) + 0.5) / 512.0, f32(b) * 2.3283064e-10);
}

// What a surface of some roughness reflects, or, for the soft picture, all the light that reaches it.
@fragment
fn fs_blurred(s: Spot) -> @location(0) vec4f {
    let n = direction(s.p);
    let t = normalize(cross(select(vec3f(1.0, 0.0, 0.0), vec3f(0.0, 1.0, 0.0), abs(n.y) < 0.99), n));
    let b = cross(n, t);
    let soft = S.look.z > 0.5;
    let a = S.look.x * S.look.x;
    let pixel = 4.0 * PI / (6.0 * S.look.w * S.look.w);
    var sum = vec3f(0.0);
    var all = 0.0;
    for (var i = 0u; i < 512u; i++) {
        let e = spread(i);
        let turn = 2.0 * PI * e.x;
        var c = sqrt(1.0 - e.y);
        if !soft { c = sqrt((1.0 - e.y) / (1.0 + (a * a - 1.0) * e.y)); }
        let q = sqrt(max(1.0 - c * c, 0.0));
        let h = t * cos(turn) * q + b * sin(turn) * q + n * c;
        var l = h;
        var chance = c / PI;
        if !soft {
            l = 2.0 * c * h - n;
            let d = c * c * (a * a - 1.0) + 1.0;
            chance = a * a / (PI * d * d) / 4.0;
        }
        let nl = dot(n, l);
        if nl <= 0.0 { continue; }
        // Looks at a blurrier picture where few directions stand for many.
        let mip = max(0.5 * log2(1.0 / (512.0 * max(chance, 1e-6)) / pixel) + 1.0, 0.0);
        let w = select(nl, 1.0, soft);
        sum += textureSampleLevel(sharp, smooth_sampler, l, mip).rgb * w;
        all += w;
    }
    return vec4f(sum / max(all, 1e-6), 1.0);
}
