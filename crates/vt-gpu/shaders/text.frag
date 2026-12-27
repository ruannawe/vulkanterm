#version 450
layout(std430, binding = 0) readonly buffer Text {
    uvec4 header;
    vec4 foreground;
    uint data[];
};
layout(location=0) in vec2 uv;
layout(location=1) flat in uint colored;
layout(location=2) flat in vec4 ink;
layout(location=3) flat in vec2 extent;
layout(location=0) out vec4 color;

layout(location=4) flat in vec2 atlas;
layout(location=5) flat in uint animated;
vec4 sampleGlyph(ivec2 p) {
    if (any(lessThan(p,ivec2(0))) || any(greaterThanEqual(p,ivec2(extent)))) return vec4(0.);
    uvec2 xy=uvec2(atlas)+uvec2(p);
    return unpackUnorm4x8(data[header.w+xy.y*header.z+xy.x]);
}
void main() {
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
    vec4 texel;
    if (animated==0u) {
        texel=sampleGlyph(ivec2(uv));
    } else {
        // Filter only within this atlas entry during subpixel motion.
        ivec2 p=ivec2(floor(uv-.5));
        vec2 f=fract(uv-.5);
        texel=mix(mix(sampleGlyph(p),sampleGlyph(p+ivec2(1,0)),f.x),
                  mix(sampleGlyph(p+ivec2(0,1)),sampleGlyph(p+ivec2(1,1)),f.x),f.y);
    }
    color=vec4(colored==1u ? texel.rgb : ink.rgb, texel.a*ink.a);
}
