uniform sampler2D instanceMap;
uniform sampler2D boneMap;
uniform sampler2D morphMap;

vec4 instanceTexel(ivec2 spot) {
    return texelFetch(instanceMap, spot, 0);
}

vec4 boneTexel(int texel) {
    return texelFetch(boneMap, ivec2(texel & 1023, texel >> 10), 0);
}

vec4 morphTexel(int texel) {
    return texelFetch(morphMap, ivec2(texel & 1023, texel >> 10), 0);
}
