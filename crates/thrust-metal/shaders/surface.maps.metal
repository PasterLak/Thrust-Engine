texture2d<float> armMap;
texture2d<float> normalMap;

vec3 armTexel(vec2 uv) {
    return armMap.sample(repeated, uv).rgb;
}

vec2 normalTexel(vec2 uv) {
    return normalMap.sample(repeated, uv).rg;
}

vec4 probeTexel(vec3, float) {
    return vec4(0.0);
}

vec3 mirrorTexel(vec2) {
    return vec3(0.0);
}
