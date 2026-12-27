#ifndef THRUST_AGEING
#define THRUST_AGEING
#include "surface.slang"

static const float DADO = 1.12;

float strandCover(float across, float along, float cone) {
    float dust = valueNoise(float2(along * 55.0, 3.0));
    float body = 0.0004 * lerp(0.7, 3.2, dust * dust * dust) * lerp(0.6, 1.3, valueNoise(float2(along * 7.0, 11.0)));
    float width = max(cone * 0.5, body);
    return (1.0 - smoothstep(width * 0.4, width * 1.6, abs(across))) * min(body / width * 1.3, 0.6) * lerp(0.35, 1.0, valueNoise(float2(along * 4.0, 29.0)));
}

float spokeShift(float lane, float count, float seed) {
    return hash21(float2(lane - floor(lane / count) * count, seed + 0.5)) * 0.72;
}

float webCover(float2 uv, float cone) {
    static const float SPAN = 10.0;
    if (uv.y > SPAN * 0.5) return strandCover(uv.y - SPAN, uv.x, cone);
    float seed = floor(uv.x / SPAN + 0.5);
    float2 p = uv - float2(seed * SPAN, 0.0);
    float radius = length(p);
    float count = 13.0 + floor(hash21(float2(seed, 5.0)) * 6.0);
    float bend = (valueNoise(p * 7.0 + seed * 9.0) - 0.5) * 0.09;
    float lane = ((atan2(p.y, p.x) + bend) / (2.0 * PI) + 0.5) * count;
    float first = floor(lane);
    if (lane < first + spokeShift(first, count, seed)) first -= 1.0;
    float left = first + spokeShift(first, count, seed);
    float right = first + 1.0 + spokeShift(first + 1.0, count, seed);
    float share = (lane - left) / (right - left);
    float wide = (right - left) * 2.0 * PI / count;
    float room = 1.0 - 4.0 * (share - 0.5) * (share - 0.5);
    float spoke = min(share, 1.0 - share) * wide * radius;
    float sector = first - floor(first / count) * count;
    float slack = lerp(0.03, 0.2, hash21(float2(sector + 31.0, seed)));
    float reach = radius * cos((share - 0.5) * wide) * (1.0 + slack * room);
    float gap = lerp(0.017, 0.026, hash21(float2(seed, 8.0)));
    float turn = reach / gap + (valueNoise(p * 14.0 + seed * 5.0) - 0.5) * 1.1;
    float ring = floor(turn + 0.5);
    float thread = abs(turn - ring) * gap;
    float fate = hash21(float2(sector * 7.0 + ring, seed + ring * 0.37));
    float torn = smoothstep(0.4, 0.46, fbm(p * 6.0 + seed * 13.0, 2));
    float kept = fate > 0.24 && ring > 2.5 && hash21(float2(sector + 51.0, seed)) > 0.2 ? torn * lerp(0.35, 1.0, fate) : ring < 1.5 ? 0.7 : 0.0;
    float dust = valueNoise(p * 90.0 + seed);
    float body = 0.0003 * lerp(0.6, 2.4, dust * dust);
    float width = max(cone * 0.5, body);
    float lines = max((1.0 - smoothstep(width * 0.4, width * 1.6, spoke)) * lerp(0.4, 1.1, hash21(float2(sector + 77.0, seed))), (1.0 - smoothstep(width * 0.4, width * 1.6, thread)) * kept);
    float veil = smoothstep(0.56, 0.8, fbm(p * 26.0 + seed * 3.0, 3)) * smoothstep(0.45, 0.7, fbm(p * 5.0 + seed, 2)) * 0.22;
    return saturate(lines * min(body / width * 2.2, 0.8) + veil);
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

float peelField(float2 p, float2 q, float top) {
    float seam = abs(frac(p.x / 0.53 + 0.5) - 0.5) * 0.53;
    float loose = smoothstep(0.54, 0.68, fbm(q * 0.6 + 21.0, 2));
    float rough = (fbm(q * float2(21.0, 13.0), 4) - 0.5) * 0.2;
    return fbm(q * float2(2.4, 1.2) + 5.0, 3) + rough + 0.08 * exp(-seam * 18.0) + 0.14 * exp(-top * 2.6) - 0.4 * (1.0 - loose);
}

void agePlaster(inout Surface surface, float2 p, float amount, float cone) {
    float crack = crackLine(p, cone) * smoothstep(0.5, 0.62, fbm(p * 0.5 + 60.0, 2)) * amount;
    surface.albedo *= 1.0 - 0.72 * crack;
    surface.occlusion *= 1.0 - 0.5 * crack;
}

void ageCeiling(inout Surface surface, float cone) {
    float2 p = surface.place.xz;
    float field = fbm(p * 0.62 + 31.0, 5) + (fbm(p * 9.0, 3) - 0.5) * 0.05;
    float inside = smoothstep(0.6, 0.72, field);
    float rim = smoothstep(0.6, 0.65, field) * (1.0 - smoothstep(0.65, 0.73, field)) * valueNoise(p * 2.3 + 4.0);
    surface.albedo *= lerp(float3(1.0), float3(0.78, 0.69, 0.54), inside * 0.45);
    surface.albedo *= lerp(float3(1.0), float3(0.66, 0.53, 0.37), rim * 0.4);
    agePlaster(surface, p, 1.0, cone);
}

void ageWall(inout Surface surface, float cone) {
    float3 place = surface.place;
    bool facingX = abs(surface.smooth.x) > abs(surface.smooth.z);
    float2 p = float2(facingX ? place.z : place.x, place.y);
    float2 q = p + (facingX ? place.x : place.z) * float2(3.7, 1.9);
    float top = max(3.0 - p.y, 0.0);
    float lane = fbm(float2(q.x * 7.0, p.y * 0.35), 3);
    float run = smoothstep(0.5, 0.8, lane) * exp(-top * 1.1) * smoothstep(0.5, 0.7, fbm(float2(q.x * 0.7 + 11.0, 2.0), 2));
    surface.albedo *= lerp(float3(1.0), float3(0.55, 0.47, 0.36), run * 0.45);
    float damp = smoothstep(0.5, 0.78, fbm(q * float2(1.1, 0.7) + 43.0, 5)) * (exp(-top * 1.2) + 0.7 * exp(-max(p.y, 0.0) * 2.2));
    surface.albedo *= lerp(float3(1.0), float3(0.6, 0.54, 0.43), saturate(damp) * 0.5);
    surface.albedo *= 1.0 - 0.3 * exp(-top * 7.0) - 0.25 * exp(-max(p.y, 0.0) * 9.0);
    if (p.y < DADO || top < 0.16) return;
    static const float LIMIT = 0.72;
    float field = peelField(p, q, top);
    if (field > LIMIT - 0.04) {
        static const float STEP = 0.004;
        float2 slope = float2(peelField(p + float2(STEP, 0.0), q + float2(STEP, 0.0), top) - field, peelField(p + float2(0.0, STEP), q + float2(0.0, STEP), top) - field) / STEP;
        float steep = max(length(slope), 0.2);
        float away = (field - LIMIT) / steep;
        float soft = max(cone, 0.0012);
        float bare = smoothstep(-soft, soft, away);
        float lip = smoothstep(-0.009, -0.001, away) * (1.0 - bare) * valueNoise(q * 31.0);
        float3 plaster = float3(0.36, 0.32, 0.26) * lerp(0.75, 1.15, fbm(q * 24.0, 3)) * lerp(0.75, 1.05, fbm(q * 3.0, 3));
        float glue = smoothstep(0.42, 0.62, fbm(q * float2(16.0, 9.0) + 70.0, 3));
        float shade = bare * (1.0 - smoothstep(0.0, 0.008, away)) * saturate(0.6 + slope.y / steep * -0.4);
        surface.albedo = lerp(surface.albedo, float3(0.46, 0.41, 0.33), lip * 0.5);
        surface.albedo = lerp(surface.albedo, lerp(plaster, surface.albedo, glue * 0.55), bare) * (1.0 - 0.4 * shade);
        surface.occlusion *= 1.0 - 0.3 * shade;
        surface.roughness = lerp(surface.roughness, 0.95, bare);
        surface.shading = normalize(lerp(surface.shading, surface.smooth, bare * lerp(0.92, 0.5, glue)));
        surface.metal = 0.0;
        surface.coat *= 1.0 - bare;
    }
    agePlaster(surface, q, 0.7, cone);
}

void ageFloor(inout Surface surface, float cone) {
    float2 p = surface.place.xz;
    float wide = smoothstep(0.42, 0.78, fbm(p * 0.55 + 70.0, 4));
    float fine = fbm(p * 7.0 + 12.0, 4);
    float swept = fbm(float2(p.x * 1.6 + p.y * 9.0, p.y * 1.6 - p.x * 9.0) + 33.0, 3);
    float dust = wide * smoothstep(0.25, 0.75, fine) * lerp(0.45, 1.0, swept);
    surface.albedo = lerp(surface.albedo, float3(0.15, 0.132, 0.108), dust * 0.24);
    surface.coat *= 1.0 - dust * 0.65;
    surface.roughness = lerp(surface.roughness, 0.85, dust * 0.35);
    if (cone > 0.004) return;
    static const float SIZE = 0.03;
    float2 cell = floor(p / SIZE);
    float seed = hash21(cell);
    if (seed > wide * wide * smoothstep(0.45, 0.7, fbm(p * 2.6 + 5.0, 2)) * 0.5) return;
    float2 center = (cell + 0.5 + (float2(hash21(cell + 3.1), hash21(cell + 7.7)) - 0.5) * 0.8) * SIZE;
    float angle = hash21(cell + 13.0) * PI;
    float2 away = p - center;
    away = float2(away.x * cos(angle) + away.y * sin(angle), away.y * cos(angle) - away.x * sin(angle));
    away.y *= lerp(1.0, 2.6, hash21(cell + 23.0));
    float big = hash21(cell + 19.0);
    float radius = lerp(0.0005, 0.0021, big * big * big);
    float soft = max(cone, 0.0003);
    float share = min(radius / soft, 1.0) * (1.0 - smoothstep(0.002, 0.004, cone));
    float body = (1.0 - smoothstep(-soft, soft, length(away) - radius)) * share;
    surface.albedo = lerp(surface.albedo, float3(0.17, 0.145, 0.115) * lerp(0.4, 1.2, hash21(cell + 29.0)), body * 0.85);
    surface.coat *= 1.0 - body;
    surface.roughness = lerp(surface.roughness, 0.95, body);
}

void applyAge(inout Surface surface, float cone) {
    if (surface.smooth.y < -0.7) ageCeiling(surface, cone);
    else if (surface.smooth.y > 0.9) ageFloor(surface, cone);
    else if (abs(surface.smooth.y) < 0.3 && !finished(surface.finish, FINISH_PUDDLES | FINISH_TILES)) ageWall(surface, cone);
}

#endif
