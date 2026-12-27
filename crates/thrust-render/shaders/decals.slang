#ifndef THRUST_DECALS
#define THRUST_DECALS
#include "surface.slang"

static const uint MOST_DECALS = 8;
static const uint UNPAINTED = FLAG_FOLIAGE | FLAG_SEA | FLAG_WINDOW | FLAG_LAMP | FLAG_GLASS | FLAG_DRIP;

void applyDecal(Frame* frame, Decal decal, inout Surface surface, float cone, bool detailed) {
    float4 place = float4(surface.position, 1.0);
    float3 local = float3(dot(decal.rows[0], place), dot(decal.rows[1], place), dot(decal.rows[2], place));
    if (any(abs(local) > 0.5)) return;
    Material material = frame->materials[decal.material];
    bool blade = has(surface.flags, FLAG_GRASS);
    if (blade && material.verge <= 0.0) return;
    float3 axis = decodeVertexNormal(decal.axis);
    float facing = blade ? material.verge : smoothstep(0.15, 0.4, abs(dot(surface.normal, axis)));
    if (facing <= 0.0) return;
    float2 uv = float2(local.x + 0.5, 0.5 - local.y);
    float lod = clamp(10.0 + log2(max(cone * length(decal.rows[0].xyz), 1e-7)), 0.0, 9.0);
    float4 paint = material.albedo != NO_TEXTURE ? sampleMap(material.albedo, uv, lod) : float4(1.0);
    float cover = paint.a * decal.opacity * facing * (1.0 - surface.snow);
    if (cover <= 0.0) return;
    if (blade) surface.shading = normalize(lerp(surface.shading, axis, cover));
    surface.albedo = lerp(surface.albedo, paint.rgb * material.color, cover);
    surface.emission = lerp(surface.emission, paint.rgb * material.color * material.emissive, cover);
    float roughness = material.roughness;
    float metal = material.metal;
    if (material.arm != NO_TEXTURE) {
        float3 arm = sampleMap(material.arm, uv, lod).rgb;
        surface.occlusion = lerp(surface.occlusion, arm.x, cover);
        roughness = clamp(arm.y * roughness, 0.04, 1.0);
        metal *= arm.z;
    }
    surface.roughness = lerp(surface.roughness, roughness, cover);
    surface.metal = lerp(surface.metal, metal, cover);
    if (detailed && material.normal != NO_TEXTURE) {
        float2 xy = sampleMap(material.normal, uv, lod).rg * 2.0 - 1.0;
        float3 side = decodeVertexNormal(decal.side);
        side = normalize(side - surface.shading * dot(side, surface.shading));
        float3 up = cross(axis, decodeVertexNormal(decal.side));
        up = normalize(up - surface.shading * dot(up, surface.shading));
        float3 bent = normalize(side * xy.x + up * xy.y + surface.shading * sqrt(saturate(1.0 - dot(xy, xy))));
        bent = normalize(lerp(surface.shading, bent, cover));
        if (blade || dot(bent, surface.normal) > 0.05) surface.shading = bent;
    }
}

void applyDecals(Frame* frame, uint instance, inout Surface surface, float cone, bool detailed) {
    bool blade = has(surface.flags, FLAG_GRASS);
    if (QUIET || surface.water || (surface.flags & UNPAINTED) != 0 || !blade && frame->instances[instance].kind != 0 && frame->instances[instance].kind != 4) return;
    uint chosen[MOST_DECALS];
    uint count = 0;
    uint node = 0;
    while (node < frame->decalNodeCount) {
        LampNode found = frame->decalNodes[node];
        bool inside = all(surface.position >= found.low) && all(surface.position <= found.high);
        node = inside ? node + 1 : found.next;
        if (!inside || found.lamp == 0xffffffff) continue;
        uint place = count < MOST_DECALS ? count++ : MOST_DECALS;
        if (place == MOST_DECALS) {
            if (found.lamp < chosen[0]) continue;
            for (uint i = 0; i + 1 < MOST_DECALS; i++) chosen[i] = chosen[i + 1];
            place = MOST_DECALS - 1;
        }
        while (place > 0 && chosen[place - 1] > found.lamp) {
            chosen[place] = chosen[place - 1];
            place--;
        }
        chosen[place] = found.lamp;
    }
    for (uint i = 0; i < count; i++) applyDecal(frame, frame->decals[chosen[i]], surface, cone, detailed);
}

#endif
