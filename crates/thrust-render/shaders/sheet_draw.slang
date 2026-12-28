#ifndef THRUST_SHEET_DRAW
#define THRUST_SHEET_DRAW
#include "common.slang"
#include "mixing.slang"

static const uint SHAPE = 0;
static const uint CRISP = 2;
static const uint TEXT = 3;

struct Mark {
    float2 center;
    float2 half;
    float2 axis;
    float radius;
    float border;
    uint2 source;
    uint color;
    uint edge;
    uint2 clip;
    uint picture;
    uint kind;
};

struct MarkCorner {
    float4 position: SV_Position;
    noperspective float2 local: TEXCOORD0;
    nointerpolation uint item: TEXCOORD1;
};

Mark* sheetMarks() {
    return (Mark*)(uint64_t(push.source) | (uint64_t(push.target) << 32));
}

uint4 unpackSides(uint2 packed) {
    return uint4(packed.x & 0xffff, packed.x >> 16, packed.y & 0xffff, packed.y >> 16);
}

#endif
