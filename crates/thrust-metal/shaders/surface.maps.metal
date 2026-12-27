texture2d<float> armMap;
texture2d<float> normalMap;

vec3 armTexel(vec2 uv) {
    return armMap.sample(repeated, uv).rgb;
}

vec2 normalTexel(vec2 uv) {
    return normalMap.sample(repeated, uv).rg;
}
