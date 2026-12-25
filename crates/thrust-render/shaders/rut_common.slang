#include "common.slang"

struct Mark {
    float4 position: SV_Position;
    noperspective float2 local: LOCAL;
    nointerpolation float4 shape: SHAPE;
};
