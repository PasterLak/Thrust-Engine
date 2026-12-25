vec4 copyPicture(vec2 uv, vec2 texel, float sharpening) {
    vec3 center = sourceTexel(uv);
    if (sharpening > 0.0) {
        vec3 ring = sourceTexel(uv + vec2(texel.x, 0.0)) + sourceTexel(uv - vec2(texel.x, 0.0));
        ring += sourceTexel(uv + vec2(0.0, texel.y)) + sourceTexel(uv - vec2(0.0, texel.y));
        center = saturate(center + (center - ring * 0.25) * sharpening);
    }
    return vec4(center, 1.0);
}
