#ifndef THRUST_COATING
#define THRUST_COATING
#include "surface.slang"
#include "ageing.slang"

float2 filmUv(Frame* frame, Material material, float2 uv) {
    float2 grid = float2(material.base & 0xffff, material.base >> 16);
    float count = grid.x * grid.y;
    float image = min(floor(frac(frame->time / material.verge) * count), count - 1.0);
    float2 cell = float2(fmod(image, grid.x), floor(image / grid.x));
    return (cell + clamp(uv, 0.02, 0.98)) / grid;
}

bool coated(Surface surface, Material material) {
    return surface.place.y < material.verge && surface.normal.y > 0.9;
}

void applyLacquer(inout Surface surface, Material material) {
    if (!coated(surface, material)) return;
    float2 p = surface.place.xz;
    float worn = smoothstep(0.5, 0.75, fbm(p * 0.9 + 5.0, 3)) * 0.6 + (surface.roughness - 0.5) * 0.25;
    surface.coat = material.coat * saturate(1.0 - worn * 0.3);
    surface.albedo *= lerp(float3(1.0), float3(0.88, 0.8, 0.74), saturate(material.coat));
    surface.metal = 0.0;
}

float dustOn(Surface surface) {
    float level = smoothstep(0.8, 0.97, surface.smooth.y);
    if (level <= 0.0) return 0.0;
    float2 p = surface.place.xz;
    return level * smoothstep(0.38, 0.72, fbm(p * 2.2 + 9.0, 3)) * lerp(0.6, 1.0, valueNoise(p * 70.0));
}

void applyVarnish(inout Surface surface, Material material) {
    if (surface.metal > 0.5) return;
    float dust = dustOn(surface) * (material.verge > 0.0 ? 1.0 : 0.0);
    float3 p = surface.place;
    float worn = smoothstep(0.55, 0.8, fbm(p.xy * 6.0 + p.z * 5.0, 3));
    surface.coat = material.coat * (1.0 - worn * 0.35) * (1.0 - dust * 0.85);
    surface.albedo = lerp(surface.albedo, float3(0.14, 0.12, 0.1), dust * 0.06);
    surface.metal = 0.0;
}

void applyTiles(inout Surface surface, Material material) {
    float3 p = surface.place;
    bool wall = abs(surface.smooth.y) < 0.5;
    if (p.y > material.verge || (!wall && surface.smooth.y < 0.9)) return;
    float grout = smoothstep(0.03, 0.14, 1.0 - dot(surface.shading, surface.smooth));
    surface.shading = normalize(lerp(surface.shading, surface.smooth, 0.75 * (1.0 - grout)));
    float grime = 1.0 - smoothstep(0.02, 0.16, luminance(surface.albedo));
    float run = 0.0;
    float damp = 0.0;
    if (wall) {
        float along = abs(surface.smooth.x) > abs(surface.smooth.z) ? p.z : p.x;
        run = smoothstep(0.6, 0.82, fbm(float2(along * 9.0, p.y * 0.5 + 3.0), 3));
        damp = smoothstep(0.62, 0.8, fbm(float2(along * 14.0 + 40.0, p.y * 0.35), 3));
    }
    surface.albedo *= lerp(float3(1.0), float3(0.66, 0.58, 0.44), run * 0.6) * lerp(1.0, 0.82, damp);
    surface.coat = material.coat * saturate((1.0 - grout * 0.92) * (1.0 - grime * 0.6) * (1.0 - run * 0.55) + damp * 0.4);
    surface.metal = 0.0;
}

void applyPolish(inout Surface surface, Material material) {
    float polish = (finished(material.finish, FINISH_VARNISH) ? 0.85 : material.coat) * smoothstep(0.3, 0.8, surface.metal);
    if (polish <= 0.0) return;
    float3 p = surface.place;
    float stain = fbm(p.xy * 9.0 + p.z * 7.0, 3);
    surface.roughness = lerp(surface.roughness, clamp(surface.roughness * 0.32, 0.1, 0.26) + (stain - 0.5) * 0.12, polish);
    surface.albedo = lerp(surface.albedo, saturate(surface.albedo * 1.35 + 0.03) * lerp(0.75, 1.1, stain), polish);
}

void applyFabric(inout Surface surface, float sheen, float cone) {
    static const float THREAD = 0.0045;
    if (surface.metal > 0.5) return;
    float3 facing = abs(surface.smooth);
    float2 p = facing.y > max(facing.x, facing.z) ? surface.place.xz : facing.x > facing.z ? surface.place.zy : surface.place.xy;
    float3 alongX = facing.x > max(facing.y, facing.z) ? float3(0.0, 0.0, 1.0) : float3(1.0, 0.0, 0.0);
    float3 alongY = facing.y > max(facing.x, facing.z) ? float3(0.0, 0.0, 1.0) : float3(0.0, 1.0, 0.0);
    float clumps = fbm(p * 26.0, 3);
    surface.albedo *= lerp(0.82, 1.16, clumps);
    surface.roughness = max(surface.roughness, 0.85);
    surface.sheen = sheen;
    surface.metal = 0.0;
    float near = 1.0 - smoothstep(THREAD * 0.2, THREAD * 0.6, cone);
    if (near <= 0.0) return;
    p += (float2(valueNoise(p * 90.0), valueNoise(p * 90.0 + 31.0)) - 0.5) * THREAD * 0.5;
    float2 grid = p / THREAD;
    float2 cell = floor(grid);
    float2 inside = grid - cell - 0.5;
    bool over = fmod(abs(cell.x + cell.y), 2.0) < 0.5;
    float2 slope = over ? float2(inside.x * 0.5, inside.y * 1.7) : float2(inside.x * 1.7, inside.y * 0.5);
    float gap = smoothstep(0.5, 0.3, over ? abs(inside.y) : abs(inside.x));
    surface.albedo *= lerp(1.0, lerp(0.5, 1.15, gap), near);
    surface.shading = normalize(surface.shading + (alongX * slope.x + alongY * slope.y) * near * 0.65);
}

float2 dripRings(Frame* frame, float2 p) {
    static const float SIZE = 1.3;
    float2 cell = floor(p / SIZE);
    float seed = hash21(cell + 4.0);
    if (seed > 0.45) return float2(0.0);
    float clock = frame->time * (0.22 + seed * 0.3) + seed * 19.0;
    float age = clock - floor(clock);
    float2 offset = p - (cell + 0.35 + 0.3 * float2(hash21(cell + 1.7), hash21(cell + 8.1))) * SIZE;
    float radius = length(offset);
    float front = radius - age * 0.6;
    float packet = exp(-front * front * 500.0) * smoothstep(0.0, 0.04, age) * (1.0 - age) * (1.0 - age);
    return offset / max(radius, 1e-3) * (sin(front * 95.0) * packet * smoothstep(0.62, 0.4, radius) * 0.14);
}

void applySeepage(Frame* frame, inout Surface surface, float ground) {
    float3 p = surface.place;
    float along = abs(surface.smooth.x) > abs(surface.smooth.z) ? p.z : p.x;
    float height = p.y - ground;
    float source = smoothstep(0.42, 0.68, fbm(float2(along * 0.8 + 2.0, height * 0.25 + p.x * 0.1), 3));
    float rise = exp(-max(height, 0.0) / 0.28) * lerp(0.6, 1.2, valueNoise(float2(along * 3.0, 7.0)));
    float bend = (valueNoise(float2(along * 2.0, height * 3.0)) - 0.5) * 0.09;
    float lane = (along + bend) * 16.0;
    float column = floor(lane);
    float seed = hash21(float2(column, 3.0));
    float across = abs(lane - column - 0.5);
    float thin = smoothstep(0.32, 0.1, across) * step(0.45, seed) * source;
    float head = frac(height * 0.35 + frame->time * (0.02 + seed * 0.05) + seed * 7.0);
    float bead = smoothstep(0.94, 0.99, head) * thin;
    float wet = saturate(source * 0.55 + rise + thin * 0.6);
    surface.albedo *= lerp(1.0, 0.5, wet);
    surface.roughness = lerp(surface.roughness, 0.24, saturate(wet * 0.9));
    surface.shading = normalize(lerp(surface.shading, surface.smooth, saturate(thin * 0.8)) + surface.smooth.zyx * ((lane - column - 0.5) * thin * 0.5));
    surface.coat = saturate(source * 0.18 + rise * 0.3 + thin * 0.75 + bead);
    surface.metal = 0.0;
}

void applyPuddles(Frame* frame, inout Surface surface, Material material) {
    if (abs(surface.smooth.y) < 0.5) {
        applySeepage(frame, surface, material.verge - 0.1);
        return;
    }
    if (!coated(surface, material)) return;
    float2 p = surface.place.xz;
    float height = saturate(luminance(surface.albedo) * 3.0);
    float level = (fbm(p * 0.55 + 3.7, 3) - 0.53) * 4.0;
    float depth = level + material.coat - height * 0.55 - (valueNoise(p * 6.0) - 0.5) * 0.12;
    float damp = saturate(depth * 0.7 + 0.7);
    float cover = smoothstep(0.0, 0.17, depth);
    surface.albedo *= lerp(1.0, 0.55, damp) * lerp(1.0, 0.8, cover);
    surface.roughness = lerp(surface.roughness, surface.roughness * 0.5, damp);
    float2 slope = float2(cos(dot(p, float2(3.1, 1.7)) + frame->time * 0.9), cos(dot(p, float2(-2.3, 4.1)) + frame->time * 1.2)) * 0.002;
    slope += dripRings(frame, p) * cover;
    surface.shading = normalize(lerp(surface.shading, normalize(float3(-slope.x, 1.0, -slope.y)), cover));
    surface.roughness = lerp(surface.roughness, 0.03, cover);
    surface.occlusion = lerp(surface.occlusion, 1.0, cover);
    surface.water = cover > 0.5;
}

void applyFinish(Frame* frame, inout Surface surface, Material material, float cone) {
    uint finish = material.finish;
    if (finished(finish, FINISH_LACQUER)) applyLacquer(surface, material);
    if (finished(finish, FINISH_PUDDLES)) applyPuddles(frame, surface, material);
    if (finished(finish, FINISH_TILES)) applyTiles(surface, material);
    bool cloth = finished(finish, FINISH_FABRIC);
    if (finished(finish, FINISH_VARNISH)) {
        float strongest = max(surface.albedo.r, max(surface.albedo.g, surface.albedo.b));
        float weakest = min(surface.albedo.r, min(surface.albedo.g, surface.albedo.b));
        cloth = cloth && strongest - weakest > strongest * 0.88;
        if (!cloth) applyVarnish(surface, material);
    }
    if (cloth) applyFabric(surface, material.sheen, cone);
    if (!finished(finish, FINISH_LACQUER | FINISH_TILES | FINISH_PUDDLES | FINISH_PANE | FINISH_FILM)) applyPolish(surface, material);
    if (finished(finish, FINISH_AGED)) applyAge(surface, cone);
}

#endif
