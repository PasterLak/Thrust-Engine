constant Lamps& lamps;
depth2d_array<float> shadowMap;
texture2d<uint, access::read> cellMap;
texture2d<float, access::read> shelterMap;
depth2d_array<float> lampShadowMap;

float shadowTexel(int layer, vec3 spot) {
    return shadowMap.sample_compare(compared, vec2(spot.x, 1.0 - spot.y), layer, spot.z, level(0));
}

uvec4 cellTexel(ivec2 spot) {
    return cellMap.read(uint2(spot));
}

vec4 shelterTexel(ivec2 spot) {
    return shelterMap.read(uint2(spot));
}

float lampShadowTexel(int layer, vec3 spot) {
    return lampShadowMap.sample_compare(compared, vec2(spot.x, 1.0 - spot.y), layer, spot.z, level(0));
}
