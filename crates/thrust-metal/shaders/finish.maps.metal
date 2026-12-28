constant Frame& frame;
vec2 pixel;
texture2d<float> sourceMap;
depth2d<float, access::read> depthMap;

float depthTexel(ivec2 spot) {
    return 1.0 - depthMap.read(uint2(spot.x, int(depthMap.get_height()) - 1 - spot.y));
}

vec3 sourceTexel(vec2 uv) {
    return sourceMap.sample(smoothly, vec2(uv.x, 1.0 - uv.y)).rgb;
}

float sourceStill(vec2 uv) {
    return sourceMap.sample(smoothly, vec2(uv.x, 1.0 - uv.y)).a;
}
