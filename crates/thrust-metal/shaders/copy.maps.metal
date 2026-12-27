texture2d<float> sourceMap;

vec3 sourceTexel(vec2 uv) {
    return sourceMap.sample(smoothly, uv).rgb;
}

vec4 overlayTexel(vec2 uv) {
    return sourceMap.sample(smoothly, vec2(uv.x, 1.0 - uv.y));
}
