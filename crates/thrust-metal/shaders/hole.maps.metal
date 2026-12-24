constant Surface& surface;
texture2d<float> albedoMap;
sampler repeated;

vec4 albedoTexel(vec2 uv) {
    return albedoMap.sample(repeated, uv);
}
