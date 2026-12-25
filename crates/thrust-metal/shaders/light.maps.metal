constant Lamps& lamps;
depth2d_array<float> shadowMap;
texture2d<uint, access::read> cellMap;

float shadowTexel(int layer, vec3 spot) {
    return shadowMap.sample_compare(compared, vec2(spot.x, 1.0 - spot.y), layer, spot.z, level(0));
}

float lampShadowTexel(int, vec3) {
    return 1.0;
}

vec4 shelterTexel(ivec2) {
    return vec4(0.0);
}

uvec4 cellTexel(ivec2 spot) {
    return cellMap.read(uint2(spot));
}
