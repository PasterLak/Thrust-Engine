#ifdef SHAFTS
vec3 skyRadiance(vec3 direction, float lod);

float airShade(vec3 place) {
    for (int i = 0; i < CASCADES; i++) {
        vec3 spot = (frame.cascades[i] * vec4(place, 1.0)).xyz;
        if (max(abs(spot.x), abs(spot.y)) < 1.0 && spot.z < 1.0) return shadowTexel(i, spot * 0.5 + 0.5);
    }
    return 1.0;
}

vec3 addShafts(vec3 color, vec3 direction, float away) {
    float reach = min(away, max(frame.splits[CASCADES - 1], 1.0));
    float start = fract(52.9829189 * fract(dot(pixel, vec2(0.06711056, 0.00583715))));
    float lit = 0.0;
    for (int i = 0; i < SHAFTS; i++) {
        float part = (float(i) + start) / float(SHAFTS);
        float gone = reach * part * part;
        lit += airShade(frame.eye + direction * gone) * part * exp(-frame.looks.y * gone);
    }
    lit *= 2.0 * reach / float(SHAFTS) * frame.looks.y;
    float toward = dot(direction, frame.light);
    float phase = 0.06 + 0.09 / pow(1.36 - 1.1 * toward, 1.5);
    float passed = exp(-frame.looks.y * reach);
    vec3 level = normalize(vec3(direction.x, max(direction.y, 0.08), direction.z));
    return color * passed + skyRadiance(level, 3.0) * (0.8 * (1.0 - passed)) + frame.lightColor * (lit * phase);
}
#endif
