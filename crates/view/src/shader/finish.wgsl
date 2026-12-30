// Steps over the whole picture: shading corners, averaging, and putting the parts together.
struct Finish {
    unproj: mat4x4f,
    proj: mat4x4f,
    rect: vec4f,          // the part of the picture that this view fills, from its top left
    size: vec4f,          // of the picture, and of one pixel
    ao: vec4f,            // reach, number of this picture, strength, how many places it looks at
    blend: vec4f,         // share of this picture; 1 to shade corners; 1 when the surfaces have another size than the screen
    inner: vec4f,         // colors of the backdrop, and the exposure
    outer: vec4f,         // and 1 for a clear backdrop
    lines: vec4f,         // shares of the two pictures of lines; the kind of tone
}

@group(0) @binding(0) var<uniform> P: Finish;
@group(0) @binding(1) var one: texture_2d<f32>;
@group(0) @binding(2) var two: texture_2d<f32>;
@group(0) @binding(3) var three: texture_2d<f32>;
@group(0) @binding(4) var four: texture_2d<f32>;

struct Spot { @builtin(position) at: vec4f, @location(0) uv: vec2f }

@vertex
fn vs(@builtin(vertex_index) i: u32) -> Spot {
    let uv = vec2f(f32((i << 1u) & 2u), f32(i & 2u));
    return Spot(vec4f(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, 0.0, 1.0), uv);
}

fn depth_at(uv: vec2f) -> f32 { return textureLoad(one, vec2i(clamp(uv * P.size.xy, vec2f(0.0), P.size.xy - 1.0)), 0).r; }
fn eye_at(uv: vec2f) -> vec3f {
    let q = (uv - P.rect.xy) / P.rect.zw;
    let p = P.unproj * vec4f(q.x * 2.0 - 1.0, 1.0 - q.y * 2.0, depth_at(uv), 1.0);
    return p.xyz / p.w;
}

// How much of the light from all around reaches each place.
@fragment
fn fs_corners(c: Spot) -> @location(0) vec4f {
    if depth_at(c.uv) >= 1.0 { return vec4f(1.0); }
    let p = eye_at(c.uv);
    let dx = vec2f(P.size.z, 0.0);
    let dy = vec2f(0.0, P.size.w);
    let r = eye_at(c.uv + dx) - p;
    let l = p - eye_at(c.uv - dx);
    let u = eye_at(c.uv - dy) - p;
    let b = p - eye_at(c.uv + dy);
    let n = normalize(cross(select(l, r, abs(r.z) < abs(l.z)), select(b, u, abs(u.z) < abs(b.z))));
    let reach = P.ao.x;
    let turn = grain(c.at.xy + 5.588 * P.ao.y) * 6.2831853;
    let start = fract(grain(c.at.yx + 3.3) + P.ao.y * 0.618034);
    let t = normalize(cross(n, select(vec3f(1.0, 0.0, 0.0), vec3f(0.0, 1.0, 0.0), abs(n.y) < 0.9)));
    let s = cross(n, t);
    let count = i32(P.ao.w);
    var hidden = 0.0;
    for (var i = 0; i < count; i++) {
        let k = (f32(i) + start) / f32(count);
        let a = turn + f32(i) * 2.3999632;
        let q = sqrt(k * 0.96);
        let j = fract(k * 7.0 + start);
        let to = p + (t * cos(a) * q + s * sin(a) * q + n * sqrt(1.0 - k * 0.96)) * reach * mix(0.08, 1.0, j * j) + n * reach * 0.004;
        let e = P.proj * vec4f(to, 1.0);
        let uv = vec2f(e.x / e.w * 0.5 + 0.5, 0.5 - e.y / e.w * 0.5);
        if any(uv < vec2f(0.0)) || any(uv > vec2f(1.0)) { continue; }
        let z = eye_at(uv * P.rect.zw + P.rect.xy).z;
        if z - to.z > reach * 0.01 { hidden += smoothstep(0.0, 1.0, reach / max(abs(p.z - z), 1e-9)); }
    }
    return vec4f(vec3f(pow(clamp(1.0 - hidden / f32(count), 0.0, 1.0), P.ao.z)), 1.0);
}

fn far(d: f32) -> f32 { return 1.0 / max(1.0 - d, 1e-7); }

// Adds one picture to the average of those before it.
@fragment
fn fs_average(c: Spot) -> @location(0) vec4f {
    let at = vec2i(c.at.xy);
    var color = textureLoad(two, at, 0);
    if P.blend.y > 0.5 {
        let z = far(textureLoad(one, at, 0).r);
        var sum = 0.0;
        var all = 0.0;
        let last = vec2i(P.size.xy) - 1;
        for (var x = -2; x < 2; x++) {
            for (var y = -2; y < 2; y++) {
                let q = clamp(at + vec2i(x, y), vec2i(0), last);
                let k = exp(-abs(far(textureLoad(one, q, 0).r) - z) / z * 60.0) + 1e-4;
                sum += textureLoad(three, q, 0).r * k;
                all += k;
            }
        }
        color = vec4f(color.rgb * mix(1.0, sum / all, step(0.001, color.a)), color.a);
    }
    return mix(textureLoad(four, at, 0), color, P.blend.x);
}

fn neutral(x: vec3f) -> vec3f {
    let s = 0.76;
    let d = 0.15;
    let m = min(x.r, min(x.g, x.b));
    let c = x - select(0.04, m - 6.25 * m * m, m < 0.08);
    let p = max(c.r, max(c.g, c.b));
    if p < s { return c; }
    let n = 1.0 - (1.0 - s) * (1.0 - s) / (p + 1.0 - 2.0 * s);
    return mix(c * n / p, vec3f(n), 1.0 - 1.0 / (d * (p - n) + 1.0));
}
fn aces(x: vec3f) -> vec3f {
    let c = x * 0.8;
    return clamp(c * (2.51 * c + 0.03) / (c * (2.43 * c + 0.59) + 0.14), vec3f(0.0), vec3f(1.0));
}
fn agx(x: vec3f) -> vec3f {
    let m = mat3x3f(0.842479062253094, 0.0423282422610123, 0.0423756549057051, 0.0784335999999992, 0.878468636469772, 0.0784336, 0.0792237451477643, 0.0791661274605434, 0.879142973793104);
    let n = mat3x3f(1.19687900512017, -0.0528968517574562, -0.0529716355144438, -0.0980208811401368, 1.15190312990417, -0.0980434501171241, -0.0990297440797205, -0.0989611768448433, 1.15107367264116);
    let v = clamp((log2(max(m * x, vec3f(1e-10))) + 12.47393) / 16.5, vec3f(0.0), vec3f(1.0));
    let a = v * v;
    let b = a * a;
    return pow(max(n * (15.5 * b * a - 40.14 * b * v + 31.96 * b - 6.868 * a * v + 0.4298 * a + 0.1191 * v - 0.00232), vec3f(0.0)), vec3f(2.2));
}

// The surfaces, whose picture may be smaller or larger than the screen.
fn surface_at(c: Spot) -> vec4f {
    let size = vec2f(textureDimensions(two));
    if P.blend.z < 0.5 { return textureLoad(two, vec2i(c.at.xy), 0); }
    let p = c.uv * size - 0.5;
    let q = floor(p);
    let k = p - q;
    let last = vec2i(size) - 1;
    let a = clamp(vec2i(q), vec2i(0), last);
    let b = clamp(vec2i(q) + 1, vec2i(0), last);
    let top = mix(textureLoad(two, a, 0), textureLoad(two, vec2i(b.x, a.y), 0), k.x);
    return mix(top, mix(textureLoad(two, vec2i(a.x, b.y), 0), textureLoad(two, b, 0), k.x), k.y);
}

// The backdrop, the surfaces and the lines, in the colors of the screen.
@fragment
fn fs_screen(c: Spot) -> @location(0) vec4f {
    let color = surface_at(c);
    let a = clamp(color.a, 0.0, 1.0);
    var x = color.rgb / max(a, 1e-4) * P.inner.w;
    switch i32(P.lines.z) {
        case 0: { x = neutral(x); }
        case 1: { x = aces(x); }
        case 2: { x = agx(x); }
        default: {}
    }
    let o = to_srgb(x);
    // Lines are as fine as the screen, whatever the resolution of the surfaces below them.
    let at = vec2i(c.at.xy);
    var l = vec4f(0.0);
    if P.lines.x > 0.0 { l += textureLoad(three, at, 0) * P.lines.x; }
    if P.lines.y > 0.0 { l += textureLoad(four, at, 0) * P.lines.y; }
    if P.outer.w > 0.5 { return vec4f(l.rgb + o * a * (1.0 - l.a), l.a + a * (1.0 - l.a)); }
    let d = length((c.uv - vec2f(0.5, 0.44)) * vec2f(1.0, 0.9));
    let back = mix(P.inner.rgb, P.outer.rgb, smoothstep(0.0, 0.85, d));
    return vec4f(l.rgb + mix(back, o, a) * (1.0 - l.a) + (vec3_hash(c.at.xy) - 0.5) / 255.0, 1.0);
}
