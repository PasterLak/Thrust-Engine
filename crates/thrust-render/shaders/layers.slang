#ifndef THRUST_LAYERS
#define THRUST_LAYERS
#include "common.slang"

static const float COAT_ROUGHNESS = 0.05;
static const float COAT_MIRROR = 0.04;
static const float FUZZ = 2.857;

struct Layers {
    float coat;
    float sheen;
    float brushed;
};

struct Grooves {
    float3 along;
    float3 across;
    float strength;
};

Layers layersOf(Material material) {
    return { material.coat, material.sheen, material.brushed };
}

float coatShare(float coat, float facing) {
    return coat * (COAT_MIRROR + (1.0 - COAT_MIRROR) * pow(1.0 - saturate(facing), 5.0));
}

float coatShine(float3 normal, float3 view, float3 light) {
    float3 h = normalize(view + light);
    float nl = saturate(dot(normal, light));
    float nv = max(dot(normal, view), 1e-3);
    float nh = saturate(dot(normal, h));
    static const float a = 0.003;
    float d = nh * nh * (a * a - 1.0) + 1.0;
    float shape = a * a / max(d * d, 1e-9) * 0.25 / max(lerp(2.0 * nl * nv, nl + nv, a) * 0.5, 1e-3);
    return min(shape * nl, 60.0) * (COAT_MIRROR + (1.0 - COAT_MIRROR) * pow(1.0 - saturate(dot(view, h)), 5.0));
}

float3 sheenTint(float sheen, float3 albedo) {
    return sheen * lerp(float3(1.0), albedo / max(max(albedo.r, max(albedo.g, albedo.b)), 1e-3), 0.5);
}

float sheenShape(float3 normal, float3 view, float3 light) {
    float nl = saturate(dot(normal, light));
    float nv = saturate(dot(normal, view));
    if (nl <= 0.0) return 0.0;
    float nh = saturate(dot(normal, normalize(view + light)));
    return (2.0 + FUZZ) * pow(max(1.0 - nh * nh, 0.0), FUZZ * 0.5) / (8.0 * max(nl + nv - nl * nv, 1e-3));
}

float sheenShare(float facing) {
    float x = 1.0 - saturate(facing);
    return 0.0585 + x * (0.1411 + x * (1.0217 + x * (-1.6885 + x * 1.2475)));
}

float2 groovedWidths(float roughness, float strength) {
    float a = max(roughness * roughness, 0.003);
    return max(float2(a * (1.0 - strength), a * (1.0 + strength)), 0.002);
}

float groovedShine(Grooves grooves, float3 normal, float3 view, float3 light, float roughness) {
    float3 h = normalize(view + light);
    float2 a = groovedWidths(roughness, grooves.strength);
    float nl = saturate(dot(normal, light));
    float nv = max(dot(normal, view), 1e-3);
    float3 s = float3(dot(h, grooves.along) / a.x, dot(h, grooves.across) / a.y, dot(h, normal));
    float d = dot(s, s);
    float middle = sqrt(a.x * a.y);
    return min(0.25 / (a.x * a.y * d * d * max(lerp(2.0 * nl * nv, nl + nv, middle) * 0.5, 1e-3)) * nl, 60.0);
}

float3 groovedNormal(Grooves grooves, float3 normal, float roughness, float2 u) {
    float2 a = groovedWidths(roughness, grooves.strength) * sqrt(u.x / max(1.0 - u.x, 1e-5));
    float turn = 2.0 * PI * u.y;
    return normalize(normal + grooves.along * (a.x * cos(turn)) + grooves.across * (a.y * sin(turn)));
}

float packGrooves(float3 normal, float3 along, float strength, float dither) {
    float3 t, b;
    basis(normal, t, b);
    float turn = frac(atan2(dot(along, b), dot(along, t)) / PI + 2.0);
    uint angle = uint(turn * 32.0 + dither) & 31;
    return float(uint(round(clamp(strength, 0.0, 1.0) * 7.0)) << 5 | angle) / 255.0;
}

Grooves unpackGrooves(float3 normal, float packed) {
    uint bits = uint(round(packed * 255.0));
    float turn = float(bits & 31) / 32.0 * PI;
    float3 t, b;
    basis(normal, t, b);
    float3 along = t * cos(turn) + b * sin(turn);
    return { along, cross(normal, along), float(bits >> 5) / 7.0 * 0.95 };
}

float packLayers(float metal, Layers layers) {
    if (layers.sheen > 0.0) return layers.sheen;
    return (round(saturate(metal) * 15.0) * 16.0 + round(saturate(layers.coat) * 15.0)) / 255.0;
}

float2 unpackCoat(float packed) {
    uint bits = uint(round(packed * 255.0));
    return float2(bits >> 4, bits & 15) / 15.0;
}

#endif
