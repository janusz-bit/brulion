// Atrament's GPU shaders in WGSL (docs/ATRAMENT.md "The GPU renderer", the standalone WebGPU
// renderer gpu/webgpurenderer.h): the same five kinds and the same per-pixel formulas as the Qt
// host's GLSL (qt/shaders/), each the CPU renderer's arithmetic (raster/raster.cpp) at the
// pixel's centre. Instances are gpu/gpuframe.h's, one vec4 per attribute, a unit square per
// instance stretched over the device pixels it draws.

struct Globals {
    // Device pixels → clip space: clip = pos * scale + offset (y down in pixels, up in clip).
    scale: vec2f,
    offset: vec2f,
    opacity: f32,
    // To 32 bytes, the buffer's size: a uniform's size a multiple of 16 where the device lacks
    // BUFFER_BINDINGS_NOT_16_BYTE_ALIGNED (OpenGL ES, WebGL: the Android emulator's GLES rejected
    // the pipelines without it).
    pad0: f32,
    pad1: vec2f,
}

@group(0) @binding(0) var<uniform> globals: Globals;
@group(0) @binding(1) var page: texture_2d<f32>;

fn clipOf(p: vec2f) -> vec4f {
    return vec4f(p * globals.scale + globals.offset, 0.0, 1.0);
}

// GPUI's quad_sdf: the corner's circle where both distances point outside it, the straight edges
// elsewhere. box = centre, half size; radii = top-left, top-right, bottom-right, bottom-left.
fn sdf(p: vec2f, box: vec4f, radii: vec4f) -> f32 {
    let dx = abs(p.x - box.x) - box.z;
    let dy = abs(p.y - box.y) - box.w;
    let left = p.x < box.x;
    var r: f32;
    if (p.y < box.y) {
        r = select(radii.y, radii.x, left);
    } else {
        r = select(radii.z, radii.w, left);
    }
    let vx = dx + r;
    let vy = dy + r;
    if (r > 0.0 && vx > 0.0 && vy > 0.0) {
        return sqrt(vx * vx + vy * vy) - r;
    }
    return max(dx, dy);
}

// Anti-aliasing over one pixel.
fn coverage(d: f32) -> f32 {
    return clamp(0.5 - d, 0.0, 1.0);
}

// Premultiplied, colour never above alpha, times the global opacity.
fn finish(c: vec4f) -> vec4f {
    return vec4f(min(c.rgb, vec3f(c.a)), c.a) * globals.opacity;
}

// ---- quads

struct QuadOut {
    @builtin(position) position: vec4f,
    @location(0) pos: vec2f,
    @location(1) @interpolate(flat) outer: vec4f,
    @location(2) @interpolate(flat) outerRadii: vec4f,
    @location(3) @interpolate(flat) inner: vec4f,
    @location(4) @interpolate(flat) innerRadii: vec4f,
    @location(5) @interpolate(flat) fill: vec4f,
    @location(6) @interpolate(flat) fill2: vec4f,
    @location(7) @interpolate(flat) border: vec4f,
    @location(8) @interpolate(flat) gradient: vec4f,
}

@vertex
fn quadVertex(@location(0) corner: vec2f, @location(1) rect: vec4f, @location(2) outer: vec4f,
              @location(3) outerRadii: vec4f, @location(4) inner: vec4f, @location(5) innerRadii: vec4f,
              @location(6) fill: vec4f, @location(7) fill2: vec4f, @location(8) border: vec4f,
              @location(9) gradient: vec4f) -> QuadOut {
    var o: QuadOut;
    o.pos = mix(rect.xy, rect.zw, corner);
    o.position = clipOf(o.pos);
    o.outer = outer;
    o.outerRadii = outerRadii;
    o.inner = inner;
    o.innerRadii = innerRadii;
    o.fill = fill;
    o.fill2 = fill2;
    o.border = border;
    o.gradient = gradient;
    return o;
}

@fragment
fn quadFragment(i: QuadOut) -> @location(0) vec4f {
    let co = coverage(sdf(i.pos, i.outer, i.outerRadii));
    // Covered by the inside of the border (all of it without a border).
    var ci = co;
    if (i.border.a > 0.0) {
        if (i.inner.z > 0.0 && i.inner.w > 0.0) {
            ci = min(co, coverage(sdf(i.pos, i.inner, i.innerRadii)));
        } else {
            ci = 0.0;
        }
    }
    var fill = i.fill;
    if (i.gradient.w > 0.0) {
        fill = mix(i.fill, i.fill2, clamp(i.gradient.x * i.pos.x + (i.gradient.y * i.pos.y + i.gradient.z), 0.0, 1.0));
    }
    // The fill under the whole quad, the border over it in the band between the edges, mixed by
    // area in premultiplied space.
    let wb = co - ci;
    let wf = ci + (1.0 - i.border.a) * wb;
    return finish(clamp(fill * wf + i.border * wb, vec4f(0.0), vec4f(1.0)));
}

// ---- shadows

struct ShadowOut {
    @builtin(position) position: vec4f,
    @location(0) pos: vec2f,
    @location(1) @interpolate(flat) box: vec4f,
    @location(2) @interpolate(flat) radii: vec4f,
    @location(3) @interpolate(flat) color: vec4f,
    @location(4) @interpolate(flat) blur: vec4f, // σ, √½ / σ, 1 / (√(2π) σ), 3σ
}

@vertex
fn shadowVertex(@location(0) corner: vec2f, @location(1) rect: vec4f, @location(2) box: vec4f,
                @location(3) radii: vec4f, @location(4) color: vec4f, @location(5) blur: vec4f) -> ShadowOut {
    var o: ShadowOut;
    o.pos = mix(rect.xy, rect.zw, corner);
    o.position = clipOf(o.pos);
    o.box = box;
    o.radii = radii;
    o.color = color;
    o.blur = blur;
    return o;
}

fn erfApprox(v: f32) -> f32 {
    let a = abs(v);
    let r1 = 1.0 + (0.278393 + (0.230389 + (0.000972 + 0.078108 * a) * a) * a) * a;
    let r2 = r1 * r1;
    return sign(v) * (1.0 - 1.0 / (r2 * r2));
}

@fragment
fn shadowFragment(i: ShadowOut) -> @location(0) vec4f {
    let px = i.pos.x - i.box.x;
    let py = i.pos.y - i.box.y;
    let hw = i.box.z;
    let hh = i.box.w;
    let sigma = i.blur.x;
    let k = i.blur.y;
    let reach = i.blur.w;
    let start = clamp(-reach, py - hh, py + hh);
    let end = clamp(reach, py - hh, py + hh);
    let step = (end - start) / 4.0;
    if (!(step > 0.0)) {
        discard;
    }
    let left = px < 0.0;
    var corner: f32;
    if (py < 0.0) {
        corner = select(i.radii.y, i.radii.x, left);
    } else {
        corner = select(i.radii.z, i.radii.w, left);
    }
    var straightWeight = 0.0;
    var curved = 0.0;
    for (var n = 0; n < 4; n++) {
        let yi = start + step * (f32(n) + 0.5);
        let u = yi / sigma;
        let weight = i.blur.z * exp(-0.5 * u * u) * step;
        let delta = min(hh - corner - abs(py - yi), 0.0);
        if (delta < 0.0) {
            let width = hw - corner + sqrt(max(0.0, corner * corner - delta * delta));
            curved += weight * 0.5 * (erfApprox((px + width) * k) - erfApprox((px - width) * k));
        } else {
            straightWeight += weight;
        }
    }
    let alpha = straightWeight * (0.5 * (erfApprox((px + hw) * k) - erfApprox((px - hw) * k))) + curved;
    return finish(i.color * clamp(alpha, 0.0, 1.0));
}

// ---- monochrome sprites: glyphs and paths, A8 coverage (an R8 page) × a colour

struct SpriteOut {
    @builtin(position) position: vec4f,
    @location(0) pos: vec2f,
    @location(1) @interpolate(flat) shift: vec2f,
    @location(2) @interpolate(flat) color: vec4f,
}

@vertex
fn spriteVertex(@location(0) corner: vec2f, @location(1) rect: vec4f, @location(2) shift: vec4f,
                @location(3) color: vec4f) -> SpriteOut {
    var o: SpriteOut;
    o.pos = mix(rect.xy, rect.zw, corner);
    o.position = clipOf(o.pos);
    o.shift = shift.xy;
    o.color = color;
    return o;
}

@fragment
fn spriteFragment(i: SpriteOut) -> @location(0) vec4f {
    // Texel for pixel (glyphs are rasterized at device size): no filtering.
    let c = textureLoad(page, vec2i(floor(i.pos)) - vec2i(i.shift), 0).r;
    return i.color * (c * globals.opacity);
}

// ---- colour sprites and pictures: premultiplied RGBA, bilinear, cut to rounded corners

struct ImageOut {
    @builtin(position) position: vec4f,
    @location(0) pos: vec2f,
    @location(1) @interpolate(flat) shape: vec4f,  // centre, half size
    @location(2) @interpolate(flat) radii: vec4f,
    @location(3) @interpolate(flat) map: vec4f,    // bounds' left, top; texels per pixel
    @location(4) @interpolate(flat) source: vec4f, // source's left, top; opacity; grey
    @location(5) @interpolate(flat) limits: vec4f, // texels [x0, x1) × [y0, y1)
}

@vertex
fn imageVertex(@location(0) corner: vec2f, @location(1) rect: vec4f, @location(2) shape: vec4f,
               @location(3) radii: vec4f, @location(4) map: vec4f, @location(5) source: vec4f,
               @location(6) limits: vec4f) -> ImageOut {
    var o: ImageOut;
    o.pos = mix(rect.xy, rect.zw, corner);
    o.position = clipOf(o.pos);
    o.shape = shape;
    o.radii = radii;
    o.map = map;
    o.source = source;
    o.limits = limits;
    return o;
}

@fragment
fn imageFragment(i: ImageOut) -> @location(0) vec4f {
    let c = clamp(0.5 - sdf(i.pos, i.shape, i.radii), 0.0, 1.0);
    if (!(c > 0.0)) {
        discard;
    }
    // Texel n covers [n, n + 1): the two around u, clamped to the source.
    var uv = i.source.xy + (i.pos - i.map.xy) * i.map.zw - 0.5;
    uv = clamp(uv, i.limits.xy, i.limits.zw - 1.0);
    let i0 = vec2i(uv);
    let i1 = min(i0 + 1, vec2i(i.limits.zw) - 1);
    let f = uv - vec2f(i0);
    let top = mix(textureLoad(page, i0, 0), textureLoad(page, vec2i(i1.x, i0.y), 0), f.x);
    let bottom = mix(textureLoad(page, vec2i(i0.x, i1.y), 0), textureLoad(page, i1, 0), f.x);
    var p = mix(top, bottom, f.y) * (c * i.source.z);
    if (i.source.w > 0.0) {
        p = vec4f(vec3f(dot(p.rgb, vec3f(0.2126, 0.7152, 0.0722))), p.a);
    }
    return finish(clamp(p, vec4f(0.0), vec4f(1.0)));
}

// ---- wavy underlines

struct UnderlineOut {
    @builtin(position) position: vec4f,
    @location(0) pos: vec2f,
    @location(1) @interpolate(flat) wave: vec4f,  // left, right, middle, amplitude
    @location(2) @interpolate(flat) wave2: vec4f, // ω, half stroke + ½
    @location(3) @interpolate(flat) color: vec4f,
}

@vertex
fn underlineVertex(@location(0) corner: vec2f, @location(1) rect: vec4f, @location(2) wave: vec4f,
                   @location(3) wave2: vec4f, @location(4) color: vec4f) -> UnderlineOut {
    var o: UnderlineOut;
    o.pos = mix(rect.xy, rect.zw, corner);
    o.position = clipOf(o.pos);
    o.wave = wave;
    o.wave2 = wave2;
    o.color = color;
    return o;
}

@fragment
fn underlineFragment(i: UnderlineOut) -> @location(0) vec4f {
    let x = floor(i.pos.x);
    let omega = i.wave2.x;
    let amplitude = i.wave.w;
    let phase = omega * (x + 0.5 - i.wave.x);
    let slope = amplitude * omega * cos(phase);
    let centre = i.wave.z + amplitude * sin(phase);
    let scale = 1.0 / sqrt(1.0 + slope * slope);
    let horizontal = clamp(min(x + 1.0, i.wave.y) - max(x, i.wave.x), 0.0, 1.0);
    let alpha = clamp(i.wave2.y - abs(i.pos.y - centre) * scale, 0.0, 1.0) * horizontal;
    return i.color * (alpha * globals.opacity);
}
