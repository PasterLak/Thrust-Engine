#ifndef THRUST_LAYERS
#define THRUST_LAYERS
#include "common.slang"

static const float COAT_ROUGHNESS = 0.05;
static const float COAT_MIRROR = 0.04;
static const float FUZZ = 2.857;

struct Layers {
    float coat;
    float sheen;
};

Layers layersOf(Material material) {
    return { material.coat, material.sheen };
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

float packLayers(float metal, Layers layers) {
    if (layers.sheen > 0.0) return layers.sheen;
    return (round(saturate(metal) * 15.0) * 16.0 + round(saturate(layers.coat) * 15.0)) / 255.0;
}

float2 unpackCoat(float packed) {
    uint bits = uint(round(packed * 255.0));
    return float2(bits >> 4, bits & 15) / 15.0;
}

#endif
