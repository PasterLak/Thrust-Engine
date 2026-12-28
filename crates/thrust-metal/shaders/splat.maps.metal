constant Frame& frame;
texture2d<uint, access::read> splatMap;

ivec2 splatSize() {
    return ivec2(splatMap.get_width(), splatMap.get_height());
}

uvec4 splatTexel(ivec2 spot) {
    return splatMap.read(uint2(spot));
}
