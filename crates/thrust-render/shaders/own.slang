#ifndef THRUST_OWN
#define THRUST_OWN

#ifdef THRUST_DRESSED
namespace own {
#include "dialect.slang"

struct Dress {
    float3 place;
    float3 view;
    float2 uv;
    float time;
    float away;
    float3 normal;
    float3 color;
    float3 glow;
    float roughness;
    float metal;
    float shade;
};

struct Values {
    float4 values[2];
};

static Values surface;

#include "own_surfaces.slang"
}

void dressMaterial(Frame* frame, uint index, float2 uv, float3 view, float away, inout Surface surface) {
    DressRecord record = frame->dresses[index];
    if (record.shader == 0) return;
    own::Dress dress;
    dress.place = surface.place;
    dress.view = view;
    dress.uv = uv;
    dress.time = frame->time;
    dress.away = away;
    dress.normal = surface.shading;
    dress.color = surface.albedo;
    dress.glow = float3(0.0);
    dress.roughness = surface.roughness;
    dress.metal = surface.metal;
    dress.shade = surface.occlusion;
    own::surface.values = record.values;
    own::dressAny(record.shader - 1, dress);
    float3 normal = normalize(dress.normal);
    surface.shading = dot(normal, surface.normal) > 0.05 ? normal : surface.smooth;
    surface.albedo = max(dress.color, 0.0);
    surface.roughness = clamp(dress.roughness, 0.04, 1.0);
    surface.metal = saturate(dress.metal);
    surface.occlusion = saturate(dress.shade);
    float glow = max(dress.glow.r, max(dress.glow.g, dress.glow.b));
    if (glow <= 0.002) return;
    float lit = max(surface.albedo.r, max(surface.albedo.g, surface.albedo.b));
    float share = glow / (glow + lit);
    surface.albedo = lerp(surface.albedo, max(dress.glow, 0.0) / glow, share);
    float strongest = max(surface.albedo.r, max(surface.albedo.g, surface.albedo.b));
    surface.emission = surface.albedo * (glow / max(strongest, 1e-4));
    surface.finish |= FINISH_GILDED;
}
#else
void dressMaterial(Frame* frame, uint index, float2 uv, float3 view, float away, inout Surface surface) {}
#endif

#endif
