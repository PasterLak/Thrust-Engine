#ifndef THRUST_PARTICLE_DRAW
#define THRUST_PARTICLE_DRAW
#include "particle_look.slang"

struct Corner {
    float4 position: SV_Position;
    float2 place: TEXCOORD0;
    nointerpolation float3 color: TEXCOORD1;
    nointerpolation float opacity: TEXCOORD2;
    float distance: TEXCOORD3;
    nointerpolation float depth: TEXCOORD4;
    nointerpolation uint shape: TEXCOORD5;
    nointerpolation float3 center: TEXCOORD6;
    nointerpolation float size: TEXCOORD7;
    nointerpolation float2 life: TEXCOORD8;
};

#endif
