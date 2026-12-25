#ifndef THRUST_LAMP_COMMON
#define THRUST_LAMP_COMMON
#include "clusters.slang"

[vk::constant_id(2)] const bool CUTOUT = false;

struct LampCorner {
    float4 position: SV_Position;
    float3 away: TEXCOORD0;
    float2 uv: TEXCOORD1;
    nointerpolation uint albedo: TEXCOORD2;
};

struct LampFace {
    bool hidden: SV_CullPrimitive;
};

uint lampSlot(LampHead* head, uint view, bool cutout, uint index) {
    return cutout ? (view + 1) * head->limit - 1 - index : view * head->limit + index;
}

#endif
