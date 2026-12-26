float speckCover(vec2 corner, int form) {
    if (form == 2) return 1.0;
    float across = saturate(1.0 - corner.x * corner.x);
    if (form == 3) return across * across * (1.0 - corner.y) * (1.0 - corner.y);
    if (form == 1) return across * across * saturate(1.0 - corner.y * corner.y) * (0.675 + 0.325 * corner.y);
    float cover = saturate(1.0 - dot(corner, corner));
    return cover * cover;
}

vec3 emberSeen(vec3 color) {
    return frame.passing.x > 0.0 ? packLight(color) : agx(color * frame.exposure);
}

vec4 shadeSpeck(vec2 corner, vec3 glowing, vec3 lighted, float opacity, int form) {
    float cover = speckCover(corner, form);
    return vec4(emberSeen(glowing * cover) + emberSeen(lighted) * (opacity * cover), opacity * cover);
}

void castSpeck(vec2 corner, float opacity, int form) {
    if (speckCover(corner, form) * opacity <= hash21(pixel)) discard;
}
