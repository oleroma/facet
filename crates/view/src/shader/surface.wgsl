@group(0) @binding(1) var room_mirror: texture_cube<f32>;
@group(0) @binding(2) var room_soft: texture_cube<f32>;
@group(0) @binding(3) var smooth_sampler: sampler;
@group(0) @binding(4) var shadow_picture: texture_depth_2d;
@group(0) @binding(5) var shadow_sampler: sampler_comparison;

// The last mip of the mirror picture, which is for the roughest surface.
const ROUGHEST = 5.0;
const SHADOW_SIZE = 2048.0;

struct Corner {
    @builtin(position) at: vec4f,
    @location(0) eye: vec3f,
    @location(1) normal: vec3f,
    @location(2) bary: vec3f,
    @location(3) dev: f32,
}

fn bary(i: u32) -> vec3f { let c = i % 3u; return vec3f(f32(c == 0u), f32(c == 1u), f32(c == 2u)); }

fn corner(p: vec3f, n: vec3f, i: u32, dev: f32) -> Corner {
    let eye = F.view * vec4f(p, 1.0);
    return Corner(F.proj * eye, eye.xyz, (F.view * vec4f(n, 0.0)).xyz, bary(i), dev);
}

@vertex
fn vs_body(@builtin(vertex_index) i: u32, @location(0) p: vec3f, @location(1) n: vec4f, @location(2) face: vec4f) -> Corner {
    return corner(p, select(n.xyz, face.xyz, F.show.w > 0.5), i, 0.0);
}

fn warped(p: vec3f, to: vec3f, dev: f32) -> vec3f {
    if D.b.x > 0.5 { return mix(p, to, D.a.w); }
    // Exaggerate only movement off the surface; a vertex that slid along it changed no shape.
    var off = 1.0;
    if F.level.w != 1.0 { off = 1.0 + (F.level.w - 1.0) * smoothstep(0.0, 0.6, abs(dev) / max(distance(p, to), 1e-20)); }
    return to + (p - to) * D.a.w * off;
}

@vertex
fn vs_changed(@builtin(vertex_index) i: u32, @location(0) p: vec3f, @location(1) n: vec3f, @location(2) face: vec3f, @location(3) dev: f32, @location(4) to: vec3f) -> Corner {
    return corner(warped(p, to, dev), select(n, face, F.show.w > 0.5), i, dev);
}

// ---- Light ----

fn shadow(eye: vec3f, n: vec3f, at: vec2f) -> f32 {
    if F.light.z < 0.5 { return 1.0; }
    let s = F.to_shadow * vec4f(eye + n * F.light.w, 1.0);
    if any(s.xy < vec2f(0.0)) || any(s.xy > vec2f(1.0)) || s.z > 1.0 { return 1.0; }
    var sum = 0.0;
    let turn = grain(at) * 2.0 * PI;
    for (var i = 0; i < 5; i++) {
        let a = turn + f32(i) * 2.3999632;
        let o = vec2f(cos(a), sin(a)) * sqrt((f32(i) + 0.5) / 5.0) * 3.0 / SHADOW_SIZE;
        sum += textureSampleCompareLevel(shadow_picture, shadow_sampler, s.xy + o, s.z - 0.0004);
    }
    return sum / 5.0;
}

struct Stuff { color: vec3f, rough: f32, metal: f32, shade: f32 }

// A physical surface in the light of the room and of one lamp.
fn lit(m: Stuff, n: vec3f, v: vec3f, eye: vec3f, at: vec2f) -> vec3f {
    let diffuse = m.color * (1.0 - m.metal);
    let f0 = mix(vec3f(0.04), m.color, m.metal);
    let nv = clamp(dot(n, v), 0.0001, 1.0);
    // The lamp.
    let l = F.key.xyz;
    let nl = clamp(dot(n, l), 0.0, 1.0);
    let h = normalize(l + v);
    let nh = clamp(dot(n, h), 0.0, 1.0);
    let alpha = m.rough * m.rough;
    let a2 = alpha * alpha;
    let d = nh * nh * (a2 - 1.0) + 1.0;
    let spread = a2 / (PI * d * d);
    let hide = 0.5 / max(nl * sqrt(a2 + (1.0 - a2) * nv * nv) + nv * sqrt(a2 + (1.0 - a2) * nl * nl), 1e-6);
    let f = f0 + (1.0 - f0) * pow(1.0 - clamp(dot(v, h), 0.0, 1.0), 5.0);
    var direct = 0.0;
    if nl > 0.0 && F.key.w > 0.0 { direct = nl * F.key.w * shadow(eye, n, at); }
    var out = direct * (diffuse / PI + f * spread * hide);
    // The room.
    let r4 = m.rough * m.rough * m.rough * m.rough;
    let mirror = normalize(mix(reflect(-v, n), n, r4));
    let glossy = textureSampleLevel(room_mirror, smooth_sampler, (F.to_room * vec4f(mirror, 0.0)).xyz, m.rough * ROUGHEST).rgb * F.light.x;
    let soft = textureSampleLevel(room_soft, smooth_sampler, (F.to_room * vec4f(n, 0.0)).xyz, 0.0).rgb * F.light.x;
    let c = m.rough * vec4f(-1.0, -0.0275, -0.572, 0.022) + vec4f(1.0, 0.0425, 1.04, -0.04);
    let x = min(c.x * c.x, exp2(-9.28 * nv)) * c.x + c.y;
    let ab = vec2f(-1.04, 1.04) * x + c.zw;
    let once = f0 * ab.x + ab.y;
    let lost = 1.0 - (ab.x + ab.y);
    let average = f0 + (1.0 - f0) * 0.047619;
    let again = once * average / (1.0 - lost * average) * lost;
    out += (glossy * once + again * soft + diffuse * (soft + F.light.y / PI)) * m.shade;
    return out;
}

// Surfaces that bend within a pixel are rougher there, or they would sparkle.
fn rougher(rough: f32, n: vec3f) -> f32 {
    let d = max(abs(dpdx(n)), abs(dpdy(n)));
    return min(max(rough, 0.045) + max(max(d.x, d.y), d.z), 1.0);
}

// ---- Ways of shading ----

fn clay(n: vec3f, v: vec3f) -> vec3f {
    let up = n.y * 0.5 + 0.5;
    let lamp = max(dot(n, normalize(vec3f(-0.45, 0.65, 0.6))), 0.0);
    let rim = pow(1.0 - abs(dot(n, v)), 3.0);
    let shine = pow(max(dot(reflect(-v, n), normalize(vec3f(-0.4, 0.7, 0.6))), 0.0), 24.0);
    return vec3f(0.16, 0.17, 0.2) * up + vec3f(0.95, 0.92, 0.88) * lamp * 0.8 + vec3f(0.35, 0.42, 0.55) * rim * 0.5 + shine * 0.18 + 0.05;
}
fn steel(n: vec3f, v: vec3f) -> vec3f {
    let r = reflect(-v, n);
    let t = r.y * 0.5 + 0.5;
    let band = smoothstep(0.45, 0.52, t) * 0.75 + smoothstep(0.78, 0.86, t) * 0.6 - smoothstep(0.6, 0.72, t) * 0.35;
    return vec3f(0.08, 0.085, 0.095) + vec3f(0.93, 0.95, 1.0) * band + pow(max(r.x * 0.6 + r.y * 0.5 + r.z * 0.3, 0.0), 10.0) * 0.7;
}
fn turbo(k: f32) -> vec3f {
    let x = clamp(k, 0.0, 1.0);
    let v = vec4f(1.0, x, x * x, x * x * x);
    let w = v.zw * v.z;
    let c = vec3f(
        dot(v, vec4f(0.13572138, 4.6153926, -42.66032258, 132.13108234)) + dot(w, vec2f(-152.94239396, 59.28637943)),
        dot(v, vec4f(0.09140261, 2.19418839, 4.84296658, -14.18503333)) + dot(w, vec2f(4.27729857, 2.82956604)),
        dot(v, vec4f(0.1066733, 12.64194608, -60.58204836, 110.36276771)) + dot(w, vec2f(-89.90310912, 27.34824973)));
    return pow(clamp(c, vec3f(0.0), vec3f(1.0)), vec3f(2.2));
}
fn diverge(s: f32) -> vec3f {
    let a = abs(s);
    let lo = mix(vec3f(0.0, 0.55, 0.95), vec3f(0.02, 0.16, 0.8), a);
    let hi = mix(vec3f(1.0, 0.45, 0.02), vec3f(0.86, 0.02, 0.05), a);
    return mix(vec3f(0.62), select(hi, lo, s < 0.0), smoothstep(0.0, 0.28, a) * 0.75 + 0.25 * a);
}

const STUDIO = 0u;
const CLAY = 1u;
const STEEL = 2u;
const ZEBRA = 3u;
const NORMALS = 4u;
const FLAT = 5u;
const HEAT_OFF = 0u;
const HEAT_SIGNED = 1u;

fn paint(c: Corner, front: bool, changed: bool) -> vec4f {
    let v = normalize(-c.eye);
    // Change per pixel across a border. fwidth would make it up to 1.4 times wider on slanted ones.
    let slope = max(length(vec2f(dpdx(c.dev), dpdy(c.dev))), 1e-20);
    let across = vec3f(length(vec2f(dpdx(c.bary.x), dpdy(c.bary.x))), length(vec2f(dpdx(c.bary.y), dpdy(c.bary.y))), length(vec2f(dpdx(c.bary.z), dpdy(c.bary.z))));
    var n = normalize(c.normal);
    if F.show.w > 0.5 {
        // Rounding can turn a triangle thinner than a pixel around; its own normal still knows the outside.
        if dot(n, v) < 0.0 { n = -n; }
    } else if !front { n = -n; }
    let bent = normalize(cross(dpdy(c.eye), dpdx(c.eye)));
    if F.level.w != 1.0 { n = bent; }
    let rough = rougher(D.surface.x, n);
    if F.cap.w > 0.5 && dot(c.eye, F.clip.xyz) + F.clip.w < 0.0 { discard; }

    var base = D.color.rgb;
    var on = 1.0;
    var tinted = 1.0;
    var k = 0.0;
    var hue = vec3f(0.0);
    let old = D.b.x > 0.5;
    let ghost = D.a.x > 0.5;
    if changed {
        let size = abs(c.dev);
        on = clamp((size - F.level.x) / slope + 0.5, 0.0, 1.0);
        let grows = select(c.dev > 0.0, c.dev < 0.0, old);
        // Old surface inside the new shape is buried under added material; only the part outside is gone.
        if ghost && (on <= 0.0 || grows) { discard; }
        if F.show.z > 0.5 && on <= 0.0 { discard; }
        if D.a.z > 0.5 { tinted = on; }
        k = level(max(size, F.level.x * 1.0001)) * on;
        hue = hot(select(F.del.rgb, F.add.rgb, grows), k);
        let share = pow(clamp(size / F.level.y, 0.0, 1.0), 0.7);
        if F.kind.x == HEAT_OFF {
            base = mix(base, hue, on * mix(0.62, 1.0, k));
            base = mix(base, F.topo.rgb, (1.0 - on) * F.topo.w * 0.4);
        } else if F.kind.x == HEAT_SIGNED {
            base = mix(base, diverge(sign(c.dev) * select(1.0, -1.0, old) * share), on);
        } else {
            base = mix(base, turbo(0.06 + 0.9 * share), on);
        }
    }
    base = mix(base, D.tint.rgb, D.tint.w * tinted);

    var out: vec3f;
    switch F.kind.y {
        case CLAY: { out = clay(n, v) * base * 1.35; }
        case STEEL: { out = steel(n, v) * mix(vec3f(1.0), base * 1.5, 0.55); }
        case ZEBRA: {
            let r = reflect(-v, n);
            let s = sin(atan2(r.y, length(r.xz)) * 26.0);
            let a = max(length(vec2f(dpdx(s), dpdy(s))), 0.001);
            out = mix(vec3f(0.02), vec3f(0.95), smoothstep(-a, a, s)) * mix(vec3f(1.0), base * 1.4, 0.5);
        }
        case NORMALS: { out = pow(n * 0.5 + 0.5, vec3f(2.2)); }
        case FLAT: { out = base * 0.9; }
        default: { out = lit(Stuff(base, rough, D.surface.y, 1.0), n, v, c.eye, c.at.xy); }
    }
    // Big changes light up by themselves, so shadow and angle cannot hide them.
    if F.kind.x == HEAT_OFF { out += hue * k * k * 0.42; }
    if !front {
        if F.cap.w > 0.5 {
            let px = F.depth_scale.z;
            let stripe = smoothstep(0.35, 0.65, abs(fract((c.at.x - c.at.y) / (9.0 * px)) - 0.5) * 2.0);
            out = mix(F.cap.rgb, F.cap.rgb * 0.72, stripe);
            if k > 0.0 { out = mix(out, hue, 0.75); }
        } else if F.show.y > 0.5 { out = vec3f(0.75, 0.08, 0.5) * (0.35 + 0.65 * abs(dot(n, v))); }
    }
    if F.wire.w > 0.0 {
        let wide = F.wire.w * F.depth_scale.z;
        let e = smoothstep(across * (wide * 0.5 - 0.5), across * (wide * 0.5 + 0.6), c.bary);
        // Fade out where triangles are smaller than the line, instead of going solid.
        let dense = max(max(across.x, across.y), across.z) * wide;
        let w = (1.0 - min(min(e.x, e.y), e.z)) * (1.0 - smoothstep(0.35, 1.1, dense) * 0.85);
        out = mix(out, F.wire.rgb, w * 0.85);
    }
    let f = 1.0 - abs(dot(n, v));
    if ghost { return vec4f(hue * (0.55 + 0.5 * f + 0.35 * k), clamp(0.24 + 0.2 * k + 0.4 * f * f, 0.0, 0.9) * on); }
    if D.a.y > 0.5 {
        let a = 0.07 + 0.75 * pow(f, 2.2);
        return vec4f(mix(base * (0.5 + f), hue, step(0.001, k) * 0.9), select(a, max(a, 0.45), k > 0.0));
    }
    return vec4f(out, 1.0);
}

@fragment
fn fs_body(c: Corner, @builtin(front_facing) front: bool) -> @location(0) vec4f { return paint(c, front, false); }
@fragment
fn fs_changed(c: Corner, @builtin(front_facing) front: bool) -> @location(0) vec4f { return paint(c, front, true); }

// ---- The materials of the file ----

struct Rich {
    @builtin(position) at: vec4f,
    @location(0) eye: vec3f,
    @location(1) normal: vec3f,
    @location(2) uv: vec2f,
    @location(3) color: vec4f,
}

@group(2) @binding(0) var color_map: texture_2d<f32>;
@group(2) @binding(1) var color_sampler: sampler;
@group(2) @binding(2) var normal_map: texture_2d<f32>;
@group(2) @binding(3) var normal_sampler: sampler;
@group(2) @binding(4) var rough_map: texture_2d<f32>;
@group(2) @binding(5) var rough_sampler: sampler;
@group(2) @binding(6) var glow_map: texture_2d<f32>;
@group(2) @binding(7) var glow_sampler: sampler;
@group(2) @binding(8) var shade_map: texture_2d<f32>;
@group(2) @binding(9) var shade_sampler: sampler;

@vertex
fn vs_rich(@location(0) p: vec3f, @location(1) n: vec4f, @location(5) uv: vec2f, @location(6) color: vec4f) -> Rich {
    let eye = F.view * vec4f(p, 1.0);
    return Rich(F.proj * eye, eye.xyz, (F.view * vec4f(n.xyz, 0.0)).xyz, uv, color);
}

fn placed(i: i32, uv: vec2f) -> vec2f {
    let p = vec3f(uv, 1.0);
    return vec2f(dot(D.place[i * 2].xyz, p), dot(D.place[i * 2 + 1].xyz, p));
}

@fragment
fn fs_rich(c: Rich, @builtin(front_facing) front: bool) -> @location(0) vec4f {
    let color = textureSample(color_map, color_sampler, placed(0, c.uv));
    let bump_uv = placed(1, c.uv);
    let bump = textureSample(normal_map, normal_sampler, bump_uv).xyz * 2.0 - 1.0;
    let rm = textureSample(rough_map, rough_sampler, placed(2, c.uv));
    let glow = textureSample(glow_map, glow_sampler, placed(3, c.uv)).rgb;
    let shade = textureSample(shade_map, shade_sampler, placed(4, c.uv)).r;
    let q0 = dpdx(c.eye);
    let q1 = -dpdy(c.eye);
    let s0 = dpdx(bump_uv);
    let s1 = -dpdy(bump_uv);
    var n = normalize(c.normal);
    if !front { n = -n; }
    if D.has.y > 0.5 {
        let a = cross(q1, n);
        let b = cross(n, q0);
        let t = a * s0.x + b * s1.x;
        let u = a * s0.y + b * s1.y;
        let det = max(dot(t, t), dot(u, u));
        let k = select(0.0, inverseSqrt(det), det > 0.0);
        n = normalize(t * k * bump.x * D.surface.z - u * k * bump.y * D.surface.z + n * bump.z);
    }
    let bent = rougher(1.0, n);
    let v = normalize(-c.eye);
    if F.cap.w > 0.5 && dot(c.eye, F.clip.xyz) + F.clip.w < 0.0 { discard; }
    var base = D.color * c.color;
    if D.has.x > 0.5 { base *= color; }
    if base.a < D.surface.w { discard; }
    var out = base.rgb;
    if D.glow.w < 0.5 {
        var m = Stuff(base.rgb, min(max(D.surface.x, 0.045), 1.0), D.surface.y, 1.0);
        if D.has.z > 0.5 { m.rough = max(m.rough * rm.g, 0.045); m.metal *= rm.b; }
        if D.more.x > 0.5 { m.shade = shade; }
        m.rough = min(m.rough, bent);
        out = lit(m, n, v, c.eye, c.at.xy);
        out += D.glow.rgb * select(vec3f(1.0), glow, D.has.w > 0.5);
    }
    return vec4f(out, base.a);
}

// ---- Shadows ----

@vertex
fn vs_body_shadow(@location(0) p: vec3f) -> @builtin(position) vec4f { return F.proj * (F.view * vec4f(p, 1.0)); }
@vertex
fn vs_changed_shadow(@location(0) p: vec3f, @location(3) dev: f32, @location(4) to: vec3f) -> @builtin(position) vec4f {
    return F.proj * (F.view * vec4f(warped(p, to, dev), 1.0));
}

// ---- The floor ----

struct Floor { @builtin(position) at: vec4f, @location(0) p: vec3f, @location(1) eye: vec3f }

fn floor_corner(i: u32, height: f32) -> Floor {
    let c = vec2f(f32(i & 1u), f32(i >> 1u)) - 0.5;
    let p = vec3f(F.grid.x + c.x * F.grid.w, height, F.grid.z + c.y * F.grid.w);
    let eye = F.world * vec4f(p, 1.0);
    return Floor(F.proj * eye, p, eye.xyz);
}
@vertex
fn vs_grid(@builtin(vertex_index) i: u32) -> Floor { return floor_corner(i, F.grid.y); }
@vertex
fn vs_ground(@builtin(vertex_index) i: u32) -> Floor { return floor_corner(i, F.grid_look.w); }

fn rows(p: vec2f, step: f32, width: f32, slope: vec2f) -> f32 {
    let f = slope / step;
    let g = abs(fract(p / step - 0.5) - 0.5) / max(f, vec2f(1e-6));
    let k = 1.0 - smoothstep(vec2f(width - 0.5), vec2f(width + 0.5), g);
    return max(k.x, k.y) * (1.0 - smoothstep(0.25, 0.6, max(f.x, f.y)));
}

@fragment
fn fs_grid(c: Floor) -> @location(0) vec4f {
    let p = c.p.xz;
    let slope = vec2f(length(vec2f(dpdx(p.x), dpdy(p.x))), length(vec2f(dpdx(p.y), dpdy(p.y))));
    let far = 1.0 - smoothstep(0.25, 1.0, length(p - F.grid.xz) / F.grid_look.y);
    var a = max(rows(p, F.grid_look.x, 0.5, slope) * 0.22, rows(p, F.grid_look.x * 10.0, 0.6, slope) * 0.5);
    let axis = 1.0 - smoothstep(vec2f(0.6), vec2f(1.6), abs(p.yx) / slope.yx);
    var color = mix(F.grid_color.rgb, vec3f(0.391, 0.080, 0.107), axis.x);
    color = mix(color, vec3f(0.069, 0.153, 0.392), axis.y);
    a = max(a, max(axis.x, axis.y) * 0.8);
    return vec4f(color, a * far * F.grid_look.z);
}

@fragment
fn fs_ground(c: Floor) -> @location(0) vec4f {
    return vec4f(0.0, 0.0, 0.0, (1.0 - shadow(c.eye, vec3f(0.0), c.at.xy)) * F.grid_color.w);
}
