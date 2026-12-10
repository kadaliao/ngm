// Effects on one layer: its content as Vello drew it into the source atlas
// (straight alpha, sRGB-encoded 8-bit), worked on as premultiplied half
// floats, and finally written back as straight sRGB 8-bit into the result
// atlas Vello draws from. CSS's filters work on the sRGB-encoded values, as
// Chromium's do; an SVG filter's (color-interpolation-filters: linearRGB)
// on linear ones: a kind of 16 or more (params.w) says so.
//
// Blurs are done at reduced resolution: the layer is box-averaged down by
// a power of two, blurred there with what sigma remains, and the composite
// that consumes the blur samples it back up bilinearly. Every read is
// bounds-checked against the region in use: scratch textures are shared by
// layers and hold old pixels outside it.
//
// This file is compiled twice: DST is rgba16float for the intermediate
// passes and rgba8unorm for the composite that writes the result.

struct K {
    // Output size (xy) and input size (zw), in texels.
    sizes: vec4f,
    // Where the input region starts (xy) and the output region (zw).
    origins: vec4f,
    // The blurred texture's region size (xy), and the offset in pixels at
    // which a composite reads it (zw).
    aux: vec4f,
    // sigma, axis (0 x, 1 y), reduction factor, composite kind
    params: vec4f,
    // strength, 1 when `color` is set
    extra: vec4f,
    // straight sRGB
    color: vec4f,
}

@group(0) @binding(0) var<uniform> k: K;
@group(0) @binding(1) var src: texture_2d<f32>;
@group(0) @binding(2) var aux: texture_2d<f32>;
@group(0) @binding(3) var dst: texture_storage_2d<DST, write>;
// Tables of 256 bytes, four bytes a word, lowest first (kind 6).
@group(0) @binding(4) var<storage, read> tables: array<u32>;

// Byte `v` (0..1, at its nearest; halves down, as Skia's lookup through
// a texture comes out) of table `t` of the four at word `base`.
fn table(base: u32, t: u32, v: f32) -> f32 {
    let i = u32(ceil(clamp(v, 0.0, 1.0) * 255.0 - 0.5));
    let w = tables[base + t * 64u + i / 4u];
    return f32((w >> (8u * (i % 4u))) & 255u) / 255.0;
}

fn decode(c: vec3f) -> vec3f {
    return select(pow((c + 0.055) / 1.055, vec3f(2.4)), c / 12.92, c <= vec3f(0.04045));
}

fn encode(c: vec3f) -> vec3f {
    let v = clamp(c, vec3f(0.0), vec3f(1.0));
    return select(1.055 * pow(v, vec3f(1.0 / 2.4)) - 0.055, v * 12.92, v <= vec3f(0.0031308));
}

fn linear() -> bool {
    return k.params.w >= 15.5;
}

// To the working values, from straight sRGB.
fn working(c: vec3f) -> vec3f {
    if linear() { return decode(c); }
    return c;
}

fn outside(id: vec3u) -> bool {
    return f32(id.x) >= k.sizes.x || f32(id.y) >= k.sizes.y;
}

fn load(q: vec2i) -> vec4f {
    if q.x < 0 || q.y < 0 || f32(q.x) >= k.sizes.z || f32(q.y) >= k.sizes.w {
        return vec4f(0.0);
    }
    return textureLoad(src, q + vec2i(k.origins.xy), 0);
}

fn load_aux(q: vec2i) -> vec4f {
    if q.x < 0 || q.y < 0 || f32(q.x) >= k.aux.x || f32(q.y) >= k.aux.y {
        return vec4f(0.0);
    }
    return textureLoad(aux, q, 0);
}

// The blurred texture at full-size pixel center `p`, bilinear.
fn blurred(p: vec2f) -> vec4f {
    let q = p / k.params.z - 0.5;
    let i = floor(q);
    let f = q - i;
    let n = vec2i(i);
    let top = mix(load_aux(n), load_aux(n + vec2i(1, 0)), f.x);
    let bottom = mix(load_aux(n + vec2i(0, 1)), load_aux(n + vec2i(1, 1)), f.x);
    return mix(top, bottom, f.y);
}

fn store(p: vec2u, c: vec4f) {
    textureStore(dst, vec2i(p) + vec2i(k.origins.zw), c);
}

// `v` folded into [lo, hi) as a mirror repeats: lo - 1 is lo, hi is
// hi - 1 (Skia's mirror tiling).
fn fold(v: i32, lo: i32, hi: i32) -> i32 {
    let n = hi - lo;
    if n <= 0 { return lo; }
    var t = (v - lo) % (2 * n);
    if t < 0 { t += 2 * n; }
    if t >= n { t = 2 * n - 1 - t; }
    return lo + t;
}

// The source atlas to premultiplied working values; with params.y, what
// is past the rectangle aux holds (x0, y0, x1, y1) read from inside it,
// mirrored.
@compute @workgroup_size(16, 16)
fn load_layer(@builtin(global_invocation_id) id: vec3u) {
    if outside(id) { return; }
    var q = vec2i(id.xy);
    if k.params.y > 0.5 {
        let r = vec4i(k.aux);
        q = vec2i(fold(q.x, r.x, r.z), fold(q.y, r.y, r.w));
    }
    let c = load(q);
    // params.x: its alpha made all or nothing, black (what casts a hard
    // shadow, as Figma's `hardAlpha`).
    if k.params.x > 0.5 {
        store(id.xy, vec4f(0.0, 0.0, 0.0, min(1.0, 127.0 * c.a)));
        return;
    }
    store(id.xy, vec4f(working(c.rgb) * c.a, c.a));
}

// Halves: each output texel averages a 2x2 block.
@compute @workgroup_size(16, 16)
fn down(@builtin(global_invocation_id) id: vec3u) {
    if outside(id) { return; }
    let o = vec2i(id.xy) * 2;
    let sum = load(o) + load(o + vec2i(1, 0)) + load(o + vec2i(0, 1)) + load(o + vec2i(1, 1));
    store(id.xy, sum * 0.25);
}

// One axis of a gaussian, out to three sigma.
@compute @workgroup_size(16, 16)
fn blur(@builtin(global_invocation_id) id: vec3u) {
    if outside(id) { return; }
    let sigma = max(k.params.x, 0.01);
    let taps = i32(ceil(3.0 * sigma));
    var step = vec2i(1, 0);
    if k.params.y > 0.5 { step = vec2i(0, 1); }
    let q = vec2i(id.xy);
    var sum = load(q);
    var total = 1.0;
    for (var t = 1; t <= taps; t++) {
        let w = exp(-f32(t * t) / (2.0 * sigma * sigma));
        sum += w * (load(q + step * t) + load(q - step * t));
        total += 2.0 * w;
    }
    store(id.xy, sum / total);
}

// One axis of a morphology (feMorphology): each channel the most of it
// (params.z 1, dilate) or the least within params.x texels either way;
// what is outside the layer is transparent, as in Skia.
@compute @workgroup_size(16, 16)
fn morph(@builtin(global_invocation_id) id: vec3u) {
    if outside(id) { return; }
    let r = i32(k.params.x);
    var step = vec2i(1, 0);
    if k.params.y > 0.5 { step = vec2i(0, 1); }
    let dilate = k.params.z > 0.5;
    let q = vec2i(id.xy);
    var m = load(q);
    for (var t = 1; t <= r; t++) {
        let a = load(q + step * t);
        let b = load(q - step * t);
        m = select(min(m, min(a, b)), max(m, max(a, b)), dilate);
    }
    store(id.xy, m);
}

fn tint() -> vec4f {
    return vec4f(working(k.color.rgb) * k.color.a, k.color.a);
}

// What an effect makes of the layer (`src`) and its blur (`aux`).
// Kinds: 0 blur, 1 shadow under the layer, 2 glow under the layer, 3 the
// shadow alone, 4 a color matrix, 5 a shadow under the layer and not where
// it is (its alpha made all or nothing: times 127, as Figma's hardAlpha),
// 6 tables, 7 an inner shadow, 8 a displacement.
@compute @workgroup_size(16, 16)
fn composite(@builtin(global_invocation_id) id: vec3u) {
    if outside(id) { return; }
    let p = vec2f(id.xy) + 0.5;
    let c = load(vec2i(id.xy));
    var out = c;
    let kind = i32(k.params.w) % 16;
    if kind == 0 {
        out = blurred(p);
    } else if kind == 1 {
        out = c + tint() * blurred(p - k.aux.zw).a * (1.0 - c.a);
    } else if kind == 3 {
        out = tint() * blurred(p - k.aux.zw).a;
    } else if kind == 5 {
        out = c + tint() * blurred(p - k.aux.zw).a * (1.0 - c.a) * (1.0 - min(1.0, 127.0 * c.a));
    } else if kind == 7 {
        // An inner shadow, over the content: where its alpha made all or
        // nothing is less the moved, blurred alpha.
        let s = tint() * clamp(min(1.0, 127.0 * c.a) - blurred(p - k.aux.zw).a, 0.0, 1.0);
        out = s + c * (1.0 - s.a);
    } else if kind == 6 {
        // Each channel through its table (red, green, blue, alpha, from
        // word params.y), unpremultiplied, read at its nearest byte.
        let base = u32(k.params.y);
        let u = select(vec3f(0.0), c.rgb / c.a, c.a > 0.0);
        let a = table(base, 3u, c.a);
        out = vec4f(vec3f(table(base, 0u, u.r), table(base, 1u, u.g), table(base, 2u, u.b)) * a, a);
    } else if kind == 8 {
        // Displaced (feDisplacementMap): from the pixel the map's channels
        // (selected by extra and color) move it to, less a half, times
        // the amounts (aux.xy), the nearest. The map is straight, at
        // aux.zw in the source atlas.
        let m = textureLoad(aux, vec2i(id.xy) + vec2i(k.aux.zw), 0);
        let d = k.aux.xy * (vec2f(dot(m, k.extra), dot(m, k.color)) - 0.5);
        out = load(vec2i(floor(p + d)));
    } else if kind == 4 {
        // A color matrix: rows in aux, color and extra, alpha scale in params.y.
        out = vec4f(0.0);
        if c.a > 0.0 {
            let v = vec4f(c.rgb / c.a, 1.0);
            let m = clamp(vec3f(dot(k.aux, v), dot(k.color, v), dot(k.extra, v)), vec3f(0.0), vec3f(1.0));
            let a = clamp(c.a * k.params.y, 0.0, 1.0);
            out = vec4f(m * a, a);
        }
    } else {
        var g = blurred(p);
        if k.extra.y > 0.5 { g = tint() * g.a; }
        out = c + min(g * k.extra.x, vec4f(1.0)) * (1.0 - c.a);
    }
    if FINAL {
        out = clamp(out, vec4f(0.0), vec4f(1.0));
        if out.a > 0.0 {
            var s = out.rgb / out.a;
            if linear() { s = encode(s); }
            out = vec4f(clamp(s, vec3f(0.0), vec3f(1.0)), out.a);
        }
    }
    store(id.xy, out);
}

// A flat drawing in the source atlas (straight sRGB 8-bit), projected:
// each output pixel center goes through the matrix in aux, params and
// extra (rows) to where it is read from, bilinearly on premultiplied
// values as a compositor filters them. Written straight, 8-bit.
@compute @workgroup_size(16, 16)
fn warp(@builtin(global_invocation_id) id: vec3u) {
    if outside(id) { return; }
    let p = vec3f(vec2f(id.xy) + 0.5, 1.0);
    let h = vec3f(dot(k.aux.xyz, p), dot(k.params.xyz, p), dot(k.extra.xyz, p));
    var out = vec4f(0.0);
    if h.z > 0.0 {
        let c = h.xy / h.z;
        var q = c - 0.5;
        var cover = 1.0;
        let size = k.sizes.zw;
        // A pattern (color.z): its bitmap read wrapped around both ways,
        // the pixels beside an edge those of the other edge.
        let tiled = k.color.z > 0.5;
        if k.color.x > 0.5 && !tiled {
            // A canvas (color.x): its bitmap is read clamped to its edges,
            // and it covers the pixels whose centers it is over, with no
            // anti-aliasing (Chromium composites a canvas as a layer, whose
            // edges come out stepped when it is turned).
            cover = select(0.0, 1.0, all(c >= vec2f(0.0)) && all(c < size));
            q = clamp(q, vec2f(0.0), size - 1.0);
            if k.color.y > 0.5 {
                // `image-rendering: pixelated`: the bitmap pixel the
                // center is in.
                q = clamp(floor(c), vec2f(0.0), size - 1.0);
            }
        } else if tiled && k.color.y > 0.5 {
            q = floor(c);
        }
        let i = floor(q);
        let f = q - i;
        var n = vec2i(i);
        var m = n + vec2i(1);
        if tiled {
            let s = vec2i(size);
            n = ((n % s) + s) % s;
            m = ((m % s) + s) % s;
        }
        let top = mix(premultiplied(n), premultiplied(vec2i(m.x, n.y)), f.x);
        let bottom = mix(premultiplied(vec2i(n.x, m.y)), premultiplied(m), f.x);
        out = mix(top, bottom, f.y) * cover;
    }
    if out.a > 0.0 {
        out = vec4f(clamp(out.rgb / out.a, vec3f(0.0), vec3f(1.0)), out.a);
    }
    store(id.xy, out);
}

fn premultiplied(q: vec2i) -> vec4f {
    let c = load(q);
    return vec4f(c.rgb * c.a, c.a);
}
