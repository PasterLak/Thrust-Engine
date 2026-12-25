#ifndef THRUST_SURFACES
#define THRUST_SURFACES
#include "common.slang"

struct Primary {
    float distance;
    float3 shading;
    float3 normal;
    float3 albedo;
    float roughness;
    float metal;
    float glow;
    float kind;
    float occlusion;
};

#endif
