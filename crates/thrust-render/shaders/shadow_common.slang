#ifndef THRUST_SHADOW_COMMON
#define THRUST_SHADOW_COMMON
#include "clusters.slang"

[vk::constant_id(2)] const bool CUTOUT = false;

struct ShadowCorner {
    float4 position: SV_Position;
    float2 uv: TEXCOORD0;
    nointerpolation uint albedo: TEXCOORD1;
    nointerpolation float footprint: TEXCOORD2;
};

#endif
