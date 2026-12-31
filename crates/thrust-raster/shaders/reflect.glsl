HELD float turnSpread;

float probeReach(vec3 toward) {
    float code = probeTexel(toward, 4.0).a;
    return code > 0.995 ? 4000.0 : 4.0 * code / (1.0 - code);
}

vec3 probeCenter(vec3 toward) {
    vec3 a = abs(toward);
    int face = toward.z > 0.0 ? 4 : 5;
    if (a.x >= a.y && a.x >= a.z) {
        face = toward.x > 0.0 ? 0 : 1;
    } else if (a.y >= a.z) {
        face = toward.y > 0.0 ? 2 : 3;
    }
    return frame.probe[face].xyz;
}

vec3 probeRadiance(vec3 position, vec3 toward, float roughness) {
    float side = frame.probe[0].w;
    vec3 from = position - probeCenter(toward);
    float along = dot(from, toward);
    float gone = probeReach(toward);
    for (int i = 0; i < 2; i++) {
        float reach = probeReach(from + toward * gone);
        float inner = along * along - dot(from, from) + reach * reach;
        gone = max(sqrt(max(inner, 0.0)) - along, 0.05);
    }
    vec3 spot = from + toward * gone;
    float wide = max(roughness * roughness * 1.3, turnSpread) * gone / max(length(spot), 0.05);
    float lod = log2(max(wide * side / 1.57, 1.0));
    return unpackLight(probeTexel(spot, lod).rgb);
}

vec3 surroundings(vec3 position, vec3 toward, float roughness, vec3 ground, float exposed) {
    vec3 far = mix(bounced, around(toward, roughness, ground), exposed);
    if (!REFLECTIONS || frame.passing.y <= 0.0 || roughness >= 0.85) return far;
    vec3 close = probeRadiance(position, toward, roughness);
    return mix(close, far, ramp(0.5, 0.85, roughness));
}

vec3 mirrored(vec3 position, vec3 normal, float roughness, vec3 other) {
    vec3 plane = frame.mirror.xyz;
    if (!MIRRORS || roughness >= 0.15 || dot(plane, plane) <= 0.0) return other;
    if (dot(normal, plane) < 0.995 || abs(dot(plane, position) + frame.mirror.w) > 0.02) return other;
    vec3 picture = unpackLight(mirrorTexel(pixel / frame.size));
    return mix(picture, other, ramp(0.06, 0.15, roughness));
}
