constant Surface& surface;
texture2d<float> albedoMap;
sampler repeated;
bool frontFacing;

vec4 albedoTexel(vec2 uv) {
    return albedoMap.sample(repeated, uv);
}

vec4 albedoTexelAt(vec2 uv, float lod) {
    return albedoMap.sample(repeated, uv, level(lod));
}
