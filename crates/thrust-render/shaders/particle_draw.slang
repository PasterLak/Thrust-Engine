#ifndef THRUST_PARTICLE_DRAW
#define THRUST_PARTICLE_DRAW
#include "common.slang"

static const uint PER_GROUP = 64;
static const uint SHAPE_SOFT = 0;
static const uint SHAPE_STREAK = 1;
static const uint SHAPE_CHIP = 2;

struct Corner {
    float4 position: SV_Position;
    float2 place: TEXCOORD0;
    nointerpolation float3 color: TEXCOORD1;
    nointerpolation float opacity: TEXCOORD2;
    nointerpolation float distance: TEXCOORD3;
    nointerpolation float depth: TEXCOORD4;
    nointerpolation uint shape: TEXCOORD5;
    nointerpolation float3 center: TEXCOORD6;
    nointerpolation float size: TEXCOORD7;
};

#endif
