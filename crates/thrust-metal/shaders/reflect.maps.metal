texturecube<float> probeMap;
texture2d<float> mirrorMap;

vec4 probeTexel(vec3 toward, float lod) {
    return probeMap.sample(smoothly, vec3(toward.x, -toward.y, toward.z), level(lod));
}

vec3 mirrorTexel(vec2 uv) {
    return mirrorMap.sample(smoothly, vec2(uv.x, 1.0 - uv.y)).rgb;
}
