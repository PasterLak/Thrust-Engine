#ifndef THRUST_OWN
#define THRUST_OWN

#ifdef THRUST_DRESSED
namespace own {
typealias vec2 = float2;
typealias vec3 = float3;
typealias vec4 = float4;
typealias ivec2 = int2;
typealias ivec3 = int3;
typealias uvec2 = uint2;
typealias uvec3 = uint3;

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

float mix(float a, float b, float t) { return lerp(a, b, t); }
float2 mix(float2 a, float2 b, float t) { return lerp(a, b, t); }
float3 mix(float3 a, float3 b, float t) { return lerp(a, b, t); }
float4 mix(float4 a, float4 b, float t) { return lerp(a, b, t); }
float2 mix(float2 a, float2 b, float2 t) { return lerp(a, b, t); }
float3 mix(float3 a, float3 b, float3 t) { return lerp(a, b, t); }
float4 mix(float4 a, float4 b, float4 t) { return lerp(a, b, t); }

float fract(float x) { return x - floor(x); }
float2 fract(float2 x) { return x - floor(x); }
float3 fract(float3 x) { return x - floor(x); }
float4 fract(float4 x) { return x - floor(x); }

float mod(float x, float y) { return x - y * floor(x / y); }
float2 mod(float2 x, float y) { return x - y * floor(x / y); }
float3 mod(float3 x, float y) { return x - y * floor(x / y); }
float2 mod(float2 x, float2 y) { return x - y * floor(x / y); }
float3 mod(float3 x, float3 y) { return x - y * floor(x / y); }

float inversesqrt(float x) { return rsqrt(x); }
float atan(float x) { return ::atan(x); }
float atan(float y, float x) { return atan2(y, x); }
float ramp(float from, float to, float value) { return smoothstep(from, to, value); }
float fbm(float2 p) { return valueNoise(p) * 0.57 + valueNoise(p * 2.03 + 17.0) * 0.29 + valueNoise(p * 4.01 + 5.0) * 0.14; }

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
