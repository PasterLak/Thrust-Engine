depth2d_array<float> shadowMap;

float shadowTexel(int layer, vec3 spot) {
    return shadowMap.sample_compare(compared, vec2(spot.x, 1.0 - spot.y), layer, spot.z, level(0));
}

float shadowDepthTexel(int layer, vec2 uv) {
    return shadowMap.sample(exactly, vec2(uv.x, 1.0 - uv.y), layer, level(0));
}
