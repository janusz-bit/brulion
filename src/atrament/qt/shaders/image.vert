#version 440
// Atrament's colour sprites and pictures (gpu/gpuframe.h GpuImageInstance).

layout(location = 0) in vec2 corner;
layout(location = 1) in vec4 rect;
layout(location = 2) in vec4 shape;
layout(location = 3) in vec4 radii;
layout(location = 4) in vec4 map;
layout(location = 5) in vec4 source;
layout(location = 6) in vec4 limits;

layout(location = 0) out vec2 v_pos;
layout(location = 1) flat out vec4 v_shape;
layout(location = 2) flat out vec4 v_radii;
layout(location = 3) flat out vec4 v_map;
layout(location = 4) flat out vec4 v_source;
layout(location = 5) flat out vec4 v_limits;

layout(std140, binding = 0) uniform Globals {
    mat4 transform;
    float opacity;
};

void main()
{
    v_pos = mix(rect.xy, rect.zw, corner);
    v_shape = shape;
    v_radii = radii;
    v_map = map;
    v_source = source;
    v_limits = limits;
    gl_Position = transform * vec4(v_pos, 0.0, 1.0);
}
