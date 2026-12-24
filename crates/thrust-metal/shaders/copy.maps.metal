texture2d<float> sourceMap;

vec3 sourceTexel(vec2 uv) {
    return sourceMap.sample(smoothly, uv).rgb;
}
