// Is a place on the model visible? Lines and points ask this about their own middle and then show at full width or not
// at all. Testing each pixel's depth instead would let the surface that a line lies on cut into it, by an amount that
// changes with the angle, and the line would look jagged from some places and fine from others.
@group(0) @binding(1) var depth_picture: texture_2d<f32>;

fn deep(q: vec2f) -> f32 { return textureLoad(depth_picture, vec2i(clamp(q, F.depth_from.xy, F.depth_from.zw)), 0).r; }
// How much depth one pixel of distance towards the eye is.
fn pixel_depth(z: f32) -> f32 { return select(abs(F.lens.x), abs(z + F.lens.x), F.lens.z > 0.5) * F.lens.y; }

struct Stroke {
    @builtin(position) at: vec4f,
    @location(0) @interpolate(flat) ends: vec4f,    // both ends in pixels
    @location(1) @interpolate(flat) depth: vec3f,   // depth at both ends, half the width
    @location(2) @interpolate(flat) look: vec3f,    // size of the change; 1 for new triangles only; 1 inside a flat face
    @location(3) @interpolate(flat) part: vec2f,    // from where to where along the line this is
}

const OUTLINE = 0;
const CHANGED = 1;
const TRAVEL = 2;

fn on_screen(c: vec4f) -> vec2f { return vec2f(c.x / c.w * 0.5 + 0.5, 0.5 - c.y / c.w * 0.5) * F.screen.xy; }

// How far around the picture lines are kept, where 1 is its edge.
const AROUND = 1.5;

// Leaves of a part of a line what is on the inner side of a plane, given how far inside both ends of the whole line are.
// Nothing is left when it ends before it begins.
fn cut(part: vec2f, da: f32, db: f32) -> vec2f {
    if da < 0.0 && db < 0.0 { return vec2f(1.0, 0.0); }
    if da < 0.0 { return vec2f(max(part.x, da / (da - db)), part.y); }
    if db < 0.0 { return vec2f(part.x, min(part.y, da / (da - db))); }
    return part;
}

fn stroke(i: u32, a0: vec3f, b0: vec3f, width: f32, look: vec3f, shown: bool) -> Stroke {
    let nothing = Stroke(vec4f(2.0, 2.0, 2.0, 1.0), vec4f(0.0), vec3f(0.0), vec3f(0.0), vec2f(0.0));
    if !shown { return nothing; }
    var m = F.view;
    if D.b.w > 0.5 { m = F.world; }
    let a = m * vec4f(a0, 1.0);
    let b = m * vec4f(b0, 1.0);
    let pa = F.proj * a;
    let pb = F.proj * b;
    // Keep the part in front of the eye, that the section leaves, and that is near the picture. An edge that passes
    // close to the eye ends a million pixels away, more than the graphics chips of phones can place.
    var part = vec2f(0.0, 1.0);
    if F.lens.z > 0.5 {
        let near = F.proj[3][2] / F.proj[2][2] * 1.0001;
        part = cut(part, -a.z - near, -b.z - near);
    }
    if F.cap.w > 0.5 && D.b.w < 0.5 {
        part = cut(part, dot(a.xyz, F.clip.xyz) + F.clip.w, dot(b.xyz, F.clip.xyz) + F.clip.w);
    }
    part = cut(part, pa.w * AROUND - pa.x, pb.w * AROUND - pb.x);
    part = cut(part, pa.w * AROUND + pa.x, pb.w * AROUND + pb.x);
    part = cut(part, pa.w * AROUND - pa.y, pb.w * AROUND - pb.y);
    part = cut(part, pa.w * AROUND + pa.y, pb.w * AROUND + pb.y);
    if part.x > part.y { return nothing; }
    let ca = F.proj * mix(a, b, part.x);
    let cb = F.proj * mix(a, b, part.y);
    let sa = on_screen(ca);
    let sb = on_screen(cb);
    let h = width * F.depth_scale.z * 0.5;
    let len = length(sb - sa);
    let dir = select(vec2f(1.0, 0.0), (sb - sa) / max(len, 1e-12), len > 1e-6);
    // A flat strip on the screen. Giving it the depth of the ends would bend its width between them.
    let along = f32(i & 1u);
    let side = f32(i >> 1u) * 2.0 - 1.0;
    let p = mix(sa, sb, along) + (vec2f(-dir.y, dir.x) * side + dir * (along * 2.0 - 1.0)) * (h + 1.0);
    let at = p / F.screen.xy * 2.0 - 1.0;
    return Stroke(vec4f(at.x, -at.y, 0.0, 1.0), vec4f(sa, sb) + F.screen.zwzw, vec3f(ca.z / ca.w, cb.z / cb.w, h), look, part);
}

fn warp(p: vec3f, to: vec3f) -> vec3f {
    if D.b.x > 0.5 { return mix(p, to, D.a.w); }
    return to + (p - to) * D.a.w * F.level.w;
}

@vertex
fn vs_outline(@builtin(vertex_index) i: u32, @location(0) a: vec3f, @location(1) b: vec3f) -> Stroke {
    return stroke(i, a, b, D.c.x, vec3f(0.0), true);
}
@vertex
fn vs_changed(@builtin(vertex_index) i: u32, @location(0) a: vec3f, @location(1) b: vec3f, @location(2) ta: vec3f, @location(3) tb: vec3f, @location(4) value: f32) -> Stroke {
    let inner = value < 0.0;
    let k = level(abs(value));
    let fresh = k == 0.0;
    var width = D.c.x + D.c.y * k;
    if inner { width = D.c.x * 0.8; }
    if fresh { width = D.c.x * 0.75; }
    let shown = !(fresh && F.topo.w < 0.5) && !(inner && F.show.x < 0.5);
    return stroke(i, warp(a, ta), warp(b, tb), width, vec3f(k, f32(fresh), f32(inner)), shown);
}
@vertex
fn vs_travel(@builtin(vertex_index) i: u32, @location(0) p: vec3f, @location(1) to: vec3f, @location(2) value: f32) -> Stroke {
    let k = level(value);
    return stroke(i, to, to + (p - to) * F.level.w, D.c.x + D.c.y * 0.6 * k, vec3f(k, 0.0, 0.0), k > 0.0);
}

fn seen(a0: vec2f, b0: vec2f, depth: vec3f, t: f32) -> f32 {
    let a = a0 * F.depth_scale.xy;
    let ab = b0 * F.depth_scale.xy - a;
    let len = length(ab);
    let d = select(vec2f(1.0, 0.0), ab / max(len, 1e-12), len > 1e-4);
    let n = vec2f(-d.y, d.x);
    let c = a + ab * t;
    let z = mix(depth.x, depth.y, t);
    let slope = (depth.y - depth.x) / max(len, 1.0);
    // A surface through the line falls away from it evenly to each side, however steep it is on the screen.
    // How steep is measured further out, where neither rounding to pixels nor something in front confuses it.
    // It must be the surface that is in the middle too: a floor may be steep while a wall in front hides the line.
    let px = pixel_depth(z);
    var steep = 0.0;
    let q0 = floor(c) + 0.5;
    let r0 = deep(q0) - slope * dot(q0 - c, d);
    let x0 = dot(q0 - c, n);
    for (var s = -1.0; s < 2.0; s += 2.0) {
        var r: array<f32, 3>;
        var x: array<f32, 3>;
        for (var i = 0; i < 3; i++) {
            let q = floor(c + n * s * (1.2 + 1.2 * f32(i))) + 0.5;
            r[i] = deep(q) - slope * dot(q - c, d);
            x[i] = dot(q - c, n);
        }
        let k1 = (r[1] - r[0]) / (x[1] - x[0]);
        let k2 = (r[2] - r[1]) / (x[2] - x[1]);
        let k = select(k2, k1, abs(k1) < abs(k2));
        if abs(r[0] + k * (x0 - x[0]) - r0) < px + 0.4 * abs(k) { steep = max(steep, abs(k)); }
    }
    let room = 1.5 * px + 1.3 * steep + 3e-7;
    return smoothstep(-1.6 * room, -room, r0 - z);
}

fn ink(c: Stroke, kind: i32) -> vec4f {
    let a = c.ends.xy;
    let ab = c.ends.zw - a;
    let p = c.at.xy;
    let t = clamp(dot(p - a, ab) / max(dot(ab, ab), 1e-12), 0.0, 1.0);
    let h = c.depth.z;
    let k = c.look.x;
    var o = clamp(h - length(p - a - ab * t) + 0.5, 0.0, min(1.0, 2.0 * h));
    if o <= 0.0 { discard; }
    var color = D.color.rgb;
    let px = F.depth_scale.z;
    if kind == OUTLINE { o *= D.color.a; }
    if kind == CHANGED {
        if c.look.y > 0.5 {
            color = F.topo.rgb;
            o *= 0.7;
        } else {
            color = mix(mix(F.add.rgb, vec3f(1.0), 0.55), vec3f(1.0), k * 0.5);
            if D.b.x > 0.5 { color = hot(F.del.rgb, k) * 1.1; }
            o *= select(0.6 + 0.4 * k, 0.3 * clamp(D.b.y / (16.0 * px), 0.0, 1.0), c.look.z > 0.5);
        }
    }
    if kind == TRAVEL {
        color = hot(F.moved.rgb, k) * 1.15;
        o *= mix(0.25, 1.0, mix(c.part.x, c.part.y, t)) * clamp(D.b.y / (12.0 * px), 0.0, 1.0);
    }
    o *= mix(D.b.z, 1.0, seen(a, c.ends.zw, c.depth, t));
    // The colors of the screen, already multiplied: these pixels go on top of the finished picture.
    return vec4f(to_srgb(color) * o, o);
}

@fragment
fn fs_outline(c: Stroke) -> @location(0) vec4f { return ink(c, OUTLINE); }
@fragment
fn fs_changed(c: Stroke) -> @location(0) vec4f { return ink(c, CHANGED); }
@fragment
fn fs_travel(c: Stroke) -> @location(0) vec4f { return ink(c, TRAVEL); }

// ---- Points ----

struct Dot {
    @builtin(position) at: vec4f,
    @location(0) from_middle: vec2f,
    @location(1) @interpolate(flat) look: vec4f,   // size of the change, 0 added or removed 1 moved 2 new triangles, radius, how visible
}

fn steepness(q: vec2f, d: vec2f) -> f32 {
    let far = deep(q + d * 2.0);
    return min(abs(far - deep(q + d)), abs(deep(q + d * 3.0) - far));
}

@vertex
fn vs_point(@builtin(vertex_index) i: u32, @location(0) p: vec3f, @location(1) to: vec3f, @location(2) value: f32, @location(3) moved: f32) -> Dot {
    let nothing = Dot(vec4f(2.0, 2.0, 2.0, 1.0), vec2f(0.0), vec4f(0.0));
    let k = level(value);
    let eye = F.view * vec4f(warp(p, to), 1.0);
    let c = F.proj * eye;
    if (k == 0.0 && F.topo.w < 0.5) || c.w <= 0.0 { return nothing; }
    if F.cap.w > 0.5 && dot(eye.xyz, F.clip.xyz) + F.clip.w < 0.0 { return nothing; }
    let size = min(D.c.z * select(0.9 + 1.2 * k, 0.7, k == 0.0) * F.depth_scale.z, D.b.y);
    let z = c.z / c.w;
    let middle = on_screen(c);
    let q = floor((middle + F.screen.zw) * F.depth_scale.xy) + 0.5;
    let steep = max(max(steepness(q, vec2f(1.0, 0.0)), steepness(q, vec2f(-1.0, 0.0))), max(steepness(q, vec2f(0.0, 1.0)), steepness(q, vec2f(0.0, -1.0))));
    let room = 1.5 * pixel_depth(z) + 1.3 * steep + 3e-7;
    let visible = mix(D.b.z, 1.0, smoothstep(-1.6 * room, -room, deep(q) - z));
    if visible <= 0.0 { return nothing; }
    let o = (vec2f(f32(i & 1u), f32(i >> 1u)) * 2.0 - 1.0) * (size * 0.5 + 1.0);
    let at = (middle + o) / F.screen.xy * 2.0 - 1.0;
    return Dot(vec4f(at.x, -at.y, 0.0, 1.0), o, vec4f(k, select(moved, 2.0, k == 0.0), size * 0.5, visible));
}

@fragment
fn fs_point(c: Dot) -> @location(0) vec4f {
    let k = c.look.x;
    let big = c.look.z;
    let r = length(c.from_middle);
    let a = clamp(big - r + 0.5, 0.0, 1.0) * c.look.w;
    if a < 0.004 { discard; }
    var color = F.add.rgb;
    if D.b.x > 0.5 { color = F.del.rgb; }
    if c.look.y > 0.5 { color = F.moved.rgb; }
    if c.look.y > 1.5 { color = F.topo.rgb; }
    color = hot(color, k);
    color = mix(color, vec3f(0.02), smoothstep(big * 0.62, big * 0.8, r) * 0.75);
    color = mix(color, vec3f(1.0), (1.0 - smoothstep(0.0, big * 0.42, r)) * 0.7 * k);
    return vec4f(to_srgb(color) * a, a);
}
