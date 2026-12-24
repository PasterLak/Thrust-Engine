#ifndef THRUST_SKIN_DETAIL
#define THRUST_SKIN_DETAIL
#include "scene.slang"

struct SkinSpot {
    float3 place;
    float flush;
    float fold;
};

float skinNoise(Frame* frame, float3 place, float tile) {
    return volumeNoise(frame, place / tile).a;
}

float groove(float distance, float width) {
    float x = distance / width;
    return exp(-x * x);
}

float skinCells(Frame* frame, float3 place) {
    float3 turned = float3(place.x * 0.8 + place.y * 0.6, place.y * 0.8 - place.x * 0.6, place.z + place.x * 0.3);
    return volumeNoise(frame, place / 0.0125).b * 0.6 + volumeNoise(frame, turned / 0.0072).b * 0.4;
}

float2 skinFolds(Frame* frame, SkinSpot spot) {
    static const float REACH = 0.005;
    if (abs(spot.fold) > REACH * 2.0) return float2(0.0);
    float wander = valueNoise3(spot.place * 120.0) - 0.5;
    float worn = valueNoise3(spot.place * 75.0 + 7.0);
    float away = spot.fold + wander * 0.0014;
    float main = groove(away, 0.00035 + 0.0004 * worn) * (0.35 + 0.65 * worn);
    float beside = groove(abs(away + wander * 0.0012) - 0.0017, 0.0003) * smoothstep(0.35, 0.75, worn);
    return float2(main, beside * 0.4);
}

float skinHeight(Frame* frame, SkinSpot spot, float folds, float fine) {
    float height = (skinNoise(frame, spot.place, 0.009) - 0.5) * 0.00022;
    if (folds > 0.0) {
        float2 lines = skinFolds(frame, spot);
        height -= (lines.x + lines.y) * folds * 0.00026;
    }
    if (fine > 0.0) height += skinCells(frame, spot.place) * fine * 0.00016;
    return height;
}

void applySkin(Frame* frame, inout Surface surface, Hit hit, float cone, bool detailed) {
    GeometryRecord record = frame->geometries[hit.geometry];
    Material material = frame->materials[record.material];
    uint primitive = hit.primitive;
    float3 weights = float3(1.0 - hit.barycentrics.x - hit.barycentrics.y, hit.barycentrics);
    float3x3 toWorld = float3x3(hit.toWorld);
    if (material.verge < 0.0) return;
    Vertex* rest = record.rest != nullptr ? record.rest : record.vertices;
    uint* corners = record.indices + primitive * 3;
    float3 a = rest[corners[0]].position;
    float3 along = rest[corners[1]].position - a;
    float3 across = rest[corners[2]].position - a;
    float3 a2 = record.vertices[corners[0]].position;
    float3 worldAlong = mul(toWorld, record.vertices[corners[1]].position - a2);
    float3 worldAcross = mul(toWorld, record.vertices[corners[2]].position - a2);
    float scale = length(toWorld[0]);
    float3 normal = cross(along, across);
    if (dot(normal, normal) < 1e-20) return;
    float3 u = normalize(along);
    float3 v = normalize(cross(normal, along));
    float across1 = dot(across, u);
    float across2 = dot(across, v);
    float perAlong = 1.0 / length(along);
    float foldA = record.vertices[corners[0]].uv.y;
    float slopeU = (record.vertices[corners[1]].uv.y - foldA) * perAlong;
    float slopeV = (record.vertices[corners[2]].uv.y - foldA - slopeU * across1) / across2;
    float slopeSquare = slopeU * slopeU + slopeV * slopeV;
    float folds = material.verge * (1.0 - smoothstep(1.7, 4.0, slopeSquare));
    Triangle drawn = Triangle(record, primitive);
    float2 marks = drawn.a.uv * weights.x + drawn.b.uv * weights.y + drawn.c.uv * weights.z;
    SkinSpot spot = { a + along * weights.y + across * weights.z, marks.x, marks.y };

    float broad = skinNoise(frame, spot.place, 0.07) * 0.6 + skinNoise(frame, spot.place + 0.21, 0.018) * 0.4;
    float flush = saturate(material.verge > 0.0 ? spot.flush * material.verge : 0.0);
    float blood = saturate(flush * 1.0 + (broad - 0.5) * 0.9 + 0.22);
    float3 color = surface.albedo * lerp(float3(0.98, 1.03, 1.0), float3(1.08, 0.76, 0.72), blood);
    float tan = smoothstep(0.72, 0.92, valueNoise3(spot.place * 620.0 + 3.0)) * smoothstep(0.45, 0.75, valueNoise3(spot.place * 95.0 + 11.0));
    color *= lerp(float3(1.0), float3(0.8, 0.68, 0.6), tan * 0.4 * (1.0 - flush));
    surface.roughness = clamp(surface.roughness + (broad - 0.5) * 0.2, 0.2, 1.0);
    if (folds > 0.0) {
        float deep = saturate(skinFolds(frame, spot).x * folds);
        color *= lerp(float3(1.0), float3(0.88, 0.74, 0.69), deep);
    }
    surface.albedo = color;
    float pixel = cone / max(scale, 1e-4);
    float shown = saturate(1.6 - pixel / 0.0012);
    if (!detailed || shown <= 0.0) return;

    float fine = saturate(1.5 - pixel / 0.0006);
    surface.albedo *= lerp(1.0, 0.86 + 0.22 * skinCells(frame, spot.place), fine);
    float3 worldU = worldAlong * perAlong;
    float3 worldV = (worldAcross - worldU * across1) / across2;
    float step = clamp(pixel * 0.7, 0.00008, 0.0006);
    float heights[3];
    [loop]
    for (int i = 0; i < 3; i++) {
        float3 aside = i == 0 ? float3(0.0) : i == 1 ? u : v;
        float slope = i == 0 ? 0.0 : i == 1 ? slopeU : slopeV;
        SkinSpot near = { spot.place + aside * step, spot.flush, spot.fold + slope * step };
        heights[i] = skinHeight(frame, near, folds, fine);
    }
    float riseU = (heights[1] - heights[0]) / step;
    float riseV = (heights[2] - heights[0]) / step;
    float3 slope = worldU * (riseU * scale / max(dot(worldU, worldU), 1e-12)) + worldV * (riseV * scale / max(dot(worldV, worldV), 1e-12));
    float3 bent = normalize(surface.shading - (slope - surface.shading * dot(slope, surface.shading)) * shown);
    if (dot(bent, surface.normal) > 0.05) surface.shading = bent;
}

#endif
