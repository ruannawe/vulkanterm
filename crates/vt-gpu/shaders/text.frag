#version 450
layout(std430, binding = 0) readonly buffer Text {
    uvec4 header;
    vec4 foreground;
    uint data[];
};
layout(location=0) in vec2 uv;
layout(location=1) flat in uint colored;
layout(location=2) flat in uint tint;
layout(location=3) flat in vec2 extent;
layout(location=0) out vec4 color;

void main() {
    vec4 ink = tint == 0u ? foreground : unpackUnorm4x8(tint);
    if (colored > 4u) {
        vec2 halfSize = 0.5 * extent;
        float r = min(float(colored - 4u), min(halfSize.x, halfSize.y));
        vec2 q = abs(uv - halfSize) - halfSize + r;
        float d = length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - r;
        color = vec4(ink.rgb, ink.a * clamp(0.5 - d, 0.0, 1.0));
        return;
    }
    if (colored == 4u) {
        // Static microtexture, independent of time and frame rate.
        vec3 params = round(ink.rgb * 255.0);
        vec2 pos = gl_FragCoord.xy / vec2(header.xy);
        float seed = params.x + 1.0;
        float noise = fract(52.982 * fract(dot(floor(gl_FragCoord.xy), vec2(.06711,.005837)) + seed * .12));
        float axis = dot(pos - .5, vec2(cos(seed),sin(seed)));
        float sheen = exp(-abs(axis + .18) * (3.0 + mod(seed, 7.0)));
        float weave = sin(axis * (100.0 + seed * 34.0));
        float alpha = (noise - .5 + .12 * weave) * params.y * .00035 + sheen * params.z * .00042;
        color = vec4(vec3(alpha > 0.0 ? 1.0 : 0.0), abs(alpha));
        return;
    }
    if (colored == 3u) {
        color = ink;
        return;
    }
    uint index = header.w + uint(uv.y) * header.z + uint(uv.x);
    vec4 texel = unpackUnorm4x8(data[index]);
    color = colored == 1u ? texel : vec4(ink.rgb, ink.a * texel.a);
}
