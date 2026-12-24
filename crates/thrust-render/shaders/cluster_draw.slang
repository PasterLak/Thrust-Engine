#ifndef THRUST_CLUSTER_DRAW
#define THRUST_CLUSTER_DRAW
#include "clusters.slang"

[vk::constant_id(2)] const bool CUTOUT = false;

struct Corner {
    float4 position: SV_Position;
    float2 uv: TEXCOORD0;
    nointerpolation uint albedo: TEXCOORD1;
};

struct Face {
    uint id: SV_PrimitiveID;
};

#endif
