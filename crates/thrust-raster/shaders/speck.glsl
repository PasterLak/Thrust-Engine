vec3 speckColor(vec3 color) {
    return frame.passing.x > 0.0 ? packLight(color) : agx(color * frame.exposure);
}

vec4 shadeSpeck(vec2 corner, vec3 glowing, vec3 lighted, float opacity, int form) {
    float cover = 1.0;
    if (form == 1) {
        float across = saturate(1.0 - corner.x * corner.x);
        cover = across * across * saturate(1.0 - corner.y * corner.y) * (0.675 + 0.325 * corner.y);
    } else if (form == 0) {
        cover = saturate(1.0 - dot(corner, corner));
        cover *= cover;
    }
    return vec4(speckColor(glowing * cover) + speckColor(lighted) * (opacity * cover), opacity * cover);
}
