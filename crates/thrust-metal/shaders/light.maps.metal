constant Lamps& lamps;
texture2d<uint, access::read> cellMap;
texture2d<float, access::read> shelterMap;
depth2d_array<float> lampShadowMap;
depth2d_array<float> farShadeMap;
texture2d<float, access::read> occlusionMap;

uvec4 cellTexel(ivec2 spot) {
    return cellMap.read(uint2(spot));
}

vec4 shelterTexel(ivec2 spot) {
    return shelterMap.read(uint2(spot));
}

float lampShadowTexel(int layer, vec3 spot) {
    return lampShadowMap.sample_compare(compared, vec2(spot.x, 1.0 - spot.y), layer, spot.z, level(0));
}

float farShadeTexel(vec3 spot) {
    return farShadeMap.sample_compare(compared, vec2(spot.x, 1.0 - spot.y), 0, spot.z, level(0));
}

ivec2 occlusionSize() {
    return ivec2(occlusionMap.get_width(), occlusionMap.get_height());
}

vec4 occlusionTexel(ivec2 spot) {
    return occlusionMap.read(uint2(spot.x, occlusionSize().y - 1 - spot.y));
}
