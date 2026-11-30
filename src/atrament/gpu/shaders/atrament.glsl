// Atrament's GPU shaders in GLSL ES 3.00 (docs/ATRAMENT.md "The GPU renderer", the WebGL2
// renderer gpu/webgl2renderer.h): atrament.wgsl line for line — the same five kinds, the same
// per-pixel formulas (each the CPU renderer's arithmetic, raster/raster.cpp, at the pixel's
// centre). One source: the renderer prefixes `#version 300 es`, the precision and two defines, the
// stage (VERTEX or FRAGMENT) and the kind (QUAD, SHADOW, SPRITE, IMAGE, UNDERLINE). Instances are
// gpu/gpuframe.h's, one vec4 per attribute (locations 1…; 0 is the unit square's corner).

uniform vec2 scale;  // device pixels → clip space: clip = pos * scale + offset
uniform vec2 offset;
uniform float opacity;
uniform sampler2D page;

#ifdef VERTEX
layout(location = 0) in vec2 corner;
layout(location = 1) in vec4 rect;

vec2 placed()
{
    vec2 p = mix(rect.xy, rect.zw, corner);
    gl_Position = vec4(p * scale + offset, 0.0, 1.0);
    return p;
}
#else
out vec4 fragColor;

// GPUI's quad_sdf: the corner's circle where both distances point outside it, the straight edges
// elsewhere. box = centre, half size; radii = top-left, top-right, bottom-right, bottom-left.
float sdf(vec2 p, vec4 box, vec4 radii)
{
    float dx = abs(p.x - box.x) - box.z;
    float dy = abs(p.y - box.y) - box.w;
    bool left = p.x < box.x;
    float r;
    if (p.y < box.y)
        r = left ? radii.x : radii.y;
    else
        r = left ? radii.w : radii.z;
    float vx = dx + r;
    float vy = dy + r;
    if (r > 0.0 && vx > 0.0 && vy > 0.0)
        return sqrt(vx * vx + vy * vy) - r;
    return max(dx, dy);
}

// Anti-aliasing over one pixel.
float coverage(float d)
{
    return clamp(0.5 - d, 0.0, 1.0);
}

// Premultiplied, colour never above alpha, times the global opacity.
vec4 finish(vec4 c)
{
    return vec4(min(c.rgb, vec3(c.a)), c.a) * opacity;
}
#endif

// ---- quads

#ifdef QUAD
#ifdef VERTEX
layout(location = 2) in vec4 outerIn;
layout(location = 3) in vec4 outerRadiiIn;
layout(location = 4) in vec4 innerIn;
layout(location = 5) in vec4 innerRadiiIn;
layout(location = 6) in vec4 fillIn;
layout(location = 7) in vec4 fill2In;
layout(location = 8) in vec4 borderIn;
layout(location = 9) in vec4 gradientIn;
#define VARYING out
#else
#define VARYING in
#endif
VARYING vec2 pos;
flat VARYING vec4 outer;
flat VARYING vec4 outerRadii;
flat VARYING vec4 inner;
flat VARYING vec4 innerRadii;
flat VARYING vec4 fill;
flat VARYING vec4 fill2;
flat VARYING vec4 border;
flat VARYING vec4 gradient;

#ifdef VERTEX
void main()
{
    pos = placed();
    outer = outerIn;
    outerRadii = outerRadiiIn;
    inner = innerIn;
    innerRadii = innerRadiiIn;
    fill = fillIn;
    fill2 = fill2In;
    border = borderIn;
    gradient = gradientIn;
}
#else
void main()
{
    float co = coverage(sdf(pos, outer, outerRadii));
    // Covered by the inside of the border (all of it without a border).
    float ci = co;
    if (border.a > 0.0) {
        if (inner.z > 0.0 && inner.w > 0.0)
            ci = min(co, coverage(sdf(pos, inner, innerRadii)));
        else
            ci = 0.0;
    }
    vec4 f = fill;
    if (gradient.w > 0.0)
        f = mix(fill, fill2, clamp(gradient.x * pos.x + (gradient.y * pos.y + gradient.z), 0.0, 1.0));
    // The fill under the whole quad, the border over it in the band between the edges, mixed by
    // area in premultiplied space.
    float wb = co - ci;
    float wf = ci + (1.0 - border.a) * wb;
    fragColor = finish(clamp(f * wf + border * wb, vec4(0.0), vec4(1.0)));
}
#endif
#endif

// ---- shadows

#ifdef SHADOW
#ifdef VERTEX
layout(location = 2) in vec4 boxIn;
layout(location = 3) in vec4 radiiIn;
layout(location = 4) in vec4 colorIn;
layout(location = 5) in vec4 blurIn;
#define VARYING out
#else
#define VARYING in
#endif
VARYING vec2 pos;
flat VARYING vec4 box;
flat VARYING vec4 radii;
flat VARYING vec4 color;
flat VARYING vec4 blur; // σ, √½ / σ, 1 / (√(2π) σ), 3σ

#ifdef VERTEX
void main()
{
    pos = placed();
    box = boxIn;
    radii = radiiIn;
    color = colorIn;
    blur = blurIn;
}
#else
float erfApprox(float v)
{
    float a = abs(v);
    float r1 = 1.0 + (0.278393 + (0.230389 + (0.000972 + 0.078108 * a) * a) * a) * a;
    float r2 = r1 * r1;
    return sign(v) * (1.0 - 1.0 / (r2 * r2));
}

void main()
{
    float px = pos.x - box.x;
    float py = pos.y - box.y;
    float hw = box.z;
    float hh = box.w;
    float sigma = blur.x;
    float k = blur.y;
    float reach = blur.w;
    // (WGSL's clamp(e, low, high) with low > high is min(max(e, low), high), as GLSL's.)
    float start = min(max(-reach, py - hh), py + hh);
    float end = min(max(reach, py - hh), py + hh);
    float step = (end - start) / 4.0;
    if (!(step > 0.0))
        discard;
    bool left = px < 0.0;
    float corner;
    if (py < 0.0)
        corner = left ? radii.x : radii.y;
    else
        corner = left ? radii.w : radii.z;
    float straightWeight = 0.0;
    float curved = 0.0;
    for (int n = 0; n < 4; n++) {
        float yi = start + step * (float(n) + 0.5);
        float u = yi / sigma;
        float weight = blur.z * exp(-0.5 * u * u) * step;
        float delta = min(hh - corner - abs(py - yi), 0.0);
        if (delta < 0.0) {
            float width = hw - corner + sqrt(max(0.0, corner * corner - delta * delta));
            curved += weight * 0.5 * (erfApprox((px + width) * k) - erfApprox((px - width) * k));
        } else {
            straightWeight += weight;
        }
    }
    float alpha = straightWeight * (0.5 * (erfApprox((px + hw) * k) - erfApprox((px - hw) * k))) + curved;
    fragColor = finish(color * clamp(alpha, 0.0, 1.0));
}
#endif
#endif

// ---- monochrome sprites: glyphs and paths, A8 coverage (an R8 page) × a colour

#ifdef SPRITE
#ifdef VERTEX
layout(location = 2) in vec4 shiftIn;
layout(location = 3) in vec4 colorIn;
#define VARYING out
#else
#define VARYING in
#endif
VARYING vec2 pos;
flat VARYING vec2 shift;
flat VARYING vec4 color;

#ifdef VERTEX
void main()
{
    pos = placed();
    shift = shiftIn.xy;
    color = colorIn;
}
#else
void main()
{
    // Texel for pixel (glyphs are rasterized at device size): no filtering.
    float c = texelFetch(page, ivec2(floor(pos)) - ivec2(shift), 0).r;
    fragColor = color * (c * opacity);
}
#endif
#endif

// ---- colour sprites and pictures: premultiplied RGBA, bilinear, cut to rounded corners

#ifdef IMAGE
#ifdef VERTEX
layout(location = 2) in vec4 shapeIn;
layout(location = 3) in vec4 radiiIn;
layout(location = 4) in vec4 mapIn;
layout(location = 5) in vec4 sourceIn;
layout(location = 6) in vec4 limitsIn;
#define VARYING out
#else
#define VARYING in
#endif
VARYING vec2 pos;
flat VARYING vec4 shape;  // centre, half size
flat VARYING vec4 radii;
flat VARYING vec4 map;    // bounds' left, top; texels per pixel
flat VARYING vec4 source; // source's left, top; opacity; grey
flat VARYING vec4 limits; // texels [x0, x1) × [y0, y1)

#ifdef VERTEX
void main()
{
    pos = placed();
    shape = shapeIn;
    radii = radiiIn;
    map = mapIn;
    source = sourceIn;
    limits = limitsIn;
}
#else
void main()
{
    float c = clamp(0.5 - sdf(pos, shape, radii), 0.0, 1.0);
    if (!(c > 0.0))
        discard;
    // Texel n covers [n, n + 1): the two around u, clamped to the source.
    vec2 uv = source.xy + (pos - map.xy) * map.zw - 0.5;
    uv = clamp(uv, limits.xy, limits.zw - 1.0);
    ivec2 i0 = ivec2(uv);
    ivec2 i1 = min(i0 + 1, ivec2(limits.zw) - 1);
    vec2 f = uv - vec2(i0);
    vec4 top = mix(texelFetch(page, i0, 0), texelFetch(page, ivec2(i1.x, i0.y), 0), f.x);
    vec4 bottom = mix(texelFetch(page, ivec2(i0.x, i1.y), 0), texelFetch(page, i1, 0), f.x);
    vec4 p = mix(top, bottom, f.y) * (c * source.z);
    if (source.w > 0.0)
        p = vec4(vec3(dot(p.rgb, vec3(0.2126, 0.7152, 0.0722))), p.a);
    fragColor = finish(clamp(p, vec4(0.0), vec4(1.0)));
}
#endif
#endif

// ---- wavy underlines

#ifdef UNDERLINE
#ifdef VERTEX
layout(location = 2) in vec4 waveIn;
layout(location = 3) in vec4 wave2In;
layout(location = 4) in vec4 colorIn;
#define VARYING out
#else
#define VARYING in
#endif
VARYING vec2 pos;
flat VARYING vec4 wave;  // left, right, middle, amplitude
flat VARYING vec4 wave2; // ω, half stroke + ½
flat VARYING vec4 color;

#ifdef VERTEX
void main()
{
    pos = placed();
    wave = waveIn;
    wave2 = wave2In;
    color = colorIn;
}
#else
void main()
{
    float x = floor(pos.x);
    float omega = wave2.x;
    float amplitude = wave.w;
    float phase = omega * (x + 0.5 - wave.x);
    float slope = amplitude * omega * cos(phase);
    float centre = wave.z + amplitude * sin(phase);
    float scaleY = 1.0 / sqrt(1.0 + slope * slope);
    float horizontal = clamp(min(x + 1.0, wave.y) - max(x, wave.x), 0.0, 1.0);
    float alpha = clamp(wave2.y - abs(pos.y - centre) * scaleY, 0.0, 1.0) * horizontal;
    fragColor = color * (alpha * opacity);
}
#endif
#endif
