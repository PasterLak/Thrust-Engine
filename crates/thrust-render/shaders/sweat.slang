#ifndef THRUST_SWEAT
#define THRUST_SWEAT
#include "scene.slang"

struct Bead {
    float3 lean;
    float cover;
};

float3 beadPlace(float3 cell) {
    return float3(hash31(cell + 3.7), hash31(cell + 19.1), hash31(cell + 41.3));
}

Bead beadAt(float3 place, float3 normal, float size, float amount) {
    Bead bead = { float3(0.0), 0.0 };
    float3 scaled = place / size;
    float3 first = floor(scaled - 0.5);
    [loop]
    for (int i = 0; i < 8; i++) {
        float3 cell = first + float3(i & 1, (i >> 1) & 1, i >> 2);
        float chance = hash31(cell + 77.7);
        float grown = smoothstep(chance, chance + 0.25, amount * 1.25);
        if (grown <= 0.0) continue;
        float3 away = scaled - cell - 0.25 - 0.5 * beadPlace(cell);
        float radius = (0.16 + 0.26 * hash31(cell + 58.9)) * grown;
        float high = dot(away, normal);
        float reach = radius * radius - high * high;
        if (reach <= 0.0) continue;
        float3 lean = (away - normal * high) / sqrt(reach);
        float edge = length(lean);
        if (edge >= 1.0) continue;
        float cover = 1.0 - smoothstep(0.86, 1.0, edge);
        if (cover > bead.cover) bead = { lean, cover };
    }
    return bead;
}

void applySweat(Frame* frame, inout Surface surface, Hit hit, float cone) {
    static const float RED_REACH = 0.0014;
    static const float SIZES[3] = { 0.0038, 0.0021, 0.0012 };
    static const float SHARES[3] = { 0.4, 0.7, 1.0 };
    GeometryRecord record = frame->geometries[hit.geometry];
    Material material = frame->materials[record.material];
    if (material.coat <= 0.0) return;
    Vertex* rest = record.rest != nullptr ? record.rest : record.vertices;
    uint* corners = record.indices + hit.primitive * 3;
    float3 a = rest[corners[0]].position;
    float3 along = rest[corners[1]].position - a;
    float3 across = rest[corners[2]].position - a;
    float3 facet = cross(along, across);
    if (dot(facet, facet) < 1e-20) return;
    float3 normal = normalize(facet);
    float3 u = normalize(along);
    float3 v = cross(normal, u);
    float3 seenA = record.vertices[corners[0]].position;
    float3x3 toWorld = float3x3(hit.toWorld);
    float3 worldU = normalize(mul(toWorld, record.vertices[corners[1]].position - seenA));
    float3 worldV = normalize(cross(surface.normal, worldU));
    if (dot(mul(toWorld, record.vertices[corners[2]].position - seenA), worldV) * dot(across, v) < 0.0) worldV = -worldV;
    float3 place = a + along * hit.barycentrics.x + across * hit.barycentrics.y;
    float unit = material.scatter / RED_REACH;
    float pixel = cone / max(length(toWorld[0]), 1e-4);
    float patches = valueNoise3(place / (0.021 * unit)) * 0.65 + valueNoise3(place / (0.007 * unit)) * 0.35;
    float amount = material.coat * smoothstep(0.22, 0.62, patches);
    float film = material.coat * (0.35 + 0.65 * smoothstep(0.2, 0.6, patches));
    surface.roughness = lerp(surface.roughness, surface.roughness * 0.62, film);
    surface.albedo *= 1.0 - 0.08 * film;
    [loop]
    for (int i = 0; i < 3; i++) {
        float size = SIZES[i] * unit;
        float shown = saturate(1.6 - pixel / (size * 0.16));
        if (shown <= 0.0) continue;
        Bead bead = beadAt(place + float(i) * 5.3 * unit, normal, size, amount * SHARES[i]);
        float cover = bead.cover * shown;
        if (cover <= 0.0) continue;
        float3 lean = worldU * dot(bead.lean, u) + worldV * dot(bead.lean, v);
        float3 bent = normalize(surface.normal + lean * 1.15);
        surface.shading = normalize(lerp(surface.shading, bent, cover));
        surface.roughness = lerp(surface.roughness, 0.17, cover);
        surface.mirror = lerp(surface.mirror, 1.0, cover);
        surface.albedo = lerp(surface.albedo, sqrt(surface.albedo) * 0.86, cover * 0.22 * (1.0 - dot(bead.lean, bead.lean)));
        return;
    }
}

#endif
