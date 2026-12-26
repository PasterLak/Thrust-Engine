#ifndef THRUST_GROUND_LAYERS
#define THRUST_GROUND_LAYERS
#include "surface.slang"

static const uint LAYER_COUNT = 8;
static const float LAYER_LEAST = 0.004;
static const float3 GREY = float3(0.299, 0.587, 0.114);

struct LayerWeights {
    float share[LAYER_COUNT];

    [mutating] void add(float2 packed, float weight) {
        uint2 words = uint2(packed);
        for (uint i = 0; i < LAYER_COUNT; i++) share[i] += float((words[i >> 2] >> ((i & 3) * 6)) & 63) * (weight / 63.0);
    }
};

float4 layerTexture(Material layer, float3 p, float3 sides, float meters, float cone) {
    float lod = clamp(log2(max(cone, 1e-6) * 1024.0 / meters), 0.0, 9.0);
    if (!has(layer.flags, FLAG_RELIEF)) return samplePlanar(layer.albedo, p.xz / meters, meters, lod, 1);
    float4 color = float4(0.0);
    if (sides.x > 0.02) color += samplePlanar(layer.albedo, p.zy / meters, meters, lod, 0) * sides.x;
    if (sides.y > 0.02) color += samplePlanar(layer.albedo, p.xz / meters, meters, lod, 1) * sides.y;
    if (sides.z > 0.02) color += samplePlanar(layer.albedo, p.xy / meters, meters, lod, 2) * sides.z;
    return color / max(dot(sides, step(0.02, sides)), 1e-3);
}

float broadShade(Material ground, float2 p, float meters, float cone) {
    return sampleMap(ground.height, p / meters, clamp(log2(max(cone, 1e-6) * 1024.0 / meters), 0.0, 9.0)).r;
}

float3 soak(float3 albedo, float darkening) {
    return max(lerp(float3(dot(albedo, GREY)), albedo, 1.15) * (1.0 - darkening), 0.0);
}

float2 rutDepths(Ruts* ruts, float2 uv) {
    float2 found = textures[ruts->picture].SampleLevel(samplers[1], uv, 0.0).rg;
    return saturate((found - ruts->faintest) / (1.0 - ruts->faintest));
}

float rutDepth(Ruts* ruts, float2 uv, float snow, float loose) {
    float2 found = rutDepths(ruts, uv);
    return found.x * (1.0 - snow) * (1.0 - loose * 0.4) * 0.55 + max(found.y, found.x * 1.25) * snow;
}

float3 pressRuts(Ruts* ruts, float3 p, LayerWeights weights, float land, float snow, inout float3 albedo) {
    float2 uv = (p.xz - ruts->origin) * ruts->inverse;
    if (any(uv < 0.0) || any(uv > 1.0)) return float3(0.0);
    float2 found = rutDepths(ruts, uv) * land;
    if (found.x + found.y <= 0.001) return float3(0.0);
    float loose = 0.0;
    for (uint i = 0; i < LAYER_COUNT; i++) {
        if ((ruts->snowy >> i & 1) != 0) snow += weights.share[i];
        if ((ruts->loose >> i & 1) != 0) loose += weights.share[i];
    }
    snow = saturate(snow);
    loose = saturate(loose);
    float rut = found.x * (1.0 - snow) * (1.0 - loose * 0.4) * ruts->strength;
    float trench = saturate(max(found.y, found.x * 1.25)) * snow * ruts->strength;
    float3 pressed = lerp(float3(dot(albedo, GREY)), albedo, 0.6) * float3(0.56, 0.52, 0.47);
    albedo = lerp(albedo, pressed, saturate(rut * 1.1));
    albedo = lerp(albedo, albedo * float3(0.52, 0.62, 0.8), saturate(trench));
    float2 step = ruts->texel * ruts->inverse;
    float x = rutDepth(ruts, uv + float2(step.x, 0.0), snow, loose) - rutDepth(ruts, uv - float2(step.x, 0.0), snow, loose);
    float z = rutDepth(ruts, uv + float2(0.0, step.y), snow, loose) - rutDepth(ruts, uv - float2(0.0, step.y), snow, loose);
    return float3(x, 0.0, z) * (1.4 * ruts->strength * land);
}

void shadeLayers(Frame* frame, Material ground, LayerWeights weights, float3 rest, inout Surface surface, float cone, float distance, bool detailed) {
    static const float NEAR_SHARE = 0.23;
    static const float BROAD_METERS = 420.0;
    float3 p = surface.place;
    float3 n = surface.smooth;
    float3 sides = pow(abs(rest), 4.0);
    sides /= max(sides.x + sides.y + sides.z, 1e-4);
    float far = smoothstep(40.0, 220.0, distance);

    float4 samples[LAYER_COUNT];
    float best = 0.0;
    for (uint i = 0; i < LAYER_COUNT; i++) {
        samples[i] = float4(0.0);
        if (weights.share[i] < LAYER_LEAST) continue;
        Material layer = frame->materials[ground.base + i];
        float meters = 1.0 / layer.uvScale;
        samples[i] = layerTexture(layer, p, sides, meters, cone);
        if (detailed) samples[i] = lerp(samples[i], layerTexture(layer, p, sides, meters / NEAR_SHARE, cone), 0.1 + far * 0.6);
        best = max(best, weights.share[i] + samples[i].a * layer.verge);
    }
    float3 albedo = float3(0.0);
    float3 tint = float3(0.0);
    float bumps = 0.0;
    float total = 0.0;
    float whole = 0.0;
    for (uint i = 0; i < LAYER_COUNT; i++) {
        if (weights.share[i] < LAYER_LEAST) continue;
        Material layer = frame->materials[ground.base + i];
        float share = max(weights.share[i] + samples[i].a * layer.verge - best + 0.45, 0.0) * weights.share[i];
        albedo += pow(max(samples[i].rgb, 0.0), 1.0 / 2.2) * share;
        bumps += layer.emissive * share;
        total += share;
        tint += layer.color * weights.share[i];
        whole += weights.share[i];
    }
    albedo /= max(total, 1e-4);
    bumps /= max(total, 1e-4);
    tint /= max(whole, 1e-4);

    float broad = broadShade(ground, p.xz, BROAD_METERS, cone);
    float warm = broadShade(ground, p.xz + float2(0.37, 0.71) * (BROAD_METERS / 0.31), BROAD_METERS / 0.31, cone);
    albedo *= lerp(float3(0.96, 1.0, 1.04), float3(1.05, 1.0, 0.92), warm);
    albedo = pow(saturate(albedo), 2.2) * ground.color * tint * (1.0 + (broad - 0.5) * 0.44);

    float2 bump = float2(0.0);
    if (detailed) bump = samplePlanar(ground.normal, p.xz * ground.uvScale, 1.0 / ground.uvScale, clamp(log2(max(cone, 1e-6) * 1024.0 * ground.uvScale), 0.0, 9.0), 1).rg * 2.0 - 1.0;
    float band = ground.verge;
    float wet = 0.0;
    if (band > 0.0) {
        float edge = (warm - 0.5) * band * 0.6 + (bump.x + bump.y) * band * 0.08;
        wet = 1.0 - smoothstep(0.0, band, p.y + edge);
        albedo = lerp(albedo, soak(albedo, 0.35), wet * (1.0 - smoothstep(0.0, 1.2, -p.y) * 0.75));
    }
    if (frame->wetness > 0.0) {
        float soaked = frame->wetness * saturate(0.55 + (warm - 0.5) * 0.8 + n.y * 0.35);
        albedo = lerp(albedo, soak(albedo, 0.28), soaked);
        wet = max(wet, soaked * 0.8);
    }
    if (frame->snow > 0.0) {
        float level = smoothstep(0.55, 0.85, n.y + (broad - 0.5) * 0.25 + (bump.x - bump.y) * 0.05);
        float land = band > 0.0 ? smoothstep(0.05, 0.35, p.y + (broad - 0.5) * 0.2) : 1.0;
        float cover = saturate(level * smoothstep(0.0, 1.0, frame->snow * 1.6 - (1.0 - warm) * 0.6)) * land;
        albedo = lerp(albedo, pow(SNOW_COLOR, 2.2) * (0.92 + broad * 0.12), cover);
        wet *= 1.0 - cover;
        surface.snow = cover;
    }
    float3 slope = float3(0.0);
    if (detailed && frame->ruts != nullptr) {
        float land = band > 0.0 ? smoothstep(-0.1, 0.25, p.y) : 1.0;
        slope = pressRuts(frame->ruts, surface.position, weights, land, surface.snow, albedo);
    }
    surface.albedo = albedo;
    surface.roughness = lerp(ground.roughness, 0.45, wet);
    float strength = bumps * 0.45 * (1.0 - far) * (1.0 - wet * 0.7);
    float3 bent = normalize(normalize(n + slope) + float3(bump.x, 0.0, bump.y) * strength);
    surface.shading = dot(bent, surface.normal) > 0.05 ? bent : n;
}

void dustSnow(Frame* frame, float share, float coated, inout Surface surface) {
    float amount = saturate(frame->snow) * share;
    float3 p = surface.place;
    if (amount <= 0.0 || p.y < 0.13) return;
    float3 base = pow(max(surface.albedo, 0.0), 1.0 / 2.2);
    float leaf = smoothstep(0.03, 0.12, base.g - max(base.r, base.b));
    float grain = valueNoise((p.xz + float2(p.y * 0.73, -p.y * 0.61)) * lerp(0.9, 2.6, leaf));
    float level = surface.shading.y;
    float edge = level + (grain - 0.5) * lerp(0.3, 0.75, leaf) + leaf * 0.18;
    float need = lerp(1.05, 0.3, amount);
    float cover = smoothstep(need - 0.1, need + 0.06, edge) * smoothstep(0.0, 0.12, amount) * (1.0 - coated * 0.8) * step(0.0, level);
    float frost = amount * amount * 0.3 * (1.0 - abs(level)) * (1.0 - cover);
    surface.albedo = lerp(surface.albedo, surface.albedo * float3(0.86, 0.95, 1.1) + float3(0.025, 0.03, 0.04), frost);
    surface.albedo = lerp(surface.albedo, pow(float3(0.78, 0.84, 0.93), 2.2) * (0.93 + grain * 0.1), cover);
    surface.roughness = lerp(surface.roughness, 0.88, cover);
    surface.metal *= 1.0 - cover;
    surface.snow = cover;
}

#endif
