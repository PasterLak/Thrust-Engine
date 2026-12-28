constant Frame& frame;
vec2 pixel;
depth2d<float, access::read> depthMap;
texture2d<float, access::read> occlusionMap;

float depthTexel(ivec2 spot) {
    return 1.0 - depthMap.read(uint2(spot.x, int(depthMap.get_height()) - 1 - spot.y));
}

ivec2 occlusionSize() {
    return ivec2(occlusionMap.get_width(), occlusionMap.get_height());
}

vec4 occlusionTexel(ivec2 spot) {
    return occlusionMap.read(uint2(spot.x, occlusionSize().y - 1 - spot.y));
}
