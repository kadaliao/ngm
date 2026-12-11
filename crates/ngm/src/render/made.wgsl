// Pictures an SVG filter makes of nothing but its own primitives:
// feTurbulence's noise and what floods, color matrices, merges, transfer
// tables, blends and lights make of it, a pixel a thread. noise.rs
// compiles a picture to words (`Picture::kernel`); render/made.rs runs it,
// a pass for each light's heights, then one for the picture.
//
// Noise is the SVG specification's, as Skia makes it on the GPU (the
// rules are in noise.rs). Every primitive's result is held as Chromium
// holds it, premultiplied in 8 bits (`held`).

struct Job {
    // The pixels made: x, y in the frame, width, height.
    area: vec4<i32>,
    // From the frame's pixels to the element's space: a, b, c, d, then e, f.
    m: vec4<f32>,
    t: vec4<f32>,
    // Where the pass's header is in `words`.
    start: u32,
    // Where its heights go in `heights`, or NONE: it makes the picture.
    into: u32,
    // Its colors are linear, to be encoded as sRGB.
    encode: u32,
    pad: u32,
}

@group(0) @binding(0) var<uniform> job: Job;
@group(0) @binding(1) var<storage, read> words: array<u32>;
@group(0) @binding(2) var<storage, read_write> heights: array<u32>;
@group(0) @binding(3) var picture: texture_storage_2d<rgba8unorm, write>;

const NONE: u32 = 0xffffffffu;

const END: u32 = 0u;
const NOISE: u32 = 1u;
const FLOOD: u32 = 2u;
const MATRIX: u32 = 3u;
const OVER_BEGIN: u32 = 4u;
const OVER_ITEM: u32 = 5u;
const OVER_END: u32 = 6u;
const IN: u32 = 7u;
const OUT: u32 = 8u;
const TRANSFER: u32 = 9u;
const LIGHT: u32 = 10u;
const BLEND: u32 = 11u;

// sRGB's encoding of a linear value.
fn encoded(v: f32) -> f32 {
    if v <= 0.0031308 {
        return v * 12.92;
    }
    return 1.055 * pow(v, 1.0 / 2.4) - 0.055;
}

fn f(i: u32) -> f32 {
    return bitcast<f32>(words[i]);
}

// A color as a primitive is handed it: Chromium keeps what the one before
// made premultiplied in 8 bits, so a color of little alpha is coarse, and
// one of none is no color (measured: #1e293b flooded in linear light
// comes out 28, 42, 59).
fn held(c: vec4<f32>) -> vec4<f32> {
    let alpha = floor(c.a * 255.0 + 0.5);
    if alpha <= 0.0 {
        return vec4(0.0);
    }
    let color = min(floor(c.rgb * c.a * 255.0 + 0.5) / alpha, vec3(1.0));
    return vec4(color, alpha / 255.0);
}

// A noise's table at `t`: frequency x, y; whether it wraps, and where;
// octaves; fractal; then the lattice (256 words) and each channel's
// gradients (256 pairs).
fn gradient(g: u32, corner: u32, dx: f32, dy: f32) -> f32 {
    return f(g + corner * 2u) * dx + f(g + corner * 2u + 1u) * dy;
}

fn noise(t: u32, at: vec2<f32>) -> vec4<f32> {
    let frequency = vec2(f(t), f(t + 1u));
    let wraps = words[t + 2u] != 0u;
    var wrap = vec2(f(t + 3u), f(t + 4u));
    let octaves = words[t + 5u];
    let fractal = words[t + 6u] != 0u;
    let lattice = t + 8u;
    let gradients = t + 264u;
    var n = (at + 0.5) * frequency;
    var ratio = 1.0;
    var sum = vec4(0.0);
    for (var o = 0u; o < octaves; o++) {
        var low = floor(n);
        let part = n - low;
        var high = low + 1.0;
        if wraps {
            low = select(low, low - wrap, low >= wrap);
            high = select(high, high - wrap, high >= wrap);
            wrap *= 2.0;
        }
        let ease = part * part * (3.0 - 2.0 * part);
        // Lines across the page are looked up in the lattice; lines down
        // are added to them as they are.
        let lx = i32(words[lattice + u32(i32(low.x) & 255)]);
        let hx = i32(words[lattice + u32(i32(high.x) & 255)]);
        let ly = i32(low.y);
        let hy = i32(high.y);
        let c0 = u32((lx + ly) & 255);
        let c1 = u32((hx + ly) & 255);
        let c2 = u32((lx + hy) & 255);
        let c3 = u32((hx + hy) & 255);
        for (var ch = 0u; ch < 4u; ch++) {
            let g = gradients + ch * 512u;
            var u = gradient(g, c0, part.x, part.y);
            var v = gradient(g, c1, part.x - 1.0, part.y);
            let top = u + (v - u) * ease.x;
            u = gradient(g, c2, part.x, part.y - 1.0);
            v = gradient(g, c3, part.x - 1.0, part.y - 1.0);
            let bottom = u + (v - u) * ease.x;
            let value = top + (bottom - top) * ease.y;
            sum[ch] += select(abs(value), value, fractal) * ratio;
        }
        n *= 2.0;
        ratio *= 0.5;
    }
    if fractal {
        sum = sum * 0.5 + 0.5;
    }
    return clamp(sum, vec4(0.0), vec4(1.0));
}

fn unit(v: vec3<f32>) -> vec3<f32> {
    let size = sqrt(v.x * v.x + v.y * v.y + v.z * v.z);
    return select(v, v / size, size > 0.0);
}

// A height of the pass's area, its edges carried on outside it.
fn height(base: u32, i: i32, j: i32) -> f32 {
    let x = clamp(i, 0, job.area.z - 1);
    let y = clamp(j, 0, job.area.w - 1);
    return f32(heights[base + u32(y * job.area.z + x)]) / 255.0;
}

// The light at pixel (i, j) of the area, straight. Its record at `r`:
// where its heights are, the surface's depth, a distant light's way (if
// the next word says so), a point's place, a spot's way, falloff and
// cutoff (if one), its color, a specular exponent (if one).
fn light(r: u32, i: i32, j: i32) -> vec4<f32> {
    let base = words[r];
    let a = height(base, i, j);
    // Sobel's kernel, a quarter of it.
    let nx = 0.25 * (height(base, i + 1, j - 1) + 2.0 * height(base, i + 1, j) + height(base, i + 1, j + 1))
        - 0.25 * (height(base, i - 1, j - 1) + 2.0 * height(base, i - 1, j) + height(base, i - 1, j + 1));
    let ny = 0.25 * (height(base, i - 1, j + 1) + 2.0 * height(base, i, j + 1) + height(base, i + 1, j + 1))
        - 0.25 * (height(base, i - 1, j - 1) + 2.0 * height(base, i, j - 1) + height(base, i + 1, j - 1));
    let depth = f(r + 1u);
    let normal = unit(vec3(-depth * nx, -depth * ny, 1.0));
    var to_light: vec3<f32>;
    if words[r + 2u] != 0u {
        to_light = vec3(f(r + 3u), f(r + 4u), f(r + 5u));
    } else {
        let here = vec3(f32(job.area.x) + f32(i) + 0.5, f32(job.area.y) + f32(j) + 0.5, depth * a);
        to_light = unit(vec3(f(r + 6u), f(r + 7u), f(r + 8u)) - here);
    }
    var color = vec3(f(r + 15u), f(r + 16u), f(r + 17u));
    if words[r + 9u] != 0u {
        let way = vec3(f(r + 10u), f(r + 11u), f(r + 12u));
        let falloff = f(r + 13u);
        let cutoff = f(r + 14u);
        let facing = -dot(to_light, way);
        var scale = 0.0;
        if facing >= cutoff + 0.016 {
            scale = pow(facing, falloff);
        } else if facing >= cutoff {
            scale = pow(facing, falloff) * (facing - cutoff) / 0.016;
        }
        color *= scale;
    }
    if words[r + 18u] == 0u {
        let k = dot(normal, to_light);
        return vec4(clamp(k * color, vec3(0.0), vec3(1.0)), 1.0);
    }
    let halfway = unit(vec3(to_light.x, to_light.y, to_light.z + 1.0));
    var k = dot(normal, halfway);
    k = select(0.0, pow(k, f(r + 19u)), k > 0.0);
    let c = clamp(k * color, vec3(0.0), vec3(1.0));
    let alpha = max(c.r, max(c.g, c.b));
    if alpha > 0.0 {
        return vec4(c / alpha, alpha);
    }
    return vec4(0.0);
}

fn hard(b: f32, s: f32) -> f32 {
    if s <= 0.5 {
        return b * 2.0 * s;
    }
    let t = 2.0 * s - 1.0;
    return b + t - b * t;
}

// A channel of feBlend's mode from what is under (b) and on it (s),
// straight (Compositing and Blending's B(cb, cs)), in noise.rs `Blend`'s
// order.
fn blended(mode: u32, b: f32, s: f32) -> f32 {
    switch mode {
        case 0u: { return b * s; }
        case 1u: { return b + s - b * s; }
        case 2u: { return hard(s, b); }
        case 3u: { return min(b, s); }
        case 4u: { return max(b, s); }
        case 5u: {
            if b == 0.0 {
                return 0.0;
            }
            if s >= 1.0 {
                return 1.0;
            }
            return min(b / (1.0 - s), 1.0);
        }
        case 6u: {
            if b >= 1.0 {
                return 1.0;
            }
            if s <= 0.0 {
                return 0.0;
            }
            return 1.0 - min((1.0 - b) / s, 1.0);
        }
        case 7u: { return hard(b, s); }
        case 8u: {
            if s <= 0.5 {
                return b - (1.0 - 2.0 * s) * b * (1.0 - b);
            }
            var d = sqrt(b);
            if b <= 0.25 {
                d = ((16.0 * b - 12.0) * b + 4.0) * b;
            }
            return b + (2.0 * s - 1.0) * (d - b);
        }
        case 9u: { return abs(b - s); }
        default: { return b + s - 2.0 * b * s; }
    }
}

@compute @workgroup_size(8, 8)
fn make(@builtin(global_invocation_id) id: vec3<u32>) {
    let i = i32(id.x);
    let j = i32(id.y);
    if i >= job.area.z || j >= job.area.w {
        return;
    }
    // The pixel's center in the element's space.
    let p = vec2(f32(job.area.x + i) + 0.5, f32(job.area.y + j) + 0.5);
    let at = vec2(job.m.x * p.x + job.m.z * p.y + job.t.x, job.m.y * p.x + job.m.w * p.y + job.t.y);
    // Each noise the pass reads, worked out once.
    let count = words[job.start];
    var samples: array<vec4<f32>, 8>;
    for (var k = 0u; k < count; k++) {
        samples[k] = noise(words[job.start + 1u + k], at);
    }
    var stack: array<vec4<f32>, 16>;
    var sp = 0u;
    var pc = job.start + 1u + count;
    loop {
        let op = words[pc];
        if op == END || op > BLEND {
            break;
        }
        switch op {
            case NOISE: {
                stack[sp] = samples[words[pc + 1u]];
                sp += 1u;
                pc += 2u;
            }
            case FLOOD: {
                stack[sp] = vec4(f(pc + 1u), f(pc + 2u), f(pc + 3u), f(pc + 4u));
                sp += 1u;
                pc += 5u;
            }
            case MATRIX: {
                let c = held(stack[sp - 1u]);
                var made: vec4<f32>;
                for (var r = 0u; r < 4u; r++) {
                    let m = pc + 1u + r * 5u;
                    made[r] = clamp(f(m) * c.r + f(m + 1u) * c.g + f(m + 2u) * c.b + f(m + 3u) * c.a + f(m + 4u), 0.0, 1.0);
                }
                stack[sp - 1u] = made;
                pc += 21u;
            }
            case OVER_BEGIN: {
                // Premultiplied while they are put on each other.
                stack[sp] = vec4(0.0);
                sp += 1u;
                pc += 1u;
            }
            case OVER_ITEM: {
                let c = stack[sp - 1u];
                var acc = stack[sp - 2u];
                let under = 1.0 - c.a;
                acc = vec4(c.rgb * c.a + acc.rgb * under, c.a + acc.a * under);
                stack[sp - 2u] = acc;
                sp -= 1u;
                pc += 1u;
            }
            case OVER_END: {
                let acc = stack[sp - 1u];
                if acc.a > 0.0 {
                    stack[sp - 1u] = vec4(acc.rgb / acc.a, acc.a);
                }
                pc += 1u;
            }
            case IN: {
                stack[sp - 2u].a *= stack[sp - 1u].a;
                sp -= 1u;
                pc += 1u;
            }
            case OUT: {
                stack[sp - 2u].a *= 1.0 - stack[sp - 1u].a;
                sp -= 1u;
                pc += 1u;
            }
            case TRANSFER: {
                // Each channel at its nearest byte, as held. Skia samples
                // the table at 255 × it + 0.5 by the nearest texel, and a
                // GPU at a texel's edge takes the one before.
                let c = held(stack[sp - 1u]);
                let t = words[pc + 1u];
                var made: vec4<f32>;
                for (var k = 0u; k < 4u; k++) {
                    let texel = u32(clamp(ceil(c[k] * 255.0 - 0.5), 0.0, 255.0));
                    made[k] = f32(words[t + k * 256u + texel]) / 255.0;
                }
                stack[sp - 1u] = made;
                pc += 2u;
            }
            case LIGHT: {
                stack[sp] = light(words[pc + 1u], i, j);
                sp += 1u;
                pc += 2u;
            }
            case BLEND: {
                // Each as held; mixed where both are, each alone where
                // only it is.
                let s = held(stack[sp - 2u]);
                let d = held(stack[sp - 1u]);
                let mode = words[pc + 1u];
                let alpha = s.a + d.a - s.a * d.a;
                var c = vec4(0.0);
                if alpha > 0.0 {
                    c.a = alpha;
                    for (var k = 0u; k < 3u; k++) {
                        let both = s.a * d.a * blended(mode, d[k], s[k]);
                        c[k] = clamp((s[k] * s.a * (1.0 - d.a) + d[k] * d.a * (1.0 - s.a) + both) / alpha, 0.0, 1.0);
                    }
                }
                stack[sp - 2u] = c;
                sp -= 1u;
                pc += 2u;
            }
            default: {}
        }
    }
    let c = held(stack[0]);
    if job.into != NONE {
        heights[job.into + u32(j * job.area.z + i)] = u32(clamp(c.a, 0.0, 1.0) * 255.0 + 0.5);
        return;
    }
    var bytes: vec4<u32>;
    for (var k = 0u; k < 4u; k++) {
        let v = clamp(c[k], 0.0, 1.0);
        if job.encode != 0u && k < 3u {
            bytes[k] = u32(encoded(v) * 255.0 + 0.5);
        } else {
            bytes[k] = u32(v * 255.0 + 0.5);
        }
    }
    textureStore(picture, vec2(i, j), vec4<f32>(bytes) / 255.0);
}
