#ifndef THRUST_LINE_DRAW
#define THRUST_LINE_DRAW
#include "common.slang"

struct Stroke {
    float4 position: SV_Position;
    noperspective float across: TEXCOORD0;
    float3 place: TEXCOORD1;
    nointerpolation float4 color: TEXCOORD2;
    nointerpolation float reach: TEXCOORD3;
};

#endif
