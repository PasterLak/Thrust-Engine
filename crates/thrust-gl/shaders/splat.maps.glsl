uniform usampler2D sourceMap;

ivec2 splatSize() {
    return textureSize(sourceMap, 0);
}

uvec4 splatTexel(ivec2 spot) {
    return texelFetch(sourceMap, spot, 0);
}
