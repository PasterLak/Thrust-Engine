struct Laid {
    vec3 world;
    vec3 normal;
};

vec3 turned(vec4 turn, vec3 value) {
    vec3 across = cross(turn.xyz, value);
    return value + 2.0 * turn.w * across + 2.0 * cross(turn.xyz, across);
}

Laid layPatch(vec4 turn, vec4 middle, float size, vec3 position, vec3 slide, vec4 normals) {
    float away = length(middle.xyz + turned(turn, position * size) - frame.eye) / middle.w;
    float share = saturate(away * 10.0 - 9.0);
    Laid laid;
    laid.world = middle.xyz + turned(turn, (position + slide * share) * size);
    laid.normal = turned(turn, mix(decodeNormal(normals.xy), decodeNormal(normals.zw), share));
    return laid;
}
