constant Frame& frame;
texture2d<float, access::read> instances;
texture2d<float, access::read> bones;
texture2d<float, access::read> morphs;

vec4 instanceTexel(ivec2 spot) {
    return instances.read(uint2(spot));
}

vec4 boneTexel(int texel) {
    return bones.read(uint2(texel & 1023, texel >> 10));
}

vec4 morphTexel(int texel) {
    return morphs.read(uint2(texel & 1023, texel >> 10));
}
