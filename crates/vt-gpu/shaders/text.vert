#version 450
#extension GL_GOOGLE_include_directive : require
#include "motion.glsl"
layout(std430, binding = 0) readonly buffer Text {
    uvec4 header;
    vec4 foreground;
    uint data[];
};
layout(location=0) out vec2 uv;
layout(location=1) flat out uint colored;
layout(location=2) flat out vec4 ink;
layout(location=3) flat out vec2 extent;
layout(location=4) flat out vec2 atlas;
layout(location=5) flat out uint animated;
void main() {
    uint i = 8u * gl_InstanceIndex;
    ivec2 origin = ivec2(data[i], data[i+1]);
    uvec4 packedData = uvec4(data[i+2],data[i+3],data[i+4],data[i+5]);
    atlas = vec2(packedData.xy & 65535u);
    extent = vec2(packedData.zw & 65535u);
    colored = data[i+6];
    uint tint = data[i+7];
    ink = tint == 0u ? foreground : unpackUnorm4x8(tint);
    vec2 corner = vec2(gl_VertexIndex & 1, gl_VertexIndex >> 1) * extent;
    uv = corner;
    uvec4 fx=packedData>>16u;
    animated=fx.x&255u;
    if (animated!=0u) {
        animate(animated,fx.x>>8u,float(fx.y)/65535.,vec2(fx.zw),extent,corner,uv,ink);
    }
    gl_Position = vec4((origin + corner) * 2.0 / vec2(header.xy) - 1.0, 0.0, 1.0);
}
