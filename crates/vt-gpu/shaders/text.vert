#version 450
layout(std430, binding = 0) readonly buffer Text {
    uvec4 header; // framebuffer width, height, atlas stride, texel offset
    vec4 foreground;
    uint data[];
};
layout(location=0) out vec2 uv;
layout(location=1) flat out uint colored;
layout(location=2) flat out uint tint;

layout(location=3) flat out vec2 extent;
void main() {
    uint i = 8u * gl_InstanceIndex;
    ivec2 origin = ivec2(data[i], data[i+1]);
    vec2 atlas = vec2(data[i+2], data[i+3]);
    vec2 size = vec2(data[i+4], data[i+5]);
    extent = size;
    colored = data[i+6];
    tint = data[i+7];
    vec2 corner = vec2(gl_VertexIndex & 1, gl_VertexIndex >> 1) * size;
    uv = atlas + corner;
    gl_Position = vec4((origin + corner) * 2.0 / vec2(header.xy) - 1.0, 0.0, 1.0);
}
