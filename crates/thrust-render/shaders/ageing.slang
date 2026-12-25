#ifndef THRUST_AGEING
#define THRUST_AGEING
#include "surface.slang"

static const float DADO = 1.12;

float webCover(float2 p, float cone) {
    float radius = length(p);
    float turn = atan2(p.y, p.x);
    static const float SPOKES = 17.0;
    float lane = turn / (2.0 * PI) * SPOKES + (valueNoise(float2(turn * 2.0 + 9.0, 4.0)) - 0.5) * 0.5;
    float across = abs(frac(lane) - 0.5);
    float spoke = (0.5 - across) * 2.0 * PI / SPOKES * radius;
    float sag = 1.0 + 0.16 * across * across * 4.0;
    float ring = radius * sag / 0.021 + valueNoise(float2(floor(lane) * 3.1, radius * 30.0)) * 0.7;
    float thread = (0.5 - abs(frac(ring) - 0.5)) * 0.021;
    float width = max(cone * 0.75, 0.0004);
    float fine = 0.00045 / width;
    float torn = smoothstep(0.36, 0.5, fbm(p * 9.0 + 3.0, 2));
    float cover = max(1.0 - smoothstep(0.0, width * 1.6, spoke), (1.0 - smoothstep(0.0, width * 1.6, thread)) * torn);
    float veil = smoothstep(0.45, 0.8, fbm(p * 22.0, 3)) * 0.3 * exp(-radius * 5.0);
    return saturate(cover * min(fine * 2.6, 0.85) + veil);
}

float crackLine(float2 p, float cone) {
    static const float STEP = 0.01;
    float2 q = p * 1.7 + (float2(valueNoise(p * 9.0), valueNoise(p * 9.0 + 40.0)) - 0.5) * 0.16;
    float here = fbm(q, 3) - 0.5;
    float2 slope = float2(fbm(q + float2(STEP, 0.0), 3) - 0.5 - here, fbm(q + float2(0.0, STEP), 3) - 0.5 - here) / STEP;
    float away = abs(here) / max(length(slope) * 1.7, 0.25);
    float width = 0.0016 * lerp(0.3, 1.6, valueNoise(p * 3.0 + 8.0));
    float soft = max(width, cone);
    return (1.0 - smoothstep(soft * 0.5, soft * 1.5, away)) * min(1.0, width / soft * 1.4);
}

float peelField(float2 p, float top) {
    float seam = abs(frac(p.x / 0.53 + 0.5) - 0.5) * 0.53;
    return fbm(p * 1.1 + 21.0, 3) + (valueNoise(p * 11.0) - 0.5) * 0.07 + 0.07 * exp(-seam * 14.0) + 0.1 * exp(-top * 2.2);
}

void agePlaster(inout Surface surface, float2 p, float amount, float cone) {
    float crack = crackLine(p, cone) * smoothstep(0.5, 0.62, fbm(p * 0.5 + 60.0, 2)) * amount;
    surface.albedo *= 1.0 - 0.72 * crack;
    surface.occlusion *= 1.0 - 0.5 * crack;
}

void ageCeiling(inout Surface surface, float cone) {
    float2 p = surface.place.xz;
    float field = fbm(p * 0.62 + 31.0, 4);
    float inside = smoothstep(0.62, 0.66, field);
    float rim = inside * (1.0 - smoothstep(0.655, 0.71, field));
    surface.albedo *= lerp(float3(1.0), float3(0.8, 0.7, 0.52), inside * 0.5);
    surface.albedo *= lerp(float3(1.0), float3(0.62, 0.47, 0.3), rim * 0.5);
    agePlaster(surface, p, 1.0, cone);
}

void ageWall(inout Surface surface, float cone) {
    float3 place = surface.place;
    bool facingX = abs(surface.smooth.x) > abs(surface.smooth.z);
    float2 p = float2(facingX ? place.z : place.x, place.y);
    float3 side = facingX ? float3(0.0, 0.0, 1.0) : float3(1.0, 0.0, 0.0);
    float top = max(3.0 - p.y, 0.0);
    float lane = fbm(float2(p.x * 7.0 + place.x + place.z, p.y * 0.35), 3);
    float run = smoothstep(0.55, 0.75, lane) * exp(-top * 0.9) * smoothstep(0.42, 0.62, fbm(float2(p.x * 0.7 + 11.0, 2.0), 2));
    surface.albedo *= lerp(float3(1.0), float3(0.5, 0.41, 0.3), run * 0.75);
    surface.albedo *= 1.0 - 0.3 * exp(-top * 7.0) - 0.25 * exp(-max(p.y, 0.0) * 9.0);
    if (p.y < DADO || top < 0.16) return;
    static const float LIMIT = 0.7;
    static const float LIP = 0.05;
    float field = peelField(p, top);
    if (field > LIMIT - LIP) {
        static const float STEP = 0.004;
        float2 slope = float2(peelField(p + float2(STEP, 0.0), top) - field, peelField(p + float2(0.0, STEP), top) - field) / STEP;
        float steep = max(length(slope), 0.05);
        float2 toward = slope / steep;
        float away = (field - LIMIT) / steep;
        float soft = max(steep * cone, 0.003);
        float bare = smoothstep(LIMIT - soft, LIMIT + soft, field);
        float lip = smoothstep(-0.022, 0.0, away) * (1.0 - bare);
        float grain = fbm(p * 24.0, 3);
        float3 plaster = float3(0.33, 0.29, 0.235) * lerp(0.62, 1.2, grain) * lerp(0.75, 1.0, fbm(p * 3.0, 2));
        float shade = bare * (1.0 - smoothstep(0.0, 0.016, away));
        surface.albedo = lerp(surface.albedo, lerp(surface.albedo, float3(0.42, 0.37, 0.29), 0.45), lip);
        surface.albedo = lerp(surface.albedo, plaster, bare) * (1.0 - 0.55 * shade);
        surface.occlusion *= 1.0 - 0.45 * shade;
        surface.roughness = lerp(surface.roughness, 0.95, bare);
        surface.shading = normalize(lerp(surface.shading, surface.smooth, bare * 0.6) - (side * toward.x + float3(0.0, 1.0, 0.0) * toward.y) * (lip * 0.7 - shade * 0.5));
        surface.metal = 0.0;
        surface.coat *= 1.0 - bare;
    }
    agePlaster(surface, p + float2(place.z, 0.0), 0.8, cone);
}

void ageFloor(inout Surface surface, float cone) {
    float2 p = surface.place.xz;
    float patch = smoothstep(0.52, 0.72, fbm(p * 0.8 + 70.0, 3));
    if (patch <= 0.0 || cone > 0.02) return;
    float near = 1.0 - smoothstep(0.008, 0.02, cone);
    float dust = patch * lerp(0.4, 1.0, valueNoise(p * 40.0));
    surface.albedo = lerp(surface.albedo, float3(0.2, 0.18, 0.15), dust * 0.16);
    surface.coat *= 1.0 - dust * 0.5;
    for (int layer = 0; layer < 2; layer++) {
        float size = layer == 0 ? 0.06 : 0.024;
        float2 cell = floor(p / size);
        float seed = hash21(cell + float(layer) * 53.0);
        if (seed > patch * (layer == 0 ? 0.3 : 0.45)) continue;
        float2 center = (cell + 0.5 + (float2(hash21(cell + 3.1), hash21(cell + 7.7)) - 0.5) * 0.4) * size;
        float2 away = p - center;
        float turn = atan2(away.y, away.x);
        float radius = size * lerp(0.08, 0.24, hash21(cell + 19.0)) * (1.0 + 0.3 * sin(turn * 3.0 + seed * 90.0) + 0.15 * sin(turn * 5.0 + seed * 40.0));
        float gap = length(away) - radius;
        float soft = max(cone, 0.0006);
        float body = (1.0 - smoothstep(-soft, soft, gap)) * near;
        float shade = (1.0 - smoothstep(0.0, radius * 0.7 + soft, gap)) * near;
        surface.albedo = lerp(surface.albedo * (1.0 - 0.45 * shade), float3(0.42, 0.38, 0.31) * lerp(0.45, 1.0, hash21(cell + 29.0)), body);
        float2 lean = away / max(radius, 1e-4) * body * 0.8;
        surface.shading = normalize(surface.shading + float3(lean.x, 0.0, lean.y));
        surface.coat *= 1.0 - body;
        surface.roughness = lerp(surface.roughness, 0.95, body);
    }
}

void applyAge(inout Surface surface, float cone) {
    if (surface.smooth.y < -0.7) ageCeiling(surface, cone);
    else if (surface.smooth.y > 0.9) ageFloor(surface, cone);
    else if (abs(surface.smooth.y) < 0.3 && !finished(surface.finish, FINISH_PUDDLES | FINISH_TILES)) ageWall(surface, cone);
}

#endif
