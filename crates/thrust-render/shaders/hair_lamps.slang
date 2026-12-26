#ifndef THRUST_HAIR_LAMPS
#define THRUST_HAIR_LAMPS
#include "hair.slang"
#include "lights.slang"

float strandFacing(float3 normal, float3 light) {
    return 0.35 + 0.65 * abs(dot(normal, light));
}

float widerStrand(Light light, float roughness, float distance) {
    if ((light.flags & LAMP_PANEL) == 0) return roughness;
    return min(roughness + 0.25 * max(light.shape.x, light.shape.y) / distance, 1.0);
}

float3 hairGloss(Frame* frame, float3 position, float3 along, float3 normal, float3 view, float3 albedo, float roughness, float3 arrived) {
    static const int MOST_LAMPS = 8;
    float3 gloss = float3(0.0);
    float3 open = float3(0.0);
    float3 direction;
    float distance;
    uint node = 0;
    uint lamp = nextLamp(frame, position, node);
    [loop]
    for (int i = 0; i < MOST_LAMPS && lamp != NO_LAMP; i++) {
        float3 reached = lampIrradiance(frame, lamp, position, normal, true, direction, distance);
        open += reached;
        gloss += reached / strandFacing(normal, direction) * hairShine(along, normal, view, direction, albedo, widerStrand(frame->lights[lamp], roughness, distance));
        lamp = nextLamp(frame, position, node);
    }
    return gloss * saturate(luminance(arrived) / max(luminance(open), 1e-6));
}

float3 seenHairGloss(Frame* frame, Surface surface, float3 along, float3 view, float3 origin, inout Random random) {
    float3 direction;
    float distance;
    float total = 0.0;
    float chosenWeight = 0.0;
    uint chosen = NO_LAMP;
    uint node = 0;
    for (uint lamp = nextLamp(frame, surface.position, node); lamp != NO_LAMP; lamp = nextLamp(frame, surface.position, node)) {
        float weight = luminance(lampIrradiance(frame, lamp, surface.position, surface.shading, true, direction, distance));
        if (weight <= 0.0) continue;
        total += weight;
        if (random.next() * total < weight) {
            chosen = lamp;
            chosenWeight = weight;
        }
    }
    if (chosenWeight <= 1e-6) return float3(0.0);
    float3 value = lampSample(frame, chosen, surface.position, origin, surface.shading, true, random, direction, distance);
    float3 shine = hairShine(along, surface.shading, view, direction, surface.albedo, surface.roughness) / strandFacing(surface.shading, direction);
    return value * shine * (traceVisibility(frame, origin, direction, max(distance, 0.0)) * total / chosenWeight);
}

#endif
