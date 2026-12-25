#ifndef THRUST_SKIN_DETAIL
#define THRUST_SKIN_DETAIL
#include "scene.slang"

struct SkinSpot {
    float3 place;
    float flush;
    float fold;
    float3 bend;
};

static const float3x3 ASKEW = float3x3(0.36, 0.48, -0.8, -0.8, 0.6, 0.0, 0.48, 0.64, 0.6);
static const float3x3 ACROSS = float3x3(0.6, 0.0, 0.8, 0.64, 0.6, -0.48, -0.48, 0.8, 0.36);

SkinSpot spotAt(float3 place, float2 marks) {
    float3 bend = float3(valueNoise3(place * 170.0), valueNoise3(place * 170.0 + 31.0), valueNoise3(place * 170.0 + 67.0));
    return { place, marks.x, marks.y, (bend - 0.5) * 0.006 };
}

float4 skinVolume(Frame* frame, SkinSpot spot, float tile) {
    float3 place = (spot.place + spot.bend) / tile;
    return (volumeNoise(frame, mul(ASKEW, place)) + volumeNoise(frame, mul(ACROSS, place) + 0.37)) * 0.5;
}

float skinNoise(Frame* frame, SkinSpot spot, float tile) {
    return skinVolume(frame, spot, tile).a;
}

float groove(float distance, float width) {
    float x = distance / width;
    return exp(-x * x);
}

float skinCells(Frame* frame, SkinSpot spot) {
    return skinVolume(frame, spot, 0.0125).b * 0.6 + skinVolume(frame, spot, 0.0072).b * 0.4;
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
    float height = (skinNoise(frame, spot, 0.009) - 0.5) * 0.00022;
    if (folds > 0.0) {
        float2 lines = skinFolds(frame, spot);
        height -= (lines.x + lines.y) * folds * 0.00026;
    }
    if (fine > 0.0) height += skinCells(frame, spot) * fine * 0.00016;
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
    SkinSpot spot = spotAt(a + along * weights.y + across * weights.z, marks);

    float broad = volumeNoise(frame, spot.place / 0.07).a * 0.6 + skinNoise(frame, spot, 0.018) * 0.4;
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
    surface.albedo *= lerp(1.0, 0.86 + 0.22 * skinCells(frame, spot), fine);
    float3 worldU = worldAlong * perAlong;
    float3 worldV = (worldAcross - worldU * across1) / across2;
    float step = clamp(pixel * 0.7, 0.00008, 0.0006);
    float heights[3];
    [loop]
    for (int i = 0; i < 3; i++) {
        float3 aside = i == 0 ? float3(0.0) : i == 1 ? u : v;
        float slope = i == 0 ? 0.0 : i == 1 ? slopeU : slopeV;
        SkinSpot near = spot;
        near.place += aside * step;
        near.fold += slope * step;
        heights[i] = skinHeight(frame, near, folds, fine);
    }
    float riseU = (heights[1] - heights[0]) / step;
    float riseV = (heights[2] - heights[0]) / step;
    float3 slope = worldU * (riseU * scale / max(dot(worldU, worldU), 1e-12)) + worldV * (riseV * scale / max(dot(worldV, worldV), 1e-12));
    float3 bent = normalize(surface.shading - (slope - surface.shading * dot(slope, surface.shading)) * shown);
    if (dot(bent, surface.normal) > 0.05) surface.shading = bent;
}

#endif
